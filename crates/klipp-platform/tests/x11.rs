//! X11 integration tests. They need an X server and skip themselves without one:
//!
//! ```sh
//! Xvfb :99 -noreset & DISPLAY=:99 cargo test -p klipp-platform --test x11
//! ```
#![cfg(target_os = "linux")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use klipp_platform::{AppRef, Captured, ClipboardSource, system};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask, InputFocus,
    KeyButMask, PropMode, Property, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

/// The tests share one clipboard, so they take turns.
static CLIPBOARD: Mutex<()> = Mutex::new(());

fn x11() -> Option<MutexGuard<'static, ()>> {
    let display = std::env::var_os("DISPLAY").is_some_and(|d| !d.is_empty());
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty());
    if !display || wayland || std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland") {
        eprintln!("skipped: needs an X11 session (DISPLAY set, not Wayland)");
        return None;
    }
    Some(CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner()))
}

fn watcher() -> Box<dyn ClipboardSource> {
    let mut source = klipp_platform::system_clipboard().expect("clipboard source");
    assert_eq!(source.backend_name(), "X11 (XFixes)");
    // The first poll reports what is on the clipboard already.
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

/// A minimal clipboard owner, serving `targets` and `text` (as UTF8_STRING),
/// incrementally in `incr_chunk`-sized pieces when given.
struct Owner {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Vec<String>>>,
}

impl Owner {
    fn start(targets: &[&str], text: Vec<u8>, incr_chunk: Option<usize>) -> Owner {
        let stop = Arc::new(AtomicBool::new(false));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let targets: Vec<String> = targets.iter().map(|t| t.to_string()).collect();
        let thread = {
            let stop = stop.clone();
            std::thread::spawn(move || serve(&targets, &text, incr_chunk, &stop, ready_tx))
        };
        ready_rx
            .recv_timeout(Duration::from_secs(5))
            .expect("owner ready");
        Owner {
            stop,
            thread: Some(thread),
        }
    }

    /// Stops serving and returns the target names that were requested.
    fn finish(mut self) -> Vec<String> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap()
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn intern(conn: &RustConnection, name: &str) -> Atom {
    conn.intern_atom(false, name.as_bytes())
        .unwrap()
        .reply()
        .unwrap()
        .atom
}

fn serve(
    targets: &[String],
    text: &[u8],
    incr_chunk: Option<usize>,
    stop: &AtomicBool,
    ready: std::sync::mpsc::Sender<()>,
) -> Vec<String> {
    let (conn, screen) = RustConnection::connect(None).unwrap();
    let root = conn.setup().roots[screen].root;
    let window = conn.generate_id().unwrap();
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        window,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        COPY_FROM_PARENT,
        &CreateWindowAux::new(),
    )
    .unwrap()
    .check()
    .unwrap();
    let clipboard = intern(&conn, "CLIPBOARD");
    let targets_atom = intern(&conn, "TARGETS");
    let utf8 = intern(&conn, "UTF8_STRING");
    let incr = intern(&conn, "INCR");
    let offered: Vec<Atom> = targets.iter().map(|t| intern(&conn, t)).collect();
    conn.set_selection_owner(window, clipboard, CURRENT_TIME).unwrap();
    let owner = conn
        .get_selection_owner(clipboard)
        .unwrap()
        .reply()
        .unwrap()
        .owner;
    assert_eq!(owner, window);
    ready.send(()).unwrap();

    let mut requested = Vec::new();
    // An incremental transfer in progress: (requestor, property, bytes sent).
    let mut incr_state: Option<(u32, Atom, usize)> = None;
    while !stop.load(Ordering::Relaxed) {
        let Some(event) = conn.poll_for_event().unwrap() else {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        };
        match event {
            Event::SelectionRequest(req) => {
                let name = conn.get_atom_name(req.target).unwrap().reply().unwrap().name;
                requested.push(String::from_utf8(name).unwrap());
                let mut property = req.property;
                if req.target == targets_atom {
                    conn.change_property32(
                        PropMode::REPLACE,
                        req.requestor,
                        req.property,
                        AtomEnum::ATOM,
                        &offered,
                    )
                    .unwrap();
                } else if req.target == utf8 && offered.contains(&utf8) {
                    match incr_chunk {
                        Some(chunk) if text.len() > chunk => {
                            conn.change_window_attributes(
                                req.requestor,
                                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
                            )
                            .unwrap();
                            conn.change_property32(
                                PropMode::REPLACE,
                                req.requestor,
                                req.property,
                                incr,
                                &[text.len() as u32],
                            )
                            .unwrap();
                            incr_state = Some((req.requestor, req.property, 0));
                        }
                        _ => {
                            conn.change_property8(PropMode::REPLACE, req.requestor, req.property, utf8, text)
                                .unwrap();
                        }
                    }
                } else {
                    property = NONE;
                }
                let notify = SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: req.time,
                    requestor: req.requestor,
                    selection: req.selection,
                    target: req.target,
                    property,
                };
                conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify)
                    .unwrap();
                conn.flush().unwrap();
            }
            Event::PropertyNotify(p) if p.state == Property::DELETE => {
                if let Some((requestor, property, sent)) = incr_state
                    && p.window == requestor
                    && p.atom == property
                {
                    let chunk = incr_chunk.unwrap();
                    let end = (sent + chunk).min(text.len());
                    // Writes errors (BadWindow) asynchronously if the requestor gave up.
                    let _ =
                        conn.change_property8(PropMode::REPLACE, requestor, property, utf8, &text[sent..end]);
                    incr_state = (end > sent).then_some((requestor, property, end));
                    conn.flush().unwrap();
                }
            }
            _ => {}
        }
    }
    requested
}

