//! Automatic updates from GitHub releases, through Tauri's updater plugin.
//!
//! Klipp checks shortly after it starts and then every few hours. A newer version
//! is downloaded and verified against Klipp's signing key, then installed: on
//! macOS and with the AppImage right away; a `.deb` needs the administrator
//! password, so it waits until the user chooses to install it. Klipp then restarts
//! into the new version as soon as it is not in use (popup and Settings closed,
//! no paste running).
//!
//! Only published, non-pre-release GitHub releases are offered (the endpoint is
//! `releases/latest`), so a draft or a pre-release never reaches anyone.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::AppState;

/// Sent to every window when the update status changes.
pub const STATUS_EVENT: &str = "update-status";
/// The argument Klipp restarts itself with after installing an update: the new
/// process waits for the old one to let go of the instance lock.
pub const AFTER_UPDATE_ARG: &str = "--after-update";

const FIRST_CHECK: Duration = Duration::from_secs(30);
/// A check or download that takes longer has stalled (a half-open connection);
/// give up so the next one can run.
const CHECK_TIMEOUT: Duration = Duration::from_secs(60);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(20 * 60);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const IDLE_POLL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Status {
    /// This copy cannot update itself (built from source, or not installed from
    /// a release package).
    Unsupported,
    Idle,
    Checking,
    UpToDate,
    /// A newer version exists; automatic updates are off.
    Available {
        version: String,
    },
    Downloading {
        version: String,
        percent: Option<u8>,
    },
    /// Downloaded and verified; installing needs the user (an administrator
    /// password, for a `.deb`).
    Downloaded {
        version: String,
    },
    Installing {
        version: String,
    },
    /// Installed; Klipp restarts into it when it is not in use.
    Installed {
        version: String,
    },
    Failed {
        message: String,
    },
}

pub struct Updates {
    status: Mutex<Status>,
    /// The update the last check found, and its package once downloaded.
    pending: Mutex<Option<(Update, Option<Vec<u8>>)>>,
    /// One check, download or install at a time.
    busy: AtomicBool,
    /// Set once the restart-when-idle watcher runs.
    restart_scheduled: AtomicBool,
}

impl Updates {
    pub fn new() -> Self {
        Self {
            status: Mutex::new(if supported() {
                Status::Idle
            } else {
                Status::Unsupported
            }),
            pending: Mutex::new(None),
            busy: AtomicBool::new(false),
            restart_scheduled: AtomicBool::new(false),
        }
    }
}

/// The running `Klipp.app` (macOS).
#[cfg(target_os = "macos")]
fn app_bundle() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Klipp.app/Contents/MacOS/klipp-app
    let bundle = exe.parent()?.parent()?.parent()?;
    (bundle.extension()? == "app").then(|| bundle.to_path_buf())
}

/// Whether this copy can replace itself: an installed app bundle on macOS (not
/// one run from the disk image, or from the read-only copy macOS makes of an
/// app it has not moved yet), a `.deb` or an AppImage on Linux. Debug builds
/// never update.
fn supported() -> bool {
    if cfg!(debug_assertions) {
        return false;
    }
    #[cfg(target_os = "macos")]
    {
        app_bundle().is_some_and(|b| {
            let path = b.to_string_lossy();
            !path.contains("/AppTranslocation/") && !path.starts_with("/Volumes/")
        })
    }
    #[cfg(not(target_os = "macos"))]
    {
        tauri::utils::platform::bundle_type().is_some()
    }
}

