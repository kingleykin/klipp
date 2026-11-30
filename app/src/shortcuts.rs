//! Global shortcuts from `[hotkeys]` in the config.

use std::str::FromStr;
use std::sync::atomic::Ordering;

use klipp_core::config::Hotkeys;
use klipp_core::hotkey::{Hotkey, Platform};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

use crate::{AppState, popup};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    ToggleHistory,
    PasteLast,
    PauseRecording,
    ClearHistory,
}

impl Action {
    pub const ALL: [Action; 4] = [
        Action::ToggleHistory,
        Action::PasteLast,
        Action::PauseRecording,
        Action::ClearHistory,
    ];

    /// The key of this action in `[hotkeys]`.
    pub fn config_name(self) -> &'static str {
        match self {
            Action::ToggleHistory => "toggle_history",
            Action::PasteLast => "paste_plain_last",
            Action::PauseRecording => "pause_recording",
            Action::ClearHistory => "clear_history",
        }
    }

    pub fn from_config_name(name: &str) -> Option<Action> {
        Some(match name {
            "toggle_history" => Action::ToggleHistory,
            "paste_plain_last" => Action::PasteLast,
            "pause_recording" => Action::PauseRecording,
            "clear_history" => Action::ClearHistory,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::ToggleHistory => "Show or hide history",
            Action::PasteLast => "Paste newest entry",
            Action::PauseRecording => "Pause or resume recording",
            Action::ClearHistory => "Clear unpinned history",
        }
    }
}

/// Converts Klipp's hotkey to the plugin's type. Klipp's key names (`V`, `F5`,
/// `PageDown`, `Space`…) and `Super` are understood by the plugin's parser.
pub fn to_shortcut(hotkey: &Hotkey) -> Result<Shortcut, String> {
    let text = hotkey.to_config_string(Platform::Linux);
    Shortcut::from_str(&text).map_err(|e| format!("{text}: {e}"))
}

/// A shortcut that is now active, for the status line and the tray menu.
#[derive(Debug, Clone)]
pub struct Registered {
    pub action: Action,
    pub shortcut: Shortcut,
    pub display: String,
}

/// Registers every bound, valid shortcut. Problems (taken by another app,
/// reserved, duplicated) are returned as messages; the rest still work.
pub fn register_all(app: &AppHandle, hotkeys: &Hotkeys) -> (Vec<Registered>, Vec<String>) {
    let platform = Platform::current();
    let mut registered: Vec<Registered> = Vec::new();
    let mut problems = Vec::new();

    for (name, binding) in hotkeys.iter() {
        let (Some(hotkey), Some(action)) = (&binding.0, Action::from_config_name(name)) else {
            continue;
        };
        let display = hotkey.display(platform);
        if hotkey.is_reserved(platform) {
            problems.push(format!(
                "{display} is reserved by the system; “{}” has no shortcut.",
                action.label()
            ));
            continue;
        }
        let shortcut = match to_shortcut(hotkey) {
            Ok(s) => s,
            Err(e) => {
                problems.push(format!("Unsupported shortcut {e}"));
                continue;
            }
        };
        if let Some(other) = registered.iter().find(|r| r.shortcut == shortcut) {
            problems.push(format!(
                "{display} is set for both “{}” and “{}”; only the first works.",
                other.action.label(),
                action.label()
            ));
            continue;
        }
        match app.global_shortcut().register(shortcut) {
            Ok(()) => registered.push(Registered {
                action,
                shortcut,
                display,
            }),
            Err(e) => problems.push(format!(
                "Could not use {display} for “{}”: another app may own it ({e}). Choose another shortcut in config.toml.",
                action.label()
            )),
        }
    }
    (registered, problems)
}

/// Whether the desktop portal owns the shortcuts (Wayland), so the shortcut plugin
/// must stay out of the way (its grabs only work in X11 windows there).
pub fn uses_portal(app: &AppHandle) -> bool {
    app.state::<AppState>().uses_portal
}

/// Replaces every registered shortcut with `hotkeys`. On any problem nothing of
/// the new set stays registered and the problems are returned; the caller
/// re-applies the previous set.
pub fn apply(app: &AppHandle, hotkeys: &Hotkeys) -> Result<(), Vec<String>> {
    if uses_portal(app) {
        return Ok(());
    }
    let _ = app.global_shortcut().unregister_all();
    let (registered, problems) = register_all(app, hotkeys);
    if !problems.is_empty() {
        let _ = app.global_shortcut().unregister_all();
        return Err(problems);
    }
    if let Ok(mut list) = app.state::<AppState>().shortcuts.lock() {
        *list = registered;
    }
    Ok(())
}

