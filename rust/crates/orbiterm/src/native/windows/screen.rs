//! The windows on the screen, this app's and every other's.

use orbiterm_mascot::{cloaked, edge, on_screen};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongPtrW, WS_EX_TRANSPARENT};

/// The window seen at a place, in physical pixels, as if `but` weren't there. One the pointer goes through doesn't count.
pub fn at(x: i32, y: i32, but: Option<HWND>) -> Option<HWND> {
    // SAFETY: a plain query.
    let through = |h: HWND| unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT != 0;
    let here = |h: HWND| edge(h).is_some_and(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y));
    on_screen().into_iter().find(|h| Some(*h) != but && !through(*h) && !cloaked(*h) && here(*h))
}
