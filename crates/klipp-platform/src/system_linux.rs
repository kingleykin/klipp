//! Linux: writing the clipboard, pressing Ctrl+V, the pointer position and focus.
//!
//! | | X11 | Wayland |
//! |---|---|---|
//! | Ctrl+V | XTEST | `wtype`, else `ydotool` |
//! | [`frontmost_app`] / [`activate_app`] | EWMH `_NET_ACTIVE_WINDOW` | not possible (`None` / `false`) |
//! | [`pointer_location`] | `QueryPointer` | not possible (`None`) |
//! | [`caret_rect`] | `None` (would need AT-SPI) | `None` |
//!
//! Wayland does not let apps see or change which window has focus, or where the
//! pointer is, so those stay unavailable there; callers fall back to the windowing
//! toolkit and to the compositor's own focus handling (the popup closing hands focus
//! back to the previous window).

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
    KeyButMask, Window,
};
use x11rb::protocol::xtest::{self, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;
use x11rb::{CURRENT_TIME, NONE};

use crate::linux::Session;
use crate::linux::x11::backend;
use crate::{AppRef, Error, Rect, Result};

/// Kept alive for as long as Klipp runs: on X11 the clipboard owner has to stay
/// around to hand the content to other apps.
static OWNER: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

/// Keysyms (X11/keysymdef.h).
const XK_V: u32 = 0x0076;
const XK_CONTROL_L: u32 = 0xffe3;

/// How long to wait for the user to let go of the modifiers of the shortcut that
/// triggered the paste, so that they cannot turn Ctrl+V into, say, Ctrl+Shift+V.
const MODIFIER_RELEASE_WAIT: Duration = Duration::from_millis(800);
/// How long `wtype` / `ydotool` may take.
const TOOL_TIMEOUT: Duration = Duration::from_secs(2);

const WTYPE_ARGS: &[&str] = &["-M", "ctrl", "v", "-m", "ctrl"];
/// Linux input event codes: 29 = KEY_LEFTCTRL, 47 = KEY_V; `code:1` presses, `code:0` releases.
const YDOTOOL_ARGS: &[&str] = &["key", "29:1", "47:1", "47:0", "29:0"];
/// ydotool 0.1.x (Ubuntu 22.04) takes key names instead.
const YDOTOOL_LEGACY_ARGS: &[&str] = &["key", "ctrl+v"];

const NO_WAYLAND_TOOL: &str = "pasting for you on Wayland needs `wtype` (Sway, Hyprland and other wlroots \
     compositors) or `ydotool` (any compositor, with the ydotoold service running); install one, or press Ctrl+V";

/// Runs `f` with the long-lived clipboard owner, creating it on first use.
fn with_owner<T>(
    f: impl FnOnce(&mut arboard::Clipboard) -> std::result::Result<T, arboard::Error>,
) -> Result<T> {
    let mut owner = OWNER
        .lock()
        .map_err(|_| Error::Backend("clipboard lock poisoned".into()))?;
    if owner.is_none() {
        *owner = Some(arboard::Clipboard::new().map_err(|e| Error::Unavailable(e.to_string()))?);
    }
    f(owner.as_mut().expect("set just above")).map_err(|e| Error::Backend(e.to_string()))
}

pub fn write_text(text: &str) -> Result<()> {
    with_owner(|c| c.set_text(text))
}

/// Puts `text` on the clipboard, also as HTML when given. (RTF has no common
/// clipboard type on Linux, so it is left out.)
pub fn write_clip(text: &str, html: Option<&str>, _rtf: Option<&[u8]>) -> Result<()> {
    match html {
        Some(html) => with_owner(|c| c.set_html(html, Some(text))),
        None => write_text(text),
    }
}

/// Puts a PNG image on the clipboard.
pub fn write_image(png: &[u8]) -> Result<()> {
    let (width, height, rgba) =
        klipp_core::imaging::png_to_rgba(png).map_err(|e| Error::Backend(e.to_string()))?;
    with_owner(|c| {
        c.set_image(arboard::ImageData {
            width: width as usize,
            height: height as usize,
            bytes: rgba.into(),
        })
    })
}

/// The app owning the active window (X11 only), identified by its window class,
/// e.g. "firefox" or "org.gnome.Nautilus", which is what Settings asks for when
/// excluding apps. (Process names are cut at 15 characters and may be renamed.)
pub fn frontmost_app_info() -> Option<crate::AppInfo> {
    if Session::current() != Session::X11 {
        return None;
    }
    let (conn, root) = x11_connect().ok()?;
    let atoms = Atoms::new(&conn).ok()?.reply().ok()?;
    let window = first_u32(&conn, root, atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW).filter(|&w| w != NONE)?;
    let reply = conn
        .get_property(false, window, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 256)
        .ok()?
        .reply()
        .ok()?;
    let class = window_class(&reply.value)?;
    Some(crate::AppInfo {
        name: class.clone(),
        id: Some(class),
    })
}

/// The class part of a WM_CLASS value ("instance\0class\0"), the app's stable name.
fn window_class(value: &[u8]) -> Option<String> {
    let mut parts = value.split(|&b| b == 0).filter(|p| !p.is_empty());
    let instance = parts.next()?;
    let class = parts.next().unwrap_or(instance);
    let class = String::from_utf8_lossy(class).trim().to_string();
    (!class.is_empty()).then_some(class)
}

/// Not listed on Linux; Settings lets you type the window class instead.
pub fn running_apps() -> Vec<crate::AppInfo> {
    Vec::new()
}

/// Whether [`send_paste`] can work: always on X11 (XTEST needs no permission), and
/// on Wayland when `wtype` or `ydotool` is installed.
pub fn accessibility_trusted() -> bool {
    match Session::current() {
        Session::X11 => true,
        Session::Wayland => crate::linux::uinput::writable() || wayland_paste_tool().is_some(),
        Session::None => false,
    }
}

pub fn open_accessibility_settings() -> Result<()> {
    Err(Error::Unsupported(match Session::current() {
        Session::Wayland => NO_WAYLAND_TOOL.into(),
        _ => "there is no accessibility permission to grant on Linux".into(),
    }))
}

/// Whether the key labelled V on a QWERTY keyboard types "v" in the layout in
/// use: Klipp's virtual keyboard sends key positions. True for QWERTY, AZERTY,
/// QWERTZ, Colemak and the Vietnamese layouts; false for Dvorak, Workman,
/// Bépo, Neo and Colemak-DH, where pasting then goes through `wtype` or the
/// desktop, which type characters. Reads GNOME's input sources; elsewhere it
/// assumes QWERTY-like.
fn v_is_where_qwerty_has_it() -> bool {
    let read = |key: &str| {
        Command::new("gsettings")
            .args(["get", "org.gnome.desktop.input-sources", key])
            .stderr(Stdio::null())
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
    };
    // The most recently used source is the one in use.
    let sources = read("mru-sources")
        .filter(|s| s.contains("('"))
        .or_else(|| read("sources"));
    match sources.as_deref().and_then(first_xkb_layout) {
        Some(layout) => layout_keeps_v(&layout),
        None => true,
    }
}

/// The first xkb layout in GNOME's input sources, e.g. "us+dvorak" from
/// `[('xkb', 'us+dvorak'), ('ibus', 'Bamboo')]`. An input method (IBus) types
/// through the layout below it, so it is skipped.
fn first_xkb_layout(sources: &str) -> Option<String> {
    const XKB: &str = "('xkb', '";
    let rest = &sources[sources.find(XKB)? + XKB.len()..];
    Some(rest[..rest.find('\'')?].to_string())
}

/// Whether `layout` (an xkb "layout+variant" such as "us+dvorak" or "fr+bepo")
/// keeps V where QWERTY has it.
fn layout_keeps_v(layout: &str) -> bool {
    const MOVED: [&str; 9] = [
        "dvorak", "dvp", "workman", "bepo", "neo", "dh", "koy", "bone", "mine",
    ];
    !layout
        .to_ascii_lowercase()
        .split(['+', '-', '_', '(', ')'])
        .any(|part| MOVED.contains(&part))
}

/// Gets pasting ready ahead of the first paste: on Wayland, creates Klipp's
/// virtual keyboard when allowed (the compositor needs a moment to pick it up).
pub fn prepare_paste() {
    if Session::current() == Session::Wayland {
        crate::linux::uinput::prepare();
    }
}

/// Presses Ctrl+V in the focused window.
///
/// On X11, refuses (without pressing anything) when another app than `target` is
/// in front, like on macOS. On Wayland the focused window cannot be queried, so
/// `target` is not checked and the keystroke goes wherever the focus is.
pub fn send_paste(target: AppRef) -> Result<()> {
    match Session::current() {
        Session::X11 => x11_paste(target),
        Session::Wayland => {
            let path = std::env::var_os("PATH").unwrap_or_default();
            let mut last_error = None;
            // wtype first when installed: it types the character whatever the
            // keyboard layout (and fails at once on GNOME and KDE). Then Klipp's
            // own virtual keyboard (the .deb's udev rule allows it), which sends
            // key positions like ydotool.
            if let Some(tool) = find_in_path("wtype", &path) {
                match run_tool(&tool, WTYPE_ARGS) {
                    Ok(()) => return Ok(()),
                    Err(e) => last_error = Some(e),
                }
            }
            if crate::linux::uinput::writable() && v_is_where_qwerty_has_it() {
                match crate::linux::uinput::press_ctrl_v() {
                    Ok(()) => return Ok(()),
                    Err(e) => last_error = Some(e),
                }
            }
            // ydotool 0.1 (Ubuntu 22.04) takes a different syntax than 1.x: try
            // each in turn until one works.
            let attempts: [(&str, &[&str]); 2] =
                [("ydotool", YDOTOOL_ARGS), ("ydotool", YDOTOOL_LEGACY_ARGS)];
            let ydotool_daemon = ydotool_ready();
            for (name, args) in attempts {
                // ydotool 1.x without its daemon only fails; 0.1.x (legacy
                // syntax) has no daemon and may still work.
                if args == YDOTOOL_ARGS && !ydotool_daemon {
                    continue;
                }
                let Some(tool) = find_in_path(name, &path) else {
                    continue;
                };
                match run_tool(&tool, args) {
                    Ok(()) => return Ok(()),
                    Err(e) => last_error = Some(e),
                }
            }
            Err(last_error.unwrap_or_else(|| Error::Unsupported(NO_WAYLAND_TOOL.into())))
        }
        Session::None => Err(Error::Unsupported("no graphical session to paste into".into())),
    }
}

/// The app owning the active window (X11 with an EWMH window manager). Always
/// `None` on Wayland, which keeps that private.
pub fn frontmost_app() -> Option<AppRef> {
    if Session::current() != Session::X11 {
        return None;
    }
    let (conn, root) = x11_connect().ok()?;
    active_app(&conn, root)
}

/// Asks the window manager to focus the topmost window of `app` (X11 only).
/// Returns whether the request was sent; the switch itself is asynchronous.
pub fn activate_app(app: AppRef) -> bool {
    if Session::current() != Session::X11 {
        return false;
    }
    x11_connect().is_ok_and(|(conn, root)| x11_activate(&conn, root, app).unwrap_or(false))
}

/// The mouse pointer, in logical points (device pixels divided by the GTK scale
/// factor), origin at the top-left of the screen. X11 only.
pub fn pointer_location() -> Option<(f64, f64)> {
    if Session::current() != Session::X11 {
        return None;
    }
    let (conn, root) = x11_connect().ok()?;
    let pointer = conn.query_pointer(root).ok()?.reply().ok()?;
    let scale = f64::from(gtk_scale(&conn));
    Some((
        f64::from(pointer.root_x) / scale,
        f64::from(pointer.root_y) / scale,
    ))
}

/// Whether [`frontmost_app`] can see which app has focus (X11 yes, Wayland no).
pub fn focus_trackable() -> bool {
    Session::current() == Session::X11
}

pub fn reduce_transparency() -> bool {
    false
}

/// Not available on Linux: it would need the AT-SPI accessibility bus, which many
/// apps do not populate. Callers fall back to the pointer.
pub fn caret_rect() -> Option<Rect> {
    None
}

// --- X11 ----------------------------------------------------------------------

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_ACTIVE_WINDOW,
        _NET_WM_PID,
        _NET_CLIENT_LIST_STACKING,
        _NET_CLIENT_LIST,
        _XSETTINGS_SETTINGS,
    }
}

