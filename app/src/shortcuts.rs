//! Global shortcuts from `[hotkeys]` in the config.

use std::str::FromStr;
use std::sync::atomic::Ordering;

use klipp_core::config::Hotkeys;
use klipp_core::hotkey::{Hotkey, Platform};
use tauri::{AppHandle, Manager};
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
    fn from_config_name(name: &str) -> Option<Action> {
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

    match action {
        Action::ToggleHistory => popup::toggle(app),
        Action::PasteLast => {
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(e) = popup::paste(&app, None, true) {
                    log::warn!("paste newest entry: {e}");
                }
            });
        }
        Action::PauseRecording => crate::set_paused(app, !state.paused.load(Ordering::Relaxed)),
        Action::ClearHistory => {
            let app = app.clone();
            std::thread::spawn(move || crate::clear_unpinned(&app));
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
