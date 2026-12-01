//! macOS: writing the pasteboard, pressing ⌘V, finding the text caret, and
//! returning focus to the app the user was typing in.

use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU16, Ordering};

use objc2::rc::autoreleasepool;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSPasteboard, NSPasteboardTypeString,
    NSRunningApplication, NSWorkspace,
};
use objc2_application_services::{
    AXError, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElement, AXValue, AXValueType,
    kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType, CGRect, kCFBooleanTrue};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation};
use objc2_foundation::{NSData, NSString, NSURL};

use crate::{AppInfo, AppRef, Error, Rect, Result};

/// Virtual key code of the V key position on QWERTY (`kVK_ANSI_V`), used until
/// [`refresh_paste_key`] has looked up the current layout.
const KEY_V_QWERTY: u16 = 9;

/// The key that types "v" while ⌘ is held in the current keyboard layout (on
/// Dvorak that is not the QWERTY V key). Apps match ⌘ shortcuts by character.
static PASTE_KEY: AtomicU16 = AtomicU16::new(KEY_V_QWERTY);

/// How long to wait for another app to answer an accessibility query. Without a
/// limit a hung app would freeze the popup for the system default of 6 s.
const AX_TIMEOUT_SECONDS: f32 = 0.25;

pub fn write_text(text: &str) -> Result<()> {
    write_clip(text, None, None)
}

/// Puts `text` on the clipboard, with its original formatting when given, so
/// apps that understand HTML or RTF paste it as it was copied.
pub fn write_clip(text: &str, html: Option<&str>, rtf: Option<&[u8]>) -> Result<()> {
    autoreleasepool(|_| {
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        let mut ok = pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
        if let Some(html) = html {
            ok &= pb.setData_forType(
                Some(&NSData::with_bytes(html.as_bytes())),
                &NSString::from_str("public.html"),
            );
        }
        if let Some(rtf) = rtf {
            ok &= pb.setData_forType(Some(&NSData::with_bytes(rtf)), &NSString::from_str("public.rtf"));
        }
        if ok {
            Ok(())
        } else {
            Err(Error::Backend("the pasteboard refused the content".into()))
        }
    })
}

/// Puts a PNG image on the clipboard.
pub fn write_image(png: &[u8]) -> Result<()> {
    autoreleasepool(|_| {
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        if pb.setData_forType(Some(&NSData::with_bytes(png)), &NSString::from_str("public.png")) {
            Ok(())
        } else {
            Err(Error::Backend("the pasteboard refused the image".into()))
        }
    })
}

/// Apps with a Dock presence that are running now, by name, for picking apps
/// to exclude from history.
pub fn running_apps() -> Vec<AppInfo> {
    autoreleasepool(|_| {
        let mut apps: Vec<AppInfo> = NSWorkspace::sharedWorkspace()
            .runningApplications()
            .iter()
            .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
            .filter_map(|a| {
                let id = a.bundleIdentifier()?.to_string();
                let name = a.localizedName().map_or_else(|| id.clone(), |n| n.to_string());
                Some(AppInfo { name, id: Some(id) })
            })
            .collect();
        apps.sort_by_key(|a| a.name.to_lowercase());
        apps.dedup_by(|a, b| a.id == b.id);
        apps
    })
}

/// Name and bundle id of the frontmost app.
pub fn frontmost_app_info() -> Option<AppInfo> {
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let id = app.bundleIdentifier().map(|s| s.to_string());
        let name = app
            .localizedName()
            .map(|s| s.to_string())
            .or_else(|| id.clone())?;
        Some(AppInfo { name, id })
    })
}

#[allow(non_upper_case_globals)]
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *mut c_void;
    fn TISCopyCurrentASCIICapableKeyboardLayoutInputSource() -> *mut c_void;
    fn TISGetInputSourceProperty(source: *mut c_void, key: *const c_void) -> *const c_void;
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn LMGetKbdType() -> u8;
    #[allow(clippy::too_many_arguments)]
    fn UCKeyTranslate(
        layout: *const c_void,
        virtual_key: u16,
        action: u16,
        modifier_state: u32,
        keyboard_type: u32,
        options: u32,
        dead_key_state: *mut u32,
        max_len: usize,
        actual_len: *mut usize,
        chars: *mut u16,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn CFRelease(cf: *const c_void);
}

