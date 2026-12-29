//! The Mac's side.

mod crt;
mod panel;
mod ride;
mod tile;

pub use crt::{crt, crt_over};
pub use panel::{pin, terminal};
pub use ride::*;
pub use tile::{fill, tile};

use super::hidden;
use gpui::*;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::ffi::{CStr, CString};

const FLOATING: isize = 3;
const NORMAL: isize = 0;
// NSWindowCollectionBehavior: canJoinAllSpaces, participatesInCycle, fullScreenAuxiliary.
const ALL_SPACES: usize = 1;
const CYCLE: usize = 1 << 5;
const FULL_SCREEN_AUX: usize = 1 << 8;
const INFORMATIONAL: usize = 10;
/// NSEventTypeKeyDown.
const KEY_DOWN: usize = 10;

unsafe fn ns_window(window: &Window) -> Option<*mut AnyObject> {
    let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
    let own: *mut AnyObject = unsafe { msg_send![h.ns_view.as_ptr().cast::<AnyObject>(), window] };
    (!own.is_null()).then_some(own)
}

unsafe fn ns_string(s: &str) -> *mut AnyObject {
    let c = CString::new(s.replace('\0', "")).unwrap_or_default();
    unsafe { msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()] }
}

unsafe fn rust_string(s: *mut AnyObject) -> String {
    if s.is_null() {
        return String::new();
    }
    let p: *const std::ffi::c_char = unsafe { msg_send![s, UTF8String] };
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
}

unsafe fn app() -> *mut AnyObject {
    unsafe { msg_send![class!(NSApplication), sharedApplication] }
}

