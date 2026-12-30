//! The number on a window's taskbar button, drawn as a small icon.

use super::{hidden, hwnd, wide};
use gpui::Window;
use std::cell::{OnceCell, RefCell};
use std::ffi::c_void;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, DestroyIcon, HICON, ICONINFO, IsWindow};
use windows_sys::core::GUID;

// ITaskbarList3, called through its table: slots 2 (Release), 3 (HrInit) and 18 (SetOverlayIcon).
const CLSID_TASKBAR_LIST: GUID = GUID { data1: 0x56fdf344, data2: 0xfd6d, data3: 0x11d0, data4: [0x95, 0x8a, 0x00, 0x60, 0x97, 0xc9, 0xc0, 0x90] };
const IID_TASKBAR_LIST3: GUID = GUID { data1: 0xea1afb91, data2: 0x9e28, data3: 0x4b86, data4: [0x90, 0xe9, 0x9e, 0x9f, 0x8a, 0x5e, 0xef, 0xaf] };

/// Never let go of: when the process ends COM is closed before a thread's own things are dropped.
struct Taskbar(*mut *const usize);

thread_local! {
    static TASKBAR: OnceCell<Taskbar> = const { OnceCell::new() };
    /// The windows that carry a number now, and which one.
    static CARRYING: RefCell<Vec<(isize, usize)>> = const { RefCell::new(Vec::new()) };
}

impl Taskbar {
    fn make() -> Option<Taskbar> {
        unsafe {
            let mut out: *mut c_void = std::ptr::null_mut();
            if CoCreateInstance(&CLSID_TASKBAR_LIST, std::ptr::null_mut(), CLSCTX_INPROC_SERVER, &IID_TASKBAR_LIST3, &mut out) < 0 || out.is_null() {
                return None;
            }
            let this = Taskbar(out.cast());
            let init: unsafe extern "system" fn(*mut c_void) -> i32 = std::mem::transmute(*(*this.0).add(3));
            if init(out) >= 0 {
                return Some(this);
            }
            let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*(*this.0).add(2));
            release(out);
            None
        }
    }

    fn overlay(&self, window: HWND, icon: HICON, text: &str) -> bool {
        unsafe {
            let set: unsafe extern "system" fn(*mut c_void, HWND, HICON, *const u16) -> i32 = std::mem::transmute(*(*self.0).add(18));
            set(self.0.cast(), window, icon, wide(text).as_ptr()) >= 0
        }
    }
}

/// A 5 by 7 picture of each digit and of the plus, one row to a byte.
const GLYPHS: [[u8; 7]; 11] = [
    [0x0e, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0e],
    [0x04, 0x0c, 0x04, 0x04, 0x04, 0x04, 0x0e],
    [0x0e, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1f],
    [0x1f, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0e],
    [0x02, 0x06, 0x0a, 0x12, 0x1f, 0x02, 0x02],
    [0x1f, 0x10, 0x1e, 0x01, 0x01, 0x11, 0x0e],
    [0x06, 0x08, 0x10, 0x1e, 0x11, 0x11, 0x0e],
    [0x1f, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    [0x0e, 0x11, 0x11, 0x0e, 0x11, 0x11, 0x0e],
    [0x0e, 0x11, 0x11, 0x0f, 0x01, 0x02, 0x0c],
    [0x00, 0x04, 0x04, 0x1f, 0x04, 0x04, 0x00],
];

/// The red disc with the number in white (9+ for ten and more), 32 by 32, as an icon.
fn icon_of(label: &str) -> Option<HICON> {
    const N: usize = 32;
    let mut px = vec![0u8; N * N * 4];
    let (r, red) = (16.0f32, [0x4d, 0x48, 0xe5]);
    for y in 0..N {
        for x in 0..N {
            let d = ((x as f32 + 0.5 - r).powi(2) + (y as f32 + 0.5 - r).powi(2)).sqrt();
            let a = (r - d + 0.5).clamp(0.0, 1.0);
            let at = (y * N + x) * 4;
            px[at..at + 4].copy_from_slice(&[red[0], red[1], red[2], (a * 255.0) as u8]);
        }
    }
    let glyphs: Vec<usize> = label.chars().map(|c| c.to_digit(10).map_or(10, |d| d as usize)).collect();
    let scale = if glyphs.len() > 1 { 2 } else { 3 };
    let width = glyphs.len() * 5 * scale + (glyphs.len() - 1) * scale;
    let (left, top) = ((N - width) / 2, (N - 7 * scale) / 2);
    for (i, g) in glyphs.iter().enumerate() {
        for (row, bits) in GLYPHS[*g].iter().enumerate() {
            for col in 0..5 {
                if bits >> (4 - col) & 1 == 1 {
                    for (dy, dx) in (0..scale).flat_map(|dy| (0..scale).map(move |dx| (dy, dx))) {
                        let (x, y) = (left + i * 6 * scale + col * scale + dx, top + row * scale + dy);
                        let at = (y * N + x) * 4;
                        px[at..at + 4].copy_from_slice(&[255, 255, 255, 255]);
                    }
                }
            }
        }
    }
    unsafe {
        let color = CreateBitmap(N as i32, N as i32, 1, 32, px.as_ptr().cast());
        let mask = CreateBitmap(N as i32, N as i32, 1, 1, vec![0u8; N * N / 8].as_ptr().cast());
        let info = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&info);
        DeleteObject(color.cast());
        DeleteObject(mask.cast());
        (!icon.is_null()).then_some(icon)
    }
}

/// The number on the window's taskbar button; none takes it off. `text` is read out for it.
pub fn badge(window: Option<&Window>, n: usize, text: &str) {
    if hidden() {
        return;
    }
    let Some(h) = window.and_then(hwnd) else { return };
    let now = CARRYING.with(|c| c.borrow().iter().find(|(w, _)| *w == h as isize).map_or(0, |(_, shown)| *shown));
    if now == n.min(10) {
        return;
    }
    let done = TASKBAR.with(|t| {
        // Not lent out while it asks Explorer: a message that comes in meanwhile may ask for a number too.
        if t.get().is_none()
            && let Some(made) = Taskbar::make()
        {
            let _ = t.set(made);
        }
        let Some(list) = t.get() else { return false };
        if n == 0 {
            return list.overlay(h, std::ptr::null_mut(), "");
        }
        let Some(icon) = icon_of(&if n > 9 { "9+".to_owned() } else { n.to_string() }) else { return false };
        let ok = list.overlay(h, icon, text);
        unsafe { DestroyIcon(icon) };
        ok
    });
    // The button may not exist yet: the next state asks again.
    CARRYING.with(|c| {
        let mut c = c.borrow_mut();
        // A window that is hidden has no button to take it off from, and gets a new one without it.
        c.retain(|(w, _)| (*w != h as isize || !(done || n == 0)) && unsafe { IsWindow(*w as HWND) } != 0);
        if done && n > 0 {
            c.push((h as isize, n.min(10)));
        }
    });
}