/// Looks up which key types "v" with ⌘ held in the current keyboard layout and
/// remembers it for [`send_paste`]. Call it on the main thread (the text input
/// APIs require it), e.g. when the popup opens.
pub fn refresh_paste_key() {
    // The current layout first; a layout without "v" (Russian, Greek…) uses the
    // ASCII-capable layout macOS keeps for shortcuts; failing both, QWERTY.
    let key = unsafe { paste_key_in(TISCopyCurrentKeyboardLayoutInputSource()) }
        .or_else(|| unsafe { paste_key_in(TISCopyCurrentASCIICapableKeyboardLayoutInputSource()) })
        .unwrap_or(KEY_V_QWERTY);
    PASTE_KEY.store(key, Ordering::Relaxed);
}

/// The key code typing "v" with ⌘ in `source` (a +1 TIS input source, released here).
unsafe fn paste_key_in(source: *mut c_void) -> Option<u16> {
    const KUC_KEY_ACTION_DISPLAY: u16 = 3;
    const KUC_KEY_TRANSLATE_NO_DEAD_KEYS: u32 = 1;
    const CMD_KEY_STATE: u32 = (1 << 8) >> 8; // cmdKey >> 8

    if source.is_null() {
        return None;
    }
    unsafe {
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let found = if data.is_null() {
            None
        } else {
            let layout = CFDataGetBytePtr(data).cast::<c_void>();
            let kbd = u32::from(LMGetKbdType());
            (0u16..128).find(|&key| {
                let mut dead = 0u32;
                let mut len = 0usize;
                let mut chars = [0u16; 4];
                let status = UCKeyTranslate(
                    layout,
                    key,
                    KUC_KEY_ACTION_DISPLAY,
                    CMD_KEY_STATE,
                    kbd,
                    KUC_KEY_TRANSLATE_NO_DEAD_KEYS,
                    &mut dead,
                    chars.len(),
                    &mut len,
                    chars.as_mut_ptr(),
                );
                status == 0 && len == 1 && (chars[0] == u16::from(b'v') || chars[0] == u16::from(b'V'))
            })
        };
        CFRelease(source);
        found
    }
}

/// Nothing to get ready on macOS (see the Linux version).
pub fn prepare_paste() {}

pub fn accessibility_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// Asks macOS to list Klipp under Privacy & Security → Accessibility (switched
/// off, for the user to turn on) and shows the system's own prompt, then opens
/// that settings page.
pub fn open_accessibility_settings() -> Result<()> {
    let prompt = unsafe { kAXTrustedCheckOptionPrompt };
    if let Some(yes) = unsafe { kCFBooleanTrue } {
        let options = CFDictionary::<CFString, CFBoolean>::from_slices(&[prompt], &[yes]);
        unsafe { AXIsProcessTrustedWithOptions(Some(options.as_opaque())) };
    }
    autoreleasepool(|_| {
        let url = NSURL::URLWithString(&NSString::from_str(
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility",
        ))
        .ok_or_else(|| Error::Backend("bad settings URL".into()))?;
        if NSWorkspace::sharedWorkspace().openURL(&url) {
            Ok(())
        } else {
            Err(Error::Backend("could not open System Settings".into()))
        }
    })
}

/// Presses ⌘V in `target`, which must be the frontmost app. Needs the
/// Accessibility permission; without it macOS drops the events silently, so check
/// first. Fails without pressing anything if `target` is not in front when the
/// keystroke is about to be sent (the user switched apps meanwhile).
pub fn send_paste(target: AppRef) -> Result<()> {
    if !accessibility_trusted() {
        return Err(Error::PermissionDenied(
            "Klipp needs the Accessibility permission to paste for you".into(),
        ));
    }
    // A shortcut such as ⌥⇧⌘V fires while its keys are still held; wait (briefly)
    // for the user to let go so held modifiers cannot change our ⌘V.
    let held = CGEventFlags::MaskShift
        | CGEventFlags::MaskControl
        | CGEventFlags::MaskAlternate
        | CGEventFlags::MaskCommand;
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(800);
    while CGEventSource::flags_state(CGEventSourceStateID::CombinedSessionState).intersects(held)
        && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    // Checked last, right before posting: everything above may have waited.
    if frontmost_app() != Some(target) {
        return Err(Error::Backend(
            "another app came to the front; not pasting".into(),
        ));
    }
    for key_down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, PASTE_KEY.load(Ordering::Relaxed), key_down)
            .ok_or_else(|| Error::Backend("could not create a key event".into()))?;
        // Set the flags explicitly so modifiers the user is still holding (say,
        // from the shortcut that opened the popup) do not turn ⌘V into ⌘⇧V.
        CGEvent::set_flags(Some(&event), CGEventFlags::MaskCommand);
        CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
    }
    Ok(())
}

