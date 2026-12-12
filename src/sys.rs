//! Thin safe wrappers around the C APIs NoQuit needs: the keyboard event tap,
//! synthesized key events, run loop timers and the Accessibility permission.
//! Everything here runs on the main thread.

use std::cell::Cell;
use std::ffi::c_void;
use std::ptr;

type CFTypeRef = *const c_void;
type CFStringRef = *const c_void;
type CFMachPortRef = *mut c_void;
type CFRunLoopTimerRef = *mut c_void;
type CGEventRef = *mut c_void;

type TapCallback = extern "C" fn(*mut c_void, u32, CGEventRef, *mut c_void) -> CGEventRef;
type TimerCallback = extern "C" fn(CFRunLoopTimerRef, *mut c_void);

#[repr(C)]
struct CFRunLoopTimerContext {
    version: isize,
    info: *mut c_void,
    retain: *const c_void,
    release: *const c_void,
    copy_description: *const c_void,
}

const SESSION_EVENT_TAP: u32 = 1;
const HEAD_INSERT_EVENT_TAP: u32 = 0;
const EVENT_TAP_OPTION_DEFAULT: u32 = 0;

const EVENT_KEY_DOWN: u32 = 10;
const EVENT_KEY_UP: u32 = 11;
const EVENT_FLAGS_CHANGED: u32 = 12;
const EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

const FIELD_AUTOREPEAT: u32 = 8;
const FIELD_KEYCODE: u32 = 9;
const FIELD_SOURCE_USER_DATA: u32 = 42;

const FLAG_SHIFT: u64 = 0x0002_0000;
const FLAG_CONTROL: u64 = 0x0004_0000;
const FLAG_ALTERNATE: u64 = 0x0008_0000;
const FLAG_COMMAND: u64 = 0x0010_0000;

/// kVK_ANSI_Q
pub const KEY_Q: i64 = 12;
/// Marker on synthesized events, so the tap lets them through untouched.
const SYNTHETIC_MARKER: i64 = 0x4E4F_5154; // "NOQT"

const ACCESSIBILITY_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopCommonModes: CFStringRef;
    static kCFBooleanTrue: CFTypeRef;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;

    fn CFMachPortCreateRunLoopSource(alloc: CFTypeRef, port: CFMachPortRef, order: isize) -> *mut c_void;
    fn CFRunLoopGetMain() -> *mut c_void;
    fn CFRunLoopAddSource(rl: *mut c_void, source: *mut c_void, mode: CFStringRef);
    fn CFRunLoopAddTimer(rl: *mut c_void, timer: CFRunLoopTimerRef, mode: CFStringRef);
    fn CFRunLoopTimerCreate(
        alloc: CFTypeRef,
        fire_date: f64,
        interval: f64,
        flags: usize,
        order: isize,
        callout: TimerCallback,
        context: *mut CFRunLoopTimerContext,
    ) -> CFRunLoopTimerRef;
    fn CFRunLoopTimerInvalidate(timer: CFRunLoopTimerRef);
    fn CFAbsoluteTimeGetCurrent() -> f64;
    fn CFDictionaryCreate(
        alloc: CFTypeRef,
        keys: *const CFTypeRef,
        values: *const CFTypeRef,
        num_values: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CFTypeRef;
    fn CFRelease(cf: CFTypeRef);
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: TapCallback,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    fn CGEventGetFlags(event: CGEventRef) -> u64;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventCreateKeyboardEvent(source: CFTypeRef, keycode: u16, key_down: bool) -> CGEventRef;
    fn CGEventPost(tap: u32, event: CGEventRef);
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: CFStringRef;
    fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> u8;
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    fn NSBeep();
}

// ---------- Keyboard event tap ----------

pub enum KeyEvent {
    Down { keycode: i64, flags: u64, repeat: bool },
    Up { keycode: i64 },
    FlagsChanged { flags: u64 },
}

/// ⌘ held without ⇧, ⌃ or ⌥.
pub fn is_plain_cmd(flags: u64) -> bool {
    flags & FLAG_COMMAND != 0 && flags & (FLAG_SHIFT | FLAG_CONTROL | FLAG_ALTERNATE) == 0
}

/// Returns true to let the event through, false to swallow it.
pub type KeyHandler = fn(KeyEvent) -> bool;

thread_local! {
    static TAP: Cell<CFMachPortRef> = const { Cell::new(ptr::null_mut()) };
    static HANDLER: Cell<Option<KeyHandler>> = const { Cell::new(None) };
}

pub fn tap_installed() -> bool {
    !TAP.get().is_null()
}

/// Installs the system-wide keyboard tap. Returns false without Accessibility access.
pub fn install_tap(handler: KeyHandler) -> bool {
    if tap_installed() {
        return true;
    }
    if !accessibility_trusted(false) {
        return false;
    }
    let mask = (1 << EVENT_KEY_DOWN) | (1 << EVENT_KEY_UP) | (1 << EVENT_FLAGS_CHANGED);
    unsafe {
        let tap = CGEventTapCreate(
            SESSION_EVENT_TAP,
            HEAD_INSERT_EVENT_TAP,
            EVENT_TAP_OPTION_DEFAULT,
            mask,
            tap_callback,
            ptr::null_mut(),
        );
        if tap.is_null() {
            return false;
        }
        let source = CFMachPortCreateRunLoopSource(ptr::null(), tap, 0);
        CFRunLoopAddSource(CFRunLoopGetMain(), source, kCFRunLoopCommonModes);
        CGEventTapEnable(tap, true);
        TAP.set(tap);
    }
    HANDLER.set(Some(handler));
    true
}