/// Changes the shortcut of one action, leaving the others alone. If the new one
/// cannot be registered, the action keeps its previous shortcut.
pub fn rebind(app: &AppHandle, action: Action, hotkey: Option<&Hotkey>) -> Result<(), String> {
    if uses_portal(app) {
        return Err("on Wayland, change shortcuts in your desktop's settings".into());
    }
    resume(app);
    let state = app.state::<AppState>();
    let gs = app.global_shortcut();
    let mut list = state.shortcuts.lock().map_err(|_| "shortcuts unavailable")?;
    let old = list
        .iter()
        .position(|r| r.action == action)
        .map(|i| list.remove(i));
    if let Some(old) = &old {
        let _ = gs.unregister(old.shortcut);
    }
    let Some(hotkey) = hotkey else { return Ok(()) };
    let shortcut = to_shortcut(hotkey)?;
    match gs.register(shortcut) {
        Ok(()) => {
            list.push(Registered {
                action,
                shortcut,
                display: hotkey.display(Platform::current()),
            });
            Ok(())
        }
        Err(e) => {
            if let Some(old) = old
                && gs.register(old.shortcut).is_ok()
            {
                list.push(old);
            }
            Err(e.to_string())
        }
    }
}

/// Turns Klipp's shortcuts off while the user records a new one in Settings, so
/// pressing the current ⌘⇧V records it instead of opening the popup.
pub fn suspend(app: &AppHandle) {
    if uses_portal(app) {
        return;
    }
    app.state::<AppState>()
        .shortcuts_suspended
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let _ = app.global_shortcut().unregister_all();
}

/// Turns them back on from the settings in effect, if they were suspended. Every
/// shortcut that can be registered is, even if another one fails (as at start-up).
pub fn resume(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state
        .shortcuts_suspended
        .swap(false, std::sync::atomic::Ordering::SeqCst)
    {
        return;
    }
    let hotkeys = match state.config.read() {
        Ok(c) => c.hotkeys.clone(),
        Err(_) => return,
    };
    install(app, &hotkeys);
}

/// Replaces the registered shortcuts with every one of `hotkeys` that can be
/// registered (like at start-up); problems are logged, not fatal.
pub fn install(app: &AppHandle, hotkeys: &Hotkeys) {
    if uses_portal(app) {
        return;
    }
    let _ = app.global_shortcut().unregister_all();
    let (registered, problems) = register_all(app, hotkeys);
    if !problems.is_empty() {
        log::warn!("shortcuts: {}", problems.join("; "));
    }
    if let Ok(mut list) = app.state::<AppState>().shortcuts.lock() {
        *list = registered;
    }
}

/// Called by the plugin for every press and release of a registered shortcut.
pub fn handle(app: &AppHandle, shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state != ShortcutState::Pressed {
        return;
    }
    let state = app.state::<AppState>();
    let action = state
        .shortcuts
        .lock()
        .ok()
        .and_then(|list| list.iter().find(|r| &r.shortcut == shortcut).map(|r| r.action));
    let Some(action) = action else { return };
    run(app, action);
}

/// Does what a shortcut stands for (from the shortcut plugin or, on Wayland, the
/// desktop portal). Call it on the main thread.
pub fn run(app: &AppHandle, action: Action) {
    let state = app.state::<AppState>();
    match action {
        Action::ToggleHistory => popup::toggle(app),
        Action::PasteLast => {
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(e) = popup::paste(&app, None, true, true) {
                    log::warn!("paste newest entry: {e}");
                }
            });
        }
        Action::PauseRecording => crate::set_paused(app, !state.paused.load(Ordering::Relaxed)),
        // Never clear without asking: open the popup's confirmation instead.
        Action::ClearHistory => {
            popup::show(app);
            let _ = app.emit_to(popup::LABEL, "confirm-clear", ());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri_plugin_global_shortcut::{Code, Modifiers};

    fn hk(s: &str) -> Hotkey {
        Hotkey::parse(s).unwrap()
    }

    #[test]
    fn converts_hotkeys() {
        assert_eq!(
            to_shortcut(&hk("Cmd+Shift+V")).unwrap(),
            Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyV)
        );
        assert_eq!(
            to_shortcut(&hk("Ctrl+Alt+F12")).unwrap(),
            Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::F12)
        );
        for s in [
            "Super+V",
            "Ctrl+9",
            "Ctrl+Alt+Space",
            "Ctrl+PageDown",
            "Cmd+Shift+Up",
            "Ctrl+Shift+Escape",
        ] {
            assert!(to_shortcut(&hk(s)).is_ok(), "{s}");
        }
    }
}