pub fn frontmost_app() -> Option<AppRef> {
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        Some(AppRef {
            pid: app.processIdentifier(),
        })
    })
}

pub fn activate_app(app: AppRef) -> bool {
    autoreleasepool(|_| {
        NSRunningApplication::runningApplicationWithProcessIdentifier(app.pid)
            .is_some_and(|a| a.activateWithOptions(NSApplicationActivationOptions::empty()))
    })
}

/// The mouse pointer, in points with the origin at the top-left of the main screen.
pub fn pointer_location() -> Option<(f64, f64)> {
    let event = CGEvent::new(None)?;
    let p = CGEvent::location(Some(&event));
    Some((p.x, p.y))
}

/// Whether [`frontmost_app`] can see which app has focus: always on macOS.
pub fn focus_trackable() -> bool {
    true
}

pub fn reduce_transparency() -> bool {
    autoreleasepool(|_| NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceTransparency())
}

/// Screen rectangle of the text caret in the focused app, in points with the
/// origin at the top-left of the main screen. `None` when the app does not
/// report it (many don't) or Klipp lacks the Accessibility permission.
pub fn caret_rect() -> Option<Rect> {
    if !accessibility_trusted() {
        return None;
    }
    autoreleasepool(|_| {
        let system = unsafe { AXUIElement::new_system_wide() };
        unsafe { system.set_messaging_timeout(AX_TIMEOUT_SECONDS) };
        let focused = copy_attribute(&system, "AXFocusedUIElement")?
            .downcast::<AXUIElement>()
            .ok()?;

        // Preferred: the bounds of the current selection (an empty selection is
        // the caret itself).
        if let Some(range) = copy_attribute(&focused, "AXSelectedTextRange")
            && let Some(bounds) = copy_parameterized(&focused, "AXBoundsForRange", &range)
            && let Some(rect) = rect_from(&bounds)
        {
            return Some(rect);
        }

        // Fallback: the focused element itself, if it is about one line tall (a
        // text field). A whole editor or web area says nothing about the caret;
        // the pointer is a better guess then.
        let value = copy_attribute(&focused, "AXFrame")?;
        rect_from(&value).filter(|frame| frame.height <= 60.0)
    })
}

fn copy_attribute(element: &AXUIElement, name: &str) -> Option<CFRetained<CFType>> {
    let mut out: *const CFType = std::ptr::null();
    let err = unsafe { element.copy_attribute_value(&CFString::from_str(name), NonNull::from(&mut out)) };
    take(err, out)
}

fn copy_parameterized(element: &AXUIElement, name: &str, param: &CFType) -> Option<CFRetained<CFType>> {
    let mut out: *const CFType = std::ptr::null();
    let err = unsafe {
        element.copy_parameterized_attribute_value(&CFString::from_str(name), param, NonNull::from(&mut out))
    };
    take(err, out)
}

/// Takes ownership of a "Copy" result (+1 retained), if the call succeeded.
fn take(err: AXError, out: *const CFType) -> Option<CFRetained<CFType>> {
    if err != AXError::Success {
        return None;
    }
    NonNull::new(out.cast_mut()).map(|p| unsafe { CFRetained::from_raw(p) })
}

fn rect_from(value: &CFType) -> Option<Rect> {
    let value = value.downcast_ref::<AXValue>()?;
    let mut rect = CGRect::default();
    let ok = unsafe { value.value(AXValueType::CGRect, NonNull::from(&mut rect).cast()) };
    // Some apps (Electron, some browsers) answer with an empty rect at 0,0.
    let plausible =
        rect.size.width >= 0.0 && rect.size.height > 0.0 && !(rect.origin.x == 0.0 && rect.origin.y == 0.0);
    (ok && plausible).then_some(Rect {
        x: rect.origin.x,
        y: rect.origin.y,
        width: rect.size.width,
        height: rect.size.height,
    })
}
