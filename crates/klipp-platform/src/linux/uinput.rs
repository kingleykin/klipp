//! A virtual keyboard through `/dev/uinput`, to press Ctrl+V on Wayland without
//! ydotool or the desktop's RemoteDesktop portal.
//!
//! Writing to `/dev/uinput` usually needs root or the `input` group. Klipp's
//! `.deb` installs a udev rule that lets the user at the computer (logind's
//! "uaccess") use it, as Steam does for game controllers; without it, Klipp
//! falls back to the other ways of pasting.
//!
//! The keyboard is created once and kept: the compositor takes a moment to
//! notice a new device, and keys sent before that are lost.
//!
//! Keys are sent by position (evdev key codes), like ydotool does: on QWERTY-like
//! layouts (US, Vietnamese…) KEY_V types "v"; on Dvorak and similar it does not.

use std::fs::File;
use std::io::Write;
use std::os::fd::AsRawFd;
use std::sync::Mutex;
use std::time::Duration;

use crate::{Error, Result};

const UINPUT: &str = "/dev/uinput";

// linux/uinput.h and linux/input-event-codes.h
const UI_SET_EVBIT: libc::Ioctl = 0x4004_5564;
const UI_SET_KEYBIT: libc::Ioctl = 0x4004_5565;
const UI_DEV_SETUP: libc::Ioctl = 0x405c_5503;
const UI_DEV_CREATE: libc::Ioctl = 0x5501;
const UI_DEV_DESTROY: libc::Ioctl = 0x5502;
const EV_SYN: u16 = 0x00;
const EV_KEY: u16 = 0x01;
const SYN_REPORT: u16 = 0;
const BUS_VIRTUAL: u16 = 0x06;
const KEY_LEFTCTRL: u16 = 29;
const KEY_V: u16 = 47;

/// How long the compositor may take to start using a new keyboard.
const SETTLE: Duration = Duration::from_millis(250);

struct Keyboard {
    file: File,
    created: std::time::Instant,
}

impl Drop for Keyboard {
    fn drop(&mut self) {
        // SAFETY: the fd is open and owned by `self.file`.
        unsafe { libc::ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY) };
    }
}

/// The highest key code declared, like ydotool: a device with the usual keys is
/// what udev marks as a keyboard (ID_INPUT_KEYBOARD), which compositors expect.
const KEY_MAX_DECLARED: u16 = 248;

static KEYBOARD: Mutex<Option<Keyboard>> = Mutex::new(None);

/// Whether this user may create a virtual keyboard.
pub fn writable() -> bool {
    // SAFETY: access() only reads the path, a valid NUL-terminated string.
    unsafe { libc::access(c"/dev/uinput".as_ptr(), libc::W_OK) == 0 }
}

fn ioctl_int(file: &File, request: libc::Ioctl, value: libc::c_int) -> Result<()> {
    // SAFETY: the fd is open; these requests take an int by value.
    if unsafe { libc::ioctl(file.as_raw_fd(), request, value) } < 0 {
        return Err(Error::Backend(format!(
            "{UINPUT}: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(())
}

fn create() -> Result<Keyboard> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(UINPUT)
        .map_err(|e| Error::Unavailable(format!("{UINPUT}: {e}")))?;
    ioctl_int(&file, UI_SET_EVBIT, EV_KEY as libc::c_int)?;
    ioctl_int(&file, UI_SET_EVBIT, EV_SYN as libc::c_int)?;
    for key in 1..=KEY_MAX_DECLARED {
        ioctl_int(&file, UI_SET_KEYBIT, key as libc::c_int)?;
    }

    // SAFETY: an all-zero uinput_setup is valid (plain integers and bytes).
    let mut setup: libc::uinput_setup = unsafe { std::mem::zeroed() };
    setup.id.bustype = BUS_VIRTUAL;
    setup.id.vendor = 0x4b6c; // "Kl"
    setup.id.product = 0x0001;
    setup.id.version = 1;
    for (dst, src) in setup.name.iter_mut().zip(b"Klipp virtual keyboard") {
        *dst = *src as libc::c_char;
    }
    // SAFETY: the fd is open and `setup` is a valid uinput_setup.
    if unsafe { libc::ioctl(file.as_raw_fd(), UI_DEV_SETUP, &setup) } < 0
        // SAFETY: as above; UI_DEV_CREATE takes no argument.
        || unsafe { libc::ioctl(file.as_raw_fd(), UI_DEV_CREATE) } < 0
    {
        return Err(Error::Backend(format!(
            "{UINPUT}: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(Keyboard {
        file,
        created: std::time::Instant::now(),
    })
}

/// Creates the keyboard now (if allowed), so the first paste is not lost while
/// the compositor picks it up.
pub fn prepare() {
    if !writable() {
        return;
    }
    let Ok(mut slot) = KEYBOARD.lock() else { return };
    if slot.is_none() {
        match create() {
            Ok(keyboard) => {
                *slot = Some(keyboard);
                log::info!("pasting through Klipp's virtual keyboard (/dev/uinput)");
            }
            Err(e) => log::info!("no virtual keyboard: {e}"),
        }
    }
}

fn event(type_: u16, code: u16, value: i32) -> libc::input_event {
    // SAFETY: an all-zero input_event is valid; the kernel stamps the time.
    let mut ev: libc::input_event = unsafe { std::mem::zeroed() };
    ev.type_ = type_;
    ev.code = code;
    ev.value = value;
    ev
}

/// Presses Ctrl+V on the virtual keyboard.
pub fn press_ctrl_v() -> Result<()> {
    let mut slot = KEYBOARD
        .lock()
        .map_err(|_| Error::Backend("virtual keyboard lock poisoned".into()))?;
    if slot.is_none() {
        *slot = Some(create()?);
    }
    // A keyboard created moments ago (here, or by `prepare` at start-up) may not
    // be in use by the compositor yet.
    if let Some(keyboard) = slot.as_ref() {
        let age = keyboard.created.elapsed();
        if age < SETTLE {
            std::thread::sleep(SETTLE - age);
        }
    }
    let result = slot.as_mut().map_or(Ok(()), type_ctrl_v);
    if result.is_err() {
        // The device went away (or was never usable): start over next time.
        *slot = None;
    }
    result
}

fn type_ctrl_v(keyboard: &mut Keyboard) -> Result<()> {
    let sequence = [(KEY_LEFTCTRL, 1), (KEY_V, 1), (KEY_V, 0), (KEY_LEFTCTRL, 0)];
    for (code, value) in sequence {
        for ev in [event(EV_KEY, code, value), event(EV_SYN, SYN_REPORT, 0)] {
            // SAFETY: input_event is plain old data; viewing it as bytes is sound.
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    (&ev as *const libc::input_event).cast::<u8>(),
                    std::mem::size_of::<libc::input_event>(),
                )
            };
            keyboard
                .file
                .write_all(bytes)
                .map_err(|e| Error::Backend(format!("{UINPUT}: {e}")))?;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    Ok(())
}
