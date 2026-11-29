//! Klipp desktop app.
//!
//! Milestone 1: records clipboard history in the background and shows it in a
//! window with search, pin and delete. The global hotkey, tray icon and
//! paste-on-select arrive in milestone 2.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use klipp_core::store::InsertOutcome;
use klipp_core::{Config, EntrySummary, Store, paths};
use klipp_platform::Captured;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

/// Event sent to the window whenever the stored history changes.
const HISTORY_CHANGED: &str = "history-changed";
/// Characters of each entry sent to the list view.
const PREVIEW_CHARS: usize = 400;

type SharedStore = Arc<Mutex<Store>>;

struct AppState {
    /// `None` when the database could not be opened; `problems` says why.
    store: Option<SharedStore>,
    recording: AtomicBool,
    problems: Mutex<Vec<String>>,
    stop_watcher: Arc<AtomicBool>,
}

/// What the window shows above the list when something is wrong.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    recording: bool,
    problems: Vec<String>,
}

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
struct EntryView {
    id: i64,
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
            truncated: e.is_truncated(),
            char_count: e.char_count,
            pinned: e.pinned,
            last_used_at: e.last_used_at,
            preview: e.preview,
        }
    }
}

fn notify(app: &AppHandle) {
    if let Err(e) = app.emit(HISTORY_CHANGED, ()) {
        log::warn!("could not notify the window: {e}");
    }
}

#[tauri::command]
fn app_status(state: State<'_, AppState>) -> Status {
    Status {
        recording: state.recording.load(Ordering::Relaxed),
        problems: state.problems.lock().map(|p| p.clone()).unwrap_or_default(),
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

#[tauri::command]
async fn delete_entry(app: AppHandle, state: State<'_, AppState>, id: i64) -> Result<bool, String> {
    let deleted = state.with_store(move |s| s.delete(id)).await?;
    notify(&app);
    Ok(deleted)
}

#[tauri::command]
async fn clear_history(
    app: AppHandle,
    state: State<'_, AppState>,
    keep_pinned: bool,
) -> Result<usize, String> {
    let n = state.with_store(move |s| s.clear(keep_pinned)).await?;
    notify(&app);
    Ok(n)
}

/// Starts the background thread that records the clipboard into `store`.
fn spawn_watcher(
    app: AppHandle,
    store: SharedStore,
    config: &Config,
    stop: Arc<AtomicBool>,
) -> Result<(), String> {
    let source = klipp_platform::system_clipboard().map_err(|e| e.to_string())?;
    let interval = Duration::from_millis(config.history.poll_interval_ms);
    let max_items = config.history.max_items;

    std::thread::Builder::new()
        .name("klipp-watcher".into())
        .spawn(move || {
            klipp_platform::watch(source, interval, stop, |captured| {
                let text = match captured {
                    Captured::Text(text) => text,
                    Captured::Sensitive => {
                        log::debug!("ignored concealed clipboard content");
                        return;
                    }
                    Captured::Unsupported => return,
                };
                let outcome = match store.lock() {
                    Ok(mut s) => s.insert_text(&text, max_items),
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

/// Loads the config. Returns `None` when history must not be recorded, because
/// recording with fallback settings could prune entries the user meant to keep.
fn load_config(problems: &mut Vec<String>) -> Option<Config> {
    let path = match paths::config_file() {
        Ok(p) => p,
        Err(e) => {
            problems.push(e.to_string());
            return None;
        }
    };
    let config = match Config::load(&path) {
        Ok(c) => c,
        Err(e) => {
            problems.push(format!("{e}. Recording is paused until the file is fixed."));
            return None;
        }
    };
    let history = config.history_problems();
    for p in history.iter().chain(config.hotkey_problems().iter()) {
        problems.push(format!("{}: {p}", path.display()));
    }
    if history.is_empty() {
        Some(config)
    } else {
        problems.push("Recording is paused until [history] is fixed.".into());
        None
    }
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let mut problems = Vec::new();
    let config = load_config(&mut problems);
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
    let stop_watcher = Arc::new(AtomicBool::new(false));

    let state = AppState {
        store: store.clone(),
        recording: AtomicBool::new(false),
        problems: Mutex::new(problems),
        stop_watcher: stop_watcher.clone(),
    };

    // State is managed before `setup`, because the window (and its first
    // `invoke`) can exist before `setup` runs.
    let result = tauri::Builder::default()
        .manage(state)
        .setup(move |app| {
            if let (Some(config), Some(store)) = (&config, store) {
                let state = app.state::<AppState>();
                match spawn_watcher(app.handle().clone(), store, config, stop_watcher) {
                    Ok(()) => state.recording.store(true, Ordering::Relaxed),
                    Err(e) => {
                        log::error!("{e}");
                        if let Ok(mut p) = state.problems.lock() {
                            p.push(e);
                        }
                    }
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_status,
            list_history,
            count_unpinned,
            set_pinned,
            delete_entry,
            clear_history
        ])
        .build(tauri::generate_context!());

    match result {
        Ok(app) => app.run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                app.state::<AppState>()
                    .stop_watcher
                    .store(true, Ordering::Relaxed);
            }
        }),
        Err(e) => {
            log::error!("could not start Klipp: {e}");
            std::process::exit(1);
        }
    }
}
