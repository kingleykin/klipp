//! Global shortcuts on Wayland, through the XDG GlobalShortcuts portal
//! (GNOME 48+, KDE Plasma, Hyprland…).
//!
//! Wayland does not let apps grab keys themselves. Klipp asks the desktop for its
//! shortcuts instead: the first time, the desktop shows its own dialog where you
//! confirm (or change) them, and it tells Klipp when one is pressed.
//!
//! The portal identifies an unsandboxed app by a `.desktop` file named after its
//! app ID. The `.deb` installs `io.github.kingleykin.klipp.desktop` as Klipp's
//! launcher; for an AppImage (or a build run by hand) Klipp writes one to
//! `~/.local/share/applications` first.

use std::collections::HashMap;
use std::path::PathBuf;

use futures_util::StreamExt;
use klipp_core::config::Hotkeys;
use klipp_core::hotkey::{Hotkey, Platform};
use tauri::{AppHandle, Manager};
use tokio::sync::{mpsc, oneshot};

use ashpd::desktop::Session;
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use ashpd::wire::{OwnedObjectPath, OwnedVariant};

use crate::AppState;
use crate::shortcuts::{self, Action, Registered};

/// Requests to the running portal task.
pub enum Command {
    /// Open the desktop's settings for Klipp's shortcuts, or, if they were never
    /// confirmed, ask the desktop again. The reply says what happened.
    Configure(oneshot::Sender<Result<(), String>>),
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
/// "Shift+Super+V"…) into Klipp's style ("Super+Shift+V"). Anything it does not
/// understand is shown as the desktop wrote it.
pub fn describe(trigger_description: &str) -> Option<String> {
    let text = trigger_description.trim().trim_start_matches("Press ").trim();
    if text.is_empty() {
        return None;
    }
    if !text.starts_with('<') {
        return Some(text.to_string()); // already readable (KDE, Hyprland…)
    }
    let mut mods: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(after_open) = rest.strip_prefix('<') {
        let Some(end) = after_open.find('>') else {
            return Some(text.to_string());
        };
        let name = &after_open[..end];
        rest = &after_open[end + 1..];
        match name.to_ascii_lowercase().as_str() {
            "super" | "logo" | "meta" => mods.push("Super"),
            "primary" | "control" | "ctrl" => mods.push("Ctrl"),
            "alt" => mods.push("Alt"),
            "shift" => mods.push("Shift"),
            _ => return Some(text.to_string()),
        }
    }
    let order = ["Super", "Ctrl", "Alt", "Shift"];
    mods.sort_by_key(|m| order.iter().position(|o| o == m));
    mods.dedup();
    let key = rest.trim();
    if key.is_empty() {
        return Some(text.to_string());
    }
    let key = if key.chars().count() == 1 {
        key.to_uppercase()
    } else {
        key.to_string()
    };
    mods.push(&key);
    Some(mods.join("+"))
}

/// Starts the portal task. Problems are reported to the app's status (so the
/// popup shows them), never silently dropped.
pub fn start(app: &AppHandle, hotkeys: &Hotkeys) {
    // Every action is offered to the desktop, so any can be given a key there;
    // only those with a configured shortcut come with a suggestion.
    let wanted: Vec<(Action, Option<Hotkey>)> = Action::ALL
        .iter()
        .map(|&action| {
            let hotkey = hotkeys
                .iter()
                .into_iter()
                .find(|(name, _)| *name == action.config_name())
                .and_then(|(_, b)| b.0.clone());
            (action, hotkey)
        })
        .collect();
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
         Categories=Utility;\nTerminal=false\n"
    );
    std::fs::create_dir_all(&user_dir).map_err(|e| e.to_string())?;
    std::fs::write(user_dir.join(&name), contents).map_err(|e| e.to_string())
}

