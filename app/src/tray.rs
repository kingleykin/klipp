//! The menu-bar (tray) icon: show history, pause recording, settings, quit.

use std::sync::atomic::Ordering;

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

use crate::shortcuts::Action;
use crate::updater::{self, Status};
use crate::{AppState, popup};

const SHOW: &str = "show";
const PAUSE: &str = "pause";
const SETTINGS: &str = "settings";
const UPDATE: &str = "update";
const QUIT: &str = "quit";

/// Whether a menu-bar icon can be created. On Linux the tray library panics (it
/// cannot be caught as an error) when no AppIndicator library is installed, so
/// look for one first.
pub fn available() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        const LIBS: &[&str] = &[
            "libayatana-appindicator3.so.1",
            "libappindicator3.so.1",
            "libayatana-appindicator3.so",
            "libappindicator3.so",
        ];
        // SAFETY: only probes whether the library loads; nothing is called.
        let found = LIBS
            .iter()
            .any(|name| unsafe { libloading::Library::new(*name) }.is_ok());
        if !found {
            return Err("no AppIndicator library is installed (install libayatana-appindicator3)".into());
        }
    }
    Ok(())
}

/// Menu items whose text or check mark follows the app's state.
pub struct TrayItems {
    show: MenuItem<Wry>,
    pause: CheckMenuItem<Wry>,
    /// Absent in a copy that cannot update itself.
    update: Option<MenuItem<Wry>>,
}

const SHOW_LABEL: &str = "Show Clipboard History";
const PAUSE_LABEL: &str = "Pause Recording";

/// "Label    ⇧⌘V" when the action has a working shortcut.
fn with_hint(app: &AppHandle, label: &str, action: Action) -> String {
    let keys = app.state::<AppState>().shortcuts.lock().ok().and_then(|list| {
        list.iter()
            .find(|r| r.action == action)
            .map(|r| r.display.clone())
    });
    match keys {
        Some(keys) => format!("{label}    {keys}"),
        None => label.to_string(),
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<AppState>();
    let show = MenuItem::with_id(
        app,
        SHOW,
        with_hint(app, SHOW_LABEL, Action::ToggleHistory),
        true,
        None::<&str>,
    )?;
    let pause = CheckMenuItem::with_id(
        app,
        PAUSE,
        with_hint(app, PAUSE_LABEL, Action::PauseRecording),
        state.recording.load(Ordering::Relaxed),
        state.paused.load(Ordering::Relaxed),
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(app, SETTINGS, "Settings…", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, "Quit Klipp", true, None::<&str>)?;
    let status = updater::status(app);
    let update = if status == updater::Status::Unsupported {
        None
    } else {
        let (text, enabled) = update_label(&status);
        Some(MenuItem::with_id(app, UPDATE, text, enabled, None::<&str>)?)
    };
    let separator = PredefinedMenuItem::separator(app)?;
    let separator2 = PredefinedMenuItem::separator(app)?;
    let mut items: Vec<&dyn tauri::menu::IsMenuItem<Wry>> = vec![&show, &pause, &separator, &settings];
    if let Some(update) = &update {
        items.push(update);
    }
    items.push(&separator2);
    items.push(&quit);
    let menu = Menu::with_items(app, &items)?;
    app.manage(TrayItems { show, pause, update });

    TrayIconBuilder::with_id("klipp")
        .icon_templated(Image::from_bytes(include_bytes!("../icons/tray.png"))?)
        .tooltip("Klipp")
        .menu(&menu)
        .on_menu_event(|app, event| match event.id().as_ref() {
            SHOW => popup::show(app),
            PAUSE => {
                let paused = app.state::<AppState>().paused.load(Ordering::Relaxed);
                crate::set_paused(app, !paused);
            }
            UPDATE => updater::act(app),
            SETTINGS => {
                if let Err(e) = crate::settings::open(app) {
                    log::error!("could not open Settings: {e}");
                }
            }
            QUIT => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

/// Keeps the menu's check mark in sync after pausing from a shortcut.
pub fn sync_pause(app: &AppHandle, paused: bool) {
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.pause.set_checked(paused);
    }
}

/// Updates the shortcut hints after the shortcuts changed in Settings.
pub fn refresh(app: &AppHandle) {
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items
            .show
            .set_text(with_hint(app, SHOW_LABEL, Action::ToggleHistory));
        let _ = items
            .pause
            .set_text(with_hint(app, PAUSE_LABEL, Action::PauseRecording));
    }
}

/// The update item's text, and whether it can be clicked.
fn update_label(status: &Status) -> (String, bool) {
    match status {
        Status::Checking => ("Checking for Updates…".into(), false),
        Status::Downloading { version, .. } => (format!("Downloading Klipp {version}…"), false),
        Status::Installing { version } => (format!("Installing Klipp {version}…"), false),
        Status::Available { version } | Status::Downloaded { version } => {
            (format!("Install Klipp {version}…"), true)
        }
        Status::Installed { version } => (format!("Restart to Use Klipp {version}"), true),
        Status::Unsupported | Status::Idle | Status::UpToDate | Status::Failed { .. } => {
            ("Check for Updates…".into(), true)
        }
    }
}

/// Follows the update status in the menu.
pub fn refresh_update(app: &AppHandle, status: &Status) {
    if let Some(update) = app
        .try_state::<TrayItems>()
        .and_then(|items| items.update.clone())
    {
        let (text, enabled) = update_label(status);
        let _ = update.set_text(text);
        let _ = update.set_enabled(enabled);
    }
}
