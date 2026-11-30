//! Unix socket that lets `klipp toggle`, `klipp paste 12`… control the running app.

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use klipp_core::ipc::{MAX_REQUEST_BYTES, Request};
use klipp_core::paths;
use tauri::{AppHandle, Manager};

use crate::{AppState, popup};

/// Each client gets this long to send its request.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(2);
/// Clients served at the same time; more are turned away.
const MAX_CLIENTS: usize = 8;

/// Asks the running instance (which holds the instance lock) to show its popup.
/// Retries for a few seconds, since it may still be starting up.
pub fn hand_over_to_running_instance(request: Request) -> bool {
    let Ok(socket) = paths::socket_file() else {
        return false;
    };
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if klipp_core::ipc::send(&socket, request).is_ok() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Binds the socket and serves requests in the background. Call it only while
/// holding the instance lock: it replaces whatever socket file is there.
pub fn start(app: AppHandle) -> Result<PathBuf, String> {
    paths::ensure_data_dir().map_err(|e| e.to_string())?;
    let socket = paths::socket_file().map_err(|e| e.to_string())?;
    // Left behind by an instance that crashed; we hold the lock, so it is stale.
    match std::fs::remove_file(&socket) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{}: {e}", socket.display())),
    }
    let listener = UnixListener::bind(&socket).map_err(|e| format!("{}: {e}", socket.display()))?;
    std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| format!("{}: {e}", socket.display()))?;

    std::thread::Builder::new()
        .name("klipp-ipc".into())
        .spawn(move || {
            let active = Arc::new(AtomicUsize::new(0));
            for stream in listener.incoming() {
                let stream = match stream {
                    Ok(stream) => stream,
                    Err(e) => {
                        log::warn!("ipc accept: {e}");
                        continue;
                    }
                };
                // One short-lived thread per client, so a slow client cannot hold up
                // the others; at most MAX_CLIENTS at once.
                if active.fetch_add(1, Ordering::SeqCst) >= MAX_CLIENTS {
                    active.fetch_sub(1, Ordering::SeqCst);
                    let _ = writeln!(&stream, "error busy");
                    continue;
                }
                let app = app.clone();
                let slot = active.clone();
                let spawned = std::thread::Builder::new()
                    .name("klipp-ipc-client".into())
                    .spawn(move || {
                        if let Err(e) = serve(&app, stream) {
                            log::debug!("ipc client: {e}");
                        }
                        slot.fetch_sub(1, Ordering::SeqCst);
                    });
                if let Err(e) = spawned {
                    active.fetch_sub(1, Ordering::SeqCst);
                    log::warn!("ipc: could not start a client thread: {e}");
                }
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(socket)
}

/// Reads one request line within `REQUEST_TIMEOUT` overall: the remaining time is
/// recomputed before every read, so a client trickling bytes cannot stretch it.
fn read_request(mut stream: &UnixStream) -> std::io::Result<Result<String, String>> {
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    let mut line = Vec::with_capacity(64);
    let mut buf = [0u8; 64];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(Err("request timed out".into()));
        }
        stream.set_read_timeout(Some(remaining))?;
        let n = match stream.read(&mut buf) {
            Ok(n) => n,
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(Err("request timed out".into()));
            }
            Err(e) => return Err(e),
        };
        if n == 0 {
            return Ok(Err("request not terminated by a newline".into()));
        }
        line.extend_from_slice(&buf[..n]);
        if let Some(end) = line.iter().position(|&b| b == b'\n') {
            line.truncate(end + 1);
            break;
        }
        if line.len() >= MAX_REQUEST_BYTES {
            return Ok(Err("request too long".into()));
        }
    }
    Ok(String::from_utf8(line).map_err(|_| "request is not UTF-8".to_string()))
}

fn serve(app: &AppHandle, stream: UnixStream) -> std::io::Result<()> {
    let reply = match read_request(&stream)? {
        Ok(line) => match Request::parse(&line).and_then(|request| handle(app, request)) {
            Ok(detail) if detail.is_empty() => "ok".to_string(),
            Ok(detail) => format!("ok {detail}"),
            Err(e) => format!("error {e}"),
        },
        Err(e) => format!("error {e}"),
    };
    writeln!(&stream, "{}", reply.replace('\n', " "))
}

fn handle(app: &AppHandle, request: Request) -> Result<String, String> {
    match request {
        Request::Toggle => popup::toggle(app),
        Request::Show => popup::show(app),
        Request::Hide => popup::hide(app, true),
        Request::Paste { id, press } => return popup::paste(app, id, press, false),
        Request::Status => return Ok(status_line(app)),
        Request::Settings => crate::settings::open(app).map_err(|e| e.to_string())?,
    }
    Ok(String::new())
}

fn status_line(app: &AppHandle) -> String {
    let state = app.state::<AppState>();
    let yes_no = |b: bool| if b { "yes" } else { "no" };
    let shortcuts = state
        .shortcuts
        .lock()
        .map(|list| {
            list.iter()
                .map(|r| r.display.clone())
                .collect::<Vec<_>>()
                .join(",")
        })
        .unwrap_or_default();
    let problems = state.problems.lock().map(|p| p.len()).unwrap_or(0);
    format!(
        "recording={} paused={} accessibility={} popup={} shortcuts={} problems={}",
        yes_no(state.recording.load(Ordering::Relaxed)),
        yes_no(state.paused.load(Ordering::Relaxed)),
        yes_no(klipp_platform::system::accessibility_trusted()),
        if popup::is_open(app) { "open" } else { "closed" },
        if shortcuts.is_empty() {
            "none".into()
        } else {
            shortcuts
        },
        problems
    )
}