/// Shows the shortcuts the desktop bound: `bound` maps action ids to the desktop's
/// description of their trigger (`None`: bound, but the trigger is unknown).
fn publish(app: &AppHandle, bound: &HashMap<String, Option<String>>, wanted: &[(Action, Option<Hotkey>)]) {
    let platform = Platform::current();
    let registered: Vec<Registered> = wanted
        .iter()
        .filter_map(|(action, hotkey)| {
            let description = bound.get(action.config_name())?;
            let display = description
                .as_deref()
                .and_then(describe)
                .or_else(|| hotkey.as_ref().map(|h| h.display(platform)))?;
            // The plugin's shortcut value only carries the action here; it is never
            // registered with the plugin on Wayland.
            let shortcut =
                shortcuts::to_shortcut(hotkey.as_ref().unwrap_or(&Hotkey::parse("Ctrl+F24").ok()?)).ok()?;
            Some(Registered {
                action: *action,
                shortcut,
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

const NOT_CONFIRMED: &str = "Klipp's shortcut was not confirmed. Open Klipp Settings → Shortcuts → \
     “Set Up in System Settings…” to try again.";

/// Asks the desktop for Klipp's shortcuts on a new session. Returns the session
/// if the shortcuts are bound; a session that failed is closed.
async fn bind(
    app: &AppHandle,
    portal: &GlobalShortcuts,
    wanted: &[(Action, Option<Hotkey>)],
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
            let trigger = hotkey.as_ref().map(trigger);
            NewShortcut::new(action.config_name(), action.label()).preferred_trigger(trigger.as_deref())
        })
        .collect();
    let outcome = match portal
        .bind_shortcuts(&session, &requested, None, Default::default())
        .await
    {
        Ok(request) => request.response().map(|bound| {
            bound
                .shortcuts()
                .iter()
                .map(|s| (s.id().to_string(), Some(s.trigger_description().to_string())))
                .collect::<HashMap<_, _>>()
        }),
        Err(e) => Err(e),
    };
    match outcome {
        Ok(bound) => {
            log::info!("portal bound {} shortcut(s)", bound.len());
            publish(app, &bound, wanted);
            Some(session)
        }
        // GNOME leaves out the trigger of an action without a key, which ashpd
        // cannot decode; the actions with a suggestion are bound all the same.
        Err(ashpd::Error::Zbus(ashpd::zbus::Error::Failure(m))) if m.contains("missing field") => {
            log::info!("portal reply partly unreadable ({m}); assuming the suggested shortcuts are bound");
            let bound = wanted
                .iter()
                .filter(|(_, h)| h.is_some())
                .map(|(a, _)| (a.config_name().to_string(), None))
                .collect();
            publish(app, &bound, wanted);
            Some(session)
        }
        Err(ashpd::Error::Response(e)) => {
            log::warn!("shortcuts not confirmed: {e}");
            let _ = session.close().await;
            crate::report_problem(app, NOT_CONFIRMED.into());
            None
        }
        Err(e) => {
            log::warn!("binding shortcuts failed: {e}");
            let _ = session.close().await;
            crate::report_problem(
                app,
                format!("Your desktop could not set up Klipp's shortcuts ({e})."),
            );
            None
        }
    }
}

/// Opens GNOME's own page for an app (its shortcuts live there), for desktops
/// whose portal cannot open a shortcut editor itself (GNOME 50 has no
/// ConfigureShortcuts).
fn open_desktop_app_settings(app_id: &str) -> Result<(), String> {
    let gnome = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d.to_ascii_uppercase().contains("GNOME"));
    if !gnome {
        return Err(
            "your desktop cannot show Klipp's shortcuts; change them in its keyboard settings".into(),
        );
    }
    let mut child = std::process::Command::new("gnome-control-center")
        .args(["applications", app_id])
        .spawn()
        .map_err(|e| format!("could not open GNOME Settings: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Shortcut updates, read without requiring every field (GNOME omits the trigger
/// of an action with no key, which makes ashpd drop the whole signal).
type ChangedSignal = (OwnedObjectPath, Vec<(String, HashMap<String, OwnedVariant>)>);

fn read_changed(message: &ashpd::zbus::Message) -> Option<HashMap<String, Option<String>>> {
    let (_session, shortcuts): ChangedSignal = message.body().deserialize().ok()?;
    Some(
        shortcuts
            .into_iter()
            .map(|(id, info)| {
                let trigger = info
                    .get("trigger_description")
                    .and_then(|v| <&str>::try_from(v).ok())
                    .filter(|t| !t.is_empty())
                    .map(str::to_string);
                (id, trigger)
            })
            // An action whose key was removed has no trigger: it is not bound.
            .filter(|(_, trigger)| trigger.is_some())
            .collect(),
    )
}

/// A shortcut press: its id and the desktop's permission to take focus (the
/// activation token), for the popup.
type ActivatedSignal = (OwnedObjectPath, String, u64, HashMap<String, OwnedVariant>);

fn read_activated(message: &ashpd::zbus::Message) -> Option<(String, Option<String>)> {
    let (_session, id, _timestamp, options): ActivatedSignal = message.body().deserialize().ok()?;
    let token = options
        .get("activation_token")
        .and_then(|v| <&str>::try_from(v).ok())
        .filter(|t| !t.is_empty())
        .map(str::to_string);
    Some((id, token))
}

async fn run(
    app: &AppHandle,
    wanted: Vec<(Action, Option<Hotkey>)>,
    mut commands: mpsc::Receiver<Command>,
) -> Result<(), String> {
    let app_id = app.config().identifier.clone();
    if let Err(e) = ensure_desktop_file(&app_id) {
        log::warn!("could not write Klipp's .desktop file for the portal: {e}");
    }
    // One connection for everything: the portal knows the app by the connection
    // that registered it, and sends a session's signals only to the connection
    // that created it.
    let connection = ashpd::zbus::Connection::session()
        .await
        .map_err(|e| e.to_string())?;
    if let Ok(id) = ashpd::AppID::try_from(app_id.as_str())
        && let Err(e) = ashpd::register_host_app_with_connection(connection.clone(), id).await
    {
        log::warn!("portal app registration failed: {e}; the desktop may refuse Klipp's shortcuts");
    }

    // Pasting for you without wtype/ydotool goes through the same registered
    // connection (remote_paste.rs).
    tauri::async_runtime::spawn(crate::remote_paste::init(app.clone(), connection.clone()));

    let portal = GlobalShortcuts::with_connection(connection.clone())
        .await
        .map_err(|e| e.to_string())?;
    // Signals are read straight off the bus, so one ashpd cannot decode is
    // logged instead of silently dropped. Subscribe before binding, so no press
    // between the two is lost.
    let raw = ashpd::zbus::Proxy::new(
        &connection,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.GlobalShortcuts",
    )
    .await
    .map_err(|e| e.to_string())?;
    let mut activated = raw.receive_signal("Activated").await.map_err(|e| e.to_string())?;
    let mut changed = raw
        .receive_signal("ShortcutsChanged")
        .await
        .map_err(|e| e.to_string())?;

    // If the desktop ends the session later (a portal restart), presses stop
    // arriving; "Set Up in System Settings…" in Settings binds a new one.
    let mut session = bind(app, &portal, &wanted).await;

    loop {
        tokio::select! {
            message = activated.next() => {
                let Some(message) = message else { return Err("the shortcut service stopped".into()) };
                let Some((id, token)) = read_activated(&message) else {
                    log::warn!(
                        "unreadable shortcut press from the desktop ({})",
                        message.body().signature()
                    );
                    continue;
                };
                log::info!("desktop shortcut pressed: {id}");
                let Some(action) = Action::from_config_name(&id) else { continue };
                let handle = app.clone();
                let _ = app.run_on_main_thread(move || {
                    if let Some(token) = token {
                        crate::popup::set_activation_token(&handle, &token);
                    }
                    shortcuts::run(&handle, action);
                    log::info!("{action:?} done; popup open: {}", crate::popup::is_open(&handle));
                });
            }
            message = changed.next() => {
                if let Some(bound) = message.as_ref().and_then(read_changed) {
                    publish(app, &bound, &wanted);
                }
            }
            command = commands.recv() => match command {
                Some(Command::Configure(reply)) => {
                    let result = match &session {
                        // Portals before version 2 (GNOME 50) cannot show an editor.
                        Some(s) if portal.version() >= 2 => portal
                            .configure_shortcuts(s, None, Default::default())
                            .await
                            .map_err(|e| e.to_string())
                            .or_else(|e| {
                                log::info!("ConfigureShortcuts failed ({e}); opening the desktop's settings");
                                open_desktop_app_settings(&app_id)
                            }),
                        Some(_) => open_desktop_app_settings(&app_id),
                        // Never confirmed, cancelled or lost: ask again on a new session.
                        None => {
                            let _ = reply.send(Ok(()));
                            session = bind(app, &portal, &wanted).await;
                            continue;
                        }
                    };
                    let _ = reply.send(result);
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
        assert_eq!(trigger(&hk("Super+Alt+V")), "ALT+LOGO+v");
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
        // Unknown modifiers are shown as written, and never loop.
        assert_eq!(describe("Press <Hyper>v").as_deref(), Some("<Hyper>v"));
        assert_eq!(describe("<Shift").as_deref(), Some("<Shift"));
        assert_eq!(describe("").as_deref(), None);
    }
}