fn x11_connect() -> Result<(RustConnection, Window)> {
    let (conn, screen) = RustConnection::connect(None).map_err(|e| Error::Unavailable(e.to_string()))?;
    let root = conn.setup().roots[screen].root;
    Ok((conn, root))
}

fn x11_paste(target: AppRef) -> Result<()> {
    let (conn, root) = x11_connect()?;
    if conn
        .extension_information(xtest::X11_EXTENSION_NAME)
        .map_err(backend)?
        .is_none()
    {
        return Err(Error::Unsupported("the X server has no XTEST extension".into()));
    }

    let held = KeyButMask::SHIFT | KeyButMask::CONTROL | KeyButMask::MOD1 | KeyButMask::MOD4;
    let deadline = Instant::now() + MODIFIER_RELEASE_WAIT;
    let holding = || -> Result<bool> {
        let mask = conn
            .query_pointer(root)
            .map_err(backend)?
            .reply()
            .map_err(backend)?
            .mask;
        Ok(u16::from(mask) & u16::from(held) != 0)
    };
    while holding()? && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(15));
    }

    let setup = conn.setup();
    let (min, max) = (setup.min_keycode, setup.max_keycode);
    let mapping = conn
        .get_keyboard_mapping(min, max - min + 1)
        .map_err(backend)?
        .reply()
        .map_err(backend)?;
    let find = |keysym| find_keycode(&mapping.keysyms, mapping.keysyms_per_keycode, min, keysym);
    let ctrl = find(XK_CONTROL_L).ok_or_else(|| Error::Backend("no key is mapped to Control_L".into()))?;
    let v = find(XK_V)
        .ok_or_else(|| Error::Backend("no key types \"v\" in the current keyboard layout".into()))?;

    // Checked last, right before pressing: everything above may have waited.
    if let Some(front) = active_app(&conn, root)
        && front != target
    {
        return Err(Error::Backend(
            "another app came to the front; not pasting".into(),
        ));
    }
    for (kind, key) in [
        (KEY_PRESS_EVENT, ctrl),
        (KEY_PRESS_EVENT, v),
        (KEY_RELEASE_EVENT, v),
        (KEY_RELEASE_EVENT, ctrl),
    ] {
        conn.xtest_fake_input(kind, key, CURRENT_TIME, root, 0, 0, 0)
            .map_err(backend)?;
    }
    // A round trip, so the server has handled the events before we disconnect.
    conn.get_input_focus()
        .map_err(backend)?
        .reply()
        .map_err(backend)?;
    Ok(())
}

