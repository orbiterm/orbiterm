//! Windows that show without being the user's: a card in the screen's corner, a show over the whole screen. GPUI opens them;
//! where they stand, that they don't take the keyboard, and whether clicks pass through is told to the system here.

use crate::ui::{self, c, em, mono};
use crate::ui::scope::cpx;
use crate::look;
use gpui::prelude::*;
use gpui::*;

/// Where on the screen the user is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    BottomRight,
    TopLeft,
    Middle,
    /// All that the menu bar and the Dock leave.
    Room,
    /// All of it, the menu bar and the Dock too.
    Whole,
}

/// From the edges of what the Dock and the menu bar leave.
const MARGIN: f64 = 12.0;

/// A window for `place`: nothing around it, see-through, not shown yet.
pub fn options(size: Size<Pixels>) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(cpx(0.0), cpx(0.0)), size))),
        titlebar: None,
        focus: false,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    }
}

/// What such a window holds, at the app's text size.
struct Holder(AnyView);

impl Render for Holder {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        window.set_rem_size(rem());
        div().size_full().text_color(c("txt")).text_size(em(1.0)).font_family(mono()).child(self.0.clone())
    }
}

pub fn rem() -> Pixels {
    px(ui::TEXT * look::ui_scale())
}

/// A window with this view in it, `size` in em. `through`: clicks go to what is under it.
pub fn open(spot: Spot, size: (f32, f32), through: bool, cx: &mut App, make: impl FnOnce(&mut Window, &mut App) -> AnyView) -> Option<AnyWindowHandle> {
    let made = cx.open_window(options(points(size)), |window, cx| {
        let view = make(window, cx);
        cx.new(|_| Holder(view))
    });
    match made {
        Ok(handle) => {
            stand(handle.into(), spot, size, through, cx);
            Some(handle.into())
        }
        Err(e) => {
            tracing::error!("cannot open a window over the others: {e:#}");
            None
        }
    }
}

/// Puts such a window in its place again.
pub fn stand(handle: AnyWindowHandle, spot: Spot, size: (f32, f32), through: bool, cx: &mut App) {
    let Some(native) = handle.update(cx, |_, window, _| Native::of(window)).ok().flatten() else { return };
    let main = beside(cx);
    let size = points(size);
    later(cx, move || {
        native.click_through(through);
        native.place(spot, size, main.as_ref());
    });
}

fn points(size: (f32, f32)) -> Size<Pixels> {
    let of = |v: f32| (rem() * v).ceil().max(cpx(1.0));
    gpui::size(of(size.0), of(size.1))
}

/// The main window, for the screen it is on.
pub fn beside(cx: &mut App) -> Option<Native> {
    crate::window::main_window(cx)?.update(cx, |_, window, _| Native::of(window)).ok().flatten()
}

/// A spot in an area that starts at (0, 0), its y downwards.
fn spot_in(spot: Spot, area: (f64, f64), size: (f64, f64), margin: f64) -> (f64, f64) {
    match spot {
        Spot::BottomRight => (area.0 - size.0 - margin, area.1 - size.1 - margin),
        Spot::TopLeft => (margin, margin),
        Spot::Middle => ((area.0 - size.0) / 2.0, (area.1 - size.1) / 2.0),
        Spot::Whole | Spot::Room => (0.0, 0.0),
    }
}

