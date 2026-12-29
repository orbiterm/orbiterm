//! What the system is asked for beside GPUI: a window kept above the others, the Dock's number and bounce, the taskbar's number
//! and flash, the menus the Mac names for its own use, the About box. Hidden runs (`ORBITERM_HIDDEN`) show and bounce nothing.

use gpui::*;

fn hidden() -> bool {
    std::env::var_os("ORBITERM_HIDDEN").is_some()
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::{CStr, CString};

    const FLOATING: isize = 3;
    const NORMAL: isize = 0;
    // NSWindowCollectionBehavior: canJoinAllSpaces, participatesInCycle, fullScreenAuxiliary.
    const ALL_SPACES: usize = 1;
    const CYCLE: usize = 1 << 5;
    const FULL_SCREEN_AUX: usize = 1 << 8;
    const INFORMATIONAL: usize = 10;

    unsafe fn ns_window(window: &Window) -> Option<*mut AnyObject> {
        let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        let own: *mut AnyObject = unsafe { msg_send![h.ns_view.as_ptr().cast::<AnyObject>(), window] };
        (!own.is_null()).then_some(own)
    }

    unsafe fn ns_string(s: &str) -> *mut AnyObject {
        let c = CString::new(s.replace('\0', "")).unwrap_or_default();
        unsafe { msg_send![class!(NSString), stringWithUTF8String: c.as_ptr()] }
    }

    unsafe fn rust_string(s: *mut AnyObject) -> String {
        if s.is_null() {
            return String::new();
        }
        let p: *const std::ffi::c_char = unsafe { msg_send![s, UTF8String] };
        if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() }
    }

    unsafe fn app() -> *mut AnyObject {
        unsafe { msg_send![class!(NSApplication), sharedApplication] }
    }

    /// Above every other app's windows and on every Space, or an ordinary window again.
    pub fn pin(window: &Window, on: bool) {
        if hidden() {
            return;
        }
        unsafe {
            let Some(w) = ns_window(window) else { return };
            let _: () = msg_send![w, setLevel: if on { FLOATING } else { NORMAL }];
            let behaviour = if on { ALL_SPACES | FULL_SCREEN_AUX | CYCLE } else { FULL_SCREEN_AUX | CYCLE };
            let _: () = msg_send![w, setCollectionBehavior: behaviour];
            // A pinned window stays when the app is hidden.
            let _: () = msg_send![w, setCanHide: !on];
        }
    }

    /// The number on the Dock's icon; none takes it off.
    pub fn badge(_: Option<&Window>, n: usize) {
        thread_local!(static LAST: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
        if hidden() || LAST.replace(n) == n {
            return;
        }
        unsafe {
            let tile: *mut AnyObject = msg_send![app(), dockTile];
            let label: *mut AnyObject = if n == 0 { std::ptr::null_mut() } else { ns_string(&n.to_string()) };
            let _: () = msg_send![tile, setBadgeLabel: label];
        }
    }

    /// The Dock's icon jumps once.
    pub fn attend(_: Option<&Window>) {
        if hidden() {
            return;
        }
        unsafe {
            let _: isize = msg_send![app(), requestUserAttention: INFORMATIONAL];
        }
    }

    pub fn stop_attending(_: Option<&Window>) {}

    /// The menus with these names are the Mac's Window and Help menus: the first lists the windows, the second has the search.
    pub fn name_menus(window: &str, help: &str) {
        unsafe {
            let app = app();
            let main: *mut AnyObject = msg_send![app, mainMenu];
            if main.is_null() {
                return;
            }
            let n: isize = msg_send![main, numberOfItems];
            for i in 0..n {
                let item: *mut AnyObject = msg_send![main, itemAtIndex: i];
                let sub: *mut AnyObject = msg_send![item, submenu];
                if item.is_null() || sub.is_null() {
                    continue;
                }
                let title = rust_string(msg_send![item, title]);
                if title == window {
                    let _: () = msg_send![app, setWindowsMenu: sub];
                } else if title == help {
                    let _: () = msg_send![app, setHelpMenu: sub];
                }
            }
        }
    }

    pub fn bring_all_to_front() {
        unsafe {
            let _: () = msg_send![app(), arrangeInFront: std::ptr::null::<AnyObject>()];
        }
    }

    pub fn about(version: &str) {
        unsafe {
            let dict: *mut AnyObject = msg_send![class!(NSMutableDictionary), dictionary];
            for (key, value) in [("ApplicationName", "Orbiterm"), ("ApplicationVersion", version)] {
                let _: () = msg_send![dict, setObject: ns_string(value), forKey: ns_string(key)];
            }
            let _: () = msg_send![app(), activateIgnoringOtherApps: true];
            let _: () = msg_send![app(), orderFrontStandardAboutPanelWithOptions: dict];
        }
    }

    /// Whether the key that is being handled is one held down, sent again.
    pub fn repeats() -> bool {
        const KEY_DOWN: usize = 10;
        unsafe {
            let event: *mut AnyObject = msg_send![app(), currentEvent];
            if event.is_null() {
                return false;
            }
            // Only a key's event can be asked for it.
            let kind: usize = msg_send![event, type];
            kind == KEY_DOWN && msg_send![event, isARepeat]
        }
    }

    /// Whether the left mouse button is down, anywhere.
    pub fn left_down() -> bool {
        let pressed: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
        pressed & 1 != 0
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Pair(f64, f64);
    unsafe impl objc2::encode::Encode for Pair {
        const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect(Pair, Pair);
    unsafe impl objc2::encode::Encode for Rect {
        const ENCODING: objc2::encode::Encoding = objc2::encode::Encoding::Struct("CGRect", &[Pair::ENCODING, Pair::ENCODING]);
    }

    /// How high the first display is: the Mac's places count up from its bottom, GPUI's down from its top.
    fn high() -> Option<f64> {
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

    /// Where the pointer is, in the points GPUI uses for the screen (y down from the top of the first display).
    pub fn pointer() -> Option<Point<Pixels>> {
        let at: Pair = unsafe { msg_send![class!(NSEvent), mouseLocation] };
        Some(point(px(at.0 as f32), px((high()? - at.1) as f32)))
    }

    /// `window.bounds()` counts from the display the window is on, this from the first one, on whichever it is.
    pub fn place(window: &Window) -> Option<Bounds<Pixels>> {
        let frame: Rect = unsafe { msg_send![ns_window(window)?, frame] };
        let (at, size_of) = (frame.0, frame.1);
        Some(Bounds::new(point(px(at.0 as f32), px((high()? - at.1 - size_of.1) as f32)), size(px(size_of.0 as f32), px(size_of.1 as f32))))
    }

    /// The displays, counted as `place` counts.
    pub fn screens() -> Option<Vec<Bounds<Pixels>>> {
        let high = high()?;
        let screens: *mut AnyObject = unsafe { msg_send![class!(NSScreen), screens] };
        let count: usize = unsafe { msg_send![screens, count] };
        let one = |i: usize| {
            let frame: Rect = unsafe {
                let screen: *mut AnyObject = msg_send![screens, objectAtIndex: i];
                msg_send![screen, frame]
            };
            let (at, size_of) = (frame.0, frame.1);
            Bounds::new(point(px(at.0 as f32), px((high - at.1 - size_of.1) as f32)), size(px(size_of.0 as f32), px(size_of.1 as f32)))
        };
        Some((0..count).map(one).collect())
    }

    pub fn number(window: &Window) -> Option<isize> {
        unsafe { Some(msg_send![ns_window(window)?, windowNumber]) }
    }

    /// The number of the window seen at a place of the screen, ours or another app's, as if this one weren't there: a pinned
    /// one lies over it, not under.
    pub fn below(window: &Window, at: Point<Pixels>) -> Option<isize> {
        let (own, at) = (number(window)?, Pair(f64::from(at.x), high()? - f64::from(at.y)));
        let seen = |under: isize| -> isize { unsafe { msg_send![class!(NSWindow), windowNumberAtPoint: at, belowWindowWithWindowNumber: under] } };
        let first = seen(0);
        Some(if first == own { seen(own) } else { first }).filter(|n| *n > 0)
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::cell::RefCell;
    use std::ffi::c_void;
    use orbiterm_web::native_win::{cloaked, edge, on_screen, style};
    use windows_sys::Win32::Foundation::{HWND, POINT};
    use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
    use windows_sys::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON, VK_SHIFT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyIcon, FLASHW_STOP, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetCursorPos, GetSystemMetrics, HICON, HWND_NOTOPMOST, HWND_TOPMOST, ICONINFO,
        IsWindow, SM_SWAPBUTTON, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos, WS_EX_TRANSPARENT,
    };
    use windows_sys::core::GUID;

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

    // ITaskbarList3, called through its table: slots 2 (Release), 3 (HrInit) and 18 (SetOverlayIcon).
    const CLSID_TASKBAR_LIST: GUID = GUID { data1: 0x56fdf344, data2: 0xfd6d, data3: 0x11d0, data4: [0x95, 0x8a, 0x00, 0x60, 0x97, 0xc9, 0xc0, 0x90] };
    const IID_TASKBAR_LIST3: GUID = GUID { data1: 0xea1afb91, data2: 0x9e28, data3: 0x4b86, data4: [0x90, 0xe9, 0x9e, 0x9f, 0x8a, 0x5e, 0xef, 0xaf] };

    struct Taskbar(*mut *const usize);

    thread_local! {
        static TASKBAR: RefCell<Option<Taskbar>> = const { RefCell::new(None) };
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
                (init(out) >= 0).then_some(this)
            }
        }

        fn overlay(&self, window: HWND, icon: HICON, text: &str) -> bool {
            unsafe {
                let set: unsafe extern "system" fn(*mut c_void, HWND, HICON, *const u16) -> i32 = std::mem::transmute(*(*self.0).add(18));
                set(self.0.cast(), window, icon, wide(text).as_ptr()) >= 0
            }
        }
    }

    impl Drop for Taskbar {
        fn drop(&mut self) {
            unsafe {
                let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*(*self.0).add(2));
                release(self.0.cast());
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
            let mut t = t.borrow_mut();
            if t.is_none() {
                *t = Taskbar::make();
            }
            let Some(list) = t.as_ref() else { return false };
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
            c.retain(|(w, _)| (*w != h as isize || !done) && unsafe { IsWindow(*w as HWND) } != 0);
            if done && n > 0 {
                c.push((h as isize, n.min(10)));
            }
        });
    }

    /// The window's taskbar button flashes until the window has the keys.
    pub fn attend(window: Option<&Window>) {
        flash(window, FLASHW_TRAY | FLASHW_TIMERNOFG);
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

    /// The window seen at a place of the screen (in the points of `window`) as if this one weren't there, ours or another app's.
    pub fn below(window: &Window, at: Point<Pixels>) -> Option<isize> {
        let (own, scale) = (hwnd(window)?, window.scale_factor());
        let (x, y) = ((f32::from(at.x) * scale) as i32, (f32::from(at.y) * scale) as i32);
        let hit = |h: HWND| style(h) & WS_EX_TRANSPARENT == 0 && !cloaked(h) && edge(h).is_some_and(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y));
        on_screen().into_iter().find(|h| *h != own && hit(*h)).map(|h| h as isize)
    }

    /// Where the pointer is, in the points GPUI uses for the screen. Physical pixels over the scale of the display it is on.
    pub fn pointer(scale: f32) -> Option<Point<Pixels>> {
        let mut at = POINT { x: 0, y: 0 };
        (unsafe { GetCursorPos(&mut at) } != 0).then(|| point(px(at.x as f32 / scale), px(at.y as f32 / scale)))
    }
}

