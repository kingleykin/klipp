//! Pressing Ctrl+V on Wayland without extra tools, through the RemoteDesktop
//! portal (GNOME, KDE).
//!
//! Wayland does not let an app press keys in another app's window. `wtype` and
//! `ydotool` get around that but must be installed (ydotool also needs a
//! service); the RemoteDesktop portal is part of the desktop. The first time,
//! the desktop asks the user to allow Klipp to control the keyboard; the
//! permission is kept with a restore token, so later pastes ask nothing.
//!
//! Each paste opens a keyboard-only session, presses Ctrl+V and closes it, so
//! the desktop's "remote control" indicator does not stay on.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use ashpd::desktop::PersistMode;
use ashpd::desktop::remote_desktop::{DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions};

/// The session bus connection Klipp registered its app ID on (portal.rs); the
/// portal tells apps apart by it.
static CONNECTION: OnceLock<ashpd::zbus::Connection> = OnceLock::new();
/// The portal offers keyboard control.
static AVAILABLE: AtomicBool = AtomicBool::new(false);
/// The user turned the permission down: do not ask again until Klipp restarts.
static DECLINED: AtomicBool = AtomicBool::new(false);
/// One portal paste at a time: a second one while the permission dialog is
/// open would open another dialog and race for the restore token.
static BUSY: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// A dialog was shown when starting took longer than this; focus then needs a
/// moment to go back to the app being pasted into.
const DIALOG_SHOWN_AFTER: Duration = Duration::from_millis(200);
const REFOCUS_DELAY: Duration = Duration::from_millis(300);

/// How long one paste may take, the permission dialog aside.
const STEP_TIMEOUT: Duration = Duration::from_secs(5);
/// The user may take a while to answer the permission dialog.
const START_TIMEOUT: Duration = Duration::from_secs(120);

const XK_CONTROL_L: i32 = 0xffe3;
const XK_V: i32 = 0x0076;

/// Called once Klipp's app ID is registered on `connection`: checks whether the
/// portal can press keys. Version 1 of the portal cannot keep the permission
/// (no restore tokens), so the desktop would ask before every paste: Klipp
/// leaves it alone there.
pub async fn init(app: tauri::AppHandle, connection: ashpd::zbus::Connection) {
    let _ = CONNECTION.set(connection.clone());
    match RemoteDesktop::with_connection(connection).await {
        Ok(portal) if portal.version() < 2 => {
            log::info!("the RemoteDesktop portal is too old to remember permission (version 1)")
        }
        Ok(portal) => match portal.available_device_types().await {
            Ok(types) if types.contains(DeviceType::KEYBOARD) => {
                AVAILABLE.store(true, Ordering::Release);
                log::info!("pasting through the RemoteDesktop portal is available");
                crate::status_changed(&app);
            }
            Ok(_) => log::info!("the RemoteDesktop portal offers no keyboard"),
            Err(e) => log::info!("the RemoteDesktop portal is unavailable: {e}"),
        },
        Err(e) => log::info!("the RemoteDesktop portal is unavailable: {e}"),
    }
}

/// Whether Klipp can press Ctrl+V through the portal.
pub fn available() -> bool {
    AVAILABLE.load(Ordering::Acquire) && !DECLINED.load(Ordering::Acquire)
}

fn token_file() -> Option<PathBuf> {
    klipp_core::paths::data_dir()
        .ok()
        .map(|d| d.join("remote-desktop.token"))
}

fn load_token() -> Option<String> {
    let token = std::fs::read_to_string(token_file()?).ok()?;
    let token = token.trim();
    (!token.is_empty()).then(|| token.to_string())
}

fn save_token(token: &str) {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let Some(path) = token_file() else { return };
    if klipp_core::paths::ensure_data_dir().is_err() {
        return;
    }
    let written = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&path)
        .and_then(|mut f| f.write_all(token.as_bytes()));
    if let Err(e) = written {
        log::warn!("could not keep the paste permission ({}): {e}", path.display());
    }
}

