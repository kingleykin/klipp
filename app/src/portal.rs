//! Global shortcuts on Wayland, through the XDG GlobalShortcuts portal
//! (GNOME 48+, KDE Plasma, Hyprland…).
//!
//! Wayland does not let apps grab keys themselves. Klipp asks the desktop for its
//! shortcuts instead: the first time, the desktop shows its own dialog where you
//! confirm (or change) them, and it tells Klipp when one is pressed.
//!
//! The portal identifies an unsandboxed app by a `.desktop` file named after its
//! app ID. The `.deb` installs one; for an AppImage (or a build run by hand) Klipp
//! writes one to `~/.local/share/applications` first.

use std::path::PathBuf;

use futures_util::StreamExt;
use klipp_core::config::Hotkeys;
use klipp_core::hotkey::{Hotkey, Platform};
use tauri::{AppHandle, Manager};
use tokio::sync::mpsc;

use ashpd::desktop::Session;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut, Shortcut};

use crate::AppState;
use crate::shortcuts::{self, Action, Registered};

/// Requests to the running portal task.
pub enum Command {
    /// Open the desktop's own settings for Klipp's shortcuts, or, if they were
    /// never confirmed, ask the desktop again.
    Configure,
}

/// Whether this is a Wayland session, where shortcuts go through the portal.
/// `XDG_SESSION_TYPE` decides when set (an X11 session may still export
/// `WAYLAND_DISPLAY`).
pub fn is_wayland() -> bool {
    match std::env::var("XDG_SESSION_TYPE") {
        Ok(t) if !t.is_empty() => t.eq_ignore_ascii_case("wayland"),
        _ => std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty()),
    }
}

/// How to run "toggle" from a desktop shortcut with this build: the AppImage
/// itself, or the `klipp` command the `.deb` installs.
pub fn toggle_command() -> String {
    match std::env::var("APPIMAGE") {
        Ok(path) if !path.is_empty() => format!("\"{path}\" toggle"),
        _ => "klipp toggle".to_string(),
    }
}

/// A shortcut in the XDG shortcuts format, e.g. `SHIFT+LOGO+v`, used as the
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
    let keysym = match hotkey.key.as_str() {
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

/// Turns the desktop's description of a trigger ("Press <Shift><Super>v",
/// "Shift+Super+V"…) into Klipp's style ("Super+Shift+V").
pub fn describe(trigger_description: &str) -> Option<String> {
    let text = trigger_description.trim().trim_start_matches("Press ").trim();
    if text.is_empty() {
        return None;
    }
    let mut mods: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        let Some(end) = rest[start..].find('>') else { break };
        let name = &rest[start + 1..start + end];
        mods.push(match name.to_ascii_lowercase().as_str() {
            "super" | "logo" | "meta" => "Super",
            "primary" | "control" | "ctrl" => "Ctrl",
            "alt" => "Alt",
            "shift" => "Shift",
            _ => continue,
        });
        rest = &rest[start + end + 1..];
    }
    if mods.is_empty() {
        // Already readable (KDE, Hyprland…).
        return Some(text.to_string());
    }
    let order = ["Super", "Ctrl", "Alt", "Shift"];
    mods.sort_by_key(|m| order.iter().position(|o| o == m));
    mods.dedup();
    let key = rest.trim();
    let key = if key.chars().count() == 1 {
        key.to_uppercase()
    } else {
        key.to_string()
    };
    Some(format!("{}+{key}", mods.join("+")))
}

