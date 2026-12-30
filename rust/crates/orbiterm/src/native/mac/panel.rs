//! A terminal's window is a panel, as the Swift app's TerminalWindow: only a panel can stand over another app's full screen and take the
//! keys there without bringing this app forward. What a panel does else that a window doesn't is taken off it.

use super::ride::known;
use super::{ALL_SPACES, CYCLE, FLOATING, FULL_SCREEN_AUX, KEY_DOWN, NORMAL, Pair, Rect, Size, app, ns_window};
use gpui::Window;
use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
use objc2::{class, msg_send, sel};

/// NSWindowStyleMaskNonactivatingPanel.
const NONACTIVATING: usize = 1 << 7;

type Method = extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject);

/// Once a terminal's window is made: it stays while another app is in front, is in the Window menu, keeps its Esc, and comes back from
/// the Dock on the display the user is on. Its background is wholly clear, as in main (GPUI's has a trace of black in it): the system
/// then gives its shadow to the picture alone. The TV effect squeezes that, and the shadow stayed as large as the window without it.
pub fn terminal(window: &Window) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    unsafe {
        let Some(w) = ns_window(window) else { return };
        known(w);
        let _: () = msg_send![w, setHidesOnDeactivate: false];
        let _: () = msg_send![w, setExcludedFromWindowsMenu: false];
        let clear: *mut AnyObject = msg_send![class!(NSColor), clearColor];
        let _: () = msg_send![w, setBackgroundColor: clear];
        let class: &AnyClass = msg_send![w, class];
        ONCE.call_once(|| {
            for (name, method) in [(sel!(deminiaturize:), from_dock as Method), (sel!(cancelOperation:), nothing as Method)] {
                // SAFETY: both take the sender and answer nothing, which is what the types say.
                let method = std::mem::transmute::<Method, Imp>(method);
                objc2::ffi::class_addMethod(std::ptr::from_ref(class).cast_mut(), name, method, c"v@:@".as_ptr());
            }
        });
    }
}

extern "C-unwind" fn nothing(_: *mut AnyObject, _: Sel, _: *mut AnyObject) {}

extern "C-unwind" fn from_dock(w: *mut AnyObject, _: Sel, sender: *mut AnyObject) {
    unsafe {
        to_users_screen(w);
        let _: () = msg_send![super(w, class!(NSPanel)), deminiaturize: sender];
    }
}

/// To the display the pointer is on, when the window is on another one: as large as it was or as fits, at the same part of it. Brought
/// back with a key the pointer says nothing about where the user is.
pub(super) unsafe fn to_users_screen(w: *mut AnyObject) {
    unsafe {
        let event: *mut AnyObject = msg_send![app(), currentEvent];
        if !event.is_null() {
            let kind: usize = msg_send![event, type];
            if kind == KEY_DOWN {
                return;
            }
        }
        let at: Pair = msg_send![class!(NSEvent), mouseLocation];
        let from: *mut AnyObject = msg_send![w, screen];
        let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
        let count: usize = msg_send![screens, count];
        let to = (0..count).map(|i| -> *mut AnyObject { msg_send![screens, objectAtIndex: i] }).find(|s| {
            let Rect(start, size): Rect = msg_send![*s, frame];
            (start.0..start.0 + size.0).contains(&at.0) && (start.1..start.1 + size.1).contains(&at.1)
        });
        let Some(to) = to.filter(|to| !from.is_null() && *to != from) else { return };
        let (Rect(a, a_size), Rect(b, b_size)): (Rect, Rect) = (msg_send![from, visibleFrame], msg_send![to, visibleFrame]);
        let Rect(own, own_size): Rect = msg_send![w, frame];
        let size = Size(own_size.0.min(b_size.0), own_size.1.min(b_size.1));
        let part = |at: f64, start: f64, long: f64| if long > 0.0 { (at - start) / long } else { 0.0 };
        let x = (b.0 + part(own.0, a.0, a_size.0) * b_size.0).max(b.0).min(b.0 + b_size.0 - size.0);
        let y = (b.1 + part(own.1, a.1, a_size.1) * b_size.1).max(b.1).min(b.1 + b_size.1 - size.1);
        let _: () = msg_send![w, setFrame: Rect(Pair(x, y), size), display: true];
    }
}

/// Above every other app's windows and on every Space, another app's full screen too (ChatWindow.togglePin), or an ordinary window again.
pub fn pin(window: &Window, on: bool) {
    unsafe {
        let Some(w) = ns_window(window) else { return };
        let mask: usize = msg_send![w, styleMask];
        if (mask & NONACTIVATING != 0) != on {
            let _: () = msg_send![w, setStyleMask: mask ^ NONACTIVATING];
            // The mask alone changes nothing for a window that is made: the window server is told with this.
            let told: bool = msg_send![w, respondsToSelector: sel!(_setPreventsActivation:)];
            if told {
                let _: () = msg_send![w, _setPreventsActivation: on];
            }
        }
        let _: () = msg_send![w, setLevel: if on { FLOATING } else { NORMAL }];
        let behaviour = if on { ALL_SPACES | FULL_SCREEN_AUX | CYCLE } else { FULL_SCREEN_AUX | CYCLE };
        let _: () = msg_send![w, setCollectionBehavior: behaviour];
        // A pinned window stays when the app is hidden.
        let _: () = msg_send![w, setCanHide: !on];
        let shown: bool = msg_send![w, isVisible];
        if on && shown {
            let _: () = msg_send![w, orderFrontRegardless];
        }
    }
}
