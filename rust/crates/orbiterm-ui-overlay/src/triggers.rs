//! What opens the Ring besides its keys, anywhere in the app's windows: on the Mac a four-finger (or three-finger, or no)
//! click of the trackpad and the mouse button set for it (Touch.swift, AppDelegate.installMonitors), on Windows the middle
//! button with Ctrl, alone, or not at all (preload.js). The press goes to nothing else.

use gpui::*;

/// A press that opens the Ring: the window it was in (NSWindow / HWND) and where, in its own coordinates.
struct Press {
    window: usize,
    at: Point<Pixels>,
}

/// Starts them, once, on the main thread. The Ring opens at the pointer, in the window that was pressed.
pub fn start_triggers(cx: &mut App) {
    let (tx, rx) = async_channel::unbounded::<Press>();
    sys::start(tx);
    cx.spawn(async move |cx| {
        while let Ok(press) = rx.recv().await {
            cx.update(|cx| open(press, cx));
        }
    })
    .detach();
}

/// The app is in front, or not: the trackpad is listened to only while it is.
pub(crate) fn set_active(on: bool) {
    sys::set_active(on);
}

fn open(press: Press, cx: &mut App) {
    // The Ring lies in a window: one too small for it (a friend's chat, a notice) hands it to the app's own in front.
    let fits = |s: Size<Pixels>| s.width >= px(340.0) && s.height >= px(360.0);
    let mut spare = None;
    for w in cx.windows() {
        let seen = w.update(cx, |_, window, cx| {
            let (it, size) = (sys::native(window) == Some(press.window), window.viewport_size());
            if it && fits(size) {
                crate::open_ring(press.at, window, cx);
            }
            (it, fits(size), window.is_window_active())
        });
        match seen {
            Ok((true, true, _)) => return,
            Ok((false, true, active)) if active || spare.is_none() => spare = Some(w),
            _ => {}
        }
    }
    if let Some(w) = spare {
        let _ = w.update(cx, |_, window, cx| {
            window.activate_window();
            let size = window.viewport_size();
            crate::open_ring(point(size.width / 2.0, size.height / 2.0), window, cx);
        });
    }
}

#[cfg(target_os = "macos")]
mod sys {
    use super::Press;
    use block2::RcBlock;
    use gpui::{Window, point, px};
    use objc2::encode::{Encode, Encoding};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use orbiterm_model::shortcuts::{KeyPress, Shortcuts};
    use parking_lot::Mutex;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::ffi::{c_char, c_void};
    use std::sync::LazyLock;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
    use std::time::{Duration, Instant};

    /// What the trackpad says (Touch.swift): how many fingers are on it, when four last were, when three that came down
    /// together last were, and when each finger there now first touched it.
    static FINGERS: AtomicI32 = AtomicI32::new(0);
    static TOUCH: LazyLock<Mutex<Touch>> = LazyLock::new(Mutex::default);
    static ACTIVE: AtomicBool = AtomicBool::new(true);

    #[derive(Default)]
    struct Touch {
        four: Option<Instant>,
        three: Option<Instant>,
        seen: Vec<(i32, Instant)>,
    }

    /// Fingers that came down within this of each other: a click with three fingers, not a resting hand plus two.
    const TOGETHER: Duration = Duration::from_millis(150);
    /// Fingers lifted this lately still count as down.
    const JUST: Duration = Duration::from_millis(250);

    extern "C" fn contact(_: *mut c_void, touches: *const u8, fingers: i32, _: f64, _: i32) -> i32 {
        FINGERS.store(fingers, Ordering::Relaxed);
        let now = Instant::now();
        let mut t = TOUCH.lock();
        if fingers >= 4 {
            t.four = Some(now);
        }
        if touches.is_null() || fingers <= 0 {
            t.seen.clear();
            return 0;
        }
        // An MTTouch is 96 bytes; its identifier (the finger's id while it stays down) sits at byte 16.
        let ids: Vec<i32> = (0..fingers.min(16) as usize).map(|i| unsafe { touches.add(i * 96 + 16).cast::<i32>().read_unaligned() }).collect();
        t.seen.retain(|s| ids.contains(&s.0));
        for id in ids {
            if !t.seen.iter().any(|s| s.0 == id) {
                t.seen.push((id, now));
            }
        }
        // The three newest came down together; anything older is a resting thumb or palm.
        let mut times: Vec<Instant> = t.seen.iter().map(|s| s.1).collect();
        times.sort_unstable_by(|a, b| b.cmp(a));
        if times.len() >= 3 && times[0] - times[2] <= TOGETHER {
            t.three = Some(now);
        }
        0
    }