/// Whether installing asks for an administrator password, so it must never
/// start without the user: always for a `.deb`, and on macOS when the folder
/// holding Klipp.app is not writable (a standard user and /Applications).
fn needs_password() -> bool {
    #[cfg(target_os = "linux")]
    {
        use tauri::utils::config::BundleType;
        matches!(
            tauri::utils::platform::bundle_type(),
            Some(BundleType::Deb | BundleType::Rpm)
        )
    }
    #[cfg(target_os = "macos")]
    {
        let Some(folder) = app_bundle().and_then(|b| b.parent().map(|p| p.to_path_buf())) else {
            return true;
        };
        let probe = folder.join(format!(".klipp-update-{}", std::process::id()));
        match std::fs::File::create(&probe) {
            Ok(_) => {
                let _ = std::fs::remove_file(&probe);
                false
            }
            Err(_) => true,
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

/// Whether an update waits for the user: one was found with automatic updates
/// off, or a package that needs a password is downloaded. The menu-bar icon,
/// the popup and Settings show this; routine progress and the automatic
/// restart do not need the user.
pub fn needs_attention(status: &Status) -> bool {
    matches!(status, Status::Available { .. } | Status::Downloaded { .. })
}

pub fn status(app: &AppHandle) -> Status {
    app.state::<Updates>()
        .status
        .lock()
        .map(|s| s.clone())
        .unwrap_or(Status::Idle)
}

fn set_status(app: &AppHandle, status: Status) {
    let updates = app.state::<Updates>();
    if let Ok(mut s) = updates.status.lock() {
        if *s == status {
            return;
        }
        *s = status.clone();
    }
    let _ = app.emit(STATUS_EVENT, &status);
    crate::tray::refresh_update(app, &status);
}

fn auto_update_enabled(app: &AppHandle) -> bool {
    app.state::<AppState>()
        .config
        .read()
        .map(|c| c.general.auto_update)
        .unwrap_or(true)
}

/// Starts the periodic check. Does nothing in a copy that cannot update itself.
pub fn start(app: &AppHandle) {
    if !supported() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            if auto_update_enabled(&app) {
                run(&app, false).await;
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

/// Releases the busy flag however the pass ends.
struct BusyGuard<'a>(&'a AtomicBool);

impl Drop for BusyGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// One pass: check, then download and install as far as allowed. With
/// `user_asked`, the user chose to install, so nothing waits for permission.
pub async fn run(app: &AppHandle, user_asked: bool) {
    if !supported() {
        return;
    }
    let updates = app.state::<Updates>();
    if updates.busy.swap(true, Ordering::AcqRel) {
        return;
    }
    let _busy = BusyGuard(&updates.busy);
    if matches!(status(app), Status::Installed { .. }) {
        return; // Already done; waiting to restart.
    }
    if let Err(message) = pass(app, user_asked).await {
        log::warn!("update: {message}");
        set_status(app, Status::Failed { message });
    }
}

async fn pass(app: &AppHandle, user_asked: bool) -> Result<(), String> {
    let updates = app.state::<Updates>();
    let cached = updates.pending.lock().ok().and_then(|p| p.clone());
    // An update found earlier is still current if the user is acting on it.
    let earlier = if user_asked { cached.clone() } else { None };
    let (update, bytes) = match earlier {
        Some(found) => found,
        None => {
            set_status(app, Status::Checking);
            let found = tokio::time::timeout(CHECK_TIMEOUT, updater(app)?.check())
                .await
                .map_err(|_| "checking for updates timed out".to_string())
                .and_then(|r| r.map_err(|e| format!("could not check for updates: {e}")));
            let found = match found {
                Ok(found) => found,
                // Offline, say: a package already downloaded and verified stays
                // ready to install.
                Err(e) => match &cached {
                    Some((update, Some(_))) => {
                        log::info!("update: {e}; keeping the downloaded Klipp {}", update.version);
                        set_status(
                            app,
                            Status::Downloaded {
                                version: update.version.clone(),
                            },
                        );
                        return Ok(());
                    }
                    _ => return Err(e),
                },
            };
            match found {
                // The same version as the package already downloaded: reuse it.
                Some(update) => match cached {
                    Some((old, Some(bytes))) if old.version == update.version => (old, Some(bytes)),
                    _ => (update, None),
                },
                None => {
                    if let Ok(mut p) = updates.pending.lock() {
                        *p = None;
                    }
                    set_status(app, Status::UpToDate);
                    return Ok(());
                }
            }
        }
    };
    let version = update.version.clone();
    log::info!("update: Klipp {version} is available");

    if !user_asked && !auto_update_enabled(app) {
        if let Ok(mut p) = updates.pending.lock() {
            *p = Some((update, None));
        }
        set_status(app, Status::Available { version });
        return Ok(());
    }

    let bytes = match bytes {
        Some(bytes) => bytes,
        None => download(app, &update).await?,
    };
    // Automatic updates may have been turned off during the download: keep the
    // package, but install it only when the user asks.
    if !user_asked && (needs_password() || !auto_update_enabled(app)) {
        if let Ok(mut p) = updates.pending.lock() {
            *p = Some((update, Some(bytes)));
        }
        set_status(app, Status::Downloaded { version });
        return Ok(());
    }

    set_status(
        app,
        Status::Installing {
            version: version.clone(),
        },
    );
    let installing = update.clone();
    tauri::async_runtime::spawn_blocking(move || installing.install(bytes))
        .await
        .map_err(|e| format!("could not install the update: {e}"))?
        .map_err(|e| format!("could not install the update: {e}"))?;
    if let Ok(mut p) = updates.pending.lock() {
        *p = None;
    }
    log::info!("update: Klipp {version} is installed; restarting when Klipp is not in use");
    set_status(app, Status::Installed { version });
    restart_when_idle(app);
    Ok(())
}

fn updater(app: &AppHandle) -> Result<tauri_plugin_updater::Updater, String> {
    let mut builder = app.updater_builder();
    // For testing an update end to end against a local server. The package must
    // still carry a valid signature, so this cannot install anything else.
    if let Ok(url) = std::env::var("KLIPP_UPDATE_ENDPOINT")
        && !url.is_empty()
    {
        let url = url.parse().map_err(|e| format!("KLIPP_UPDATE_ENDPOINT: {e}"))?;
        builder = builder.endpoints(vec![url]).map_err(|e| e.to_string())?;
    }
    builder
        .build()
        .map_err(|e| format!("updates are not set up: {e}"))
}

async fn download(app: &AppHandle, update: &Update) -> Result<Vec<u8>, String> {
    let version = update.version.clone();
    set_status(
        app,
        Status::Downloading {
            version: version.clone(),
            percent: None,
        },
    );
    let mut received = 0usize;
    let mut last_percent = None;
    let progress_app = app.clone();
    let download = update.download(
        |chunk, total| {
            received += chunk;
            let percent = total
                .filter(|t| *t > 0)
                .map(|t| ((received as u64 * 100) / t).min(100) as u8);
            if percent != last_percent {
                last_percent = percent;
                set_status(
                    &progress_app,
                    Status::Downloading {
                        version: version.clone(),
                        percent,
                    },
                );
            }
        },
        || {},
    );
    tokio::time::timeout(DOWNLOAD_TIMEOUT, download)
        .await
        .map_err(|_| format!("downloading Klipp {} timed out", update.version))?
        .map_err(|e| format!("could not download Klipp {}: {e}", update.version))
}

/// Whether Klipp is in use: the popup or Settings is open, or a paste is running.
fn in_use(app: &AppHandle) -> bool {
    let settings_open = app
        .get_webview_window(crate::settings::LABEL)
        .is_some_and(|w| w.is_visible().unwrap_or(false));
    let pasting = crate::popup::pasting(app);
    crate::popup::is_open(app) || settings_open || pasting
}

/// Restarts into the installed version once Klipp is not in use.
fn restart_when_idle(app: &AppHandle) {
    if app
        .state::<Updates>()
        .restart_scheduled
        .swap(true, Ordering::AcqRel)
    {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(IDLE_POLL);
            if !in_use(&app) {
                restart(&app);
                return;
            }
        }
    });
}

/// Starts the installed version and exits. The new process waits for this one
/// to let go of the instance lock (see `AFTER_UPDATE_ARG`).
///
/// It must outlive this one: a Klipp started at login belongs to a launchd job
/// (macOS) whose whole process group goes when this process exits, so on macOS
/// LaunchServices starts it (`open -n`), and on Linux it gets its own process
/// group and no inherited terminal.
pub fn restart(app: &AppHandle) {
    match spawn_new_version(app) {
        Ok(()) => {
            log::info!("update: restarting");
            app.exit(0);
        }
        Err(e) => {
            app.state::<Updates>()
                .restart_scheduled
                .store(false, Ordering::Release);
            set_status(
                app,
                Status::Failed {
                    message: format!(
                        "the update is installed, but Klipp could not restart ({e}); quit and open it again"
                    ),
                },
            );
        }
    }
}

#[cfg(target_os = "macos")]
fn spawn_new_version(_app: &AppHandle) -> std::io::Result<()> {
    let bundle = app_bundle().ok_or_else(|| std::io::Error::other("Klipp.app not found"))?;
    let mut open = std::process::Command::new("/usr/bin/open");
    open.arg("-n").arg("-g");
    // `open` does not pass this process's environment on; keep a separate
    // data directory (KLIPP_HOME) when one is set.
    if let Some(home) = std::env::var_os("KLIPP_HOME").filter(|h| !h.is_empty()) {
        let mut pair = std::ffi::OsString::from("KLIPP_HOME=");
        pair.push(home);
        open.arg("--env").arg(pair);
    }
    let status = open.arg(&bundle).arg("--args").arg(AFTER_UPDATE_ARG).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("open exited with {status}")))
    }
}

