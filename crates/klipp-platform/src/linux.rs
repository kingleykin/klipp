//! Linux clipboard watchers.
//!
//! In order of preference:
//!
//! 1. Wayland sessions: [`wayland::DataControlSource`], which listens for selection
//!    changes through the data-control protocol (`ext-data-control-v1` or
//!    `wlr-data-control`: KDE Plasma, Sway, Hyprland and other wlroots
//!    compositors). GNOME does not offer data-control.
//! 2. X11 sessions (and Wayland sessions without data-control but with XWayland):
//!    [`x11::XFixesSource`], which gets change notifications from the XFixes
//!    extension.
//! 3. [`ArboardSource`], which compares the clipboard text every poll and cannot see
//!    password-manager hints.
//!
//! The first two read the offered formats before the content, so anything a
//! password manager marks as secret (see [`SENSITIVE_TYPES`]) is reported as
//! [`Captured::Sensitive`] without its text ever being transferred.

use std::ffi::OsStr;

use arboard::Clipboard;

use crate::{Captured, ClipboardSource, Error, Result};

pub(crate) mod uinput;
pub(crate) mod wayland;
pub(crate) mod x11;

/// Formats (X11 targets / Wayland MIME types) that mark clipboard content as a
/// secret that clipboard managers should not keep.
///
/// - `x-kde-passwordManagerHint` is set by KeePassXC and other KDE-aware apps, with
///   the value `secret`. Klipp does not read the value: the type being offered is
///   enough to skip the entry.
/// - The `org.nspasteboard.*` names are the macOS conventions
///   (<http://nspasteboard.org>), which some cross-platform apps also offer as
///   MIME types on Linux.
pub(crate) const SENSITIVE_TYPES: &[&str] = &[
    "x-kde-passwordManagerHint",
    "org.nspasteboard.ConcealedType",
    "org.nspasteboard.TransientType",
];

/// Largest text Klipp transfers from another app; the history refuses anything
/// bigger anyway.
pub(crate) const MAX_TEXT_BYTES: usize = klipp_core::store::MAX_TEXT_BYTES;

pub(crate) fn is_sensitive_type(name: &str) -> bool {
    SENSITIVE_TYPES.contains(&name)
}

/// Plain-text formats Klipp reads, best first. `STRING` is Latin-1 (ICCCM, see
/// [`is_latin1`]); the others are UTF-8 in practice.
pub(crate) const TEXT_TYPES: &[&str] = &["UTF8_STRING", "text/plain;charset=utf-8", "text/plain", "STRING"];

pub(crate) fn is_latin1(format: &str) -> bool {
    format == "STRING"
}

/// What to do with a clipboard offer, decided from its formats alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Plan {
    /// Marked secret: report [`Captured::Sensitive`] and read nothing.
    Sensitive,
    /// Read the text in the first of these formats the owner actually provides.
    /// (Some advertise formats they then refuse: arboard lists
    /// `text/plain;charset=utf-8` but only serves `UTF8_STRING`.)
    Text(Vec<&'static str>),
    /// No plain text on offer (an image, files…).
    NoText,
}

pub(crate) fn plan(offered: &[&str]) -> Plan {
    if offered.iter().any(|t| is_sensitive_type(t)) {
        return Plan::Sensitive;
    }
    let formats: Vec<&'static str> = TEXT_TYPES
        .iter()
        .copied()
        .filter(|t| offered.contains(t))
        .collect();
    if formats.is_empty() {
        Plan::NoText
    } else {
        Plan::Text(formats)
    }
}

/// The kind of graphical session Klipp runs in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Session {
    /// A Wayland compositor is reachable (`WAYLAND_DISPLAY`).
    Wayland,
    /// An X server is reachable (`DISPLAY`) and the session is not Wayland.
    X11,
    /// Neither: a text console, SSH without forwarding, a container…
    None,
}

impl Session {
    pub(crate) fn current() -> Session {
        let var = |name| std::env::var_os(name);
        Session::detect(
            var("XDG_SESSION_TYPE").as_deref(),
            var("WAYLAND_DISPLAY").as_deref(),
            var("DISPLAY").as_deref(),
        )
    }

    /// `XDG_SESSION_TYPE` decides when it names x11 or wayland; otherwise a
    /// non-empty `WAYLAND_DISPLAY` means Wayland, and a non-empty `DISPLAY` X11.
    pub(crate) fn detect(
        session_type: Option<&OsStr>,
        wayland_display: Option<&OsStr>,
        display: Option<&OsStr>,
    ) -> Session {
        let set = |v: Option<&OsStr>| v.is_some_and(|v| !v.is_empty());
        match session_type.and_then(OsStr::to_str) {
            Some("x11") if set(display) => Session::X11,
            Some("x11") => Session::None,
            Some("wayland") if set(wayland_display) => Session::Wayland,
            Some("wayland") if set(display) => Session::X11,
            _ if set(wayland_display) => Session::Wayland,
            _ if set(display) => Session::X11,
            _ => Session::None,
        }
    }

    pub(crate) fn has_x11() -> bool {
        std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty())
    }
}