/// Starts the portal task. Problems are reported to the app's status (so the
/// popup shows them), never silently dropped.
pub fn start(app: &AppHandle, hotkeys: &Hotkeys) {
    let wanted: Vec<(Action, Hotkey)> = hotkeys
        .iter()
        .into_iter()
        .filter_map(|(name, binding)| Some((Action::from_config_name(name)?, binding.0.clone()?)))
        .collect();
    let (tx, rx) = mpsc::channel(4);
    if let Ok(mut slot) = app.state::<AppState>().portal.lock() {
        *slot = Some(tx);
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = run(&app, wanted, rx).await {
            log::warn!("global shortcuts portal: {e}");
            crate::report_problem(
                &app,
                format!(
                    "Your desktop has no shortcut service Klipp can use ({e}). In your keyboard settings, add a \
                     shortcut that runs: {}",
                    toggle_command()
                ),
            );
        }
    });
}

/// Writes `~/.local/share/applications/<app id>.desktop` when no `.desktop` file
/// for Klipp's app ID is installed, so the portal can tell who is asking.
fn ensure_desktop_file(app_id: &str) -> Result<(), String> {
    let name = format!("{app_id}.desktop");
    let data_dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let data_home = match std::env::var_os("XDG_DATA_HOME").filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os("HOME").ok_or("no home directory")?).join(".local/share"),
    };
    let user_dir = data_home.join("applications");
    let installed = std::iter::once(user_dir.clone())
        .chain(std::env::split_paths(&data_dirs).map(|d| d.join("applications")))
        .any(|d| d.join(&name).is_file());
    // An AppImage may have moved since its file was written: always refresh it.
    let appimage = std::env::var_os("APPIMAGE").map(PathBuf::from);
    if installed && appimage.is_none() {
        return Ok(());
    }
    let exec = match appimage {
        Some(p) => p,
        None => std::env::current_exe().map_err(|e| e.to_string())?,
    };
    let exec = exec.to_string_lossy().replace('"', "\\\"");
    let contents = format!(
        "[Desktop Entry]\nType=Application\nName=Klipp\nComment=Clipboard history\nExec=\"{exec}\"\n\
         Categories=Utility;\nNoDisplay=true\n"
    );
    std::fs::create_dir_all(&user_dir).map_err(|e| e.to_string())?;
    std::fs::write(user_dir.join(&name), contents).map_err(|e| e.to_string())
}

/// Shows what the desktop bound. Falls back to what Klipp asked for when the
/// desktop gives no description.
fn publish(app: &AppHandle, bound: Option<&[Shortcut]>, wanted: &[(Action, Hotkey)]) {
    let platform = Platform::current();
    let registered: Vec<Registered> = wanted
        .iter()
        .filter_map(|(action, hotkey)| {
            let display = match bound {
                Some(list) => {
                    let s = list.iter().find(|s| s.id() == action.config_name())?;
                    describe(s.trigger_description()).unwrap_or_else(|| hotkey.display(platform))
                }
                None => hotkey.display(platform),
            };
            Some(Registered {
                action: *action,
                shortcut: shortcuts::to_shortcut(hotkey).ok()?,
                display,
            })
        })
        .collect();
    if let Ok(mut list) = app.state::<AppState>().shortcuts.lock() {
        *list = registered;
    }
    crate::tray::refresh(app);
    crate::status_changed(app);
}