/// The keycode that produces `keysym`, preferring one where it needs no Shift or
/// group switch (the first column of the mapping).
fn find_keycode(keysyms: &[u32], per_keycode: u8, min_keycode: u8, keysym: u32) -> Option<u8> {
    let per = usize::from(per_keycode);
    if per == 0 {
        return None;
    }
    (0..per).find_map(|column| {
        keysyms
            .chunks_exact(per)
            .position(|syms| syms[column] == keysym)
            .and_then(|index| u8::try_from(index).ok())
            .and_then(|index| min_keycode.checked_add(index))
    })
}

fn first_u32(conn: &RustConnection, window: Window, property: u32, kind: AtomEnum) -> Option<u32> {
    let reply = conn
        .get_property(false, window, property, kind, 0, 1)
        .ok()?
        .reply()
        .ok()?;
    reply.value32()?.next()
}

fn active_app(conn: &RustConnection, root: Window) -> Option<AppRef> {
    let atoms = Atoms::new(conn).ok()?.reply().ok()?;
    let window = first_u32(conn, root, atoms._NET_ACTIVE_WINDOW, AtomEnum::WINDOW).filter(|&w| w != NONE)?;
    let pid = first_u32(conn, window, atoms._NET_WM_PID, AtomEnum::CARDINAL)?;
    Some(AppRef {
        pid: i32::try_from(pid).ok()?,
    })
}

