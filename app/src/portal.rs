//! Global shortcuts on Wayland, through the XDG GlobalShortcuts portal
//! (GNOME 48+, KDE Plasma, Hyprland…).
//!
//! Wayland does not let apps grab keys themselves. Klipp asks the desktop for its
//! shortcuts instead: the first time, the desktop shows its own dialog where you
//! confirm (or change) them, and it tells Klipp when one is pressed.

use futures_util::StreamExt;
use klipp_core::config::Hotkeys;
use klipp_core::hotkey::{Hotkey, Platform};
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc;

use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};

use crate::AppState;
use crate::shortcuts::{self, Action, Registered};

/// Requests to the running portal session.
pub enum Command {
    /// Open the desktop's own shortcut settings for Klipp.
    Configure,
}

/// Whether this is a Wayland session, where shortcuts go through the portal.
pub fn is_wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t.eq_ignore_ascii_case("wayland"))
        || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// A shortcut in the XDG shortcuts format, e.g. `LOGO+SHIFT+v`, used as the
/// suggestion shown in the desktop's dialog.
pub fn trigger(hotkey: &Hotkey) -> String {
    let mut parts: Vec<String> = Vec::new();
    if hotkey.mods.ctrl {
        parts.push("CTRL".into());
    }
    if hotkey.mods.alt {
        parts.push("ALT".into());
    }
    if hotkey.mods.shift {
        parts.push("SHIFT".into());
    }
    if hotkey.mods.super_key {
        parts.push("LOGO".into());
    }
    let key = hotkey.key.as_str();
    let keysym = match key {
        "Space" => "space".to_string(),
        "Enter" => "Return".to_string(),
        "Backspace" => "BackSpace".to_string(),
        "PageUp" => "Page_Up".to_string(),
        "PageDown" => "Page_Down".to_string(),
        k if k.len() == 1 => k.to_ascii_lowercase(),
        k => k.to_string(), // F1–F24, Tab, Escape, Delete, Insert, Home, End, arrows
    };
    parts.push(keysym);
    parts.join("+")
}

/// Starts the portal session in the background. Problems are reported to the
/// app's status (so the popup shows them), not returned.
pub fn start(app: &AppHandle, hotkeys: &Hotkeys) {
    let wanted: Vec<(Action, Hotkey)> = hotkeys
        .iter()
        .into_iter()
        .filter_map(|(name, binding)| Some((Action::from_config_name(name)?, binding.0.clone()?)))
        .collect();
    if wanted.is_empty() {
        return;
    }
    let (tx, rx) = mpsc::channel(4);
    if let Ok(mut slot) = app.state::<AppState>().portal.lock() {
        *slot = Some(tx);
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run(&app, wanted, rx).await {
            log::warn!("global shortcuts portal: {e}");
            if let Ok(mut slot) = app.state::<AppState>().portal.lock() {
                *slot = None;
            }
            crate::report_problem(
                &app,
                format!(
                    "Your desktop did not set up Klipp's shortcut ({e}). Add one yourself in your \
                     desktop's keyboard settings that runs `klipp toggle`."
                ),
            );
        }
    });
}

async fn run(
    app: &AppHandle,
    wanted: Vec<(Action, Hotkey)>,
    mut commands: mpsc::Receiver<Command>,
) -> Result<(), String> {
    // Outside a sandbox, the portal learns who we are from this registration;
    // it needs a matching .desktop file, which the .deb installs.
    let app_id = app.config().identifier.clone();
    if let Ok(id) = ashpd::AppID::try_from(app_id.as_str())
        && let Err(e) = ashpd::register_host_app(id).await
    {
        log::info!("portal app registration: {e} (continuing without it)");
    }

    let portal = GlobalShortcuts::new().await.map_err(|e| e.to_string())?;
    let session = portal
        .create_session(Default::default())
        .await
        .map_err(|e| e.to_string())?;
    let requested: Vec<NewShortcut> = wanted
        .iter()
        .map(|(action, hotkey)| {
            let trigger = trigger(hotkey);
            NewShortcut::new(action.config_name(), action.label()).preferred_trigger(Some(trigger.as_str()))
        })
        .collect();
    let bound = portal
        .bind_shortcuts(&session, &requested, None, Default::default())
        .await
        .map_err(|e| e.to_string())?
        .response()
        .map_err(|e| format!("the shortcuts were not confirmed: {e}"))?;

    // What the desktop actually bound (the user may have changed or skipped some).
    let registered: Vec<Registered> = bound
        .shortcuts()
        .iter()
        .filter_map(|s| {
            let action = Action::from_config_name(s.id())?;
            let hotkey = wanted.iter().find(|(a, _)| *a == action).map(|(_, h)| h)?;
            let display = if s.trigger_description().is_empty() {
                hotkey.display(Platform::current())
            } else {
                s.trigger_description().to_string()
            };
            Some(Registered {
                action,
                shortcut: shortcuts::to_shortcut(hotkey).ok()?,
                display,
            })
        })
        .collect();
    log::info!("portal bound {} shortcut(s)", registered.len());
    if let Ok(mut list) = app.state::<AppState>().shortcuts.lock() {
        *list = registered;
    }
    crate::tray::refresh(app);

    let mut activated = portal.receive_activated().await.map_err(|e| e.to_string())?;
    loop {
        tokio::select! {
            event = activated.next() => {
                let Some(event) = event else { return Err("the portal stopped sending shortcuts".into()) };
                if let Some(action) = Action::from_config_name(event.shortcut_id()) {
                    let handle = app.clone();
                    let _ = app.run_on_main_thread(move || shortcuts::run(&handle, action));
                }
            }
            command = commands.recv() => match command {
                Some(Command::Configure) => {
                    if let Err(e) = portal.configure_shortcuts(&session, None, Default::default()).await {
                        log::warn!("could not open the desktop's shortcut settings: {e}");
                    }
                }
                None => return Ok(()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_triggers() {
        let hk = |s: &str| Hotkey::parse(s).unwrap();
        assert_eq!(trigger(&hk("Super+Shift+V")), "SHIFT+LOGO+v");
        assert_eq!(trigger(&hk("Ctrl+Alt+Space")), "CTRL+ALT+space");
        assert_eq!(trigger(&hk("Ctrl+PageDown")), "CTRL+Page_Down");
        assert_eq!(trigger(&hk("Super+F5")), "LOGO+F5");
    }
}
