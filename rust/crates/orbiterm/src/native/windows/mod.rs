//! Windows' side.

mod badge;
mod ride;
mod screen;

pub use badge::badge;
pub use ride::*;

use super::hidden;
use gpui::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON, VK_SHIFT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FLASHW_STOP, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GWL_EXSTYLE, GetCursorPos, GetSystemMetrics, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA, SM_SWAPBUTTON,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, WS_EX_LAYERED,
};

fn hwnd(window: &Window) -> Option<HWND> {
    let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
    Some(h.hwnd.get() as HWND)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Above every other app's windows, or an ordinary window again.
pub fn pin(window: &Window, on: bool) {
    if hidden() {
        return;
    }
    if let Some(h) = hwnd(window) {
        unsafe { SetWindowPos(h, if on { HWND_TOPMOST } else { HWND_NOTOPMOST }, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

/// The whole window `percent` opaque, its text and title bar too, as Electron's `opacity` makes it (a layered window's alpha).
pub fn opacity(window: &Window, percent: u8) {
    if hidden() {
        return;
    }
    if let Some(h) = hwnd(window) {
        // SAFETY: the window's own extended style gets the layered bit, then its alpha.
        unsafe {
            let style = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, style | WS_EX_LAYERED as isize);
            SetLayeredWindowAttributes(h, 0, (255 * percent as u32 / 100) as u8, LWA_ALPHA);
        }
    }
}

/// The window's taskbar button flashes until the window has the keys.
pub fn attend(window: Option<&Window>) {
    flash(window, FLASHW_TRAY | FLASHW_TIMERNOFG);
}

pub fn beep() {
    // SAFETY: MB_OK (0) is the system's default sound.
    unsafe { MessageBeep(0) };
}

pub fn stop_attending(window: Option<&Window>) {
    flash(window, FLASHW_STOP);
}

fn flash(window: Option<&Window>, flags: u32) {
    if hidden() {
        return;
    }
    if let Some(h) = window.and_then(hwnd) {
        let info = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: h, dwFlags: flags, uCount: u32::MAX, dwTimeout: 0 };
        unsafe { FlashWindowEx(&info) };
    }
}

pub fn bring_all_to_front() {}

/// The button that drags: the right one of a mouse whose buttons are swapped, which is what is asked for here.
pub fn left_down() -> bool {
    unsafe { GetAsyncKeyState(i32::from(if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON })) < 0 }
}

pub fn shift_down() -> bool {
    unsafe { GetAsyncKeyState(i32::from(VK_SHIFT)) < 0 }
}

pub fn number(window: &Window) -> Option<isize> {
    hwnd(window).map(|h| h as isize)
}

/// The window seen at a place of the screen (in the points of `window`), ours or another app's; `through`: as if this one weren't there.
pub fn seen(window: &Window, at: Point<Pixels>, through: bool) -> Option<isize> {
    let (own, scale) = (hwnd(window)?, window.scale_factor());
    let (x, y) = ((f32::from(at.x) * scale) as i32, (f32::from(at.y) * scale) as i32);
    screen::at(x, y, through.then_some(own)).map(|h| h as isize)
}

/// Where the pointer is, in the points GPUI uses for the screen. Physical pixels over the scale of the display it is on.
pub fn pointer(scale: f32) -> Option<Point<Pixels>> {
    let mut at = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut at) } != 0).then(|| point(px(at.x as f32 / scale), px(at.y as f32 / scale)))
}

/// The display the pointer is on, as GPUI numbers them.
pub fn pointer_display() -> Option<u64> {
    let mut at = POINT { x: 0, y: 0 };
    // SAFETY: the place goes into a struct of ours.
    unsafe { (GetCursorPos(&mut at) != 0).then(|| MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST) as u64) }
}
