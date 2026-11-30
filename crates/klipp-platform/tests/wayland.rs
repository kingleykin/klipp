//! Wayland integration tests. They need a compositor with the data-control
//! protocol and skip themselves without `WAYLAND_DISPLAY`, for example:
//!
//! ```sh
//! WLR_BACKENDS=headless WLR_RENDERER=pixman sway &
//! WAYLAND_DISPLAY=wayland-1 cargo test -p klipp-platform --test wayland
//! ```
#![cfg(target_os = "linux")]

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use klipp_platform::{AppRef, Captured, ClipboardSource, system};
use wl_clipboard_rs::copy::{MimeSource, MimeType, Options, Source};

static CLIPBOARD: Mutex<()> = Mutex::new(());

fn wayland() -> Option<MutexGuard<'static, ()>> {
    if !std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty()) {
        eprintln!("skipped: needs a Wayland compositor (WAYLAND_DISPLAY)");
        return None;
    }
    Some(CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()))
}

fn watcher() -> Box<dyn ClipboardSource> {
    let mut source = klipp_platform::system_clipboard().expect("clipboard source");
    assert_eq!(source.backend_name(), "Wayland (data-control)");
    source.poll().expect("first poll");
    source
}

fn next_capture(source: &mut dyn ClipboardSource) -> Option<Captured> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Some(captured) = source.poll().expect("poll") {
            return Some(captured);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

fn copy(offers: &[(&str, &[u8])]) {
    let sources = offers
        .iter()
        .map(|(mime, bytes)| MimeSource {
            source: Source::Bytes((*bytes).into()),
            mime_type: MimeType::Specific(mime.to_string()),
        })
        .collect();
    // Serves from a background thread until something else is copied.
    Options::new().copy_multi(sources).expect("copy");
}

#[test]
fn reports_copied_text() {
    let Some(_turn) = wayland() else { return };
    let mut source = watcher();
    copy(&[("text/plain;charset=utf-8", "xin chào, Wayland".as_bytes())]);
    assert_eq!(
        next_capture(&mut *source),
        Some(Captured::Text("xin chào, Wayland".into()))
    );
}

#[test]
fn reports_text_written_by_klipp() {
    let Some(_turn) = wayland() else { return };
    let mut source = watcher();
    let text = format!("klipp wayland test {}", std::process::id());
    system::write_text(&text).unwrap();
    assert_eq!(next_capture(&mut *source), Some(Captured::Text(text)));
}

#[test]
fn password_manager_hint_is_sensitive() {
    let Some(_turn) = wayland() else { return };
    let mut source = watcher();
    copy(&[
        ("text/plain;charset=utf-8", b"hunter2"),
        ("x-kde-passwordManagerHint", b"secret"),
    ]);
    assert_eq!(next_capture(&mut *source), Some(Captured::Sensitive));
}

#[test]
fn oversized_text_is_unsupported() {
    let Some(_turn) = wayland() else { return };
    let mut source = watcher();
    let big = vec![b'x'; 1024 * 1024 + 1];
    copy(&[("text/plain;charset=utf-8", &big)]);
    assert_eq!(next_capture(&mut *source), Some(Captured::Unsupported));
}

#[test]
fn image_is_unsupported() {
    let Some(_turn) = wayland() else { return };
    let mut source = watcher();
    copy(&[("image/png", b"\x89PNG")]);
    assert_eq!(next_capture(&mut *source), Some(Captured::Unsupported));
}

#[test]
fn paste_uses_an_installed_tool() {
    let Some(_turn) = wayland() else { return };
    let have_wtype = which("wtype");
    assert_eq!(system::accessibility_trusted(), have_wtype || which("ydotool"));
    if have_wtype {
        system::send_paste(AppRef { pid: 0 }).expect("wtype runs");
    } else if !which("ydotool") {
        let err = system::send_paste(AppRef { pid: 0 }).unwrap_err().to_string();
        assert!(err.contains("wtype") && err.contains("ydotool"), "{err}");
    }
    assert_eq!(system::frontmost_app(), None);
    assert_eq!(system::pointer_location(), None);
}

fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(name).is_file()))
}