/// The number on the Dock's icon; none takes it off.
pub fn badge(_: Option<&Window>, n: usize) {
    thread_local!(static LAST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
    if hidden() || LAST.replace(n) == n {
        return;
    }
    unsafe {
        let tile: *mut AnyObject = msg_send![app(), dockTile];
        let label: *mut AnyObject = if n == 0 { std::ptr::null_mut() } else { ns_string(&n.to_string()) };
        let _: () = msg_send![tile, setBadgeLabel: label];
    }
}

/// The Dock's icon jumps once.
pub fn attend(_: Option<&Window>) {
    if hidden() {
        return;
    }
    unsafe {
        let _: isize = msg_send![app(), requestUserAttention: INFORMATIONAL];
    }
}

pub fn beep() {
    unsafe extern "C" {
        fn NSBeep();
    }
    // SAFETY: AppKit's own function, which takes nothing.
    unsafe { NSBeep() };
}

pub fn stop_attending(_: Option<&Window>) {}

/// The menus with these names are the Mac's Window and Help menus: the first lists the windows, the second has the search.
pub fn name_menus(window: &str, help: &str) {
    unsafe {
        let app = app();
        let main: *mut AnyObject = msg_send![app, mainMenu];
        if main.is_null() {
            return;
        }
        let n: isize = msg_send![main, numberOfItems];
        for i in 0..n {
            let item: *mut AnyObject = msg_send![main, itemAtIndex: i];
            let sub: *mut AnyObject = msg_send![item, submenu];
            if item.is_null() || sub.is_null() {
                continue;
            }
            let title = rust_string(msg_send![item, title]);
            if title == window {
                let _: () = msg_send![app, setWindowsMenu: sub];
            } else if title == help {
                let _: () = msg_send![app, setHelpMenu: sub];
            }
        }
    }
}

pub fn bring_all_to_front() {
    unsafe {
        let _: () = msg_send![app(), arrangeInFront: std::ptr::null::<AnyObject>()];
    }
}

pub fn about(version: &str, build: u32) {
    // The panel's "Version 0.31.0 (43)": the build is the bundle's `CFBundleVersion`, passed here as "Version".
    let build = build.to_string();
    unsafe {
        let dict: *mut AnyObject = msg_send![class!(NSMutableDictionary), dictionary];
        for (key, value) in [("ApplicationName", "Orbiterm"), ("ApplicationVersion", version), ("Version", if build == "0" { "" } else { build.as_str() })] {
            let _: () = msg_send![dict, setObject: ns_string(value), forKey: ns_string(key)];
        }
        let _: () = msg_send![app(), activateIgnoringOtherApps: true];
        let _: () = msg_send![app(), orderFrontStandardAboutPanelWithOptions: dict];
    }
}

/// Whether the key that is being handled is one held down, sent again.
pub fn repeats() -> bool {
    unsafe {
        let event: *mut AnyObject = msg_send![app(), currentEvent];
        if event.is_null() {
            return false;
        }
        // Only a key's event can be asked for it.
        let kind: usize = msg_send![event, type];
        kind == KEY_DOWN && msg_send![event, isARepeat]
    }
}

/// Whether the left mouse button is down, anywhere.
pub fn left_down() -> bool {
    let pressed: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
    pressed & 1 != 0
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct Pair(f64, f64);
unsafe impl objc2::encode::Encode for Pair {
    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct Size(f64, f64);
unsafe impl objc2::encode::Encode for Size {
    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
struct Rect(Pair, Size);
unsafe impl objc2::encode::Encode for Rect {
    const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct("CGRect", &[Pair::ENCODING, Size::ENCODING]);
}

/// How high the first display is: the Mac's places count up from its bottom, GPUI's down from its top.
fn high() -> Option<f64> {
    unsafe {
        let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
        let first: *mut AnyObject = msg_send![screens, firstObject];
        if first.is_null() {
            return None;
        }
        let frame: Rect = msg_send![first, frame];
        Some(frame.1.1)
    }
}

/// Where the pointer is, in the points GPUI uses for the screen (y down from the top of the first display).
pub fn pointer() -> Option<Point<Pixels>> {
    let at: Pair = unsafe { msg_send![class!(NSEvent), mouseLocation] };
    Some(point(px(at.0 as f32), px((high()? - at.1) as f32)))
}

/// `window.bounds()` counts from the display the window is on, this from the first one, on whichever it is.
pub fn place(window: &Window) -> Option<Bounds<Pixels>> {
    let frame: Rect = unsafe { msg_send![ns_window(window)?, frame] };
    let (at, size_of) = (frame.0, frame.1);
    Some(Bounds::new(point(px(at.0 as f32), px((high()? - at.1 - size_of.1) as f32)), size(px(size_of.0 as f32), px(size_of.1 as f32))))
}

/// The displays, counted as `place` counts: each whole, and without the menu bar and the Dock.
pub fn screens() -> Option<Vec<(Bounds<Pixels>, Bounds<Pixels>)>> {
    let high = high()?;
    let screens: *mut AnyObject = unsafe { msg_send![class!(NSScreen), screens] };
    let count: usize = unsafe { msg_send![screens, count] };
    let ours = |Rect(at, size_of): Rect| Bounds::new(point(px(at.0 as f32), px((high - at.1 - size_of.1) as f32)), size(px(size_of.0 as f32), px(size_of.1 as f32)));
    let one = |i: usize| unsafe {
        let screen: *mut AnyObject = msg_send![screens, objectAtIndex: i];
        (ours(msg_send![screen, frame]), ours(msg_send![screen, visibleFrame]))
    };
    Some((0..count).map(one).collect())
}

pub fn number(window: &Window) -> Option<isize> {
    unsafe { Some(msg_send![ns_window(window)?, windowNumber]) }
}

/// The number of the window seen at a place of the screen, ours or another app's. One of ours the pointer goes through doesn't
/// count, nor does this one with `through`: a pinned one lies over it, not under.
pub fn seen(window: &Window, at: Point<Pixels>, through: bool) -> Option<isize> {
    let (own, at) = (number(window)?, Pair(f64::from(at.x), high()? - f64::from(at.y)));
    let below = |n: isize| -> isize { unsafe { msg_send![class!(NSWindow), windowNumberAtPoint: at, belowWindowWithWindowNumber: n] } };
    let passes = |n: isize| unsafe {
        let w: *mut AnyObject = msg_send![app(), windowWithWindowNumber: n];
        !w.is_null() && msg_send![w, ignoresMouseEvents]
    };
    let mut first = below(0);
    while first > 0 && (through && first == own || passes(first)) {
        first = below(first);
    }
    Some(first).filter(|n| *n > 0)
}