fn x11_activate(conn: &RustConnection, root: Window, app: AppRef) -> Result<bool> {
    let atoms = Atoms::new(conn).map_err(backend)?.reply().map_err(backend)?;
    let mut windows = Vec::new();
    for list in [atoms._NET_CLIENT_LIST_STACKING, atoms._NET_CLIENT_LIST] {
        let reply = conn
            .get_property(false, root, list, AtomEnum::WINDOW, 0, 4096)
            .map_err(backend)?
            .reply()
            .map_err(backend)?;
        if let Some(values) = reply.value32() {
            windows.extend(values);
        }
        if !windows.is_empty() {
            break;
        }
    }
    // Bottom to top: take the topmost window of the app.
    let Some(window) = windows.into_iter().rev().find(|&w| {
        first_u32(conn, w, atoms._NET_WM_PID, AtomEnum::CARDINAL).and_then(|p| i32::try_from(p).ok())
            == Some(app.pid)
    }) else {
        return Ok(false);
    };
    // Source indication 2 ("pager"): a request on the user's behalf, which window
    // managers honour instead of treating it as focus stealing.
    let event = ClientMessageEvent::new(32, window, atoms._NET_ACTIVE_WINDOW, [2, CURRENT_TIME, 0, 0, 0]);
    conn.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    )
    .map_err(backend)?;
    conn.flush().map_err(backend)?;
    Ok(true)
}

