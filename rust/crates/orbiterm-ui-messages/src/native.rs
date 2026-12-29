//! What GPUI has no words for: moving a window that is open, putting it out of the way, keeping it above another one. Places are
//! in points with y downwards on both systems (on the Mac 0 is the main display's bottom edge, so they are negative there).

use gpui::Window;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    /// The whole of it inside `area`, cut only where that is smaller.
    pub fn within(self, area: Frame) -> Frame {
        let (width, height) = (self.width.min(area.width), self.height.min(area.height));
        Frame { left: self.left.min(area.left + area.width - width).max(area.left), top: self.top.min(area.top + area.height - height).max(area.top), width, height }
    }
}

/// Runs that are watched from outside, like the drawing program's, show no window.
fn hidden() -> bool {
    std::env::var_os("ORBITERM_HIDDEN").is_some()
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use objc2::encode::{Encode, Encoding};
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Pair(f64, f64);
    unsafe impl Encode for Pair {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Extent(f64, f64);
    unsafe impl Encode for Extent {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect(Pair, Extent);
    unsafe impl Encode for Rect {
        const ENCODING: Encoding = Encoding::Struct("CGRect", &[Pair::ENCODING, Extent::ENCODING]);
    }

    impl From<Rect> for Frame {
        fn from(r: Rect) -> Frame {
            Frame { left: r.0.0, top: -(r.0.1 + r.1.1), width: r.1.0, height: r.1.1 }
        }
    }

    #[derive(Clone)]
    pub struct Native(Retained<AnyObject>);

    /// The frost under a window.
    #[derive(Clone)]
    pub struct Frost(Retained<AnyObject>);

    impl Frost {
        /// Shows or goes, in so many seconds.
        pub fn fade(&self, on: bool, seconds: f64) {
            unsafe {
                let group = class!(NSAnimationContext);
                let _: () = msg_send![group, beginGrouping];
                let now: *mut AnyObject = msg_send![group, currentContext];
                let _: () = msg_send![now, setDuration: seconds];
                let soft: *mut AnyObject = msg_send![&*self.0, animator];
                let _: () = msg_send![soft, setAlphaValue: if on { 0.97f64 } else { 0.0 }];
                let _: () = msg_send![group, endGrouping];
            }
        }
    }

    impl Native {
        pub fn of(window: &Window) -> Option<Native> {
            let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
            unsafe {
                let view = h.ns_view.as_ptr().cast::<AnyObject>();
                let own: *mut AnyObject = msg_send![view, window];
                Retained::retain(own).map(Native)
            }
        }

        pub fn frame(&self) -> Frame {
            let r: Rect = unsafe { msg_send![&*self.0, frame] };
            r.into()
        }

        pub fn set_frame(&self, f: Frame) {
            let r = Rect(Pair(f.left, -f.top - f.height), Extent(f.width, f.height));
            unsafe { msg_send![&*self.0, setFrame: r, display: true] }
        }

        /// What the menu bar and the Dock leave of this window's display, or of the one in use.
        pub fn area(beside: Option<&Native>) -> Option<Frame> {
            unsafe {
                let mut screen: *mut AnyObject = match beside.filter(|b| b.visible()) {
                    Some(b) => msg_send![&*b.0, screen],
                    None => std::ptr::null_mut(),
                };
                if screen.is_null() {
                    screen = msg_send![class!(NSScreen), mainScreen];
                }
                if screen.is_null() {
                    return None;
                }
                let r: Rect = msg_send![screen, visibleFrame];
                Some(r.into())
            }
        }

        pub fn visible(&self) -> bool {
            unsafe { msg_send![&*self.0, isVisible] }
        }

        pub fn shakeable(&self) -> bool {
            self.visible()
        }

        /// Shows it above the others; the keyboard stays where it is.
        pub fn show(&self) {
            if !hidden() {
                unsafe { msg_send![&*self.0, orderFrontRegardless] }
            }
        }

        pub fn hide(&self) {
            unsafe {
                let parent: *mut AnyObject = msg_send![&*self.0, parentWindow];
                if !parent.is_null() {
                    let _: () = msg_send![parent, removeChildWindow: &*self.0];
                }
                msg_send![&*self.0, orderOut: std::ptr::null::<AnyObject>()]
            }
        }

        /// Keeps it above another window, on top of whatever else is kept there.
        pub fn pin(&self, above: &Native) {
            if hidden() || !above.visible() {
                return;
            }
            unsafe {
                let all: *mut AnyObject = msg_send![&*above.0, childWindows];
                let last: *mut AnyObject = if all.is_null() { all } else { msg_send![all, lastObject] };
                if !std::ptr::eq(last, &*self.0) {
                    let _: () = msg_send![&*above.0, removeChildWindow: &*self.0];
                    let _: () = msg_send![&*above.0, addChildWindow: &*self.0, ordered: 1isize];
                }
            }
        }

        /// The system's frost (the HUD material, as the Swift chat window has) under everything, `inset` in from the edges,
        /// with rounded corners.
        pub fn frost(&self, inset: f64, radius: f64) -> Option<Frost> {
            unsafe {
                let content: *mut AnyObject = msg_send![&*self.0, contentView];
                if content.is_null() {
                    return None;
                }
                let bounds: Rect = msg_send![content, bounds];
                let at = Rect(Pair(inset, inset), Extent(bounds.1.0 - 2.0 * inset, bounds.1.1 - 2.0 * inset));
                let view: *mut AnyObject = msg_send![class!(NSVisualEffectView), alloc];
                let view: *mut AnyObject = msg_send![view, initWithFrame: at];
                let _: () = msg_send![view, setMaterial: 13isize];
                let _: () = msg_send![view, setBlendingMode: 0isize];
                let _: () = msg_send![view, setState: 1isize];
                let _: () = msg_send![view, setAutoresizingMask: 18usize];
                let _: () = msg_send![view, setWantsLayer: true];
                let layer: *mut AnyObject = msg_send![view, layer];
                if !layer.is_null() {
                    let _: () = msg_send![layer, setCornerRadius: radius];
                    let _: () = msg_send![layer, setMasksToBounds: true];
                }
                let _: () = msg_send![content, addSubview: view, positioned: -1isize, relativeTo: std::ptr::null::<AnyObject>()];
                Retained::from_raw(view).map(Frost)
            }
        }

        /// Without its three buttons: the page has its own.
        pub fn bare(&self) {
            for i in 0..3usize {
                unsafe {
                    let b: *mut AnyObject = msg_send![&*self.0, standardWindowButton: i];
                    if !b.is_null() {
                        let _: () = msg_send![b, setHidden: true];
                    }
                }
            }
        }
    }

    pub fn button_held() -> bool {
        let held: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
        held != 0
    }

    pub fn reduce_motion() -> bool {
        unsafe {
            let space: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            !space.is_null() && msg_send![space, accessibilityDisplayShouldReduceMotion]
        }
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWLP_HWNDPARENT, GetForegroundWindow, GetWindowRect, HWND_TOP, IsIconic, IsWindowVisible, IsZoomed, SPI_GETCLIENTAREAANIMATION, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
        SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW,
    };

    #[derive(Clone)]
    pub struct Native(HWND);

    /// The pages have none on Windows.
    #[derive(Clone)]
    pub struct Frost;

    impl Frost {
        pub fn fade(&self, _: bool, _: f64) {}
    }

    fn scale(near: HWND) -> f64 {
        let (mut dpi, mut dpi_y) = (96, 96);
        unsafe { GetDpiForMonitor(MonitorFromWindow(near, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y) };
        f64::from(dpi) / 96.0
    }

    fn frame_of(r: RECT, k: f64) -> Frame {
        Frame { left: f64::from(r.left) / k, top: f64::from(r.top) / k, width: f64::from(r.right - r.left) / k, height: f64::from(r.bottom - r.top) / k }
    }

    impl Native {
        pub fn of(window: &Window) -> Option<Native> {
            let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
            Some(Native(h.hwnd.get() as HWND))
        }

        pub fn frame(&self) -> Frame {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            unsafe { GetWindowRect(self.0, &mut r) };
            frame_of(r, scale(self.0))
        }

        pub fn set_frame(&self, f: Frame) {
            let k = scale(self.0);
            let px = |v: f64| (v * k).round() as i32;
            unsafe { SetWindowPos(self.0, HWND_TOP, px(f.left), px(f.top), px(f.width), px(f.height), SWP_NOACTIVATE | SWP_NOZORDER) };
        }

        pub fn area(beside: Option<&Native>) -> Option<Frame> {
            unsafe {
                let near = beside.filter(|b| b.visible()).map_or_else(|| GetForegroundWindow(), |b| b.0);
                let mut info: MONITORINFO = std::mem::zeroed();
                info.cbSize = size_of::<MONITORINFO>() as u32;
                (GetMonitorInfoW(MonitorFromWindow(near, MONITOR_DEFAULTTONEAREST), &mut info) != 0).then(|| frame_of(info.rcWork, scale(near)))
            }
        }

        pub fn visible(&self) -> bool {
            unsafe { IsWindowVisible(self.0) != 0 }
        }

        /// On screen, not in the taskbar, not maximized or full screen: a nudge may move it.
        pub fn shakeable(&self) -> bool {
            unsafe { IsWindowVisible(self.0) != 0 && IsIconic(self.0) == 0 && IsZoomed(self.0) == 0 }
        }

        pub fn show(&self) {
            if !hidden() {
                unsafe { SetWindowPos(self.0, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
            }
        }

        pub fn hide(&self) {
            unsafe { ShowWindow(self.0, SW_HIDE) };
        }

        pub fn pin(&self, above: &Native) {
            if !hidden() {
                unsafe { SetWindowLongPtrW(self.0, GWLP_HWNDPARENT, above.0 as isize) };
            }
        }

        pub fn frost(&self, _: f64, _: f64) -> Option<Frost> {
            None
        }
        pub fn bare(&self) {}
    }

    pub fn button_held() -> bool {
        unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON)) < 0 || GetAsyncKeyState(i32::from(VK_RBUTTON)) < 0 }
    }

    pub fn reduce_motion() -> bool {
        let mut on: i32 = 1;
        unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
        on == 0
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod system {
    use super::*;

    #[derive(Clone)]
    pub struct Native;

    #[derive(Clone)]
    pub struct Frost;

    impl Frost {
        pub fn fade(&self, _: bool, _: f64) {}
    }

    impl Native {
        pub fn of(_: &Window) -> Option<Native> {
            None
        }
        pub fn frame(&self) -> Frame {
            Frame::default()
        }
        pub fn set_frame(&self, _: Frame) {}
        pub fn area(_: Option<&Native>) -> Option<Frame> {
            None
        }
        pub fn visible(&self) -> bool {
            true
        }
        pub fn show(&self) {}
        pub fn hide(&self) {}
        pub fn pin(&self, _: &Native) {}
        pub fn frost(&self, _: f64, _: f64) -> Option<Frost> {
            None
        }
        pub fn bare(&self) {}
    }

    pub fn button_held() -> bool {
        false
    }

    pub fn reduce_motion() -> bool {
        false
    }
}

pub use system::*;

/// The system's setting; a run that is watched from outside can set it with `ORBITERM_REDUCE_MOTION`.
pub fn reduce_motion() -> bool {
    hidden() && std::env::var_os("ORBITERM_REDUCE_MOTION").is_some() || system::reduce_motion()
}

/// Moving or showing a window calls back into GPUI: it is done once the update that asked for it is over.
pub fn later(cx: &gpui::App, act: impl FnOnce() + 'static) {
    cx.spawn(async move |_| act()).detach();
}