/// A window above every other app's, or an ordinary one again.
pub fn pin(window: &Window, on: bool) {
    system::pin(window, on);
}

/// How many chats need the user: the Dock's icon (the Mac), the number on the taskbar button of `window` (Windows).
pub fn badge(window: Option<&Window>, n: usize) {
    #[cfg(target_os = "macos")]
    system::badge(window, n);
    #[cfg(windows)]
    system::badge(window, n, &orbiterm_base::tp("window.badge.waiting", &[("count", &n.to_string())]));
}

/// Calls the user once: the Dock's icon jumps, the taskbar button of `window` flashes until it has the keys.
pub fn attend(window: Option<&Window>) {
    system::attend(window);
}

/// The user came back: what flashes stops.
pub fn stop_attending(window: Option<&Window>) {
    system::stop_attending(window);
}

/// After the menus were set: the Mac's own names for two of them.
pub fn name_menus(window: &str, help: &str) {
    #[cfg(target_os = "macos")]
    system::name_menus(window, help);
    #[cfg(not(target_os = "macos"))]
    let _ = (window, help);
}

pub fn bring_all_to_front() {
    system::bring_all_to_front();
}

#[cfg(target_os = "macos")]
pub fn about() {
    system::about(crate::server::VERSION);
}

/// Whether the key that is being handled is one held down, sent again.
#[cfg(target_os = "macos")]
pub fn repeats() -> bool {
    system::repeats()
}