    type Contact = extern "C" fn(*mut c_void, *const u8, i32, f64, i32) -> i32;

    /// The private MultitouchSupport framework, loaded at run time: without it only the keys and the mouse open the Ring.
    struct Lib {
        list: extern "C" fn() -> *const c_void,
        register: extern "C" fn(*mut c_void, Contact),
        start: extern "C" fn(*mut c_void, i32),
        stop: Option<extern "C" fn(*mut c_void)>,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFArrayGetCount(a: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(a: *const c_void, i: isize) -> *mut c_void;
    }

    static LIB: LazyLock<Option<Lib>> = LazyLock::new(|| unsafe {
        let path = c"/System/Library/PrivateFrameworks/MultitouchSupport.framework/MultitouchSupport";
        let lib = libc::dlopen(path.as_ptr(), libc::RTLD_NOW);
        if lib.is_null() {
            return None;
        }
        let sym = |name: &std::ffi::CStr| Some(libc::dlsym(lib, name.as_ptr() as *const c_char)).filter(|p| !p.is_null());
        Some(Lib {
            list: std::mem::transmute::<*mut c_void, extern "C" fn() -> *const c_void>(sym(c"MTDeviceCreateList")?),
            register: std::mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, Contact)>(sym(c"MTRegisterContactFrameCallback")?),
            start: std::mem::transmute::<*mut c_void, extern "C" fn(*mut c_void, i32)>(sym(c"MTDeviceStart")?),
            stop: sym(c"MTDeviceStop").map(|p| std::mem::transmute::<*mut c_void, extern "C" fn(*mut c_void)>(p)),
        })
    });

    /// The trackpads (a CFArray kept for good: a device let go while its thread still calls back would crash), and whether they are
    /// listened to now.
    struct Devices {
        list: usize,
        on: bool,
    }
    static DEVICES: Mutex<Devices> = Mutex::new(Devices { list: 0, on: false });

    /// Listens to every trackpad there is, or to none: only while the app is in front and the setting wants a click.
    fn listen(on: bool) {
        let mut devices = DEVICES.lock();
        let on = on && Shortcuts::ring_fingers() > 0;
        if on == devices.on {
            return;
        }
        let Some(lib) = LIB.as_ref() else { return };
        let new = devices.list == 0;
        if new {
            devices.list = (lib.list)() as usize;
        }
        let list = devices.list as *const c_void;
        if list.is_null() {
            return;
        }
        for i in 0..unsafe { CFArrayGetCount(list) } {
            let device = unsafe { CFArrayGetValueAtIndex(list, i) };
            if device.is_null() {
                continue;
            }
            if on {
                if new {
                    (lib.register)(device, contact);
                }
                (lib.start)(device, 0);
            } else if let Some(stop) = lib.stop {
                stop(device);
            }
        }
        devices.on = on;
        if !on {
            FINGERS.store(0, Ordering::Relaxed);
        }
    }

    /// The trackpads there are now: after sleep the ones known say nothing more.
    fn again() {
        listen(false);
        DEVICES.lock().list = 0;
        listen(ACTIVE.load(Ordering::Relaxed));
    }

    pub fn set_active(on: bool) {
        ACTIVE.store(on, Ordering::Relaxed);
        if STARTED.load(Ordering::Relaxed) {
            listen(on);
        }
    }

    fn fingers_open() -> bool {
        let lately = |at: Option<Instant>| at.is_some_and(|at| at.elapsed() < JUST);
        match Shortcuts::ring_fingers() {
            3 => lately(TOUCH.lock().three),
            4 => FINGERS.load(Ordering::Relaxed) >= 4 || lately(TOUCH.lock().four),
            _ => false,
        }
    }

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

