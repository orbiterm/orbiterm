//! A terminal's window as the dashboard's child window.

use super::{Rect, high, ns_string, ns_window, number};
use gpui::Window;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};

/// The windows of the terminals by number, and of them the ones that let go of the dashboard for its minimize or their own.
static TERMINALS: parking_lot::Mutex<Vec<isize>> = parking_lot::Mutex::new(Vec::new());
static LOOSE: parking_lot::Mutex<Vec<isize>> = parking_lot::Mutex::new(Vec::new());

/// A terminal's window is made.
pub(super) unsafe fn known(w: *mut AnyObject) {
    TERMINALS.lock().push(unsafe { msg_send![w, windowNumber] });
}

/// Whether a window may be somebody's child now: on the screen, not in the Dock.
pub fn rideable(main: &Window) -> bool {
    unsafe {
        let Some(m) = ns_window(main) else { return false };
        let (shown, mini, space): (bool, bool, bool) = (msg_send![m, isVisible], msg_send![m, isMiniaturized], msg_send![m, isOnActiveSpace]);
        shown && !mini && space
    }
}

/// `window` rides on `main` as its child window, on top of the others that do. Not when it is on another display: a child is
/// pulled to its parent's Space.
pub fn ride(window: &Window, main: &Window) -> bool {
    unsafe {
        let (Some(w), Some(m)) = (ns_window(window), ns_window(main)) else { return false };
        // `addChildWindow` would show one that isn't on the screen, and pull one from another Space.
        let (shown, here): (bool, bool) = (msg_send![w, isVisible], msg_send![w, isOnActiveSpace]);
        if !shown || !here {
            return false;
        }
        let (own, theirs): (*mut AnyObject, *mut AnyObject) = (msg_send![w, screen], msg_send![m, screen]);
        if own != theirs {
            return false;
        }
        let number: isize = msg_send![w, windowNumber];
        let parent: *mut AnyObject = msg_send![w, parentWindow];
        if parent == m {
            let kids: *mut AnyObject = msg_send![m, childWindows];
            let last: *mut AnyObject = if kids.is_null() { kids } else { msg_send![kids, lastObject] };
            if last == w {
                return false;
            }
        }
        if !parent.is_null() {
            let _: () = msg_send![parent, removeChildWindow: w];
        }
        let _: () = msg_send![m, addChildWindow: w, ordered: 1isize];
        LOOSE.lock().retain(|n| *n != number);
        true
    }
}

/// Lets go of the dashboard, where it stands.
pub fn release(window: &Window) {
    unsafe {
        let Some(w) = ns_window(window) else { return };
        let parent: *mut AnyObject = msg_send![w, parentWindow];
        if !parent.is_null() {
            let _: () = msg_send![parent, removeChildWindow: w];
        }
    }
}

/// The window goes for good.
pub fn gone(window: &Window) {
    release(window);
    if let Some(n) = number(window) {
        TERMINALS.lock().retain(|k| *k != n);
        LOOSE.lock().retain(|k| *k != n);
        super::tile::gone(n);
    }
}

pub fn watch_changes(_: async_channel::Sender<isize>) {}

/// A window that let go of the dashboard (its minimize or the dashboard's) and is not its child again yet.
pub fn loose(window: &Window) -> bool {
    number(window).is_some_and(|n| LOOSE.lock().contains(&n))
}

/// The windows of the screen of normal level, front to back (`CGWindowListCopyWindowInfo`), and whether each may stand between a
/// terminal and the dashboard: this app's, or an app's wholly on another display than the dashboard's.
pub fn stack(main: &Window) -> Option<Vec<(isize, bool)>> {
    unsafe extern "C" {
        fn CGWindowListCopyWindowInfo(option: u32, window: u32) -> *mut AnyObject;
        fn CFRelease(thing: *const std::ffi::c_void);
    }
    // kCGWindowListOptionOnScreenOnly | kCGWindowListExcludeDesktopElements, kCGNullWindowID.
    const ON_SCREEN: u32 = 1 | 1 << 4;
    unsafe {
        let screen: *mut AnyObject = msg_send![ns_window(main)?, screen];
        if screen.is_null() {
            return None;
        }
        // An order reaches the window server when the turn of the run loop ends; the list has to know this turn's.
        let _: () = msg_send![class!(CATransaction), flush];
        // The dashboard's display as Quartz counts it: from the top left of the first one, downwards.
        let frame: Rect = msg_send![screen, frame];
        let (left, top) = (frame.0.0, high()? - frame.0.1 - frame.1.1);
        let (right, bottom) = (left + frame.1.0, top + frame.1.1);
        let list = CGWindowListCopyWindowInfo(ON_SCREEN, 0);
        if list.is_null() {
            return None;
        }
        let me = std::process::id() as isize;
        let count: usize = msg_send![list, count];
        let mut out = Vec::new();
        for i in 0..count {
            let one: *mut AnyObject = msg_send![list, objectAtIndex: i];
            let get = |key: &str| -> *mut AnyObject { msg_send![one, objectForKey: ns_string(key)] };
            let int = |key: &str| -> isize {
                let n = get(key);
                if n.is_null() { 0 } else { msg_send![n, integerValue] }
            };
            if int("kCGWindowLayer") != 0 {
                continue;
            }
            let bounds = get("kCGWindowBounds");
            let num = |key: &str| -> f64 {
                let n: *mut AnyObject = if bounds.is_null() { bounds } else { msg_send![bounds, objectForKey: ns_string(key)] };
                if n.is_null() { 0.0 } else { msg_send![n, doubleValue] }
            };
            let (x, y, w, h) = (num("X"), num("Y"), num("Width"), num("Height"));
            let on_display = x < right && x + w > left && y < bottom && y + h > top;
            out.push((int("kCGWindowNumber"), int("kCGWindowOwnerPID") == me || !on_display));
        }
        CFRelease(list.cast());
        Some(out)
    }
}

