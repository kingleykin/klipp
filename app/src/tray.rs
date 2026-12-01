//! The menu-bar (tray) icon: show history, pause recording, settings, quit.

use std::sync::atomic::{AtomicU8, Ordering};

use tauri::image::Image;
use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Manager, Wry};

use crate::i18n::{self, Text};
use crate::shortcuts::Action;
use crate::updater::{self, Status};
use crate::{AppState, popup};

const SHOW: &str = "show";
const PAUSE: &str = "pause";
const SETTINGS: &str = "settings";
const UPDATE: &str = "update";
const QUIT: &str = "quit";
const TRAY_ID: &str = "klipp";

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

/// Menu items whose text or check mark follows the app's state or language.
pub struct TrayItems {
    show: MenuItem<Wry>,
    pause: CheckMenuItem<Wry>,
    settings: MenuItem<Wry>,
    quit: MenuItem<Wry>,
    /// Absent in a copy that cannot update itself.
    update: Option<MenuItem<Wry>>,
}

/// The menu-bar icon, with a dot when an update needs the user. macOS gets a
/// black template image it tints itself; Linux top bars are dark, so white.
fn icon(attention: bool) -> tauri::Result<Image<'static>> {
    let bytes: &'static [u8] = match (cfg!(target_os = "macos"), attention) {
        (true, false) => include_bytes!("../icons/tray.png"),
        (true, true) => include_bytes!("../icons/tray-update.png"),
        (false, false) => include_bytes!("../icons/tray-light.png"),
        (false, true) => include_bytes!("../icons/tray-light-update.png"),
    };
    Image::from_bytes(bytes)
}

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
    let lang = i18n::current(app);
    let show = MenuItem::with_id(
        app,
        SHOW,
        with_hint(app, &i18n::tr(lang, Text::ShowHistory), Action::ToggleHistory),
        true,
        None::<&str>,
    )?;
    let pause = CheckMenuItem::with_id(
        app,
        PAUSE,
        with_hint(app, &i18n::tr(lang, Text::PauseRecording), Action::PauseRecording),
        state.recording.load(Ordering::Relaxed),
        state.paused.load(Ordering::Relaxed),
        None::<&str>,
    )?;
    let settings = MenuItem::with_id(app, SETTINGS, i18n::tr(lang, Text::Settings), true, None::<&str>)?;
    let quit = MenuItem::with_id(app, QUIT, i18n::tr(lang, Text::Quit), true, None::<&str>)?;
    let status = updater::status(app);
    let update = if status == updater::Status::Unsupported {
        None
    } else {
        let (text, enabled) = update_label(lang, &status);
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
    app.manage(TrayItems {
        show,
        pause,
        settings,
        quit,
        update,
    });

    let attention = updater::needs_attention(&status);
    DOT.store(if attention { 2 } else { 1 }, Ordering::Release);
    let image = icon(attention)?;
    let builder = TrayIconBuilder::with_id(TRAY_ID);
    let builder = if cfg!(target_os = "macos") {
        builder.icon_templated(image)
    } else {
        builder.icon(image)
    };
    builder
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

/// Updates the menu's text after the shortcuts or the language changed.
pub fn refresh(app: &AppHandle) {
    let lang = i18n::current(app);
    if let Some(items) = app.try_state::<TrayItems>() {
        let _ = items.show.set_text(with_hint(
            app,
            &i18n::tr(lang, Text::ShowHistory),
            Action::ToggleHistory,
        ));
        let _ = items.pause.set_text(with_hint(
            app,
            &i18n::tr(lang, Text::PauseRecording),
            Action::PauseRecording,
        ));
        let _ = items.settings.set_text(i18n::tr(lang, Text::Settings));
        let _ = items.quit.set_text(i18n::tr(lang, Text::Quit));
    }
    refresh_update(app, &updater::status(app));
}

/// The update item's text, and whether it can be clicked.
fn update_label(lang: klipp_core::config::Language, status: &Status) -> (String, bool) {
    match status {
        Status::Checking => (i18n::tr(lang, Text::Checking), false),
        Status::Downloading { version, .. } => (i18n::tr(lang, Text::Downloading(version)), false),
        Status::Installing { version } => (i18n::tr(lang, Text::Installing(version)), false),
        Status::Available { version } | Status::Downloaded { version } => {
            (i18n::tr(lang, Text::Install(version)), true)
        }
        Status::Installed { version } => (i18n::tr(lang, Text::Restart(version)), true),
        Status::Unsupported | Status::Idle | Status::UpToDate | Status::Failed { .. } => {
            (i18n::tr(lang, Text::CheckForUpdates), true)
        }
    }
}

/// Whether the icon shows the update dot: 0 not drawn yet, 1 no, 2 yes. The
/// icon is replaced only when this changes, not on every download percent.
static DOT: AtomicU8 = AtomicU8::new(0);

/// Follows the update status in the menu and in the icon's dot.
pub fn refresh_update(app: &AppHandle, status: &Status) {
    let lang = i18n::current(app);
    if let Some(update) = app
        .try_state::<TrayItems>()
        .and_then(|items| items.update.clone())
    {
        let (text, enabled) = update_label(lang, status);
        let _ = update.set_text(text);
        let _ = update.set_enabled(enabled);
    }
    let attention = updater::needs_attention(status);
    if DOT.swap(if attention { 2 } else { 1 }, Ordering::AcqRel) == if attention { 2 } else { 1 } {
        return;
    }
    if let (Some(tray), Ok(image)) = (app.tray_by_id(TRAY_ID), icon(attention)) {
        let _ = if cfg!(target_os = "macos") {
            tray.set_icon_templated(Some(image))
        } else {
            tray.set_icon(Some(image))
        };
    }
}
