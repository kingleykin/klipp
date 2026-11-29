//! macOS-only window tweaks.

use objc2_app_kit::{NSWindow, NSWindowCollectionBehavior};
use tauri::WebviewWindow;

/// Lets the popup appear on every Space, including over full-screen apps,
/// instead of switching back to the desktop Space when it opens.
pub fn allow_over_full_screen_apps(win: &WebviewWindow) {
    let Ok(ptr) = win.ns_window() else { return };
    // SAFETY: Tauri hands out the live NSWindow of this webview window, and this
    // runs on the main thread (inside `setup`), where AppKit must be used.
    let ns_window: &NSWindow = unsafe { &*ptr.cast::<NSWindow>() };
    let behavior = ns_window.collectionBehavior()
        | NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::FullScreenAuxiliary;
    ns_window.setCollectionBehavior(behavior);
}
