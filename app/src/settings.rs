//! The Settings window and the commands it uses. Every change is applied while
//! Klipp runs and saved to `config.toml`; a change that cannot be applied leaves
//! the previous setting in place.

use klipp_core::config::{Language, MAX_ITEMS_LIMIT};
use klipp_core::hotkey::{Binding, Hotkey, Platform};
use klipp_core::{Config, paths};
use klipp_platform::system;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::shortcuts::{self, Action};
use crate::{AppState, popup};

pub const LABEL: &str = "settings";

/// Opens the Settings window, or brings it forward if it is open.
pub fn open(app: &AppHandle) -> tauri::Result<()> {
    if popup::is_open(app) {
        popup::hide(app, false);
    }
    if let Some(win) = app.get_webview_window(LABEL) {
        win.show()?;
        return win.set_focus();
    }
    let builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("settings.html".into()))
        .title(crate::i18n::tr(
            crate::i18n::current(app),
            crate::i18n::Text::SettingsTitle,
        ))
        .inner_size(600.0, 640.0)
        .min_inner_size(560.0, 480.0)
        .center()
        .focused(true);
    #[cfg(target_os = "macos")]
    let builder = builder
        .transparent(true)
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true)
        .effects(tauri::utils::config::WindowEffectsConfig {
            effects: vec![
                tauri::utils::WindowEffect::LiquidGlassRegular,
                tauri::utils::WindowEffect::Sidebar,
            ],
            state: Some(tauri::utils::WindowEffectState::FollowsWindowActiveState),
            radius: None,
            color: None,
            interactive: false,
        });
    let win = builder.build()?;
    crate::lean_webview(&win);
    win.set_focus()
}

/// Saves `config` unless the file on disk could not be read at start-up: then
/// writing would replace the user's (broken) file, so they must fix it first.
fn save(state: &AppState, config: &Config) -> Result<(), String> {
    if !state.config_writable {
        return Err("config.toml has a problem; fix the file first (see the popup)".into());
    }
    let path = paths::config_file().map_err(|e| e.to_string())?;
    config.save(&path).map_err(|e| e.to_string())
}