#[cfg(not(target_os = "macos"))]
fn spawn_new_version(app: &AppHandle) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let binary = tauri::process::current_binary(&app.env())?;
    Command::new(binary)
        .arg(AFTER_UPDATE_ARG)
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

/// What the tray item and the Settings button do: install what was found, or
/// restart into what was installed, or check now.
pub fn act(app: &AppHandle) {
    match status(app) {
        Status::Installed { .. } => restart(app),
        Status::Available { .. } | Status::Downloaded { .. } => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { run(&app, true).await });
        }
        Status::Checking | Status::Downloading { .. } | Status::Installing { .. } | Status::Unsupported => {}
        Status::Failed { .. } if has_download(app) => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move { run(&app, true).await });
        }
        Status::Idle | Status::UpToDate | Status::Failed { .. } => check_now(app),
    }
}

/// Whether a downloaded, verified package is waiting to be installed.
fn has_download(app: &AppHandle) -> bool {
    app.state::<Updates>()
        .pending
        .lock()
        .is_ok_and(|p| p.as_ref().is_some_and(|(_, bytes)| bytes.is_some()))
}

/// Checks in the background, now (and, with automatic updates on, installs).
pub fn check_now(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move { run(&app, false).await });
}

#[tauri::command]
pub fn update_status(app: AppHandle) -> Status {
    status(&app)
}

#[tauri::command]
pub fn update_action(app: AppHandle) {
    act(&app);
}