/// GTK's window scale on X11, which Klipp's own windows use: `GDK_SCALE`, else the
/// XSETTINGS value `Gdk/WindowScalingFactor`, else 1.
fn gtk_scale(conn: &RustConnection) -> i32 {
    if let Some(scale) = std::env::var("GDK_SCALE")
        .ok()
        .and_then(|s| s.trim().parse::<i32>().ok())
    {
        return scale.max(1);
    }
    xsettings(conn)
        .and_then(|data| xsettings_int(&data, "Gdk/WindowScalingFactor"))
        .unwrap_or(1)
        .max(1)
}

fn xsettings(conn: &RustConnection) -> Option<Vec<u8>> {
    let atoms = Atoms::new(conn).ok()?.reply().ok()?;
    // Screen 0 is what GTK reads too on a normal single-screen display.
    let selection = conn.intern_atom(true, b"_XSETTINGS_S0").ok()?.reply().ok()?.atom;
    if selection == NONE {
        return None;
    }
    let owner = conn.get_selection_owner(selection).ok()?.reply().ok()?.owner;
    if owner == NONE {
        return None;
    }
    let reply = conn
        .get_property(
            false,
            owner,
            atoms._XSETTINGS_SETTINGS,
            AtomEnum::ANY,
            0,
            64 * 1024,
        )
        .ok()?
        .reply()
        .ok()?;
    Some(reply.value)
}