/// Applies `change` to a copy of the config, saves it, and only then makes it the
/// config in effect.
fn update(state: &AppState, change: impl FnOnce(&mut Config)) -> Result<Config, String> {
    let _serial = state.settings_lock.lock().map_err(|_| "settings unavailable")?;
    // Start from the file on disk, so edits made by hand while Klipp runs are kept.
    let path = paths::config_file().map_err(|e| e.to_string())?;
    let mut config = if path.exists() {
        Config::load(&path).map_err(|e| format!("config.toml has a problem, fix it first: {e}"))?
    } else {
        state.config.read().map_err(|_| "settings unavailable")?.clone()
    };
    change(&mut config);
    save(state, &config)?;
    *state.config.write().map_err(|_| "settings unavailable")? = config.clone();
    Ok(config)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutView {
    action: &'static str,
    label: &'static str,
    keys: Option<String>,
    default_keys: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppView {
    id: String,
    name: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    platform: &'static str,
    version: &'static str,
    writable: bool,
    shortcuts: Vec<ShortcutView>,
    /// Shortcuts are managed by the desktop (Wayland portal), not recorded here.
    system_shortcuts: bool,
    /// (action, keys) actually in effect.
    bound_shortcuts: Vec<(&'static str, String)>,
    /// An input method that may catch the desktop's shortcuts while you type
    /// (Wayland), e.g. "Bamboo"; the window warns about it.
    input_method: Option<String>,
    max_items: usize,
    max_items_limit: usize,
    poll_interval_ms: u64,
    launch_at_login: bool,
    auto_update: bool,
    /// "en" or "vi": the language the window shows.
    language: &'static str,
    /// "auto", "en" or "vi": what the user chose.
    language_setting: &'static str,
    excluded_apps: Vec<AppView>,
    config_path: String,
}

fn display(binding: &Binding) -> Option<String> {
    binding.0.as_ref().map(|h| h.display(Platform::current()))
}

fn binding_for(hotkeys: &klipp_core::config::Hotkeys, action: Action) -> &Binding {
    hotkeys
        .iter()
        .into_iter()
        .find(|(name, _)| *name == action.config_name())
        .map(|(_, b)| b)
        .expect("every action has a binding")
}

fn binding_mut(hotkeys: &mut klipp_core::config::Hotkeys, action: Action) -> &mut Binding {
    match action {
        Action::ToggleHistory => &mut hotkeys.toggle_history,
        Action::PasteLast => &mut hotkeys.paste_plain_last,
        Action::PauseRecording => &mut hotkeys.pause_recording,
        Action::ClearHistory => &mut hotkeys.clear_history,
    }
}

#[tauri::command]
pub fn get_settings(app: AppHandle, state: State<'_, AppState>) -> Result<SettingsView, String> {
    use tauri_plugin_autostart::ManagerExt;
    let config = state.config.read().map_err(|_| "settings unavailable")?.clone();
    let defaults = Config::default();
    let running = system::running_apps();
    let name_of = |id: &str| {
        running
            .iter()
            .find(|a| a.id.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(id)))
            .map_or_else(|| id.to_string(), |a| a.name.clone())
    };
    Ok(SettingsView {
        platform: if cfg!(target_os = "macos") {
            "macos"
        } else {
            "linux"
        },
        version: env!("CARGO_PKG_VERSION"),
        writable: state.config_writable,
        shortcuts: Action::ALL
            .iter()
            .map(|&a| ShortcutView {
                action: a.config_name(),
                label: a.label(),
                keys: display(binding_for(&config.hotkeys, a)),
                default_keys: display(binding_for(&defaults.hotkeys, a)),
            })
            .collect(),
        system_shortcuts: state.uses_portal,
        // With the portal, what the desktop really bound (none until confirmed).
        bound_shortcuts: state
            .shortcuts
            .lock()
            .map(|list| {
                list.iter()
                    .map(|r| (r.action.config_name(), r.display.clone()))
                    .collect()
            })
            .unwrap_or_default(),
        input_method: if state.uses_portal { input_method() } else { None },
        max_items: config.history.max_items,
        max_items_limit: MAX_ITEMS_LIMIT,
        poll_interval_ms: config.history.poll_interval_ms,
        // What the system will actually do at login, not just what was saved.
        launch_at_login: app
            .autolaunch()
            .is_enabled()
            .unwrap_or(config.general.launch_at_login),
        auto_update: config.general.auto_update,
        language: crate::i18n::current(&app).code(),
        language_setting: config.general.language.code(),
        excluded_apps: config
            .privacy
            .excluded_apps
            .iter()
            .map(|id| AppView {
                id: id.clone(),
                name: name_of(id),
            })
            .collect(),
        config_path: paths::config_file()
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
    })
}

/// Sets (or with `keys: None`, removes) the shortcut of `action`. Returns the new
/// shortcut as displayed. On any problem the previous shortcuts stay in effect.
#[tauri::command]
pub fn set_shortcut(
    app: AppHandle,
    state: State<'_, AppState>,
    action: String,
    keys: Option<String>,
) -> Result<Option<String>, String> {
    let action = Action::from_config_name(&action).ok_or("unknown action")?;
    if state.uses_portal {
        return Err("On Wayland, change Klipp's shortcuts in your desktop's settings.".into());
    }
    let platform = Platform::current();
    let hotkey = match keys.as_deref() {
        Some(k) => Some(Hotkey::parse(k).map_err(|e| match e {
            klipp_core::Error::Hotkey { reason, .. } if reason.contains("modifier") => {
                "Add a modifier such as Command, Control, or Option.".to_string()
            }
            klipp_core::Error::Hotkey { reason, .. } => format!("Can't use this shortcut: {reason}."),
            other => other.to_string(),
        })?),
        None => None,
    };
    let previous = state.config.read().map_err(|_| "settings unavailable")?.clone();
    if let Some(h) = &hotkey {
        if h.is_reserved(platform) {
            return Err("Reserved by the system. Previous shortcut kept.".into());
        }
        if let Some(other) = Action::ALL
            .iter()
            .find(|&&a| a != action && binding_for(&previous.hotkeys, a).0.as_ref() == Some(h))
        {
            return Err(format!(
                "Already used by “{}”. Previous shortcut kept.",
                other.label()
            ));
        }
    }
    let old_hotkey = binding_for(&previous.hotkeys, action).0.clone();

    // Only this action's shortcut changes; the others keep working whatever happens.
    if let Err(e) = shortcuts::rebind(&app, action, hotkey.as_ref()) {
        log::warn!("new shortcut rejected: {e}");
        return Err(
            "Couldn't register this shortcut. Another app may be using it. Previous shortcut kept.".into(),
        );
    }
    let new_binding = Binding(hotkey.clone());
    if let Err(e) = update(&state, |c| *binding_mut(&mut c.hotkeys, action) = new_binding) {
        let _ = shortcuts::rebind(&app, action, old_hotkey.as_ref());
        return Err(format!("Couldn't save. Previous shortcut kept. ({e})"));
    }
    crate::tray::refresh(&app);
    Ok(hotkey.map(|h| h.display(platform)))
}

#[tauri::command]
pub fn restore_default_shortcuts(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if state.uses_portal {
        return Err("On Wayland, change Klipp's shortcuts in your desktop's settings.".into());
    }
    let previous = state
        .config
        .read()
        .map_err(|_| "settings unavailable")?
        .hotkeys
        .clone();
    let defaults = Config::default().hotkeys;
    shortcuts::resume(&app);
    if shortcuts::apply(&app, &defaults).is_err() {
        shortcuts::install(&app, &previous);
        return Err("Couldn't restore defaults. Current shortcuts kept.".into());
    }
    if let Err(e) = update(&state, |c| c.hotkeys = defaults) {
        shortcuts::install(&app, &previous);
        return Err(format!(
            "Couldn't restore defaults. Current shortcuts kept. ({e})"
        ));
    }
    crate::tray::refresh(&app);
    Ok(())
}

/// Opens the desktop's own settings for Klipp's shortcuts (Wayland portal), or
/// asks the desktop again if they were never confirmed.
#[tauri::command]
pub async fn configure_system_shortcuts(state: State<'_, AppState>) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let sender = state.portal.lock().map_err(|_| "unavailable")?.clone();
        let Some(tx) = sender else {
            return Err(format!(
                "Your desktop's shortcut service is not available. In your keyboard settings, add a shortcut that runs: {}",
                crate::portal::toggle_command()
            ));
        };
        let (reply_tx, reply_rx) = tokio::sync::oneshot::channel();
        tx.send(crate::portal::Command::Configure(reply_tx))
            .await
            .map_err(|_| "the shortcut service stopped".to_string())?;
        reply_rx
            .await
            .map_err(|_| "the shortcut service stopped".to_string())?
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = state;
        Err("only used on Wayland".into())
    }
}

/// While recording a shortcut, Klipp's own shortcuts are off.
#[tauri::command]
pub fn suspend_shortcuts(app: AppHandle, suspended: bool) {
    if suspended {
        shortcuts::suspend(&app);
    } else {
        shortcuts::resume(&app);
    }
}

/// How many entries keeping `max_items` would delete now.
#[tauri::command]
pub async fn count_over_limit(state: State<'_, AppState>, max_items: usize) -> Result<usize, String> {
    state.with_store(move |s| s.count_over_limit(max_items)).await
}

#[tauri::command]
pub async fn set_max_items(
    app: AppHandle,
    state: State<'_, AppState>,
    max_items: usize,
) -> Result<usize, String> {
    if max_items == 0 || max_items > MAX_ITEMS_LIMIT {
        return Err(format!("Enter a whole number from 1 to {MAX_ITEMS_LIMIT}."));
    }
    update(&state, |c| c.history.max_items = max_items)?;
    let removed = state.with_store(move |s| s.prune(max_items)).await?;
    crate::notify(&app);
    Ok(removed)
}

/// Takes effect the next time Klipp starts.
#[tauri::command]
pub fn set_poll_interval(state: State<'_, AppState>, ms: u64) -> Result<(), String> {
    if !klipp_core::config::POLL_INTERVAL_RANGE_MS.contains(&ms) {
        return Err("Enter a whole number from 50 to 5,000.".into());
    }
    update(&state, |c| c.history.poll_interval_ms = ms).map(|_| ())
}

#[tauri::command]
pub fn set_launch_at_login(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    let launcher = app.autolaunch();
    let before = launcher.is_enabled().unwrap_or(!enabled);
    let result = if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    };
    result.map_err(|e| format!("Couldn't change this setting. Try again. ({e})"))?;
    let actual = launcher.is_enabled().unwrap_or(enabled);
    if let Err(e) = update(&state, |c| c.general.launch_at_login = actual) {
        // Keep the login item and the config in agreement.
        let _ = if before {
            launcher.enable()
        } else {
            launcher.disable()
        };
        return Err(e);
    }
    Ok(actual)
}

