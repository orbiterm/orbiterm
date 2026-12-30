//! A terminal's window owned by the dashboard: it stays above it and goes behind other apps with it. Windows minimizes a window that
//! has an owner to a bar on the desktop, not to the taskbar: it lets go of its owner on the way (SC_MINIMIZE, the header's button) and
//! the rest is `ride::rejoin`'s, once it is back.

use super::hwnd;
use gpui::Window;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWLP_HWNDPARENT, GetWindowLongPtrW, HTMINBUTTON, IsIconic, IsWindowVisible, SC_MINIMIZE, SC_RESTORE, SIZE_MINIMIZED, SW_HIDE, SW_SHOWNA, SetWindowLongPtrW, ShowWindow, WM_NCDESTROY, WM_NCLBUTTONUP,
    WM_SHOWWINDOW, WM_SIZE, WM_SYSCOMMAND,
};

static BACK: std::sync::OnceLock<async_channel::Sender<()>> = std::sync::OnceLock::new();
const SUBCLASS: usize = 0x4f52_4254;

/// Every minimize, restore, show and hide of a terminal's window, by its handle: they are counted towards a loop (windowloop.js).
static CHANGED: std::sync::OnceLock<async_channel::Sender<isize>> = std::sync::OnceLock::new();

pub fn watch_changes(tx: async_channel::Sender<isize>) {
    let _ = CHANGED.set(tx);
}

fn changed(h: HWND) {
    if let Some(tx) = CHANGED.get() {
        let _ = tx.try_send(h as isize);
    }
}

/// The windows that are free are looked at again, once all has settled.
fn look_again() {
    if let Some(back) = BACK.get() {
        let _ = back.try_send(());
    }
}

/// Lets go of the owner, where the window stands.
fn let_go(h: HWND) {
    // SAFETY: only the window's owner is changed.
    unsafe {
        if GetWindowLongPtrW(h, GWLP_HWNDPARENT) != 0 {
            SetWindowLongPtrW(h, GWLP_HWNDPARENT, 0);
        }
    }
}

pub fn release(window: &Window) {
    if let Some(h) = hwnd(window) {
        let_go(h);
    }
}

unsafe extern "system" fn minimizing(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _id: usize, _data: usize) -> LRESULT {
    // SAFETY: the message's own rules; the owner is only let go of.
    unsafe {
        if msg == WM_SYSCOMMAND && (w & 0xfff0) as u32 == SC_MINIMIZE {
            let_go(hwnd);
            changed(hwnd);
        } else if msg == WM_SYSCOMMAND && (w & 0xfff0) as u32 == SC_RESTORE {
            look_again();
            changed(hwnd);
        } else if msg == WM_NCLBUTTONUP && w == HTMINBUTTON as usize {
            // GPUI minimizes for the header's own button without the system command. It rides again if the press began elsewhere.
            let_go(hwnd);
            look_again();
        } else if msg == WM_SIZE && w == SIZE_MINIMIZED as usize {
            // A minimize that was not asked for with the system command (Show Desktop, the taskbar's): the owner goes the same way.
            let_go(hwnd);
            changed(hwnd);
        } else if msg == WM_SHOWWINDOW {
            changed(hwnd);
        } else if msg == WM_NCDESTROY {
            RemoveWindowSubclass(hwnd, Some(minimizing), SUBCLASS);
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

pub fn rideable(main: &Window) -> bool {
    hwnd(main).is_some_and(|h| unsafe { IsWindowVisible(h) != 0 && IsIconic(h) == 0 })
}

/// `window` is owned by `main`.
pub fn ride(window: &Window, main: &Window) -> bool {
    let (Some(w), Some(m)) = (hwnd(window), hwnd(main)) else { return false };
    unsafe {
        // Once more with the same number changes nothing.
        SetWindowSubclass(w, Some(minimizing), SUBCLASS, 0);
        let was = GetWindowLongPtrW(w, GWLP_HWNDPARENT);
        if was != m as isize {
            SetWindowLongPtrW(w, GWLP_HWNDPARENT, m as isize);
        }
        was != m as isize
    }
}

pub fn gone(window: &Window) {
    release(window);
}

pub fn away(window: &Window, aside: bool) {
    let Some(w) = hwnd(window) else { return };
    unsafe {
        if aside {
            SetWindowLongPtrW(w, GWLP_HWNDPARENT, 0);
            ShowWindow(w, SW_HIDE);
        } else {
            ShowWindow(w, SW_SHOWNA);
        }
    }
}

pub fn minimized(window: &Window) -> bool {
    hwnd(window).is_some_and(|h| unsafe { IsIconic(h) != 0 })
}

pub fn watch_minimize(_: &Window, back: async_channel::Sender<()>) {
    let _ = BACK.set(back);
}