/// Out of the way (and free), or back on the screen without the keys.
pub fn away(window: &Window, aside: bool) {
    unsafe {
        let Some(w) = ns_window(window) else { return };
        if aside {
            let parent: *mut AnyObject = msg_send![w, parentWindow];
            if !parent.is_null() {
                let _: () = msg_send![parent, removeChildWindow: w];
            }
            let _: () = msg_send![w, orderOut: std::ptr::null::<AnyObject>()];
        } else {
            let _: () = msg_send![w, orderFrontRegardless];
        }
    }
}

/// Whether the window is in the Dock.
pub fn minimized(window: &Window) -> bool {
    unsafe { ns_window(window).is_some_and(|w| msg_send![w, isMiniaturized]) }
}

/// The dashboard goes to the Dock: AppKit would take its children along, so the terminals let go first and stay where they
/// are. A terminal's own minimize does the same. When one comes back (or the dashboard does) the number is sent on.
pub fn watch_minimize(main: &Window, back: async_channel::Sender<()>) {
    use block2::RcBlock;
    let Some(dash) = (unsafe { ns_window(main) }) else { return };
    let dash = dash as usize;
    let center: *mut AnyObject = unsafe { msg_send![class!(NSNotificationCenter), defaultCenter] };
    let queue: *mut AnyObject = unsafe { msg_send![class!(NSOperationQueue), mainQueue] };
    let nothing = std::ptr::null_mut::<AnyObject>();
    let name = |s: &std::ffi::CStr| -> *mut AnyObject { unsafe { msg_send![class!(NSString), stringWithUTF8String: s.as_ptr()] } };
    let will = RcBlock::new(move |n: *mut AnyObject| unsafe {
        let w: *mut AnyObject = msg_send![n, object];
        let number: isize = msg_send![w, windowNumber];
        if w as usize == dash {
            let kids: *mut AnyObject = msg_send![w, childWindows];
            let count: usize = if kids.is_null() { 0 } else { msg_send![kids, count] };
            let kids: Vec<*mut AnyObject> = (0..count).map(|i| msg_send![kids, objectAtIndex: i]).collect();
            for kid in kids {
                let k: isize = msg_send![kid, windowNumber];
                if TERMINALS.lock().contains(&k) {
                    let _: () = msg_send![w, removeChildWindow: kid];
                    LOOSE.lock().push(k);
                }
            }
        } else if TERMINALS.lock().contains(&number) {
            let parent: *mut AnyObject = msg_send![w, parentWindow];
            if !parent.is_null() {
                let _: () = msg_send![parent, removeChildWindow: w];
            }
            LOOSE.lock().push(number);
        }
    });
    let did = RcBlock::new(move |n: *mut AnyObject| unsafe {
        let w: *mut AnyObject = msg_send![n, object];
        let number: isize = msg_send![w, windowNumber];
        if TERMINALS.lock().contains(&number) {
            super::panel::to_users_screen(w);
        }
        if w as usize == dash || LOOSE.lock().contains(&number) {
            let _ = back.try_send(());
        }
    });
    unsafe {
        let _: *mut AnyObject = msg_send![center, addObserverForName: name(c"NSWindowWillMiniaturizeNotification"), object: nothing, queue: queue, usingBlock: &*will];
        let _: *mut AnyObject = msg_send![center, addObserverForName: name(c"NSWindowDidDeminiaturizeNotification"), object: nothing, queue: queue, usingBlock: &*did];
    }
    std::mem::forget(will);
    std::mem::forget(did);
}
