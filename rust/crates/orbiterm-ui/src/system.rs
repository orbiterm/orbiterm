//! What the system's own menus (menu.rs) and boxes (ask.rs) share, and a window as the system knows it, for what GPUI has no word for.

/// Whether one may come up: a hidden run (`ORBITERM_HIDDEN`) puts nothing on the screen, it draws them itself.
pub(crate) fn may_show() -> bool {
    !orbiterm_base::paths::hidden()
}

/// A window's place as it is kept on disk: x, y, width, height.
pub fn numbers(b: gpui::Bounds<gpui::Pixels>) -> serde_json::Value {
    serde_json::json!([f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)])
}

#[cfg(target_os = "macos")]
pub(crate) use mac::*;
#[cfg(target_os = "macos")]
pub use mac::{ns_window, view};
#[cfg(windows)]
pub(crate) use windows::*;
#[cfg(windows)]
pub use windows::{hwnd, see_through, wide};

#[cfg(target_os = "macos")]
mod mac {
    use block2::RcBlock;
    use gpui::Window;
    use objc2::encode::{Encode, Encoding};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::cell::Cell;
    use std::ffi::{CString, c_void};

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Spot(pub f64, pub f64);
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Size(pub f64, pub f64);
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Rect(pub Spot, pub Size);

    // SAFETY: AppKit's own structs, two doubles each.
    unsafe impl Encode for Spot {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }
    unsafe impl Encode for Size {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }
    unsafe impl Encode for Rect {
        const ENCODING: Encoding = Encoding::Struct("CGRect", &[Spot::ENCODING, Size::ENCODING]);
    }

    /// The view a window draws in. Held, as the window may close before the menu or the box is there.
    pub fn view(window: &Window) -> Option<Retained<AnyObject>> {
        let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        // SAFETY: the window is alive here, and so is its view.
        unsafe { Retained::retain(h.ns_view.as_ptr().cast()) }
    }

    /// AppKit's window.
    pub fn ns_window(window: &Window) -> Option<*mut AnyObject> {
        let own: *mut AnyObject = unsafe { msg_send![&*view(window)?, window] };
        (!own.is_null()).then_some(own)
    }

    pub fn string(text: &str) -> Option<Retained<AnyObject>> {
        let text = CString::new(text.replace('\0', "")).ok()?;
        unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
    }

    /// The dark look of all of the app's windows, whatever the system's is.
    pub fn dark() -> Option<Retained<AnyObject>> {
        unsafe { msg_send![class!(NSAppearance), appearanceNamed: &*string("NSAppearanceNameDarkAqua")?] }
    }

    /// Runs `f` from the run loop itself, once what runs now is through. A menu or a box turns an event loop of its own; begun in one
    /// of GPUI's tasks, which are blocks of the main queue, it would hold the queue up, and with it the terminals, until it closed.
    pub fn from_loop(f: impl FnOnce() + 'static) {
        unsafe extern "C" {
            fn CFRunLoopGetMain() -> *mut c_void;
            fn CFRunLoopWakeUp(run_loop: *mut c_void);
        }
        let f = Cell::new(Some(f));
        let block = RcBlock::new(move || {
            if let Some(f) = f.take() {
                f();
            }
        });
        // SAFETY: Foundation's own methods; the run loop keeps a copy of the block.
        unsafe {
            let Some(common) = string("kCFRunLoopCommonModes") else { return };
            let modes: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*common];
            let run_loop: Retained<AnyObject> = msg_send![class!(NSRunLoop), mainRunLoop];
            let _: () = msg_send![&*run_loop, performInModes: &*modes, block: &*block];
            CFRunLoopWakeUp(CFRunLoopGetMain());
        }
    }
}

#[cfg(windows)]
mod windows {
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW, WS_EX_LAYERED};

    /// The app is dark whatever Windows is, and so are its menus, the one beside the clock too: uxtheme's SetPreferredAppMode and
    /// FlushMenuThemes, which have no names.
    pub fn dark_menus() {
        const FORCE_DARK: i32 = 2;
        // SAFETY: what the two take and return since Windows 10 1903; before it 135 took a yes or no, which 2 is as well.
        unsafe {
            let uxtheme = LoadLibraryW(wide("uxtheme.dll").as_ptr());
            if uxtheme.is_null() {
                return;
            }
            let (Some(mode), Some(flush)) = (GetProcAddress(uxtheme, 135 as *const u8), GetProcAddress(uxtheme, 136 as *const u8)) else { return };
            let mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(mode);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            mode(FORCE_DARK);
            flush();
        }
    }

    /// Windows' window.
    pub fn hwnd(window: &Window) -> Option<HWND> {
        let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        Some(h.hwnd.get() as HWND)
    }

    /// The whole window 90 % opaque (main.js WINDOW_OPACITY), its text and title bar too, as Electron's `opacity` makes it: a
    /// layered window's alpha.
    pub fn see_through(window: &Window) {
        if let Some(h) = hwnd(window).filter(|_| super::may_show()) {
            // SAFETY: the window's own extended style gets the layered bit, then its alpha.
            unsafe {
                SetWindowLongPtrW(h, GWL_EXSTYLE, GetWindowLongPtrW(h, GWL_EXSTYLE) | WS_EX_LAYERED as isize);
                SetLayeredWindowAttributes(h, 0, (255 * 90 / 100) as u8, LWA_ALPHA);
            }
        }
    }

    /// A text as Windows takes it, with its end.
    pub fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }
}