async fn step<T, E: std::fmt::Display>(
    what: &str,
    timeout: Duration,
    future: impl std::future::Future<Output = Result<T, E>>,
) -> Result<T, String> {
    tokio::time::timeout(timeout, future)
        .await
        .map_err(|_| format!("{what} timed out"))?
        .map_err(|e| format!("{what}: {e}"))
}

/// Presses Ctrl+V in the focused window. Blocks until it is done (or the user
/// answered the permission dialog). `still_wanted` is asked right before the
/// keys go out: the dialog may have waited while a newer paste took over.
pub fn press_ctrl_v(still_wanted: &dyn Fn() -> bool) -> Result<(), String> {
    let connection = CONNECTION
        .get()
        .cloned()
        .ok_or("the RemoteDesktop portal is not set up")?;
    let Ok(_one_at_a_time) = BUSY.try_lock() else {
        return Err("another paste is waiting for the desktop's permission".into());
    };
    tauri::async_runtime::block_on(press(connection, still_wanted))
}

async fn press(connection: ashpd::zbus::Connection, still_wanted: &dyn Fn() -> bool) -> Result<(), String> {
    let portal = step(
        "RemoteDesktop",
        STEP_TIMEOUT,
        RemoteDesktop::with_connection(connection),
    )
    .await?;
    let session = step(
        "create session",
        STEP_TIMEOUT,
        portal.create_session(Default::default()),
    )
    .await?;
    let result = press_in(&portal, &session, still_wanted).await;
    let _ = session.close().await;
    result
}

async fn press_in(
    portal: &RemoteDesktop,
    session: &ashpd::desktop::Session<RemoteDesktop>,
    still_wanted: &dyn Fn() -> bool,
) -> Result<(), String> {
    let token = load_token();
    let mut options = SelectDevicesOptions::default().set_devices(DeviceType::KEYBOARD);
    // Restore tokens arrived with version 2 of the portal.
    if portal.version() >= 2 {
        options = options
            .set_persist_mode(PersistMode::ExplicitlyRevoked)
            .set_restore_token(token.as_deref());
    }
    step("select keyboard", STEP_TIMEOUT, async {
        portal.select_devices(session, options).await?.response()
    })
    .await?;
    let asked_at = std::time::Instant::now();
    let started = tokio::time::timeout(START_TIMEOUT, async {
        portal.start(session, None, Default::default()).await?.response()
    })
    .await
    .map_err(|_| "the permission dialog was not answered".to_string())?;
    let selected = match started {
        Ok(selected) => selected,
        Err(ashpd::Error::Response(ashpd::desktop::ResponseError::Cancelled)) => {
            // Turned down: copy only from now on, and forget the token.
            DECLINED.store(true, Ordering::Release);
            if token.is_some()
                && let Some(path) = token_file()
            {
                let _ = std::fs::remove_file(path);
            }
            return Err("keyboard control was not allowed".into());
        }
        Err(e) => return Err(format!("start: {e}")),
    };
    match selected.restore_token() {
        Some(new_token) if token.as_deref() != Some(new_token) => save_token(new_token),
        Some(_) => {}
        None => log::info!("the desktop gave no restore token: it may ask again next time"),
    }
    if !selected.devices().contains(DeviceType::KEYBOARD) {
        return Err("keyboard control was not granted".into());
    }
    if asked_at.elapsed() > DIALOG_SHOWN_AFTER {
        tokio::time::sleep(REFOCUS_DELAY).await;
    }
    if !still_wanted() {
        return Err("a newer paste replaced this one; not pressing Ctrl+V".into());
    }
    for (keysym, state) in [
        (XK_CONTROL_L, KeyState::Pressed),
        (XK_V, KeyState::Pressed),
        (XK_V, KeyState::Released),
        (XK_CONTROL_L, KeyState::Released),
    ] {
        step(
            "press Ctrl+V",
            STEP_TIMEOUT,
            portal.notify_keyboard_keysym(session, keysym, state, Default::default()),
        )
        .await?;
    }
    Ok(())
}
