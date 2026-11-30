//! OS-specific clipboard access.
//!
//! - macOS: polls `NSPasteboard.changeCount` (macOS has no change notification).
//! - Linux: change notifications from Wayland's data-control protocol or X11's
//!   XFixes extension, falling back to polling through `arboard`. See `linux.rs`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

/// Writing the clipboard, pasting into other apps, the caret position and focus.
#[cfg(target_os = "linux")]
#[path = "system_linux.rs"]
pub mod system;
#[cfg(target_os = "macos")]
#[path = "system_macos.rs"]
pub mod system;

/// A rectangle in screen points, origin at the top-left of the main screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Name and identifier of an application, e.g. "Safari" / "com.apple.Safari".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppInfo {
    pub name: String,
    pub id: Option<String>,
}

/// Another running application, so focus can be handed back to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppRef {
    pub pid: i32,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("clipboard is not available: {0}")]
    Unavailable(String),
    #[error("clipboard backend error: {0}")]
    Backend(String),
    #[error("{0}")]
    PermissionDenied(String),
    #[error("{0}")]
    Unsupported(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Something new appeared on the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Captured {
    Text(String),
    /// Text together with the formatting the app offered (HTML and/or RTF).
    Formatted {
        text: String,
        html: Option<String>,
        rtf: Option<Vec<u8>>,
    },
    /// Image data as the app offered it (PNG or TIFF), not yet validated.
    Image(Vec<u8>),
    /// A password manager (or similar) marked the content as concealed or
    /// transient. The content itself is never read.
    Sensitive,
    /// The clipboard changed but holds nothing we record (files, unknown types…).
    Unsupported,
}

/// A source of clipboard changes.
pub trait ClipboardSource: Send {
    /// Returns what was copied since the previous call, or `None` if nothing changed.
    /// The first call reports the current clipboard content.
    fn poll(&mut self) -> Result<Option<Captured>>;

    /// A short name for how this source watches the clipboard, for logs and
    /// `klipp status`-style diagnostics (for example "X11 (XFixes)").
    fn backend_name(&self) -> &'static str {
        "unknown"
    }
}

/// The clipboard source for the current OS.
pub fn system_clipboard() -> Result<Box<dyn ClipboardSource>> {
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::Pasteboard::new()))
    }
    #[cfg(target_os = "linux")]
    {
        let source = linux::system_clipboard()?;
        log::info!("watching the clipboard through {}", source.backend_name());
        Ok(source)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        Err(Error::Unavailable("only macOS and Linux are supported".into()))
    }
}

/// Polls `source` every `interval` until `stop` is set, calling `on_capture` for
/// each change. Errors are logged (at most once every 30 s) and polling goes on.
pub fn watch(
    mut source: Box<dyn ClipboardSource>,
    interval: Duration,
    stop: Arc<AtomicBool>,
    mut on_capture: impl FnMut(Captured),
) {
    const ERROR_LOG_EVERY: Duration = Duration::from_secs(30);
    /// After this many failed polls in a row (a compositor or X server restart,
    /// say), the clipboard connection is set up again.
    const REBUILD_AFTER_ERRORS: u32 = 40;
    let mut last_error_log: Option<Instant> = None;
    let mut errors_in_a_row = 0u32;

    while !stop.load(Ordering::Relaxed) {
        match source.poll() {
            Ok(Some(captured)) => {
                errors_in_a_row = 0;
                on_capture(captured);
            }
            Ok(None) => errors_in_a_row = 0,
            Err(e) => {
                errors_in_a_row += 1;
                if last_error_log.is_none_or(|t| t.elapsed() >= ERROR_LOG_EVERY) {
                    log::warn!("could not read the clipboard: {e}");
                    last_error_log = Some(Instant::now());
                }
                if errors_in_a_row >= REBUILD_AFTER_ERRORS {
                    errors_in_a_row = 0;
                    match system_clipboard() {
                        Ok(fresh) => {
                            log::info!("reconnected to the clipboard");
                            source = fresh;
                        }
                        Err(e) => log::warn!("could not reconnect to the clipboard: {e}"),
                    }
                }
            }
        }
        std::thread::sleep(interval);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    struct Scripted(VecDeque<Result<Option<Captured>>>, Arc<AtomicBool>);

    impl ClipboardSource for Scripted {
        fn poll(&mut self) -> Result<Option<Captured>> {
            let next = self.0.pop_front();
            if self.0.is_empty() {
                self.1.store(true, Ordering::Relaxed);
            }
            next.unwrap_or(Ok(None))
        }
    }

    #[test]
    fn watch_forwards_captures_and_survives_errors() {
        let stop = Arc::new(AtomicBool::new(false));
        let script = VecDeque::from([
            Ok(Some(Captured::Text("one".into()))),
            Err(Error::Backend("boom".into())),
            Ok(None),
            Ok(Some(Captured::Sensitive)),
            Ok(Some(Captured::Text("two".into()))),
        ]);
        let source = Box::new(Scripted(script, stop.clone()));
        let mut seen = Vec::new();
        watch(source, Duration::from_millis(1), stop, |c| seen.push(c));
        assert_eq!(
            seen,
            [
                Captured::Text("one".into()),
                Captured::Sensitive,
                Captured::Text("two".into())
            ]
        );
    }
}