/// Asks the desktop for Klipp's shortcuts on a new session. Returns the session
/// if the shortcuts are (or may be) bound.
async fn bind(
    app: &AppHandle,
    portal: &GlobalShortcuts,
    wanted: &[(Action, Hotkey)],
) -> Option<Session<GlobalShortcuts>> {
    let session = match portal.create_session(Default::default()).await {
        Ok(s) => s,
        Err(e) => {
            crate::report_problem(app, format!("Your desktop's shortcut service failed ({e})."));
            return None;
        }
    };
    let requested: Vec<NewShortcut> = wanted
        .iter()
        .map(|(action, hotkey)| {
            let trigger = trigger(hotkey);
            NewShortcut::new(action.config_name(), action.label()).preferred_trigger(Some(trigger.as_str()))
        })
        .collect();
    match portal
        .bind_shortcuts(&session, &requested, None, Default::default())
        .await
    {
        Ok(request) => match request.response() {
            Ok(bound) => {
                log::info!("portal bound {} shortcut(s)", bound.shortcuts().len());
                publish(app, Some(bound.shortcuts()), wanted);
                Some(session)
            }
            Err(e) => {
                log::warn!("shortcuts not confirmed: {e}");
                crate::report_problem(
                    app,
                    "Klipp's shortcut was not confirmed. Open Klipp Settings → Shortcuts → \
                     “Set Up in System Settings…” to try again."
                        .into(),
                );
                None
            }
        },
        // The desktop's answer could not be read (GNOME leaves out the trigger of a
        // shortcut the user removed): the rest may still be bound, so keep going.
        Err(ashpd::Error::Response(e)) => {
            log::warn!("shortcuts not confirmed: {e}");
            crate::report_problem(
                app,
                "Klipp's shortcut was not confirmed. Open Klipp Settings → Shortcuts → \
                 “Set Up in System Settings…” to try again."
                    .into(),
            );
            None
        }
        Err(e) => {
            log::warn!("could not read the desktop's answer ({e}); assuming the shortcuts are bound");
            publish(app, None, wanted);
            Some(session)
        }
    }
}

async fn run(
    app: &AppHandle,
    wanted: Vec<(Action, Hotkey)>,
    mut commands: mpsc::Receiver<Command>,
) -> Result<(), String> {
    let app_id = app.config().identifier.clone();
    if let Err(e) = ensure_desktop_file(&app_id) {
        log::warn!("could not write Klipp's .desktop file for the portal: {e}");
    }
    if let Ok(id) = ashpd::AppID::try_from(app_id.as_str())
        && let Err(e) = ashpd::register_host_app(id).await
    {
        log::warn!("portal app registration failed: {e}; the desktop may refuse Klipp's shortcuts");
    }

    let portal = GlobalShortcuts::new().await.map_err(|e| e.to_string())?;
    // Subscribe before binding, so no press between the two is lost.
    let mut activated = portal.receive_activated().await.map_err(|e| e.to_string())?;
    let mut changed = portal
        .receive_shortcuts_changed()
        .await
        .map_err(|e| e.to_string())?;
    let mut session = if wanted.is_empty() {
        None
    } else {
        bind(app, &portal, &wanted).await
    };

    loop {
        tokio::select! {
            event = activated.next() => {
                let Some(event) = event else { return Err("the shortcut service stopped".into()) };
                let Some(action) = Action::from_config_name(event.shortcut_id()) else { continue };
                // The desktop's permission to take focus, for the popup.
                let token = event
                    .options()
                    .get("activation_token")
                    .and_then(|v| <&str>::try_from(v).ok())
                    .map(str::to_string);
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if let Some(token) = token {
                        crate::popup::set_activation_token(&handle, &token);
                    }
                    shortcuts::run(&handle, action);
                });
            }
            update = changed.next() => {
                if let Some(update) = update {
                    publish(app, Some(update.shortcuts()), &wanted);
                }
            }
            command = commands.recv() => match command {
                Some(Command::Configure) => match &session {
                    Some(s) => {
                        if let Err(e) = portal.configure_shortcuts(s, None, Default::default()).await {
                            log::warn!("could not open the desktop's shortcut settings: {e}");
                        }
                    }
                    // Never confirmed (or cancelled): ask again on a new session.
                    None if !wanted.is_empty() => session = bind(app, &portal, &wanted).await,
                    None => {}
                },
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

    #[test]
    fn readable_descriptions() {
        assert_eq!(
            describe("Press <Shift><Super>v").as_deref(),
            Some("Super+Shift+V")
        );
        assert_eq!(describe("<Primary><Alt>F5").as_deref(), Some("Ctrl+Alt+F5"));
        assert_eq!(describe("Meta+Shift+V").as_deref(), Some("Meta+Shift+V"));
        assert_eq!(describe("").as_deref(), None);
    }
}
