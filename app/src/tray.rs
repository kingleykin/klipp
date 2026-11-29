//! The menu-bar (tray) icon: show history, pause recording, quit.

use std::sync::atomic::Ordering;

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

use crate::shortcuts::Action;
use crate::{AppState, popup};

const SHOW: &str = "show";
const PAUSE: &str = "pause";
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

/// The "Pause Recording" item, kept so its check mark can follow the state.
pub struct PauseItem(pub CheckMenuItem<Wry>);

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<AppState>();
    let shortcut_for = |action: Action| {
        state.shortcuts.lock().ok().and_then(|list| {
            list.iter()
                .find(|r| r.action == action)
                .map(|r| r.display.clone())
        })
    };
    let with_hint = |label: &str, action: Action| match shortcut_for(action) {
        Some(keys) => format!("{label}    {keys}"),
        None => label.to_string(),
    };

    let show = MenuItem::with_id(
        app,
        SHOW,
        with_hint("Show Clipboard History", Action::ToggleHistory),
        true,
        None::<&str>,
    )?;
    let pause = CheckMenuItem::with_id(
        app,
        PAUSE,
        with_hint("Pause Recording", Action::PauseRecording),
        state.recording.load(Ordering::Relaxed),
        state.paused.load(Ordering::Relaxed),
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, QUIT, "Quit Klipp", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &pause, &PredefinedMenuItem::separator(app)?, &quit])?;
    app.manage(PauseItem(pause));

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
            QUIT => app.exit(0),
            _ => {}
        })
        .build(app)?;
    Ok(())
}

/// Keeps the menu's check mark in sync after pausing from a shortcut.
pub fn sync_pause(app: &AppHandle, paused: bool) {
    if let Some(item) = app.try_state::<PauseItem>() {
        let _ = item.0.set_checked(paused);
    }
}