/// Sent to every window after the language changed: they reload in it.
pub const LANGUAGE_CHANGED: &str = "language-changed";

#[tauri::command]
pub fn set_language(
    app: AppHandle,
    state: State<'_, AppState>,
    language: String,
) -> Result<&'static str, String> {
    let choice = Language::from_code(&language).ok_or_else(|| format!("unknown language: {language}"))?;
    update(&state, |c| c.general.language = choice)?;
    crate::tray::refresh(&app);
    let lang = crate::i18n::current(&app);
    if let Some(win) = app.get_webview_window(LABEL) {
        let _ = win.set_title(&crate::i18n::tr(lang, crate::i18n::Text::SettingsTitle));
    }
    let shown = lang.code();
    let _ = app.emit(LANGUAGE_CHANGED, shown);
    Ok(shown)
}

#[tauri::command]
pub fn set_auto_update(app: AppHandle, state: State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    update(&state, |c| c.general.auto_update = enabled)?;
    // Turning updates on checks right away instead of hours later.
    if enabled {
        crate::updater::check_now(&app);
    }
    Ok(enabled)
}

#[tauri::command]
pub fn running_apps() -> Vec<AppView> {
    system::running_apps()
        .into_iter()
        .filter_map(|a| {
            Some(AppView {
                id: a.id?,
                name: a.name,
            })
        })
        .collect()
}

