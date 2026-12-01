//! Klipp desktop app.
//!
//! Lives in the menu bar (no Dock icon). A global shortcut (⌘⇧V on macOS,
//! Super+Alt+V on Linux) toggles the history popup next to the text caret; choosing
//! an entry pastes it into the app you were typing in. `klipp toggle` and friends
//! control it over a Unix socket.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod i18n;
mod ipc_server;
#[cfg(target_os = "macos")]
mod macos;
mod placement;
mod popup;
#[cfg(target_os = "linux")]
mod portal;
#[cfg(target_os = "linux")]
mod remote_paste;
mod settings;
mod shortcuts;
mod single_instance;
mod tray;
mod updater;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use klipp_core::store::InsertOutcome;
use klipp_core::{Clip, Config, EntryKind, EntrySummary, Source, Store, paths};
use klipp_platform::{AppRef, Captured, system};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};

/// Event sent to the window whenever the stored history changes.
const HISTORY_CHANGED: &str = "history-changed";
/// Event sent when the status (paused, problems…) changes.
pub(crate) const STATUS_CHANGED: &str = "status-changed";
/// Characters of each entry sent to the list view.
const PREVIEW_CHARS: usize = 400;

type SharedStore = Arc<Mutex<Store>>;

pub struct AppState {
    /// `None` when the database could not be opened; `problems` says why.
    store: Option<SharedStore>,
    recording: AtomicBool,
    paused: Arc<AtomicBool>,
    problems: Mutex<Vec<String>>,
    stop_watcher: Arc<AtomicBool>,
    /// The app that had focus before the popup opened.
    previous_app: Mutex<Option<AppRef>>,
    /// Where the open popup is anchored (caret or pointer), for resizing in place.
    anchor: Mutex<Option<placement::Area>>,
    shortcuts: Mutex<Vec<shortcuts::Registered>>,
    /// A paste was attempted without the Accessibility permission.
    needs_accessibility: AtomicBool,
    /// Bumped by every paste request; a pending ⌘V only fires if it is still the latest.
    paste_generation: std::sync::atomic::AtomicU64,
    /// The settings in effect; the Settings window updates them while Klipp runs.
    config: Arc<std::sync::RwLock<Config>>,
    /// False when config.toml could not be read: Settings must not overwrite it.
    config_writable: bool,
    /// Recently deleted entries, newest last, for Undo.
    undo: Mutex<Vec<(klipp_core::Snapshot, std::time::Instant)>>,
    /// Serializes config read-change-save-publish, so concurrent Settings changes
    /// cannot lose each other.
    settings_lock: Mutex<()>,
    /// Serializes paste requests from the generation bump to the clipboard write,
    /// so an older request can never overwrite a newer one's content.
    paste_lock: Mutex<()>,
    /// Pastes still in progress, including the delayed keystroke after the
    /// popup hides; an update restart waits for them.
    pastes_running: Arc<std::sync::atomic::AtomicUsize>,
    /// Shortcuts are off while Settings records a new one.
    shortcuts_suspended: AtomicBool,
    /// What Klipp itself last put on the clipboard, so the watcher does not record
    /// it again (which would, say, drop the formatting after a plain-text paste).
    own_write: Mutex<Option<OwnWrite>>,
    /// Shortcuts go through the desktop portal (Wayland), not the shortcut plugin.
    uses_portal: bool,
    /// Requests to the running portal session, while there is one.
    #[cfg(target_os = "linux")]
    portal: Mutex<Option<tokio::sync::mpsc::Sender<portal::Command>>>,
}

/// Tells the popup to fetch the status again.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn status_changed(app: &AppHandle) {
    let _ = app.emit(STATUS_CHANGED, ());
}

/// Adds a problem to the status and opens the popup so the user sees it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn report_problem(app: &AppHandle, problem: String) {
    log::error!("{problem}");
    if let Ok(mut p) = app.state::<AppState>().problems.lock() {
        p.push(problem);
    }
    let _ = app.emit(STATUS_CHANGED, ());
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || popup::show(&handle));
}

