//! The windows on the screen, this app's and every other's.

use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible, WS_EX_TRANSPARENT};
use windows_sys::core::BOOL;

/// Whether the system draws nothing of a window that says it is visible (another virtual desktop, a sleeping store app).
fn cloaked(hwnd: HWND) -> bool {
    let mut on = 0u32;
    // SAFETY: fills the number it is given the size of.
    let ok = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as u32, (&raw mut on).cast(), size_of::<u32>() as u32) };
    ok >= 0 && on != 0
}

/// A window's edge as the user sees it, without the invisible border it is resized by.
fn edge(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    // SAFETY: both fill the rectangle they are given.
    let ok = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, (&raw mut r).cast(), size_of::<RECT>() as u32) >= 0 || GetWindowRect(hwnd, &mut r) != 0 };
    (ok && r.right > r.left && r.bottom > r.top).then_some(r)
}

/// The windows on the screen, front to back.
fn all() -> Vec<HWND> {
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

/// The window seen at a place, in physical pixels, as if `own` weren't there. One the pointer goes through doesn't count.
pub fn at(x: i32, y: i32, own: HWND) -> Option<HWND> {
    // SAFETY: a plain query.
    let through = |h: HWND| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT != 0;
    let here = |h: HWND| edge(h).is_some_and(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y));
    all().into_iter().find(|h| *h != own && !through(*h) && !cloaked(*h) && here(*h))
}