/// Reads an integer setting from XSETTINGS data
/// (<https://specifications.freedesktop.org/xsettings-spec/>).
fn xsettings_int(data: &[u8], wanted: &str) -> Option<i32> {
    let big_endian = match *data.first()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let u16_at = |at: usize| {
        let b: [u8; 2] = data.get(at..at + 2)?.try_into().ok()?;
        Some(if big_endian {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    };
    let u32_at = |at: usize| {
        let b: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
        Some(if big_endian {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    };
    let pad4 = |n: usize| n.div_ceil(4) * 4;

    let count = u32_at(8)?;
    let mut at = 12;
    for _ in 0..count {
        let kind = *data.get(at)?;
        let name_len = usize::from(u16_at(at + 2)?);
        let name = data.get(at + 4..at + 4 + name_len)?;
        at += 4 + pad4(name_len) + 4; // header, name, last-change serial
        match kind {
            0 => {
                let value = u32_at(at)? as i32;
                if name == wanted.as_bytes() {
                    return Some(value);
                }
                at += 4;
            }
            1 => at += 4 + pad4(usize::try_from(u32_at(at)?).ok()?),
            2 => at += 8,
            _ => return None,
        }
    }
    None
}

// --- Wayland --------------------------------------------------------------------

/// The tool that presses Ctrl+V on Wayland, and its arguments.
fn wayland_paste_tool() -> Option<(PathBuf, &'static [&'static str])> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    choose_paste_tool(|name| {
        // ydotool 1.x only works with its daemon running, which needs access
        // to /dev/uinput (usually the `input` group): installed is not enough.
        // ydotool 0.1.x writes to /dev/uinput itself, so that is enough there.
        if name == "ydotool" && !ydotool_ready() && !crate::linux::uinput::writable() {
            return None;
        }
        find_in_path(name, &path)
    })
}

/// Whether `ydotoold` is listening: its datagram socket exists and accepts us.
fn ydotool_ready() -> bool {
    ydotool_socket().is_some_and(|socket| {
        std::os::unix::net::UnixDatagram::unbound().is_ok_and(|s| s.connect(&socket).is_ok())
    })
}

/// Where `ydotool` 1.x looks for its daemon, the same way it does:
/// `$YDOTOOL_SOCKET`, else `$XDG_RUNTIME_DIR/.ydotool_socket` when that is
/// set, else `/tmp/.ydotool_socket`.
fn ydotool_socket() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    Some(match (var("YDOTOOL_SOCKET"), var("XDG_RUNTIME_DIR")) {
        (Some(socket), _) => PathBuf::from(socket),
        (None, Some(runtime)) => PathBuf::from(runtime).join(".ydotool_socket"),
        (None, None) => PathBuf::from("/tmp/.ydotool_socket"),
    })
}

/// `wtype` first (no daemon or extra permissions; works on compositors with the
/// virtual-keyboard protocol), then `ydotool` (works everywhere through uinput,
/// but needs its daemon).
fn choose_paste_tool(find: impl Fn(&str) -> Option<PathBuf>) -> Option<(PathBuf, &'static [&'static str])> {
    find("wtype")
        .map(|p| (p, WTYPE_ARGS))
        .or_else(|| find("ydotool").map(|p| (p, YDOTOOL_ARGS)))
}

fn find_in_path(name: &str, path: &OsStr) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::env::split_paths(path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|candidate| {
            std::fs::metadata(candidate).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

fn run_tool(tool: &Path, args: &[&str]) -> Result<()> {
    let name = tool.file_name().unwrap_or(tool.as_os_str()).to_string_lossy();
    let mut child = Command::new(tool)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| Error::Backend(format!("could not run {name}: {e}")))?;
    let deadline = Instant::now() + TOOL_TIMEOUT;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(backend)? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Backend(format!("{name} did not finish")));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    if status.success() {
        return Ok(());
    }
    let mut stderr = String::new();
    if let Some(mut pipe) = child.stderr.take() {
        let _ = pipe.read_to_string(&mut stderr);
    }
    Err(Error::Backend(format!(
        "{name} failed ({status}): {}",
        stderr.trim()
    )))
}

#[cfg(test)]
mod tests {
    #[test]
    fn layouts_that_move_v() {
        use super::{first_xkb_layout, layout_keeps_v};
        let first = |s: &str| first_xkb_layout(s);
        assert_eq!(
            first("[('xkb', 'us+dvorak'), ('ibus', 'Bamboo')]").as_deref(),
            Some("us+dvorak")
        );
        assert_eq!(
            first("[('ibus', 'Bamboo'), ('xkb', 'us')]").as_deref(),
            Some("us")
        );
        assert_eq!(first("@a(ss) []"), None);
        for keeps in ["us", "vn", "fr", "de", "us+colemak", "gb+extd", "us+intl"] {
            assert!(layout_keeps_v(keeps), "{keeps}");
        }
        for moved in [
            "us+dvorak",
            "us+dvp",
            "fr+bepo",
            "de+neo",
            "us+colemak_dh",
            "us+workman",
            "fr+bepo_afnor",
        ] {
            assert!(!layout_keeps_v(moved), "{moved}");
        }
    }

    use super::*;

    #[test]
    fn reads_the_class_from_wm_class() {
        assert_eq!(window_class(b"navigator\0firefox\0").as_deref(), Some("firefox"));
        assert_eq!(
            window_class(b"gnome-terminal-server\0Gnome-terminal\0").as_deref(),
            Some("Gnome-terminal")
        );
        assert_eq!(window_class(b"only\0").as_deref(), Some("only"));
        assert_eq!(window_class(b"").as_deref(), None);
    }

