//! Linux: the minimum for milestone 2. Typing the paste shortcut, finding the
//! caret and focus handling arrive with the native X11/Wayland work (milestone 4).

use std::sync::Mutex;

use crate::{AppRef, Error, Rect, Result};

/// Kept alive for as long as Klipp runs: on X11 the clipboard owner has to stay
/// around to hand the content to other apps.
static OWNER: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

pub fn write_text(text: &str) -> Result<()> {
    let mut owner = OWNER
        .lock()
        .map_err(|_| Error::Backend("clipboard lock poisoned".into()))?;
    if owner.is_none() {
        *owner = Some(arboard::Clipboard::new().map_err(|e| Error::Unavailable(e.to_string()))?);
    }
    let clipboard = owner.as_mut().expect("set just above");
    clipboard
        .set_text(text)
        .map_err(|e| Error::Backend(e.to_string()))
}

pub fn accessibility_trusted() -> bool {
    true
}

pub fn open_accessibility_settings() -> Result<()> {
    Err(Error::Unsupported(
        "there is no accessibility permission to grant on Linux".into(),
    ))
}

pub fn send_paste(_target: AppRef) -> Result<()> {
    Err(Error::Unsupported(
        "automatic pasting is not available on Linux yet; press Ctrl+V".into(),
    ))
}

pub fn frontmost_app() -> Option<AppRef> {
    None
}

pub fn activate_app(_app: AppRef) -> bool {
    false
}

/// Not available here; callers fall back to the windowing toolkit's cursor position.
pub fn pointer_location() -> Option<(f64, f64)> {
    None
}

pub fn reduce_transparency() -> bool {
    false
}

pub fn caret_rect() -> Option<Rect> {
    None
}
