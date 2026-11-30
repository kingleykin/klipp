//! Wayland clipboard watcher through the data-control protocol
//! (`ext-data-control-v1`, or `wlr-data-control` on older compositors).
//!
//! The compositor announces every new selection together with its MIME types, so
//! nothing is read until something new is copied, and content offering a
//! password-manager hint is reported as [`Captured::Sensitive`] without its text
//! being transferred. GNOME (Mutter) does not implement data-control; there
//! [`DataControlSource::new`] fails and Klipp falls back to XWayland or polling.

use std::io::Read;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::time::Duration;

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
/// the watcher. The reading thread is then left to finish on its own.
fn read_capped(pipe: impl Read + Send + 'static) -> Result<Option<Vec<u8>>> {
    let (tx, rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("klipp-wayland-transfer".into())
        .spawn(move || {
            let mut bytes = Vec::new();
            let result = pipe
                .take(MAX_TEXT_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map(|_| (bytes.len() <= MAX_TEXT_BYTES).then_some(bytes));
            let _ = tx.send(result);
        })
        .map_err(|e| Error::Backend(e.to_string()))?;
    match rx.recv_timeout(TRANSFER_TIMEOUT) {
        Ok(result) => result.map_err(|e| Error::Backend(format!("reading the clipboard: {e}"))),
        Err(_) => Err(Error::Backend(
            "the app that owns the clipboard did not answer".into(),
        )),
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