/// Picks the best available watcher for this session (see the module docs).
pub(crate) fn system_clipboard() -> Result<Box<dyn ClipboardSource>> {
    let session = Session::current();
    if session == Session::Wayland {
        match wayland::DataControlSource::new() {
            Ok(source) => return Ok(Box::new(source)),
            Err(e) => log::warn!("Wayland clipboard watcher unavailable ({e}); trying XWayland"),
        }
    }
    if session == Session::X11 || (session == Session::Wayland && Session::has_x11()) {
        match x11::XFixesSource::new() {
            Ok(source) => {
                if session == Session::Wayland {
                    log::warn!(
                        "watching the clipboard through XWayland: depending on the compositor, \
                         copies made in Wayland apps may be missed or show up late"
                    );
                }
                return Ok(Box::new(source));
            }
            Err(e) => {
                log::warn!("X11 clipboard watcher unavailable ({e}); falling back to polling")
            }
        }
    }
    Ok(Box::new(ArboardSource::new()?))
}

/// Polls the clipboard through `arboard` and reports when the text changes: the
/// last resort when neither native watcher works.
///
/// X11 and Wayland do not expose a cheap "change counter" like macOS, so this
/// compares the text itself, and it cannot see password-manager hints.
pub struct ArboardSource {
    clipboard: Clipboard,
    last: Option<Option<String>>,
}

impl ArboardSource {
    pub fn new() -> Result<ArboardSource> {
        let clipboard = Clipboard::new().map_err(|e| Error::Unavailable(e.to_string()))?;
        log::warn!(
            "polling the clipboard without password-manager hints: \
             text copied from a password manager will be recorded"
        );
        Ok(ArboardSource {
            clipboard,
            last: None,
        })
    }
}

impl ClipboardSource for ArboardSource {
    fn poll(&mut self) -> Result<Option<Captured>> {
        let current = match self.clipboard.get_text() {
            Ok(text) => Some(text),
            Err(arboard::Error::ContentNotAvailable) => None,
            Err(e) => return Err(Error::Backend(e.to_string())),
        };
        if self.last.as_ref() == Some(&current) {
            return Ok(None);
        }
        self.last = Some(current.clone());
        Ok(Some(match current {
            Some(text) => Captured::Text(text),
            None => Captured::Unsupported,
        }))
    }

    fn backend_name(&self) -> &'static str {
        "arboard (polling)"
    }
}

/// Text in the encoding a clipboard format promises. Invalid UTF-8 is replaced
/// rather than dropped: the user did copy *something*.
pub(crate) fn decode_text(bytes: Vec<u8>, latin1: bool) -> String {
    if latin1 {
        bytes.into_iter().map(char::from).collect()
    } else {
        String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detect(t: Option<&str>, w: Option<&str>, d: Option<&str>) -> Session {
        Session::detect(t.map(OsStr::new), w.map(OsStr::new), d.map(OsStr::new))
    }

    #[test]
    fn session_detection() {
        assert_eq!(detect(None, None, None), Session::None);
        assert_eq!(detect(None, None, Some(":0")), Session::X11);
        assert_eq!(detect(None, Some("wayland-0"), Some(":0")), Session::Wayland);
        assert_eq!(detect(None, Some(""), Some(":0")), Session::X11);
        assert_eq!(detect(Some("x11"), Some("wayland-0"), Some(":0")), Session::X11);
        assert_eq!(detect(Some("x11"), None, None), Session::None);
        assert_eq!(
            detect(Some("wayland"), Some("wayland-0"), Some(":1")),
            Session::Wayland
        );
        // Wayland session but the compositor socket is not exported to us.
        assert_eq!(detect(Some("wayland"), None, Some(":1")), Session::X11);
        assert_eq!(detect(Some("tty"), None, None), Session::None);
        assert_eq!(detect(Some("tty"), Some("wayland-1"), None), Session::Wayland);
    }

    #[test]
    fn sensitive_types() {
        assert!(is_sensitive_type("x-kde-passwordManagerHint"));
        assert!(is_sensitive_type("org.nspasteboard.ConcealedType"));
        assert!(!is_sensitive_type("text/plain"));
        assert!(!is_sensitive_type("x-kde-passwordmanagerhint"));
    }

    #[test]
    fn plans() {
        assert_eq!(plan(&[]), Plan::NoText);
        assert_eq!(plan(&["image/png", "text/html"]), Plan::NoText);
        assert_eq!(
            plan(&["TARGETS", "STRING", "UTF8_STRING", "text/plain"]),
            Plan::Text(vec!["UTF8_STRING", "text/plain", "STRING"])
        );
        assert_eq!(
            plan(&["text/plain", "text/plain;charset=utf-8"]),
            Plan::Text(vec!["text/plain;charset=utf-8", "text/plain"])
        );
        assert_eq!(plan(&["STRING"]), Plan::Text(vec!["STRING"]));
        assert!(is_latin1("STRING") && !is_latin1("UTF8_STRING"));
        // KeePassXC offers the hint next to the text.
        assert_eq!(
            plan(&[
                "text/plain;charset=utf-8",
                "x-kde-passwordManagerHint",
                "UTF8_STRING"
            ]),
            Plan::Sensitive
        );
        assert_eq!(plan(&["x-kde-passwordManagerHint"]), Plan::Sensitive);
    }

    #[test]
    fn decoding() {
        assert_eq!(decode_text(b"caf\xc3\xa9".to_vec(), false), "café");
        assert_eq!(decode_text(b"caf\xe9".to_vec(), true), "café");
        assert_eq!(decode_text(b"caf\xe9".to_vec(), false), "caf\u{fffd}");
    }
}
