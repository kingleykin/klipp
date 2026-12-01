//! Showing, hiding and placing the history popup, and pasting from it.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use klipp_platform::{AppRef, system};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewWindow};

use crate::AppState;
use crate::placement::{self, Area};
use klipp_core::EntryKind;

pub const LABEL: &str = "main";
/// Sent to the popup each time it opens, so it can reset search and selection.
pub const OPENED: &str = "popup-opened";
/// Sent when the popup hides, so it can size itself for next time.
pub const CLOSED: &str = "popup-closed";

/// The popup is this wide; its height follows the content within these limits.
pub const WIDTH: f64 = 380.0;
pub const MIN_HEIGHT: f64 = 200.0;
pub const MAX_HEIGHT: f64 = 560.0;

/// How long the target app may take to come to the front before we give up on
/// pressing ⌘V (switching Spaces takes up to about 0.7 s).
const FOCUS_TIMEOUT: Duration = Duration::from_millis(1200);
/// Where focus cannot be tracked (Wayland): time for the compositor to return
/// focus to the previous window after the popup hides.
const UNTRACKED_FOCUS_DELAY: Duration = Duration::from_millis(250);
/// Pause between the target becoming frontmost and the keystroke, so its key
/// window is ready to receive it.
const SETTLE_DELAY: Duration = Duration::from_millis(40);

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(LABEL)
}

pub fn is_open(app: &AppHandle) -> bool {
    window(app).is_some_and(|w| w.is_visible().unwrap_or(false))
}

pub fn toggle(app: &AppHandle) {
    if is_open(app) { hide(app, true) } else { show(app) }
}

/// Lets the next `show` take focus with the desktop's permission (Wayland): the
/// portal hands an activation token with each shortcut press, and without one
/// GNOME's focus-stealing prevention may leave the popup unfocused.
#[cfg(target_os = "linux")]
pub fn set_activation_token(app: &AppHandle, token: &str) {
    use gtk::prelude::GtkWindowExt;
    if let Some(win) = window(app)
        && let Ok(gtk_window) = win.gtk_window()
    {
        gtk_window.set_startup_id(token);
    }
}

pub fn show(app: &AppHandle) {
    let Some(win) = window(app) else { return };

    // Remember who had focus, to give it back when the popup closes.
    if !is_open(app) {
        let me = std::process::id() as i32;
        let front = system::frontmost_app().filter(|a| a.pid != me);
        if let Ok(mut prev) = app.state::<AppState>().previous_app.lock() {
            *prev = front;
        }
    }

    // Re-placing an open popup would anchor it to its own search field.
    if !is_open(app)
        && let Err(e) = place_window(app, &win)
    {
        // Expected on Wayland, where apps cannot position their windows.
        if cfg!(target_os = "macos") {
            log::warn!("could not position the popup: {e}");
        } else {
            log::debug!("could not position the popup: {e}");
        }
    }
    // The keyboard layout may have changed since the last paste.
    #[cfg(target_os = "macos")]
    let _ = app.run_on_main_thread(system::refresh_paste_key);
    let _ = win.show();
    let _ = win.set_focus();
    let _ = app.emit_to(LABEL, OPENED, ());
}

/// Hides the popup. With `restore_focus`, the app that was in front before it
/// opened is activated again (closing with Esc or the shortcut). When the popup
/// lost focus because the user clicked elsewhere, focus is already where they want it.
pub fn hide(app: &AppHandle, restore_focus: bool) {
    let Some(win) = window(app) else { return };
    let was_open = win.is_visible().unwrap_or(false);
    let _ = win.hide();
    // Use the remembered app at most once, so a later `klipp close` cannot pull
    // an old app to the front.
    let prev = app
        .state::<AppState>()
        .previous_app
        .lock()
        .ok()
        .and_then(|mut p| p.take());
    if !was_open {
        return;
    }
    let _ = app.emit_to(LABEL, CLOSED, ());
    if restore_focus && let Some(prev) = prev {
        system::activate_app(prev);
    }
}

fn previous_app(app: &AppHandle) -> Option<AppRef> {
    app.state::<AppState>().previous_app.lock().ok().and_then(|p| *p)
}