/// Hidden runs show nothing.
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

    const FLOATING: isize = 3;
    const SCREEN_SAVER: isize = 1000;

    #[derive(Clone)]
    pub struct Native(Retained<AnyObject>);

    impl Native {
        pub fn of(window: &Window) -> Option<Native> {
            let handle = HasWindowHandle::window_handle(window).ok()?;
            let RawWindowHandle::AppKit(h) = handle.as_raw() else { return None };
            unsafe {
                let view = h.ns_view.as_ptr().cast::<AnyObject>();
                let own: *mut AnyObject = msg_send![view, window];
                Retained::retain(own).map(Native)
            }
        }

        /// Puts the window there and shows it, the keyboard staying where it is: on the screen being worked on, but the feed (top
        /// left) on that of `beside`, the main window, while it can be seen.
        pub fn place(&self, spot: Spot, size: Size<Pixels>, beside: Option<&Native>) {
            unsafe {
                let mut screen: *mut AnyObject = std::ptr::null_mut();
                if let Some(main) = beside.filter(|_| spot == Spot::TopLeft) {
                    let seen: bool = msg_send![&*main.0, isVisible];
                    if seen {
                        screen = msg_send![&*main.0, screen];
                    }
                }
                if screen.is_null() {
                    screen = msg_send![class!(NSScreen), mainScreen];
                }
                if screen.is_null() {
                    return;
                }
                let area: Rect = if spot == Spot::Whole { msg_send![screen, frame] } else { msg_send![screen, visibleFrame] };
                let size = if matches!(spot, Spot::Whole | Spot::Room) { area.1 } else { Extent(f64::from(size.width).ceil(), f64::from(size.height).ceil()) };
                let (x, y) = spot_in(spot, (area.1.0, area.1.1), (size.0, size.1), MARGIN);
                let frame = Rect(Pair((area.0.0 + x).round(), (area.0.1 + area.1.1 - y - size.1).round()), size);
                let level = if spot == Spot::Whole { SCREEN_SAVER } else { FLOATING };
                let _: () = msg_send![&*self.0, setLevel: level];
                let _: () = msg_send![&*self.0, setHasShadow: false];
                let _: () = msg_send![&*self.0, setFrame: frame, display: true];
                if !hidden() {
                    let _: () = msg_send![&*self.0, orderFrontRegardless];
                }
            }
        }

        /// Exactly there on the screen (its points as GPUI counts them), over the pinned windows too, the keyboard staying where it is.
        pub fn over(&self, b: Bounds<Pixels>, _scale: f32) {
            unsafe {
                let screens: *mut AnyObject = msg_send![class!(NSScreen), screens];
                let first: *mut AnyObject = msg_send![screens, firstObject];
                if first.is_null() {
                    return;
                }
                // The Mac's places count up from the bottom of the first display.
                let whole: Rect = msg_send![first, frame];
                let of = |v: Pixels| f64::from(f32::from(v));
                let frame = Rect(Pair(of(b.origin.x), whole.1.1 - of(b.origin.y) - of(b.size.height)), Extent(of(b.size.width), of(b.size.height)));
                let _: () = msg_send![&*self.0, setLevel: FLOATING + 1];
                let _: () = msg_send![&*self.0, setHasShadow: false];
                let _: () = msg_send![&*self.0, setFrame: frame, display: true];
                if !hidden() {
                    let _: () = msg_send![&*self.0, orderFrontRegardless];
                }
            }
        }

        pub fn hide(&self) {
            unsafe {
                let _: () = msg_send![&*self.0, orderOut: std::ptr::null::<AnyObject>()];
            }
        }

        pub fn click_through(&self, on: bool) {
            unsafe {
                let _: () = msg_send![&*self.0, setIgnoresMouseEvents: on];
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, HWND_TOPMOST, IsWindowVisible, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, ShowWindow,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT,
    };

    #[derive(Clone)]
    pub struct Native(HWND);

    impl Native {
        pub fn of(window: &Window) -> Option<Native> {
            let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
            Some(Native(h.hwnd.get() as HWND))
        }

        /// The same, on the monitor of `beside` for all of them; without it, on that of the window in front.
        pub fn place(&self, spot: Spot, size: Size<Pixels>, beside: Option<&Native>) {
            unsafe {
                let near = beside.map(|m| m.0).filter(|h| IsWindowVisible(*h) != 0).unwrap_or_else(|| GetForegroundWindow());
                let monitor = MonitorFromWindow(near, MONITOR_DEFAULTTONEAREST);
                let mut info: MONITORINFO = std::mem::zeroed();
                info.cbSize = size_of::<MONITORINFO>() as u32;
                if GetMonitorInfoW(monitor, &mut info) == 0 {
                    return;
                }
                let (mut dpi, mut dpi_y) = (96, 96);
                GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut dpi_y);
                let scale = f64::from(dpi) / 96.0;
                let area = if spot == Spot::Whole { info.rcMonitor } else { info.rcWork };
                let (w, h) = (f64::from(area.right - area.left), f64::from(area.bottom - area.top));
                let (width, height) = if matches!(spot, Spot::Whole | Spot::Room) { (w, h) } else { ((f64::from(size.width) * scale).ceil(), (f64::from(size.height) * scale).ceil()) };
                let (x, y) = spot_in(spot, (w, h), (width, height), MARGIN * scale);
                let show = if hidden() { 0 } else { SWP_SHOWWINDOW };
                SetWindowPos(self.0, HWND_TOPMOST, area.left + x as i32, area.top + y as i32, width as i32, height as i32, SWP_NOACTIVATE | show);
            }
        }

        /// Exactly there on the screen (in the points of a window with this scale), over the pinned windows too, the keyboard staying where
        /// it is.
        pub fn over(&self, b: Bounds<Pixels>, scale: f32) {
            let of = |v: Pixels| (f32::from(v) * scale).round() as i32;
            let show = if hidden() { 0 } else { SWP_SHOWWINDOW };
            unsafe {
                SetWindowPos(self.0, HWND_TOPMOST, of(b.origin.x), of(b.origin.y), of(b.size.width), of(b.size.height), SWP_NOACTIVATE | show);
            }
        }

        pub fn hide(&self) {
            unsafe {
                ShowWindow(self.0, SW_HIDE);
            }
        }

        pub fn click_through(&self, on: bool) {
            unsafe {
                let style = GetWindowLongPtrW(self.0, GWL_EXSTYLE);
                let flags = (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) as isize;
                SetWindowLongPtrW(self.0, GWL_EXSTYLE, if on { style | flags } else { style & !flags });
            }
        }
    }
}

pub use system::Native;

/// Moving a window calls back into GPUI: it is done once the update that asked for it is over.
pub fn later(cx: &App, act: impl FnOnce() + 'static) {
    cx.spawn(async move |_| act()).detach();
}
