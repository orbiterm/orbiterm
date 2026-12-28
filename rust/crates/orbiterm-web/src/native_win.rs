//! Windows' side of the map window: whether it can be seen, and the battery; and the list of the windows on the screen.

use std::ffi::c_void;
use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};
use windows_sys::core::BOOL;

/// What the window shows of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub visible: bool,
    pub focused: bool,
}

/// What the window shows now (`hwnd` is its handle): not when it is minimised, hidden, on another virtual desktop, or when the
/// windows in front of it leave nothing of it to see.
pub fn seen(hwnd: *mut c_void) -> Seen {
    // SAFETY: plain queries about a window handle.
    let focused = unsafe { GetForegroundWindow() } == hwnd;
    let open = unsafe { IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 };
    // The one in front is never covered, and most of the time it is that one.
    Seen { visible: open && (focused || !(cloaked(hwnd) || covered(hwnd))), focused }
}

/// Whether the system draws nothing of a window that says it is visible (another virtual desktop, a sleeping store app).
pub fn cloaked(hwnd: HWND) -> bool {
    let mut on = 0u32;
    // SAFETY: fills the number it is given the size of.
    let ok = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut on).cast(), size_of::<u32>() as u32) };
    ok >= 0 && on != 0
}

/// A window's edge as the user sees it, without the invisible border it is resized by.
pub fn edge(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    // SAFETY: both fill the rectangle they are given.
    let ok = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&raw mut r).cast(), size_of::<RECT>() as u32) >= 0 || GetWindowRect(hwnd, &mut r) != 0 };
    (ok && r.right > r.left && r.bottom > r.top).then_some(r)
}

pub fn style(hwnd: HWND) -> u32 {
    // SAFETY: a plain query.
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 }
}

/// The windows on the screen, front to back.
pub fn on_screen() -> Vec<HWND> {
    unsafe extern "system" fn add(hwnd: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, alive for the whole call; the rest are plain queries.
        unsafe {
            if IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 {
                (*(list as *mut Vec<HWND>)).push(hwnd);
            }
        }
        1
    }
    let mut all: Vec<HWND> = Vec::new();
    // SAFETY: calls `add` before it returns, on this thread.
    unsafe { EnumWindows(Some(add), (&raw mut all) as LPARAM) };
    all
}

/// Whether the windows in front of this one hide all of it. A window that may be see-through hides nothing.
fn covered(hwnd: HWND) -> bool {
    let Some(own) = edge(hwnd) else { return false };
    let mut left = vec![own];
    for front in on_screen().into_iter().take_while(|w| *w != hwnd) {
        if style(front) & (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 || cloaked(front) {
            continue;
        }
        let Some(over) = edge(front) else { continue };
        left = left.into_iter().flat_map(|part| without(part, &over)).collect();
        if left.is_empty() {
            return true;
        }
    }
    false
}

/// What is left of `r` outside `over`: up to four pieces.
fn without(r: RECT, over: &RECT) -> Vec<RECT> {
    let (top, bottom) = (r.top.max(over.top), r.bottom.min(over.bottom));
    if top >= bottom || r.left >= over.right || r.right <= over.left {
        return vec![r];
    }
    let pieces = [
        RECT { bottom: top, ..r },
        RECT { top: bottom, ..r },
        RECT { top, bottom, right: over.left.max(r.left), ..r },
        RECT { top, bottom, left: over.right.min(r.right), ..r },
    ];
    pieces.into_iter().filter(|p| p.right > p.left && p.bottom > p.top).collect()
}

fn status() -> Option<SYSTEM_POWER_STATUS> {
    // SAFETY: fills a plain struct.
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    (unsafe { GetSystemPowerStatus(&mut s) } != 0).then_some(s)
}

/// The battery's charge (%) while on battery power.
pub fn battery() -> Option<u8> {
    let s = status()?;
    (s.ACLineStatus == 0 && s.BatteryLifePercent <= 100).then_some(s.BatteryLifePercent)
}

/// Battery Saver.
pub fn low_power() -> bool {
    status().is_some_and(|s| s.SystemStatusFlag == 1)
}