extern "C" fn tap_callback(
    _proxy: *mut c_void,
    event_type: u32,
    event: CGEventRef,
    _info: *mut c_void,
) -> CGEventRef {
    // The system disables the tap after a slow callback or on user input; turn it back on.
    if event_type == EVENT_TAP_DISABLED_BY_TIMEOUT || event_type == EVENT_TAP_DISABLED_BY_USER_INPUT {
        unsafe { CGEventTapEnable(TAP.get(), true) };
        return event;
    }
    let field = |f| unsafe { CGEventGetIntegerValueField(event, f) };
    if field(FIELD_SOURCE_USER_DATA) == SYNTHETIC_MARKER {
        return event;
    }
    let flags = unsafe { CGEventGetFlags(event) };
    let key_event = match event_type {
        EVENT_KEY_DOWN => KeyEvent::Down {
            keycode: field(FIELD_KEYCODE),
            flags,
            repeat: field(FIELD_AUTOREPEAT) != 0,
        },
        EVENT_KEY_UP => KeyEvent::Up {
            keycode: field(FIELD_KEYCODE),
        },
        EVENT_FLAGS_CHANGED => KeyEvent::FlagsChanged { flags },
        _ => return event,
    };
    match HANDLER.get() {
        Some(handler) if !handler(key_event) => ptr::null_mut(),
        _ => event,
    }
}

/// Sends a ⌘Q press to the frontmost app; the tap recognizes it and lets it through.
pub fn post_cmd_q() {
    for key_down in [true, false] {
        unsafe {
            let event = CGEventCreateKeyboardEvent(ptr::null(), KEY_Q as u16, key_down);
            if event.is_null() {
                continue;
            }
            CGEventSetFlags(event, FLAG_COMMAND);
            CGEventSetIntegerValueField(event, FIELD_SOURCE_USER_DATA, SYNTHETIC_MARKER);
            CGEventPost(SESSION_EVENT_TAP, event);
            CFRelease(event);
        }
    }
}

// ---------- Accessibility ----------

/// Checks Accessibility access; with `prompt` the system dialog is shown when it's missing.
pub fn accessibility_trusted(prompt: bool) -> bool {
    unsafe {
        if !prompt {
            return AXIsProcessTrustedWithOptions(ptr::null()) != 0;
        }
        let keys = [kAXTrustedCheckOptionPrompt];
        let values = [kCFBooleanTrue];
        let options = CFDictionaryCreate(
            ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        let trusted = AXIsProcessTrustedWithOptions(options) != 0;
        CFRelease(options);
        trusted
    }
}

pub fn open_accessibility_settings() {
    let _ = std::process::Command::new("open").arg(ACCESSIBILITY_URL).spawn();
}

pub fn beep() {
    unsafe { NSBeep() };
}

// ---------- Timers on the main run loop ----------

/// Calls `f(arg)` once after `ms` milliseconds (0 = on the next run loop pass).
pub fn after(ms: u64, f: fn(u64), arg: u64) {
    extern "C" fn fire(_timer: CFRunLoopTimerRef, info: *mut c_void) {
        // SAFETY: created by Box::into_raw below; a one-shot timer fires exactly once.
        let (f, arg) = *unsafe { Box::from_raw(info as *mut (fn(u64), u64)) };
        f(arg);
    }
    add_timer(ms, 0, fire, Box::into_raw(Box::new((f, arg))).cast());
}

/// Calls `f` every `ms` milliseconds until it returns false.
pub fn every(ms: u64, f: fn() -> bool) {
    extern "C" fn fire(timer: CFRunLoopTimerRef, info: *mut c_void) {
        let f = unsafe { *(info as *const fn() -> bool) };
        if !f() {
            unsafe {
                CFRunLoopTimerInvalidate(timer);
                drop(Box::from_raw(info as *mut fn() -> bool));
            }
        }
    }
    add_timer(ms, ms, fire, Box::into_raw(Box::new(f)).cast());
}

fn add_timer(delay_ms: u64, interval_ms: u64, callback: TimerCallback, info: *mut c_void) {
    unsafe {
        let mut context = CFRunLoopTimerContext {
            version: 0,
            info,
            retain: ptr::null(),
            release: ptr::null(),
            copy_description: ptr::null(),
        };
        let timer = CFRunLoopTimerCreate(
            ptr::null(),
            CFAbsoluteTimeGetCurrent() + delay_ms as f64 / 1000.0,
            interval_ms as f64 / 1000.0,
            0,
            0,
            callback,
            &mut context,
        );
        CFRunLoopAddTimer(CFRunLoopGetMain(), timer, kCFRunLoopCommonModes);
        CFRelease(timer); // the run loop keeps its own reference
    }
}