#[test]
fn reports_text_written_by_klipp() {
    let Some(_turn) = x11() else { return };
    let mut source = watcher();
    let text = format!("klipp x11 test {}", std::process::id());
    system::write_text(&text).unwrap();
    assert_eq!(next_capture(&mut *source), Some(Captured::Text(text)));
    // Nothing more until the next copy.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(source.poll().unwrap(), None);
}

#[test]
fn reports_text_from_another_app() {
    let Some(_turn) = x11() else { return };
    let mut source = watcher();
    let owner = Owner::start(&["TARGETS", "UTF8_STRING"], "xin chào, Klipp".into(), None);
    assert_eq!(
        next_capture(&mut *source),
        Some(Captured::Text("xin chào, Klipp".into()))
    );
    assert_eq!(owner.finish(), ["TARGETS", "UTF8_STRING"]);
}

#[test]
fn password_manager_hint_is_sensitive_and_text_is_never_read() {
    let Some(_turn) = x11() else { return };
    let mut source = watcher();
    let owner = Owner::start(
        &["TARGETS", "UTF8_STRING", "x-kde-passwordManagerHint"],
        "hunter2".into(),
        None,
    );
    assert_eq!(next_capture(&mut *source), Some(Captured::Sensitive));
    assert_eq!(owner.finish(), ["TARGETS"]);
}

#[test]
fn non_text_content_is_unsupported() {
    let Some(_turn) = x11() else { return };
    let mut source = watcher();
    let owner = Owner::start(&["TARGETS", "image/png"], Vec::new(), None);
    assert_eq!(next_capture(&mut *source), Some(Captured::Unsupported));
    assert_eq!(owner.finish(), ["TARGETS"]);
}

#[test]
fn incremental_transfer() {
    let Some(_turn) = x11() else { return };
    let mut source = watcher();
    let text = "0123456789abcdef".repeat(40_000); // 640 KB
    let owner = Owner::start(
        &["TARGETS", "UTF8_STRING"],
        text.clone().into_bytes(),
        Some(64 * 1024),
    );
    assert_eq!(next_capture(&mut *source), Some(Captured::Text(text)));
    drop(owner);
}

#[test]
fn oversized_incremental_transfer_is_unsupported() {
    let Some(_turn) = x11() else { return };
    let mut source = watcher();
    let text = vec![b'x'; 1024 * 1024 + 1];
    let owner = Owner::start(&["TARGETS", "UTF8_STRING"], text, Some(256 * 1024));
    assert_eq!(next_capture(&mut *source), Some(Captured::Unsupported));
    drop(owner);
    // The watcher still works afterwards.
    let again = format!("after the big one {}", std::process::id());
    system::write_text(&again).unwrap();
    assert_eq!(next_capture(&mut *source), Some(Captured::Text(again)));
}

#[test]
fn xclip_copy_is_reported() {
    let Some(_turn) = x11() else { return };
    if std::process::Command::new("xclip")
        .arg("-version")
        .output()
        .is_err()
    {
        eprintln!("skipped: xclip is not installed");
        return;
    }
    let mut source = watcher();
    let mut child = std::process::Command::new("xclip")
        .args(["-selection", "clipboard", "-quiet"])
        .stdin(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    use std::io::Write;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"copied with xclip")
        .unwrap();
    let captured = next_capture(&mut *source);
    let _ = child.kill();
    let _ = child.wait();
    assert_eq!(captured, Some(Captured::Text("copied with xclip".into())));
}

