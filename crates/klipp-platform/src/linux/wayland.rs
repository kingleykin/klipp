//! Wayland clipboard watcher through the data-control protocol
//! (`ext-data-control-v1`, or `wlr-data-control` on older compositors).
//!
//! The compositor announces every new selection together with its MIME types, so
//! nothing is read until something new is copied, and content offering a
//! password-manager hint is reported as [`Captured::Sensitive`] without its text
//! being transferred. GNOME (Mutter) does not implement data-control; there
//! [`DataControlSource::new`] fails and Klipp falls back to XWayland or polling.

use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use wl_clipboard_rs::paste::Seat;
use wl_clipboard_rs::watch::{CancelHandle, ClipboardEvent, ClipboardType, Watcher};

use super::{MAX_TEXT_BYTES, Plan, decode_text, is_latin1, plan};
use crate::{Captured, ClipboardSource, Error, Result};

/// How long the app that copied gets to hand over the text.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(2);
/// How long the first poll waits for the current clipboard content.
const FIRST_POLL_WAIT: Duration = Duration::from_millis(500);

/// Runs a [`Watcher`] on its own thread (it blocks until the next selection) and
/// hands its results to [`ClipboardSource::poll`].
pub struct DataControlSource {
    events: Receiver<Result<Captured>>,
    cancel: CancelHandle,
    first_poll: bool,
}

impl DataControlSource {
    pub fn new() -> Result<DataControlSource> {
        let (setup_tx, setup_rx) = mpsc::sync_channel(1);
        let (tx, events) = mpsc::channel();
        std::thread::Builder::new()
            .name("klipp-wayland-clipboard".into())
            .spawn(move || {
                let mut watcher = match Watcher::new(ClipboardType::Regular, Seat::Unspecified) {
                    Ok(watcher) => watcher,
                    Err(e) => {
                        let _ = setup_tx.send(Err(Error::Unavailable(e.to_string())));
                        return;
                    }
                };
                let _ = setup_tx.send(Ok(watcher.cancel_handle()));
                run(&mut watcher, &tx);
            })
            .map_err(|e| Error::Backend(e.to_string()))?;
        let cancel = setup_rx
            .recv()
            .map_err(|_| Error::Backend("the Wayland clipboard thread stopped".into()))??;
        Ok(DataControlSource {
            events,
            cancel,
            first_poll: true,
        })
    }
}

/// Reports every selection change until cancelled, the receiver is gone, or the
/// compositor connection fails.
fn run(watcher: &mut Watcher, tx: &mpsc::Sender<Result<Captured>>) {
    loop {
        let captured = match watcher.next_event() {
            Ok(None) => return,
            Err(e) => {
                let _ = tx.send(Err(Error::Backend(format!(
                    "Wayland clipboard watcher stopped: {e}"
                ))));
                return;
            }
            // The owner quit or cleared the clipboard: nothing was copied.
            Ok(Some(ClipboardEvent::Cleared { .. })) => continue,
            Ok(Some(ClipboardEvent::Changed {
                mime_types,
                mut offer,
                ..
            })) => {
                let offered: Vec<&str> = mime_types.iter().map(String::as_str).collect();
                match plan(&offered) {
                    Plan::Sensitive => Ok(Captured::Sensitive),
                    Plan::NoText => Ok(Captured::Unsupported),
                    // Wayland has no "refused" answer (an owner that cannot convert
                    // just sends nothing), so only the best format is asked for.
                    Plan::Text(formats) => offer
                        .receive(formats[0])
                        .map_err(|e| Error::Backend(e.to_string()))
                        .and_then(read_capped)
                        .map(|bytes| match bytes {
                            Some(bytes) => Captured::Text(decode_text(bytes, is_latin1(formats[0]))),
                            None => Captured::Unsupported,
                        }),
                }
            }
        };
        if tx.send(captured).is_err() {
            return;
        }
    }
}

/// Reads at most [`MAX_TEXT_BYTES`] from the pipe (`None` if there is more), giving
/// up after [`TRANSFER_TIMEOUT`] so an app that never closes its end cannot stall
/// the watcher. Reads are non-blocking with a deadline, and the pipe is closed on
/// return, so a stuck transfer leaves no thread or file descriptor behind.
fn read_capped<P: Read + AsRawFd>(mut pipe: P) -> Result<Option<Vec<u8>>> {
    let fd = pipe.as_raw_fd();
    // SAFETY: `fd` is the open pipe owned by `pipe`, which outlives these calls.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags < 0 || libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) < 0 {
            return Err(Error::Backend(
                "could not make the clipboard pipe non-blocking".into(),
            ));
        }
    }
    let deadline = Instant::now() + TRANSFER_TIMEOUT;
    let mut bytes = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        match pipe.read(&mut buf) {
            Ok(0) => return Ok(Some(bytes)),
            Ok(n) => {
                bytes.extend_from_slice(&buf[..n]);
                if bytes.len() > MAX_TEXT_BYTES {
                    return Ok(None);
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(Error::Backend(
                        "the app that owns the clipboard did not answer".into(),
                    ));
                }
                let mut pfd = libc::pollfd {
                    fd,
                    events: libc::POLLIN,
                    revents: 0,
                };
                let ms = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
                // SAFETY: one valid pollfd; a failure (EINTR) just loops again.
                unsafe { libc::poll(&mut pfd, 1, ms) };
            }
            Err(e) => return Err(Error::Backend(format!("reading the clipboard: {e}"))),
        }
    }
}

impl ClipboardSource for DataControlSource {
    /// Does not wait for changes (except on the first call, briefly, for the current
    /// content). When several changes are queued, reports the newest.
    fn poll(&mut self) -> Result<Option<Captured>> {
        let mut newest = None;
        if std::mem::take(&mut self.first_poll) {
            match self.events.recv_timeout(FIRST_POLL_WAIT) {
                Ok(item) => newest = Some(item),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(stopped()),
            }
        }
        loop {
            match self.events.try_recv() {
                // The newest result wins, whether it is content or an error.
                Ok(item) => newest = Some(item),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) if newest.is_some() => break,
                Err(TryRecvError::Disconnected) => return Err(stopped()),
            }
        }
        newest.transpose()
    }

    fn backend_name(&self) -> &'static str {
        "Wayland (data-control)"
    }
}

fn stopped() -> Error {
    Error::Backend("the Wayland clipboard watcher stopped".into())
}

impl Drop for DataControlSource {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
