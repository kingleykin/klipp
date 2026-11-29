//! macOS: writing the pasteboard, pressing ⌘V, finding the text caret, and
//! returning focus to the app the user was typing in.

use std::ptr::NonNull;

use objc2::rc::autoreleasepool;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSPasteboard, NSPasteboardTypeString, NSRunningApplication, NSWorkspace,
};
use objc2_application_services::{
    AXError, AXIsProcessTrusted, AXIsProcessTrustedWithOptions, AXUIElement, AXValue, AXValueType,
    kAXTrustedCheckOptionPrompt,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFRetained, CFString, CFType, CGRect, kCFBooleanTrue};
use objc2_core_graphics::{CGEvent, CGEventFlags, CGEventSource, CGEventSourceStateID, CGEventTapLocation};
use objc2_foundation::{NSString, NSURL};

use crate::{AppRef, Error, Rect, Result};

/// Virtual key code of the V key position (`kVK_ANSI_V`). Apps match ⌘ shortcuts
/// by the character the layout produces, so this is ⌘V on QWERTY-style layouts
/// but not, for example, on plain Dvorak; looking up the key for "v" in the
/// current layout is planned (docs/PLAN.md, milestone 5).
const KEY_V: u16 = 9;

/// How long to wait for another app to answer an accessibility query. Without a
/// limit a hung app would freeze the popup for the system default of 6 s.
const AX_TIMEOUT_SECONDS: f32 = 0.25;

pub fn write_text(text: &str) -> Result<()> {
    autoreleasepool(|_| {
        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        let ok = pb.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
        if ok {
            Ok(())
        } else {
            Err(Error::Backend("the pasteboard refused the text".into()))
        }
    })
}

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
        let event = CGEvent::new_keyboard_event(None, KEY_V, key_down)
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
