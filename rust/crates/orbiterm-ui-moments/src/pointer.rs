//! The mouse pointer, hidden while a takeover that takes no click yet covers the screen (messages.css `#takeover { cursor: none }`;
//! once a key or a click counts it is the pointing hand again). GPUI has no hidden cursor style, so the system's own counted
//! hide / show is used; every `hide` is answered by one `show`.

#[cfg(target_os = "macos")]
mod sys {
    use std::ffi::{c_char, c_void};

    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }

    /// `[NSCursor hide]` or `[NSCursor unhide]`.
    pub fn set(hidden: bool) {
        // SAFETY: both selectors take no arguments and return nothing; objc_msgSend is called as a function of that shape.
        unsafe {
            let class = objc_getClass(c"NSCursor".as_ptr());
            if class.is_null() {
                return;
            }
            let send: unsafe extern "C" fn(*mut c_void, *mut c_void) = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
            send(class, sel_registerName(if hidden { c"hide" } else { c"unhide" }.as_ptr()));
        }
    }
}

#[cfg(windows)]
mod sys {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn ShowCursor(show: i32) -> i32;
    }

    pub fn set(hidden: bool) {
        // SAFETY: a plain call that only changes the thread's display count of the pointer.
        unsafe {
            ShowCursor(i32::from(!hidden));
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod sys {
    pub fn set(_hidden: bool) {}
}

/// Keeps the pointer hidden or shown to match what is wanted; asks the system only when that changes.
#[derive(Default)]
pub struct Pointer {
    hidden: bool,
}

impl Pointer {
    pub fn want_hidden(&mut self, hidden: bool) {
        if hidden != self.hidden {
            self.hidden = hidden;
            sys::set(hidden);
        }
    }
}

impl Drop for Pointer {
    fn drop(&mut self) {
        self.want_hidden(false);
    }
}