/// Resizes the popup to `height` (clamped). An open popup keeps its anchor, so
/// it grows or shrinks in place instead of jumping.
pub fn fit(app: &AppHandle, height: f64) -> tauri::Result<()> {
    let Some(win) = window(app) else { return Ok(()) };
    let height = height.clamp(MIN_HEIGHT, MAX_HEIGHT).round();
    let scale = win.scale_factor()?;
    let current = win.inner_size()?.to_logical::<f64>(scale);
    if (current.height - height).abs() < 1.0 {
        return Ok(());
    }
    win.set_size(LogicalSize::new(WIDTH, height))?;
    let anchor = app.state::<AppState>().anchor.lock().ok().and_then(|a| *a);
    if is_open(app)
        && let Some(anchor) = anchor
    {
        position_at(app, &win, anchor, (WIDTH, height))?;
    }
    Ok(())
}

fn place_window(app: &AppHandle, win: &WebviewWindow) -> tauri::Result<()> {
    let scale = win.scale_factor()?;
    let size = win.inner_size()?.to_logical::<f64>(scale);

    let anchor = match system::caret_rect() {
        Some(r) => Area {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        },
        None => {
            let (x, y) = match system::pointer_location() {
                Some(p) => p,
                None => {
                    let p = app.cursor_position()?;
                    (p.x / scale, p.y / scale)
                }
            };
            Area {
                x,
                y,
                width: 0.0,
                height: 0.0,
            }
        }
    };

    if let Ok(mut a) = app.state::<AppState>().anchor.lock() {
        *a = Some(anchor);
    }
    position_at(app, win, anchor, (size.width, size.height))
}

fn position_at(app: &AppHandle, win: &WebviewWindow, anchor: Area, size: (f64, f64)) -> tauri::Result<()> {
    let screens: Vec<Area> = app
        .available_monitors()?
        .iter()
        .map(|m| {
            let s = m.scale_factor();
            let wa = m.work_area();
            Area {
                x: wa.position.x as f64 / s,
                y: wa.position.y as f64 / s,
                width: wa.size.width as f64 / s,
                height: wa.size.height as f64 / s,
            }
        })
        .collect();
    let Some(screen) = placement::screen_for(&screens, anchor.x, anchor.y) else {
        return Ok(());
    };
    let (x, y) = placement::place(anchor, size, screen);
    win.set_position(LogicalPosition::new(x, y))
}