    pub fn native(window: &Window) -> Option<usize> {
        let RawWindowHandle::AppKit(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        let own: *mut AnyObject = unsafe { msg_send![h.ns_view.as_ptr().cast::<AnyObject>(), window] };
        (!own.is_null()).then_some(own as usize)
    }

    static STARTED: AtomicBool = AtomicBool::new(false);
    const LEFT: usize = 1;
    const RIGHT: usize = 3;
    const OTHER: usize = 25;

    pub fn start(tx: async_channel::Sender<Press>) {
        if STARTED.swap(true, Ordering::Relaxed) {
            return;
        }
        listen(ACTIVE.load(Ordering::Relaxed));
        // With two-finger secondary click on, a click with four is a right click: caught before any menu.
        let press = RcBlock::new(move |event: *mut AnyObject| -> *mut AnyObject {
            unsafe {
                let kind: usize = msg_send![event, type];
                let opens = if kind == OTHER {
                    let (flags, button): (usize, isize) = (msg_send![event, modifierFlags], msg_send![event, buttonNumber]);
                    let held = |bit: usize| flags & (1 << bit) != 0;
                    let keys = KeyPress { key: String::new(), shift: held(17), ctrl: held(18), alt: held(19), meta: held(20) };
                    Shortcuts::default().wheel_opens(button as u32, &keys, false)
                } else {
                    // The setting may have changed since: the next click finds the trackpad listened to, or not.
                    listen(ACTIVE.load(Ordering::Relaxed));
                    fingers_open()
                };
                let window: *mut AnyObject = msg_send![event, window];
                if !opens || window.is_null() || Shortcuts::recording() {
                    return event;
                }
                let at: Pair = msg_send![event, locationInWindow];
                let view: *mut AnyObject = msg_send![window, contentView];
                let frame: Rect = msg_send![view, frame];
                let _ = tx.try_send(Press { window: window as usize, at: point(px(at.0 as f32), px((frame.1.1 - at.1) as f32)) });
                std::ptr::null_mut()
            }
        });
        let mask: u64 = 1 << LEFT | 1 << RIGHT | 1 << OTHER;
        // Kept for as long as the app runs.
        unsafe {
            let monitor: *mut AnyObject = msg_send![class!(NSEvent), addLocalMonitorForEventsMatchingMask: mask, handler: &*press];
            if !monitor.is_null() {
                let _: *mut AnyObject = msg_send![monitor, retain];
            }
        }
        std::mem::forget(press);
        let woke = RcBlock::new(|_: *mut AnyObject| again());
        unsafe {
            let name: *mut AnyObject = msg_send![class!(NSString), stringWithUTF8String: c"NSWorkspaceDidWakeNotification".as_ptr()];
            let space: *mut AnyObject = msg_send![class!(NSWorkspace), sharedWorkspace];
            let center: *mut AnyObject = msg_send![space, notificationCenter];
            let main: *mut AnyObject = msg_send![class!(NSOperationQueue), mainQueue];
            let nothing = std::ptr::null_mut::<AnyObject>();
            let _: *mut AnyObject = msg_send![center, addObserverForName: name, object: nothing, queue: main, usingBlock: &*woke];
        }
        std::mem::forget(woke);
    }
}

#[cfg(windows)]
mod sys {
    use super::Press;
    use gpui::{Window, point, px};
    use orbiterm_model::shortcuts::Shortcuts;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::cell::{Cell, OnceCell};
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GA_ROOT, GetAncestor, HC_ACTION, MOUSEHOOKSTRUCT, SetWindowsHookExW, WH_MOUSE, WM_MBUTTONDBLCLK, WM_MBUTTONDOWN, WM_MBUTTONUP,
    };

    thread_local! {
        static TX: OnceCell<async_channel::Sender<Press>> = const { OnceCell::new() };
        /// The press was the Ring's: its release goes to nothing either.
        static OURS: Cell<bool> = const { Cell::new(false) };
    }

    pub fn set_active(_: bool) {}

    pub fn native(window: &Window) -> Option<usize> {
        let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        Some(h.hwnd.get() as usize)
    }

    unsafe extern "system" fn mouse(code: i32, message: WPARAM, info: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            match message as u32 {
                WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => {
                    let opens = match Shortcuts::ring_mouse().as_str() {
                        "ctrl" => (unsafe { GetKeyState(VK_CONTROL.into()) }) < 0,
                        "plain" => true,
                        _ => false,
                    };
                    let opens = opens && !Shortcuts::recording();
                    OURS.set(opens);
                    if opens {
                        let m = unsafe { &*(info as *const MOUSEHOOKSTRUCT) };
                        let window = unsafe { GetAncestor(m.hwnd, GA_ROOT) };
                        let mut p: POINT = m.pt;
                        unsafe { ScreenToClient(window, &mut p) };
                        let scale = unsafe { GetDpiForWindow(window) }.max(96) as f32 / 96.0;
                        let press = Press { window: window as usize, at: point(px(p.x as f32 / scale), px(p.y as f32 / scale)) };
                        TX.with(|tx| tx.get().map(|tx| tx.try_send(press).is_ok()));
                        return 1;
                    }
                }
                WM_MBUTTONUP if OURS.replace(false) => return 1,
                _ => {}
            }
        }
        unsafe { CallNextHookEx(std::ptr::null_mut(), code, message, info) }
    }

    pub fn start(tx: async_channel::Sender<Press>) {
        if TX.with(|t| t.set(tx)).is_ok() {
            unsafe { SetWindowsHookExW(WH_MOUSE, Some(mouse), std::ptr::null_mut(), GetCurrentThreadId()) };
        }
    }
}