    #[test]
    fn keycode_lookup_prefers_unshifted() {
        // Keycodes 8.., two keysyms each.
        let keysyms = [
            0x61, 0x41, // 8: a A
            0x56, 0x76, // 9: V v (odd layout)
            0x76, 0x56, // 10: v V
            0xffe3, 0, // 11: Control_L
        ];
        assert_eq!(find_keycode(&keysyms, 2, 8, XK_V), Some(10));
        assert_eq!(find_keycode(&keysyms, 2, 8, XK_CONTROL_L), Some(11));
        assert_eq!(find_keycode(&keysyms, 2, 8, 0x41), Some(8));
        assert_eq!(find_keycode(&keysyms, 2, 8, 0x7a), None);
        assert_eq!(find_keycode(&keysyms, 0, 8, XK_V), None);
        // Only in the shifted column.
        assert_eq!(find_keycode(&[0x56, 0x76], 2, 8, XK_V), Some(8));
        // Keycodes cannot pass 255.
        assert_eq!(find_keycode(&[0, 0x76], 1, 255, XK_V), None);
    }

    fn setting(kind: u8, name: &str, value: &[u8]) -> Vec<u8> {
        let mut out = vec![kind, 0];
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(name.as_bytes());
        out.resize(4 + name.len().div_ceil(4) * 4, 0);
        out.extend(7u32.to_le_bytes()); // last-change serial
        out.extend(value);
        out
    }

    #[test]
    fn xsettings_parsing() {
        let mut data = vec![0, 0, 0, 0];
        data.extend(1u32.to_le_bytes()); // serial
        data.extend(3u32.to_le_bytes()); // count
        let mut string = 5u32.to_le_bytes().to_vec();
        string.extend(b"hello\0\0\0");
        data.extend(setting(1, "Net/ThemeName", &string));
        data.extend(setting(2, "Gtk/Color", &[0; 8]));
        data.extend(setting(0, "Gdk/WindowScalingFactor", &2u32.to_le_bytes()));
        assert_eq!(xsettings_int(&data, "Gdk/WindowScalingFactor"), Some(2));
        assert_eq!(xsettings_int(&data, "Xft/DPI"), None);
        assert_eq!(
            xsettings_int(&data[..data.len() - 2], "Gdk/WindowScalingFactor"),
            None
        );
        assert_eq!(xsettings_int(&[], "x"), None);

        let mut big = vec![1, 0, 0, 0];
        big.extend(1u32.to_be_bytes());
        big.extend(1u32.to_be_bytes());
        big.extend([0, 0]);
        big.extend(3u16.to_be_bytes());
        big.extend(b"abc\0");
        big.extend(0u32.to_be_bytes());
        big.extend((-1i32).to_be_bytes());
        assert_eq!(xsettings_int(&big, "abc"), Some(-1));
    }

    #[test]
    fn paste_tool_choice() {
        let only = |names: &'static [&'static str]| {
            move |name: &str| {
                names
                    .contains(&name)
                    .then(|| PathBuf::from("/usr/bin").join(name))
            }
        };
        let pick = |names| choose_paste_tool(only(names)).map(|(p, args)| (p, args.to_vec()));
        assert_eq!(
            pick(&["wtype", "ydotool"]),
            Some((
                PathBuf::from("/usr/bin/wtype"),
                vec!["-M", "ctrl", "v", "-m", "ctrl"]
            ))
        );
        assert_eq!(
            pick(&["ydotool"]),
            Some((
                PathBuf::from("/usr/bin/ydotool"),
                vec!["key", "29:1", "47:1", "47:0", "29:0"]
            ))
        );
        assert_eq!(pick(&[]), None);
        assert!(NO_WAYLAND_TOOL.contains("wtype") && NO_WAYLAND_TOOL.contains("ydotool"));
    }

    #[test]
    fn path_lookup() {
        let dir = std::env::temp_dir().join(format!("klipp-path-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("fake-tool");
        let plain = dir.join("not-executable");
        std::fs::write(&exe, "#!/bin/sh\n").unwrap();
        std::fs::write(&plain, "").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::join_paths(["relative/dir".as_ref(), dir.as_path()]).unwrap();
        assert_eq!(find_in_path("fake-tool", &path), Some(exe.clone()));
        assert_eq!(find_in_path("not-executable", &path), None);
        assert_eq!(find_in_path("missing", &path), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