/// Whether the left button is down, wherever the pointer is.
pub fn left_down() -> bool {
    system::left_down()
}

/// Whether Shift is down. While Windows moves a window the keys don't come to it, so the keyboard is asked.
pub fn shift_down(window: &Window) -> bool {
    #[cfg(windows)]
    if system::shift_down() {
        return true;
    }
    window.modifiers().shift
}

/// Where a window is, in the points GPUI opens windows by, whichever display it is on.
pub fn place(window: &Window) -> Bounds<Pixels> {
    #[cfg(target_os = "macos")]
    if let Some(b) = system::place(window) {
        return b;
    }
    window.bounds()
}

/// Where a window goes back to when it is neither maximised nor full screen, counted as `place` counts, and which of them it is.
pub fn kept_place(window: &Window) -> WindowBounds {
    let shift = place(window).origin - window.bounds().origin;
    let moved = |b: Bounds<Pixels>| Bounds::new(b.origin + shift, b.size);
    match window.window_bounds() {
        WindowBounds::Windowed(b) => WindowBounds::Windowed(moved(b)),
        WindowBounds::Maximized(b) => WindowBounds::Maximized(moved(b)),
        WindowBounds::Fullscreen(b) => WindowBounds::Fullscreen(moved(b)),
    }
}

/// The displays, counted as `place` counts.
pub fn screens(cx: &App) -> Vec<Bounds<Pixels>> {
    #[cfg(target_os = "macos")]
    if let Some(all) = system::screens() {
        return all;
    }
    cx.displays().iter().map(|d| d.bounds()).collect()
}

/// What the system knows a window by.
pub fn number(window: &Window) -> Option<isize> {
    system::number(window)
}

/// The number of the window seen at a place of the screen, ours or another app's, as if this one weren't there.
pub fn below(window: &Window, at: Point<Pixels>) -> Option<isize> {
    system::below(window, at)
}

/// The pointer in the screen's points as GPUI has them.
pub fn pointer(window: &Window) -> Option<Point<Pixels>> {
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        system::pointer()
    }
    #[cfg(windows)]
    {
        system::pointer(window.scale_factor())
    }
}