fn valid_app_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 255
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

#[tauri::command]
pub fn add_excluded_app(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let id = id.trim().to_string();
    if !valid_app_id(&id) {
        return Err("Enter a valid app identifier.".into());
    }
    let already = state
        .config
        .read()
        .map_err(|_| "settings unavailable")?
        .privacy
        .is_excluded(&id);
    if already {
        return Err("This app is already excluded.".into());
    }
    update(&state, |c| c.privacy.excluded_apps.push(id)).map(|_| ())
}

#[tauri::command]
pub fn remove_excluded_app(state: State<'_, AppState>, id: String) -> Result<(), String> {
    update(&state, |c| {
        c.privacy.excluded_apps.retain(|a| !a.eq_ignore_ascii_case(&id))
    })
    .map(|_| ())
}

/// Starts `program` without waiting for it (some `xdg-open` setups block until
/// the opened app quits, which would freeze the window), reaping it later.
fn launch(program: &str, arg: &std::ffi::OsStr) -> Result<(), String> {
    let mut child = std::process::Command::new(program)
        .arg(arg)
        .spawn()
        .map_err(|e| format!("could not run {program}: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Shows config.toml in Finder (macOS) or opens its folder (Linux).
#[tauri::command]
pub fn reveal_config() -> Result<(), String> {
    let path = paths::config_file().map_err(|e| e.to_string())?;
    if cfg!(target_os = "macos") {
        let target = if path.exists() {
            path
        } else {
            paths::config_dir().map_err(|e| e.to_string())?
        };
        let mut child = std::process::Command::new("open")
            .arg("-R")
            .arg(target)
            .spawn()
            .map_err(|e| e.to_string())?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    } else {
        let dir = paths::config_dir().map_err(|e| e.to_string())?;
        launch("xdg-open", dir.as_os_str())
    }
}

#[tauri::command]
pub fn open_settings(app: AppHandle) -> Result<(), String> {
    open(&app).map_err(|e| e.to_string())
}

/// Opens the project page in the default browser.
#[tauri::command]
pub fn open_project_page() -> Result<(), String> {
    const URL: &str = "https://github.com/kingleykin/klipp";
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    launch(opener, std::ffi::OsStr::new(URL))
}

/// The input method in use, if any. On GNOME Wayland an input method sees keys
/// before the desktop's shortcuts whenever a text field has focus, and some
/// (Vietnamese ones such as Unikey) turn Super+Shift+V into a typed letter.
#[cfg(target_os = "linux")]
fn input_method() -> Option<String> {
    let gnome = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.input-sources", "sources"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| ibus_engine(&String::from_utf8_lossy(&o.stdout)));
    gnome.or_else(|| {
        let env = |k: &str| std::env::var(k).unwrap_or_default().to_ascii_lowercase();
        let uses = |im: &str| env("XMODIFIERS").contains(im) || env("GTK_IM_MODULE").contains(im);
        if uses("fcitx") {
            Some("Fcitx".to_string())
        } else if uses("ibus") {
            Some("IBus".to_string())
        } else {
            None
        }
    })
}

#[cfg(not(target_os = "linux"))]
fn input_method() -> Option<String> {
    None
}

/// The first IBus engine in GNOME's input sources, e.g. "Bamboo" from
/// `[('xkb', 'us'), ('ibus', 'Bamboo')]` (other ids: "Unikey", "m17n:vi:telex").
#[cfg(any(target_os = "linux", test))]
fn ibus_engine(sources: &str) -> Option<String> {
    const IBUS: &str = "('ibus', '";
    let rest = &sources[sources.find(IBUS)? + IBUS.len()..];
    let name = &rest[..rest.find('\'')?];
    (!name.is_empty()).then(|| name.to_string())
}

#[cfg(test)]
mod tests {
    use super::{ibus_engine, valid_app_id};

    #[test]
    fn input_sources() {
        let engine = ibus_engine;
        assert_eq!(
            engine("[('xkb', 'us'), ('ibus', 'Bamboo')]").as_deref(),
            Some("Bamboo")
        );
        assert_eq!(
            engine("[('ibus', 'm17n:vi:telex')]").as_deref(),
            Some("m17n:vi:telex")
        );
        assert_eq!(engine("[('xkb', 'us')]"), None);
        assert_eq!(engine("@a(ss) []"), None);
        assert_eq!(engine("[('ibus', '"), None);
    }

    #[test]
    fn app_ids() {
        assert!(valid_app_id("com.apple.Safari"));
        assert!(valid_app_id("org.keepassxc.KeePassXC"));
        assert!(!valid_app_id(""));
        assert!(!valid_app_id("rm -rf /"));
        assert!(!valid_app_id("a/b"));
    }
}
