use arboard::Clipboard;

use crate::{Captured, ClipboardSource, Error, Result};

/// Polls the clipboard through `arboard` and reports when the text changes.
///
/// X11 and Wayland do not expose a cheap "change counter" like macOS, so this
/// compares the text itself. It cannot see password-manager hints yet
/// (`x-kde-passwordManagerHint`); the native watchers planned for milestone 4 will.
pub struct ArboardSource {
    clipboard: Clipboard,
    last: Option<Option<String>>,
}

impl ArboardSource {
    pub fn new() -> Result<ArboardSource> {
        let clipboard = Clipboard::new().map_err(|e| Error::Unavailable(e.to_string()))?;
        log::warn!(
            "password-manager hints are not detected on Linux yet: \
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
}
