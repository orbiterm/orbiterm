//! The displays, and a window's place among them.

use gpui::{App, Bounds, DisplayId, Pixels, Window, point, px};

/// The display a window opens on: the one the top of its place is on. The Mac counts every place from its first display and needs
/// none; Windows counts each in the points of the display it is on, and a window that names none opens on the first.
pub fn at(place: &Bounds<Pixels>, cx: &App) -> Option<DisplayId> {
    if !cfg!(windows) {
        return None;
    }
    let top = point(place.center().x, place.origin.y + px(20.0));
    cx.displays().into_iter().find(|d| d.bounds().contains(&top)).map(|d| d.id())
}

/// Where a window is, in the points GPUI opens windows by, whichever display it is on. (On the Mac `window.bounds()` counts from
/// the display the window is on, this from the first one.)
pub fn place(window: &Window) -> Bounds<Pixels> {
    #[cfg(target_os = "macos")]
    if let Some(b) = mac::place(window) {
        return b;
    }
    window.bounds()
}

/// The displays, counted as `place` counts: each whole, and without the menu bar, the Dock and the taskbar.
pub fn screens(cx: &App) -> Vec<(Bounds<Pixels>, Bounds<Pixels>)> {
    #[cfg(target_os = "macos")]
    if let Some(all) = mac::screens() {
        return all;
    }
    cx.displays().iter().map(|d| (d.bounds(), d.visible_bounds())).collect()
}

/// Moves a window that is open, counted as `place` counts. After what is going on now: the window tells of each step on the way,
/// and GPUI must be free to hear it.
pub fn put(window: &Window, to: Bounds<Pixels>, cx: &App) {
    #[cfg(target_os = "macos")]
    mac::put(window, to, cx);
    #[cfg(windows)]
    windows::put(window, to, cx);
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = (window, to, cx);
}

#[cfg(target_os = "macos")]
pub use mac::high;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use crate::system::{Rect, Size, Spot, ns_window};
    use gpui::size;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};

    /// How high the first display is: the Mac's places count up from its bottom, GPUI's down from its top.
    pub fn high() -> Option<f64> {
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

    fn ours(Rect(at, long): Rect, high: f64) -> Bounds<Pixels> {
        Bounds::new(point(px(at.0 as f32), px((high - at.1 - long.1) as f32)), size(px(long.0 as f32), px(long.1 as f32)))
    }

    pub fn place(window: &Window) -> Option<Bounds<Pixels>> {
        Some(ours(unsafe { msg_send![ns_window(window)?, frame] }, high()?))
    }

    pub fn screens() -> Option<Vec<(Bounds<Pixels>, Bounds<Pixels>)>> {
        let high = high()?;
        let screens: *mut AnyObject = unsafe { msg_send![class!(NSScreen), screens] };
        let count: usize = unsafe { msg_send![screens, count] };
        let one = |i: usize| unsafe {
            let screen: *mut AnyObject = msg_send![screens, objectAtIndex: i];
            (ours(msg_send![screen, frame], high), ours(msg_send![screen, visibleFrame], high))
        };
        Some((0..count).map(one).collect())
    }

    pub fn put(window: &Window, to: Bounds<Pixels>, cx: &App) {
        // SAFETY: the window is kept until it is there.
        let Some(own) = (unsafe { ns_window(window).and_then(|w| Retained::retain(w)) }) else { return };
        let Some(high) = high() else { return };
        let of = |v: Pixels| f64::from(f32::from(v));
        let frame = Rect(Spot(of(to.left()), high - of(to.bottom())), Size(of(to.size.width), of(to.size.height)));
        cx.foreground_executor()
            .spawn(async move {
                let _: () = unsafe { msg_send![&*own, setFrame: frame, display: true] };
            })
            .detach();
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetWindowRect, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos};

    pub fn put(window: &Window, to: Bounds<Pixels>, cx: &App) {
        let Some(own) = crate::system::hwnd(window) else { return };
        let (from, k) = (window.bounds(), window.scale_factor());
        // By how much each side moves: the frame Windows has around what GPUI draws in stays as it is.
        let by = |to: Pixels, from: Pixels| (f32::from(to - from) * k).round() as i32;
        let (x, y) = (by(to.left(), from.left()), by(to.top(), from.top()));
        let (w, h) = (by(to.size.width, from.size.width), by(to.size.height, from.size.height));
        cx.foreground_executor()
            .spawn(async move {
                let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                // SAFETY: a window that has closed meanwhile is refused.
                unsafe {
                    if GetWindowRect(own, &mut r) != 0 {
                        SetWindowPos(own, std::ptr::null_mut(), r.left + x, r.top + y, r.right - r.left + w, r.bottom - r.top + h, SWP_NOACTIVATE | SWP_NOZORDER);
                    }
                }
            })
            .detach();
    }
}
