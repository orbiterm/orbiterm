//! What GPUI has no call for: a window over all others, and one shown without taking the keyboard.

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

#[cfg(target_os = "macos")]
mod os {
    use super::*;
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Bool};

    fn own(window: &Window) -> Option<*mut AnyObject> {
        let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        let own: *mut AnyObject = unsafe { msg_send![h.ns_view.as_ptr().cast::<AnyObject>(), window] };
        (!own.is_null()).then_some(own)
    }

    /// The three buttons are gone: the note's bar has its own.
    pub fn bare(window: &Window) {
        let Some(own) = own(window) else { return };
        for kind in 0..3usize {
            unsafe {
                let button: *mut AnyObject = msg_send![own, standardWindowButton: kind];
                if !button.is_null() {
                    let _: () = msg_send![button, setHidden: Bool::YES];
                }
            }
        }
    }

    /// AppKit's window, to hand to `on_top`.
    pub fn handle(window: &Window) -> Option<isize> {
        own(window).map(|w| w as isize)
    }

    /// Over every app, or only over the app's own window `main`, which it then moves with.
    pub fn on_top(window: &Window, on: bool, main: Option<isize>) {
        const EVERY_SPACE: usize = 1;
        const CYCLES: usize = 1 << 5;
        const OVER_FULL_SCREEN: usize = 1 << 8;
        let Some(own) = own(window) else { return };
        let spaces = if on { EVERY_SPACE | CYCLES | OVER_FULL_SCREEN } else { OVER_FULL_SCREEN };
        unsafe {
            let _: () = msg_send![own, setLevel: if on { 3isize } else { 0 }];
            let _: () = msg_send![own, setCollectionBehavior: spaces];
            let _: () = msg_send![own, setCanHide: Bool::new(!on)];
            let parent: *mut AnyObject = msg_send![own, parentWindow];
            if !parent.is_null() {
                let _: () = msg_send![parent, removeChildWindow: own];
            }
            // A child comes to the screen with its parent: only where the parent is there.
            if let Some(main) = main.map(|m| m as *mut AnyObject).filter(|_| !on) {
                let seen: Bool = msg_send![main, isVisible];
                if seen.as_bool() {
                    let _: () = msg_send![main, addChildWindow: own, ordered: 1isize];
                }
            }
        }
    }

    pub fn hide(window: &Window) {
        if let Some(own) = own(window) {
            unsafe {
                let parent: *mut AnyObject = msg_send![own, parentWindow];
                if !parent.is_null() {
                    let _: () = msg_send![parent, removeChildWindow: own];
                }
                let _: () = msg_send![own, orderOut: std::ptr::null::<AnyObject>()];
            }
        }
    }

    pub fn show_quietly(window: &Window) {
        if let Some(own) = own(window) {
            unsafe {
                let small: Bool = msg_send![own, isMiniaturized];
                if small.as_bool() {
                    let _: () = msg_send![own, deminiaturize: std::ptr::null::<AnyObject>()];
                }
                let _: () = msg_send![own, orderFrontRegardless];
            }
        }
    }
}

#[cfg(windows)]
mod os {
    use super::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWLP_HWNDPARENT, HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IsIconic, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos,
        ShowWindow,
    };

    fn own(window: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
        let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        Some(h.hwnd.get() as _)
    }

    pub fn bare(_: &Window) {}

    /// The window, to hand to `on_top`.
    pub fn handle(window: &Window) -> Option<isize> {
        own(window).map(|w| w as isize)
    }

    /// Over every app, or only over the app's own window `main`.
    pub fn on_top(window: &Window, on: bool, main: Option<isize>) {
        if let Some(own) = own(window) {
            unsafe {
                SetWindowLongPtrW(own, GWLP_HWNDPARENT, if on { 0 } else { main.unwrap_or(0) });
                SetWindowPos(own, if on { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
    }

    pub fn hide(window: &Window) {
        if let Some(own) = own(window) {
            unsafe { ShowWindow(own, SW_HIDE) };
        }
    }

    pub fn show_quietly(window: &Window) {
        if let Some(own) = own(window) {
            unsafe {
                if IsIconic(own) != 0 {
                    ShowWindow(own, SW_SHOWNOACTIVATE);
                }
                SetWindowPos(own, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod os {
    use super::*;
    pub fn bare(_: &Window) {}
    pub fn handle(_: &Window) -> Option<isize> {
        None
    }
    pub fn on_top(_: &Window, _: bool, _: Option<isize>) {}
    pub fn hide(_: &Window) {}
    pub fn show_quietly(_: &Window) {}
}

pub use os::*;