#[test]
fn send_paste_types_ctrl_v_into_the_focused_window() {
    let Some(_turn) = x11() else { return };
    let (conn, screen) = RustConnection::connect(None).unwrap();
    let root = conn.setup().roots[screen].root;
    let window = conn.generate_id().unwrap();
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        window,
        root,
        0,
        0,
        100,
        100,
        0,
        WindowClass::INPUT_OUTPUT,
        COPY_FROM_PARENT,
        // Override-redirect: a window manager, if any, leaves it (and its focus) alone.
        &CreateWindowAux::new()
            .override_redirect(1)
            .event_mask(EventMask::KEY_PRESS | EventMask::KEY_RELEASE),
    )
    .unwrap();
    conn.map_window(window).unwrap();
    conn.set_input_focus(InputFocus::POINTER_ROOT, window, CURRENT_TIME)
        .unwrap();
    conn.sync().unwrap();

    // Without a window manager there is no _NET_ACTIVE_WINDOW to check the target against.
    system::send_paste(system::frontmost_app().unwrap_or(AppRef { pid: 1 })).unwrap();

    let setup = conn.setup();
    let mapping = conn
        .get_keyboard_mapping(setup.min_keycode, setup.max_keycode - setup.min_keycode + 1)
        .unwrap()
        .reply()
        .unwrap();
    let keysym = |keycode: u8| {
        let per = usize::from(mapping.keysyms_per_keycode);
        mapping.keysyms[usize::from(keycode - setup.min_keycode) * per]
    };
    let mut seen = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    while seen.len() < 4 && Instant::now() < deadline {
        match conn.poll_for_event().unwrap() {
            Some(Event::KeyPress(k)) => seen.push(("press", keysym(k.detail), u16::from(k.state))),
            Some(Event::KeyRelease(k)) => seen.push(("release", keysym(k.detail), u16::from(k.state))),
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    let ctrl = u16::from(KeyButMask::CONTROL);
    assert_eq!(
        seen,
        [
            ("press", 0xffe3, 0),
            ("press", 0x76, ctrl),
            ("release", 0x76, ctrl),
            ("release", 0xffe3, ctrl),
        ]
    );
    assert!(system::accessibility_trusted());
}

#[test]
fn pointer_location_is_reported() {
    let Some(_turn) = x11() else { return };
    let (x, y) = system::pointer_location().expect("pointer");
    assert!(x >= 0.0 && y >= 0.0);
}

/// Needs an EWMH window manager (for example `openbox &`); skipped without one.
#[test]
fn frontmost_and_activate_follow_the_window_manager() {
    let Some(_turn) = x11() else { return };
    let (conn, screen) = RustConnection::connect(None).unwrap();
    let root = conn.setup().roots[screen].root;
    let wm_check = intern(&conn, "_NET_SUPPORTING_WM_CHECK");
    let wm = conn
        .get_property(false, root, wm_check, AtomEnum::WINDOW, 0, 1)
        .unwrap()
        .reply()
        .unwrap();
    if wm.value.is_empty() {
        eprintln!("skipped: no EWMH window manager");
        return;
    }
    let wm_pid = intern(&conn, "_NET_WM_PID");
    let me = std::process::id();
    let other = 999_999u32;
    for pid in [me, other] {
        let window = conn.generate_id().unwrap();
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            window,
            root,
            0,
            0,
            50,
            50,
            0,
            WindowClass::INPUT_OUTPUT,
            COPY_FROM_PARENT,
            &CreateWindowAux::new(),
        )
        .unwrap();
        conn.change_property32(PropMode::REPLACE, window, wm_pid, AtomEnum::CARDINAL, &[pid])
            .unwrap();
        conn.map_window(window).unwrap();
    }
    conn.sync().unwrap();

    for pid in [me, other, me] {
        let app = AppRef { pid: pid as i32 };
        let deadline = Instant::now() + Duration::from_secs(5);
        while system::frontmost_app() != Some(app) {
            assert!(Instant::now() < deadline, "pid {pid} never came to the front");
            system::activate_app(app);
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // `me` is in front, so pasting into the other app is refused.
    let err = system::send_paste(AppRef { pid: other as i32 }).unwrap_err();
    assert!(err.to_string().contains("another app"), "{err}");
    assert!(!system::activate_app(AppRef { pid: 424_242 }));
}