/// Content Klipp wrote to the clipboard and when.
pub(crate) struct OwnWrite {
    /// The text written, or `None` for an image.
    pub text: Option<String>,
    pub at: std::time::Instant,
}

/// The watcher ignores a capture matching Klipp's own write within this time.
const OWN_WRITE_WINDOW: Duration = Duration::from_secs(3);
/// Deleted entries kept for Undo at most (oldest dropped first).
const UNDO_MAX: usize = 20;

/// How long a deleted entry can be brought back.
const UNDO_WINDOW: Duration = Duration::from_secs(5);

impl AppState {
    /// Runs `f` on the store in a blocking worker thread, so a busy database never
    /// freezes the window (synchronous Tauri commands run on the main thread).
    async fn with_store<T, F>(&self, f: F) -> Result<T, String>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> klipp_core::Result<T> + Send + 'static,
    {
        let store = self.store.clone().ok_or("history is unavailable")?;
        tauri::async_runtime::spawn_blocking(move || {
            let mut guard = store
                .lock()
                .map_err(|_| "history store is unavailable".to_string())?;
            f(&mut guard).map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| e.to_string())?
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShortcutView {
    action: &'static str,
    keys: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    recording: bool,
    paused: bool,
    platform: &'static str,
    /// Klipp may press ⌘V for you (always true where no permission exists).
    can_paste: bool,
    /// A paste failed for lack of permission, so the popup should explain.
    needs_accessibility: bool,
    reduce_transparency: bool,
    popup_open: bool,
    shortcuts: Vec<ShortcutView>,
    problems: Vec<String>,
    /// "en" or "vi": the language the window shows.
    language: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EntryView {
    id: i64,
    kind: &'static str,
    has_formatting: bool,
    image_width: Option<u32>,
    image_height: Option<u32>,
    source_name: Option<String>,
    preview: String,
    truncated: bool,
    char_count: usize,
    pinned: bool,
    last_used_at: i64,
}

impl From<EntrySummary> for EntryView {
    fn from(e: EntrySummary) -> Self {
        EntryView {
            id: e.id,
            kind: match e.kind {
                EntryKind::Text => "text",
                EntryKind::Image => "image",
            },
            has_formatting: e.has_formatting,
            image_width: e.image_size.map(|s| s.0),
            image_height: e.image_size.map(|s| s.1),
            source_name: e.source_name.clone(),
            truncated: e.is_truncated(),
            char_count: e.char_count,
            pinned: e.pinned,
            last_used_at: e.last_used_at,
            preview: e.preview,
        }
    }
}

pub(crate) fn notify(app: &AppHandle) {
    if let Err(e) = app.emit(HISTORY_CHANGED, ()) {
        log::warn!("could not notify the window: {e}");
    }
}

pub(crate) fn set_paused(app: &AppHandle, paused: bool) {
    app.state::<AppState>().paused.store(paused, Ordering::Relaxed);
    tray::sync_pause(app, paused);
    let _ = app.emit(STATUS_CHANGED, ());
    log::info!("recording {}", if paused { "paused" } else { "resumed" });
}

// --- commands for the popup ---------------------------------------------------

#[tauri::command]
fn app_status(app: AppHandle, state: State<'_, AppState>) -> Status {
    Status {
        recording: state.recording.load(Ordering::Relaxed),
        paused: state.paused.load(Ordering::Relaxed),
        platform: if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        },
        can_paste: can_paste(),
        needs_accessibility: state.needs_accessibility.load(Ordering::Relaxed) && !can_paste(),
        reduce_transparency: system::reduce_transparency(),
        popup_open: popup::is_open(&app),
        shortcuts: state
            .shortcuts
            .lock()
            .map(|list| {
                list.iter()
                    .map(|r| ShortcutView {
                        action: r.action.config_name(),
                        keys: r.display.clone(),
                    })
                    .collect()
            })
            .unwrap_or_default(),
        problems: state.problems.lock().map(|p| p.clone()).unwrap_or_default(),
        language: i18n::current(&app).code(),
    }
}

#[tauri::command]
async fn list_history(state: State<'_, AppState>, query: Option<String>) -> Result<Vec<EntryView>, String> {
    let entries = state
        .with_store(move |s| {
            // Everything that is stored: unpinned entries are already capped by
            // max_items, and pinned ones come on top of that.
            let limit = s.count()?;
            s.list(limit, query.as_deref(), PREVIEW_CHARS)
        })
        .await?;
    Ok(entries.into_iter().map(EntryView::from).collect())
}

#[tauri::command]
async fn count_unpinned(state: State<'_, AppState>) -> Result<usize, String> {
    state.with_store(|s| s.count_unpinned()).await
}

#[tauri::command]
async fn set_pinned(
    app: AppHandle,
    state: State<'_, AppState>,
    id: i64,
    pinned: bool,
) -> Result<bool, String> {
    let changed = state.with_store(move |s| s.set_pinned(id, pinned)).await?;
    notify(&app);
    Ok(changed)
}

/// Deletes an entry for good, keeping a copy in memory for a few seconds so that
/// Undo can put it back.
#[tauri::command]
async fn delete_entry(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<bool, String> {
    let snapshot = state
        .with_store(move |s| {
            let snap = s.snapshot(id)?;
            if snap.is_some() {
                s.delete(id)?;
            }
            Ok(snap)
        })
        .await?;
    let deleted = snapshot.is_some();
    if let (Some(snap), Ok(mut undo)) = (snapshot, state.undo.lock()) {
        undo.retain(|(_, at)| at.elapsed() < UNDO_WINDOW);
        undo.push((snap, std::time::Instant::now()));
        let excess = undo.len().saturating_sub(UNDO_MAX);
        undo.drain(..excess);
    }
    // Drop the copy from memory once Undo is no longer possible.
    let expire = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(UNDO_WINDOW + Duration::from_millis(100));
        if let Ok(mut undo) = expire.state::<AppState>().undo.lock() {
            undo.retain(|(_, at)| at.elapsed() < UNDO_WINDOW);
        }
    });
    notify(&app);
    Ok(deleted)
}

/// Restores the most recently deleted entry if it was deleted less than
/// `UNDO_WINDOW` ago. Returns its id.
#[tauri::command]
async fn undo_delete(app: AppHandle, state: State<'_, AppState>) -> Result<i64, String> {
    let snap = {
        let mut undo = state.undo.lock().map_err(|_| "undo unavailable")?;
        undo.retain(|(_, at)| at.elapsed() < UNDO_WINDOW);
        undo.pop().map(|(s, _)| s).ok_or("Nothing to undo.")?
    };
    let id = snap.entry.id;
    let restored = state.with_store(move |s| s.restore(&snap)).await?;
    if !restored {
        return Err("Couldn't restore: it was copied again meanwhile.".into());
    }
    notify(&app);
    Ok(id)
}

#[tauri::command]
async fn clear_history(
    app: AppHandle,
    state: State<'_, AppState>,
    keep_pinned: bool,
) -> Result<usize, String> {
    // Undo is for single deletes; it must not bring back entries cleared in bulk.
    if let Ok(mut undo) = state.undo.lock() {
        undo.clear();
    }
    let n = state.with_store(move |s| s.clear(keep_pinned)).await?;
    notify(&app);
    Ok(n)
}

/// Copies entry `id` and, with `auto_paste`, pastes it into the app that was in
/// front before the popup opened. Returns "copied …" or "pasting …".
#[tauri::command]
async fn paste_entry(
    app: AppHandle,
    id: i64,
    auto_paste: bool,
    plain: Option<bool>,
) -> Result<String, String> {
    let plain = plain.unwrap_or(false);
    tauri::async_runtime::spawn_blocking(move || popup::paste(&app, Some(id), auto_paste, plain))
        .await
        .map_err(|e| e.to_string())?
}

fn png_data_url(png: &[u8]) -> String {
    use base64::Engine;
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

/// Thumbnail of an image entry as a `data:` URL.
#[tauri::command]
async fn entry_thumbnail(state: State<'_, AppState>, id: i64) -> Result<Option<String>, String> {
    let png = state.with_store(move |s| s.image_thumbnail(id)).await?;
    Ok(png.map(|p| png_data_url(&p)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PreviewView {
    id: i64,
    kind: &'static str,
    text: String,
    truncated: bool,
    char_count: usize,
    has_formatting: bool,
    image: Option<String>,
    image_width: Option<u32>,
    image_height: Option<u32>,
    source_name: Option<String>,
    created_at: i64,
}

/// Characters of an entry shown in the preview (the whole text is pasted).
const PREVIEW_MAX_CHARS: usize = 100_000;
/// Larger images are previewed with their thumbnail.
const PREVIEW_MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;

/// The full content of an entry, for the preview.
#[tauri::command]
async fn entry_preview(state: State<'_, AppState>, id: i64) -> Result<PreviewView, String> {
    let (entry, png) = state
        .with_store(move |s| {
            let entry = s.get(id)?;
            let png = match entry.as_ref().map(|e| e.kind) {
                Some(EntryKind::Image) => match s.image_png(id)? {
                    Some(p) if p.len() <= PREVIEW_MAX_IMAGE_BYTES => Some(p),
                    _ => s.image_thumbnail(id)?,
                },
                _ => None,
            };
            Ok((entry, png))
        })
        .await?;
    let e = entry.ok_or_else(|| format!("no entry #{id}"))?;
    let char_count = e.content.chars().count();
    Ok(PreviewView {
        id: e.id,
        kind: if e.kind == EntryKind::Image {
            "image"
        } else {
            "text"
        },
        truncated: char_count > PREVIEW_MAX_CHARS,
        text: e.content.chars().take(PREVIEW_MAX_CHARS).collect(),
        char_count,
        has_formatting: e.has_formatting(),
        image: png.map(|p| png_data_url(&p)),
        image_width: e.image_size.map(|s| s.0),
        image_height: e.image_size.map(|s| s.1),
        source_name: e.source.map(|s| s.name),
        created_at: e.created_at,
    })
}

/// Sets the popup height to fit its content (the width is fixed).
#[tauri::command]
fn fit_popup(app: AppHandle, height: f64) -> Result<(), String> {
    if !height.is_finite() {
        return Err("bad height".into());
    }
    popup::fit(&app, height).map_err(|e| e.to_string())
}

#[tauri::command]
fn set_recording_paused(app: AppHandle, paused: bool) {
    set_paused(&app, paused);
}

#[tauri::command]
fn hide_popup(app: AppHandle) {
    popup::hide(&app, true);
}

/// Keeps a window's WebKit small on Linux: the smallest cache model (Klipp's
/// pages are local and tiny) and no GPU compositing (the Linux popup is opaque,
/// so nothing is lost). WebKitGTK otherwise holds hundreds of megabytes.
/// Nothing to do elsewhere: macOS shares the system WebKit.
pub(crate) fn lean_webview(win: &tauri::WebviewWindow) {
    #[cfg(target_os = "linux")]
    {
        let done = win.with_webview(|webview| {
            use webkit2gtk::{
                CacheModel, HardwareAccelerationPolicy, SettingsExt, WebContextExt, WebViewExt,
            };
            let view = webview.inner();
            if let Some(context) = view.context() {
                context.set_cache_model(CacheModel::DocumentViewer);
            }
            if let Some(settings) = WebViewExt::settings(&view) {
                settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
            }
        });
        if let Err(e) = done {
            log::warn!("could not trim the window's memory use: {e}");
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = win;
}

/// Whether Klipp can press paste for you: the Accessibility permission on macOS,
/// XTEST on X11, `wtype`/`ydotool` or the desktop's RemoteDesktop portal on Wayland.
pub(crate) fn can_paste() -> bool {
    #[cfg(target_os = "linux")]
    {
        system::accessibility_trusted() || remote_paste::available()
    }
    #[cfg(not(target_os = "linux"))]
    {
        system::accessibility_trusted()
    }
}

#[tauri::command]
fn open_accessibility_settings() -> Result<(), String> {
    system::open_accessibility_settings().map_err(|e| e.to_string())
}

/// Clears Klipp's Accessibility entry and asks again. After an update or a
/// reinstall, System Settings may still list an old copy of Klipp that no
/// longer matches the app, so turning it on does nothing.
#[tauri::command]
fn reset_accessibility(app: AppHandle) -> Result<(), String> {
    if !cfg!(target_os = "macos") {
        return Err("only macOS has this permission".into());
    }
    let id = app.config().identifier.clone();
    let output = std::process::Command::new("/usr/bin/tccutil")
        .args(["reset", "Accessibility", &id])
        .output()
        .map_err(|e| format!("could not run tccutil: {e}"))?;
    if !output.status.success() {
        // Klipp was never listed: asking for the permission is all that is needed.
        let why = String::from_utf8_lossy(&output.stderr).trim().to_string();
        log::warn!("tccutil reset Accessibility {id}: {why}");
    }
    system::open_accessibility_settings().map_err(|e| e.to_string())
}

// --- background recording -----------------------------------------------------

/// Starts the background thread that records the clipboard into `store`.
fn spawn_watcher(app: AppHandle, store: SharedStore, interval: Duration) -> Result<(), String> {
    let source = klipp_platform::system_clipboard().map_err(|e| e.to_string())?;
    let state = app.state::<AppState>();
    let stop = state.stop_watcher.clone();
    let paused = state.paused.clone();
    let config = state.config.clone();
    // Klipp itself is never the source: its own popup may be in front, and the
    // entries it writes back come from the history anyway.
    let own_id = app.config().identifier.clone();

    std::thread::Builder::new()
        .name("klipp-watcher".into())
        .spawn(move || {
            klipp_platform::watch(source, interval, stop, |captured| {
                if paused.load(Ordering::Relaxed) {
                    return;
                }
                // Read live, so changes from the Settings window apply at once.
                let (max_items, privacy) = match config.read() {
                    Ok(c) => (c.history.max_items, c.privacy.clone()),
                    Err(_) => return,
                };
                let from = system::frontmost_app_info().filter(|a| a.id.as_deref() != Some(own_id.as_str()));
                // Same check by process, for platforms whose ids are not bundle ids.
                let from = from
                    .filter(|_| system::frontmost_app().map(|a| a.pid) != Some(std::process::id() as i32));
                if let Some(id) = from.as_ref().and_then(|a| a.id.as_deref())
                    && privacy.is_excluded(id)
                {
                    log::debug!("ignored a copy from excluded app {id}");
                    return;
                }
                // Klipp's own paste coming back: already in the history.
                let state = app.state::<AppState>();
                if let Ok(mut own) = state.own_write.lock()
                    && let Some(w) = own.as_ref()
                    && w.at.elapsed() < OWN_WRITE_WINDOW
                {
                    let ours = match (&captured, &w.text) {
                        (Captured::Text(t) | Captured::Formatted { text: t, .. }, Some(mine)) => t == mine,
                        (Captured::Image(_), None) => true,
                        _ => false,
                    };
                    if ours {
                        *own = None;
                        return;
                    }
                }
                let clip = match captured {
                    Captured::Text(text) => Clip::plain(text),
                    Captured::Formatted { text, html, rtf } => Clip::Text { text, html, rtf },
                    Captured::Image(bytes) => match klipp_core::imaging::prepare(&bytes) {
                        Ok(image) => Clip::Image(image),
                        Err(e) => {
                            log::info!("image not recorded: {e}");
                            return;
                        }
                    },
                    Captured::Sensitive => {
                        log::debug!("ignored concealed clipboard content");
                        return;
                    }
                    Captured::Unsupported => return,
                };
                let source = from.map(|a| Source {
                    name: a.name,
                    id: a.id,
                });
                let outcome = match store.lock() {
                    Ok(mut s) => s.insert(&clip, source.as_ref(), max_items),
                    Err(_) => {
                        log::error!("history store lock is poisoned; clipboard entry dropped");
                        return;
                    }
                };
                match outcome {
                    Ok(InsertOutcome::Added(_) | InsertOutcome::Bumped(_)) => notify(&app),
                    Ok(InsertOutcome::Skipped) => {}
                    Err(e) => log::error!("could not save clipboard entry: {e}"),
                }
            });
        })
        .map(|_| ())
        .map_err(|e| format!("could not start the clipboard watcher: {e}"))
}

/// Loads the config. The second value is `false` when history must not be
/// recorded, because recording with fallback settings could prune entries the
/// user meant to keep. Shortcuts fall back to the defaults, which is harmless.
fn load_config(problems: &mut Vec<String>) -> (Config, bool, bool) {
    let path = match paths::config_file() {
        Ok(p) => p,
        Err(e) => {
            problems.push(e.to_string());
            return (Config::default(), false, false);
        }
    };
    let config = match Config::load(&path) {
        Ok(c) => c,
        Err(e) => {
            problems.push(format!("{e}. Recording is paused until the file is fixed."));
            return (Config::default(), false, false);
        }
    };
    let config = migrate_linux_shortcuts(config, &path);
    let history = config.history_problems();
    for p in &history {
        problems.push(format!("{}: {p}", path.display()));
    }
    if history.is_empty() {
        (config, true, true)
    } else {
        problems.push("Recording is paused until [history] is fixed.".into());
        (config, false, true)
    }
}

/// Whether this is a Wayland session (on Linux).
fn wayland_session() -> bool {
    #[cfg(target_os = "linux")]
    {
        portal::is_wayland()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// `klipp-app toggle` (and open, close, settings, status) talks to the running app
/// like the `klipp` command does, so an AppImage, which has no `klipp` on the
/// PATH, can be bound to a desktop shortcut: `Klipp.AppImage toggle`.
fn forward_command(arg: &str) -> Option<i32> {
    use klipp_core::ipc::Request;
    let request = match arg {
        "toggle" => Request::Toggle,
        "open" => Request::Show,
        "close" => Request::Hide,
        "settings" => Request::Settings,
        "status" => Request::Status,
        _ => return None,
    };
    let socket = paths::socket_file().ok()?;
    let not_running = |e: &std::io::Error| {
        matches!(
            e.kind(),
            std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
        )
    };
    match klipp_core::ipc::send(&socket, request) {
        Ok(reply) => match reply.strip_prefix("error ") {
            Some(e) => {
                eprintln!("klipp: {e}");
                Some(1)
            }
            None => {
                let detail = reply.strip_prefix("ok").unwrap_or(&reply).trim();
                if !detail.is_empty() {
                    println!("{detail}");
                }
                Some(0)
            }
        },
        // Not running yet: `toggle`, `open` and `settings` start Klipp; `status`
        // and `close` just say so.
        Err(e) if not_running(&e) => match request {
            Request::Status => {
                println!("not running");
                Some(1)
            }
            Request::Hide => Some(0),
            _ => None,
        },
        // Running but not answering: never start a second, competing instance.
        Err(e) => {
            eprintln!("klipp: the running Klipp did not answer ({e})");
            Some(1)
        }
    }
}

/// Klipp 0.2.0 used Super+V (popup) and Super+Shift+V (paste newest) on Linux.
/// Super+V belongs to the desktop, so a config still holding exactly that pair,
/// which nobody would pick on purpose, is moved to the current defaults (and
/// saved, so Settings shows the truth). Later defaults are not moved: someone
/// may have chosen them, and on Wayland the desktop keeps the shortcut it
/// already confirmed anyway.
fn migrate_linux_shortcuts(mut config: Config, path: &std::path::Path) -> Config {
    if !cfg!(target_os = "linux") {
        return config;
    }
    let old = |s: &str| Some(klipp_core::Hotkey::parse(s).expect("valid"));
    if config.hotkeys.toggle_history.0 == old("Super+V")
        && config.hotkeys.paste_plain_last.0 == old("Super+Shift+V")
    {
        let defaults = Config::default().hotkeys;
        config.hotkeys.toggle_history = defaults.toggle_history;
        config.hotkeys.paste_plain_last = defaults.paste_plain_last;
        log::info!("moved the Linux shortcuts to the new defaults (Super+Alt+V opens the history)");
        if path.exists()
            && let Err(e) = config.save(path)
        {
            log::warn!("could not save the updated shortcuts: {e}");
        }
    }
    config
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let first_arg = std::env::args().nth(1);
    if let Some(code) = first_arg.as_deref().and_then(forward_command) {
        std::process::exit(code);
    }
    // What to ask a running instance for, if one holds the lock (it may still be
    // starting, so `forward_command` could not reach it yet).
    let handover = match first_arg.as_deref() {
        Some("toggle") => klipp_core::ipc::Request::Toggle,
        Some("settings") => klipp_core::ipc::Request::Settings,
        Some("close") => klipp_core::ipc::Request::Hide,
        Some("status") => klipp_core::ipc::Request::Status,
        _ => klipp_core::ipc::Request::Show,
    };
    let open_at_start = matches!(first_arg.as_deref(), Some("toggle" | "open"));
    let settings_at_start = first_arg.as_deref() == Some("settings");
    // Started by Klipp itself after installing an update: the old process may
    // still be exiting, so wait for it to let go of the lock.
    let after_update = first_arg.as_deref() == Some(updater::AFTER_UPDATE_ARG);
    let mut lock = single_instance::acquire();
    if after_update {
        for _ in 0..100 {
            if !matches!(lock, Ok(None)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
            lock = single_instance::acquire();
        }
    }

    // One Klipp per data directory. The lock is held until the process exits.
    let _instance_lock = match lock {
        Ok(Some(lock)) => Some(lock),
        Ok(None) => {
            if ipc_server::hand_over_to_running_instance(handover) {
                log::info!("Klipp is already running; asked it to show the history");
            } else {
                log::error!("Klipp is already running but did not answer");
            }
            return;
        }
        Err(e) => {
            // Without the lock we cannot tell whether another Klipp owns the socket
            // and the history, so do not start a second, competing instance.
            log::error!("could not take the instance lock, not starting: {e}");
            std::process::exit(1);
        }
    };

    let mut problems = Vec::new();
    let (config, may_record, config_writable) = load_config(&mut problems);
    let store = match paths::database_file().and_then(|p| Store::open(&p)) {
        Ok(s) => Some(Arc::new(Mutex::new(s))),
        Err(e) => {
            problems.push(format!("Could not open the history database: {e}"));
            None
        }
    };
    for p in &problems {
        log::error!("{p}");
    }

    let state = AppState {
        store: store.clone(),
        recording: AtomicBool::new(false),
        paused: Arc::new(AtomicBool::new(false)),
        problems: Mutex::new(problems),
        stop_watcher: Arc::new(AtomicBool::new(false)),
        previous_app: Mutex::new(None),
        anchor: Mutex::new(None),
        shortcuts: Mutex::new(Vec::new()),
        needs_accessibility: AtomicBool::new(false),
        paste_generation: std::sync::atomic::AtomicU64::new(0),
        config: Arc::new(std::sync::RwLock::new(config.clone())),
        config_writable,
        undo: Mutex::new(Vec::new()),
        settings_lock: Mutex::new(()),
        paste_lock: Mutex::new(()),
        pastes_running: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        shortcuts_suspended: AtomicBool::new(false),
        own_write: Mutex::new(None),
        uses_portal: cfg!(target_os = "linux") && wayland_session(),
        #[cfg(target_os = "linux")]
        portal: Mutex::new(None),
    };

    // State is managed before `setup`, because the window (and its first
    // `invoke`) can exist before `setup` runs.
    let result = tauri::Builder::default()
        .manage(state)
        .manage(updater::Updates::new())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(shortcuts::handle)
                .build(),
        )
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            {
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                // Before any paste: setup runs on the main thread, as the lookup needs.
                system::refresh_paste_key();
            }

            let handle = app.handle().clone();
            let state = app.state::<AppState>();
            let mut new_problems = Vec::new();

            if state.uses_portal {
                // Wayland: the desktop binds the shortcuts (and asks the user the
                // first time); see portal.rs.
                #[cfg(target_os = "linux")]
                portal::start(&handle, &config.hotkeys);
            } else {
                let (registered, shortcut_problems) = shortcuts::register_all(&handle, &config.hotkeys);
                new_problems.extend(shortcut_problems);
                if let Ok(mut list) = state.shortcuts.lock() {
                    *list = registered;
                }
            }

            if let Err(e) = ipc_server::start(handle.clone()) {
                new_problems.push(format!("`klipp` commands will not reach the app: {e}"));
            }

            if let (true, Some(store)) = (may_record, store) {
                let interval = Duration::from_millis(config.history.poll_interval_ms);
                match spawn_watcher(handle.clone(), store, interval) {
                    Ok(()) => state.recording.store(true, Ordering::Relaxed),
                    Err(e) => new_problems.push(e),
                }
            }

            // The tray is a convenience: if it fails (say, no AppIndicator library
            // on Linux), the shortcuts and `klipp toggle` still work.
            if let Err(e) = tray::available().and_then(|()| tray::create(&handle).map_err(|e| e.to_string()))
            {
                new_problems.push(format!("The menu-bar icon is unavailable: {e}"));
            }
            updater::start(&handle);
            #[cfg(target_os = "macos")]
            if let Some(win) = handle.get_webview_window(popup::LABEL) {
                macos::allow_over_full_screen_apps(&win);
            }
            if let Some(win) = handle.get_webview_window(popup::LABEL) {
                lean_webview(&win);
            }
            std::thread::spawn(system::prepare_paste);

            for p in &new_problems {
                log::error!("{p}");
            }
            let has_problems = !new_problems.is_empty();
            if let Ok(mut p) = state.problems.lock() {
                p.extend(new_problems);
            }

            // Without the permission (macOS), or when something is wrong, open the
            // popup at launch so the user sees why, instead of a silent tray icon.
            // (Linux has no permission to ask for: pasting needs a tool or the
            // desktop's consent, which the first paste asks for.)
            let needs_permission = cfg!(target_os = "macos") && !system::accessibility_trusted();
            if has_problems || needs_permission || open_at_start {
                popup::show(&handle);
            }
            if settings_at_start && let Err(e) = settings::open(&handle) {
                log::error!("could not open Settings: {e}");
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == settings::LABEL {
                // Recording a shortcut suspends them; never leave them off.
                if matches!(event, WindowEvent::Destroyed | WindowEvent::Focused(false)) {
                    shortcuts::resume(window.app_handle());
                }
                return;
            }
            if window.label() != popup::LABEL {
                return;
            }
            match event {
                // Clicking another app closes the popup, like a menu.
                WindowEvent::Focused(false) => popup::hide(window.app_handle(), false),
                // ⌘W / Alt+F4 must hide the popup, not destroy it for good.
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    popup::hide(window.app_handle(), true);
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_status,
            list_history,
            count_unpinned,
            set_pinned,
            delete_entry,
            undo_delete,
            settings::get_settings,
            settings::set_shortcut,
            settings::restore_default_shortcuts,
            settings::suspend_shortcuts,
            settings::configure_system_shortcuts,
            settings::count_over_limit,
            settings::set_max_items,
            settings::set_poll_interval,
            settings::set_launch_at_login,
            settings::set_auto_update,
            settings::set_language,
            updater::update_status,
            updater::update_action,
            settings::running_apps,
            settings::add_excluded_app,
            settings::remove_excluded_app,
            settings::reveal_config,
            settings::open_settings,
            settings::open_project_page,
            clear_history,
            paste_entry,
            entry_thumbnail,
            entry_preview,
            fit_popup,
            set_recording_paused,
            hide_popup,
            open_accessibility_settings,
            reset_accessibility
        ])
        .build(tauri::generate_context!());

    match result {
        Ok(app) => app.run(|app, event| match event {
            // Closing the popup window must not quit the menu-bar app.
            RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
            // Opening Klipp.app again while it runs (Finder, Spotlight, `open`).
            #[cfg(target_os = "macos")]
            RunEvent::Reopen { .. } => popup::show(app),
            RunEvent::Exit => {
                app.state::<AppState>()
                    .stop_watcher
                    .store(true, Ordering::Relaxed);
                if let Ok(socket) = paths::socket_file() {
                    let _ = std::fs::remove_file(socket);
                }
            }
            _ => {}
        }),
        Err(e) => {
            log::error!("could not start Klipp: {e}");
            std::process::exit(1);
        }
    }
}