/// Puts entry `id` (or the newest entry) on the clipboard and, with `press`,
/// presses the paste shortcut in the target app: the app that was in front before
/// the popup opened, or, with the popup closed, the frontmost app. Returns a short
/// description for the caller.
///
/// Blocks briefly on the database; call it off the main thread when possible.
/// Counts a paste as running until dropped (see `AppState::pastes_running`).
struct PasteRunning(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl PasteRunning {
    fn new(app: &AppHandle) -> Self {
        let counter = app.state::<AppState>().pastes_running.clone();
        counter.fetch_add(1, Ordering::SeqCst);
        Self(counter)
    }
}

impl Drop for PasteRunning {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Whether a paste is still running.
pub fn pasting(app: &AppHandle) -> bool {
    app.state::<AppState>().pastes_running.load(Ordering::SeqCst) > 0
}

pub fn paste(app: &AppHandle, id: Option<i64>, press: bool, plain: bool) -> Result<String, String> {
    let _running = PasteRunning::new(app);
    let state = app.state::<AppState>();
    let store = state.store.clone().ok_or("history is unavailable")?;
    let entry = {
        let store = store.lock().map_err(|_| "history store is unavailable")?;
        match id {
            Some(id) => store.get(id),
            None => store.newest(),
        }
        .map_err(|e| e.to_string())?
        .ok_or_else(|| match id {
            Some(id) => format!("no entry #{id}"),
            None => "the history is empty".to_string(),
        })?
    };

    // One request at a time from here to the clipboard write: an older request
    // (say, a large image still being read) can never overwrite a newer one.
    let _writing = state.paste_lock.lock().map_err(|_| "paste unavailable")?;
    // A newer paste request makes any keystroke still pending from an older one
    // stale: the clipboard no longer holds what that request wanted to paste.
    let generation = state.paste_generation.fetch_add(1, Ordering::SeqCst) + 1;
    // Tell the watcher this write is ours, before it can see it.
    if let Ok(mut own) = state.own_write.lock() {
        *own = Some(crate::OwnWrite {
            text: (entry.kind == EntryKind::Text).then(|| entry.content.clone()),
            at: Instant::now(),
        });
    }
    match entry.kind {
        EntryKind::Image => {
            let png = {
                let store = store.lock().map_err(|_| "history store is unavailable")?;
                store.image_png(entry.id).map_err(|e| e.to_string())?
            }
            .ok_or("the image data is missing")?;
            system::write_image(&png).map_err(|e| e.to_string())?;
        }
        EntryKind::Text if plain || !entry.has_formatting() => {
            system::write_text(&entry.content).map_err(|e| e.to_string())?;
        }
        EntryKind::Text => {
            system::write_clip(&entry.content, entry.html.as_deref(), entry.rtf.as_deref())
                .map_err(|e| e.to_string())?;
        }
    }
    // Move it to the top now; the watcher would too, but not while paused.
    if let Ok(mut store) = store.lock() {
        let _ = store.touch(entry.id);
    }
    crate::notify(app);

    let was_open = is_open(app);
    // Decide the target before `hide` hands focus back (and forgets it).
    let me = std::process::id() as i32;
    let target = if was_open {
        previous_app(app)
    } else {
        system::frontmost_app().filter(|a| a.pid != me)
    };
    if was_open {
        hide(app, true);
    }

    drop(_writing);
    let copied = format!("copied #{}", entry.id);
    if !press {
        return Ok(copied);
    }
    // The keyboard layout may have changed since the popup last opened (or it
    // never did, for a direct paste): look up the paste key on the main thread.
    #[cfg(target_os = "macos")]
    {
        let (tx, rx) = std::sync::mpsc::channel();
        let posted = app.run_on_main_thread(move || {
            system::refresh_paste_key();
            let _ = tx.send(());
        });
        if posted.is_ok() {
            let _ = rx.recv_timeout(Duration::from_millis(500));
        }
    }
    if !crate::can_paste() {
        // Only macOS has a permission page to send the user to.
        if cfg!(target_os = "macos") {
            state.needs_accessibility.store(true, Ordering::Relaxed);
        }
        let _ = app.emit(crate::STATUS_CHANGED, ());
        let why = if cfg!(target_os = "macos") {
            "press ⌘V to paste (Klipp lacks the Accessibility permission)"
        } else {
            "press Ctrl+V to paste (on Wayland, allow keyboard control when the desktop asks)"
        };
        return Ok(format!("{copied}; {why}"));
    }

    // Wayland keeps focus private: we cannot wait for the target to be in front,
    // only give the compositor a moment to return focus after the popup hides.
    if !system::focus_trackable() {
        let app = app.clone();
        let running = PasteRunning::new(&app);
        std::thread::spawn(move || {
            let _running = running;
            std::thread::sleep(UNTRACKED_FOCUS_DELAY);
            if app.state::<AppState>().paste_generation.load(Ordering::SeqCst) != generation {
                return;
            }
            // wtype or ydotool when installed, else the desktop's RemoteDesktop portal.
            let result = system::send_paste(AppRef { pid: 0 }).map_err(|e| e.to_string());
            #[cfg(target_os = "linux")]
            let result = match result {
                Err(_) if crate::remote_paste::available() => crate::remote_paste::press_ctrl_v(&|| {
                    app.state::<AppState>().paste_generation.load(Ordering::SeqCst) == generation
                }),
                other => other,
            };
            if let Err(e) = result {
                log::warn!("entry copied, but not pasted: {e}");
                // A refusal changes what the popup offers (paste or copy).
                crate::status_changed(&app);
            }
        });
        return Ok(format!("pasting #{}", entry.id));
    }
    let Some(target) = target else {
        return Ok(format!("{copied}; no app to paste into"));
    };

    let app = app.clone();
    let running = PasteRunning::new(&app);
    std::thread::spawn(move || {
        let _running = running;
        let current = || app.state::<AppState>().paste_generation.load(Ordering::SeqCst) == generation;
        // Activation is asynchronous (and slow across Spaces): wait until the
        // target is really in front, so ⌘V cannot land in the wrong app.
        let deadline = Instant::now() + FOCUS_TIMEOUT;
        while system::frontmost_app() != Some(target) {
            if Instant::now() >= deadline {
                log::warn!("the target app did not come to the front; entry left on the clipboard");
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(SETTLE_DELAY);
        if !current() {
            log::info!("a newer paste replaced this one; not pressing ⌘V");
            return;
        }
        if let Err(e) = system::send_paste(target) {
            log::warn!("entry copied, but not pasted: {e}");
        }
    });
    Ok(format!("pasting #{}", entry.id))
}
