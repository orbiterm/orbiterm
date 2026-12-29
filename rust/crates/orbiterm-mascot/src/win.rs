//! Windows' side of Viktoria: the window she is in, the screens, the windows she walks on, the mouse, and the cursor she sulks at.
//! Everything is in the pixels of the desktop; the program says it knows each screen's scale (its manifest), so the system
//! changes none of the numbers.

use super::place::{Main, Note, Rect, Screen, Win};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromPoint,
};
use windows_sys::Win32::System::Power::{HPOWERNOTIFY, POWERBROADCAST_SETTING, RegisterPowerSettingNotification, UnregisterPowerSettingNotification};
use windows_sys::Win32::System::RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification};
use windows_sys::Win32::System::SystemServices::GUID_CONSOLE_DISPLAY_STATE;
use windows_sys::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use windows_sys::core::BOOL;

// ---------- the system's windows ----------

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

fn style(hwnd: HWND) -> u32 {
    // SAFETY: a plain query.
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 }
}

/// The windows on the screen, front to back.
fn on_screen() -> Vec<HWND> {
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

// ---------- the screens ----------

/// A screen's number: its name (`\\.\DISPLAY1`) stays when its handle changes.
fn number_of(name: &[u16]) -> i64 {
    name.iter().take_while(|c| **c != 0).fold(0xcbf2_9ce4_8422_2325_u64, |h, c| (h ^ u64::from(*c)).wrapping_mul(0x0100_0000_01b3)) as i64
}

fn rect_of(r: RECT) -> Rect {
    Rect { x: f64::from(r.left), y: f64::from(r.top), w: f64::from(r.right - r.left), h: f64::from(r.bottom - r.top) }
}

fn screen(monitor: HMONITOR) -> Option<Screen> {
    // SAFETY: plain queries; the struct says its own size, as the call asks.
    unsafe {
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor, (&raw mut info).cast::<MONITORINFO>()) == 0 {
            return None;
        }
        let (mut dpi, mut down) = (96, 96);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut down);
        Some(Screen {
            id: number_of(&info.szDevice),
            frame: rect_of(info.monitorInfo.rcMonitor),
            visible: rect_of(info.monitorInfo.rcWork),
            scale: f64::from(dpi.max(48)) / 96.0,
        })
    }
}

pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, alive for the whole call.
        unsafe { (*(list as *mut Vec<HMONITOR>)).push(monitor) };
        1
    }
    let mut all: Vec<HMONITOR> = Vec::new();
    // SAFETY: calls `add` before it returns, on this thread.
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(add), (&raw mut all) as LPARAM) };
    all.into_iter().filter_map(screen).collect()
}

/// The main screen's id.
pub fn main_screen() -> Option<i64> {
    // SAFETY: a plain query.
    screen(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) }).map(|s| s.id)
}

// ---------- the mouse ----------

/// Where the cursor is.
pub fn mouse() -> (f64, f64) {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: fills the point. It fails while another desktop (the lock screen) has the input.
    unsafe { GetCursorPos(&mut p) };
    (f64::from(p.x), f64::from(p.y))
}

pub fn button_down() -> bool {
    // SAFETY: a plain query; the top bit is "down now".
    [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(|k| unsafe { GetAsyncKeyState(i32::from(k)) } < 0)
}

/// Puts the cursor there.
pub fn warp(x: f64, y: f64) {
    // SAFETY: a plain call.
    unsafe { SetCursorPos(x.round() as i32, y.round() as i32) };
}

/// Moves and releases of the mouse, anywhere. The cursor is looked at 30 times a second (60 while a button is down): a hook on
/// the system's mouse would sit in the way of every move the user makes.
pub struct Mouse {
    stop: Arc<AtomicBool>,
}

impl Mouse {
    /// `tell` is called when the cursor moved or a button changed, on a thread of its own.
    pub fn new(tell: Arc<dyn Fn() + Send + Sync>) -> Mouse {
        let stop = Arc::new(AtomicBool::new(false));
        let ended = stop.clone();
        std::thread::spawn(move || {
            let mut last = (mouse(), button_down());
            while !ended.load(Ordering::Relaxed) {
                let now = (mouse(), button_down());
                if now != last {
                    last = now;
                    tell();
                }
                std::thread::sleep(Duration::from_millis(if now.1 { 16 } else { 33 }));
            }
        });
        Mouse { stop }
    }
}

impl Drop for Mouse {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

// ---------- the windows she walks on ----------

fn class(hwnd: HWND) -> String {
    let mut name = [0u16; 64];
    // SAFETY: writes at most the length it is given.
    let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..n.max(0) as usize])
}

fn owner(hwnd: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: fills the number.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    pid
}

/// The windows on the screen, front to back: where they are and whose, no titles. Only the ordinary ones: not the desktop, the
/// taskbar, a tool's or a see-through one, none that stays on top of everything, at least 160 x 80 points; never `skip`.
pub fn windows(skip: i64, scale: f64) -> Vec<Win> {
    let me = std::process::id();
    on_screen()
        .into_iter()
        .filter(|w| *w as i64 != skip)
        .filter(|w| {
            let ex = style(*w);
            let tool = ex & WS_EX_TOOLWINDOW != 0 && ex & WS_EX_APPWINDOW == 0;
            !tool && ex & (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST) == 0 && !cloaked(*w)
        })
        .filter(|w| !matches!(class(*w).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"))
        .filter_map(|w| Some(Win { number: w as i64, own: owner(w) == me, rect: rect_of(edge(w)?) }))
        .filter(|w| w.rect.w >= 160.0 * scale && w.rect.h >= 80.0 * scale)
        .take(200)
        .collect()
}

/// Whether a window of Orbiterm's is the one in front.
pub fn app_active() -> bool {
    // SAFETY: a plain query.
    let front = unsafe { GetForegroundWindow() };
    !front.is_null() && owner(front) == std::process::id()
}

/// Windows hides windows, not apps.
pub fn app_hidden() -> bool {
    false
}

/// The window with this handle, as the place on the desktop that the app draws in.
pub fn main_window(handle: usize) -> Option<Main> {
    let hwnd = handle as HWND;
    // SAFETY: plain queries: a handle that is no window any more only fails them.
    unsafe {
        let (mut r, mut at) = (RECT::default(), POINT { x: 0, y: 0 });
        if GetClientRect(hwnd, &mut r) == 0 || ClientToScreen(hwnd, &mut at) == 0 {
            return None;
        }
        let frame = Rect { x: f64::from(at.x), y: f64::from(at.y), w: f64::from(r.right), h: f64::from(r.bottom) };
        let visible = IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 && !cloaked(hwnd);
        Some(Main { frame, number: hwnd as i64, visible, scale: f64::from(GetDpiForWindow(hwnd).max(48)) / 96.0 })
    }
}

// ---------- her window ----------

/// Posted by her window to itself: the keyboard goes back to who had it.
const GIVE_BACK: u32 = WM_APP + 1;
const SUBCLASS: usize = 0x4f56_4b54;

type Tell = Arc<dyn Fn(Note) + Send + Sync>;

/// What the window's extra procedure keeps.
struct State {
    tell: RefCell<Option<Tell>>,
    /// The window that was in front before the cursor came over her.
    front: Cell<HWND>,
    /// Why nobody can see her: the display is off, the computer sleeps, the screen is locked.
    away: Cell<u8>,
}

const DISPLAY_OFF: u8 = 1;
const ASLEEP: u8 = 2;
const LOCKED: u8 = 4;

impl State {
    fn note(&self, note: Note) {
        let tell = self.tell.borrow().clone();
        if let Some(tell) = tell {
            tell(note);
        }
    }

    fn set_away(&self, why: u8, on: bool) {
        let was = self.away.get();
        let now = if on { was | why } else { was & !why };
        self.away.set(now);
        if (was == 0) != (now == 0) {
            self.note(Note::Awake(now == 0));
        }
    }
}

/// Runs before GPUI's own procedure; only listens, except that a click on her never takes the keyboard.
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM, _id: usize, data: usize) -> LRESULT {
    // SAFETY: `data` is the panel's `State`, set with the subclass and taken away before it goes; `l` is what the message's own
    // rules say.
    unsafe {
        let Some(state) = (data as *const State).as_ref() else { return DefSubclassProc(hwnd, msg, w, l) };
        match msg {
            WM_MOUSEACTIVATE => {
                remember_front(hwnd, state);
                return MA_NOACTIVATE as LRESULT;
            }
            // A click that took the keyboard anyway: it goes straight back.
            WM_ACTIVATE if w & 0xffff != WA_INACTIVE as usize => {
                PostMessageW(hwnd, GIVE_BACK, 0, 0);
            }
            GIVE_BACK => {
                let front = state.front.get();
                if !front.is_null() && GetForegroundWindow() == hwnd {
                    SetForegroundWindow(front);
                }
                return 0;
            }
            WM_DPICHANGED | WM_DISPLAYCHANGE => state.note(Note::Screens),
            WM_SETTINGCHANGE if w == SPI_SETWORKAREA as usize => state.note(Note::Screens),
            WM_WTSSESSION_CHANGE if w == WTS_SESSION_LOCK as usize => state.set_away(LOCKED, true),
            WM_WTSSESSION_CHANGE if w == WTS_SESSION_UNLOCK as usize => state.set_away(LOCKED, false),
            WM_POWERBROADCAST => match w as u32 {
                PBT_APMSUSPEND => state.set_away(ASLEEP, true),
                PBT_APMRESUMEAUTOMATIC => state.set_away(ASLEEP, false),
                PBT_POWERSETTINGCHANGE => {
                    // Only the one setting is asked for: 0 off, 1 on, 2 dimmed.
                    if let Some(s) = (l as *const POWERBROADCAST_SETTING).as_ref().filter(|s| s.DataLength >= 1) {
                        state.set_away(DISPLAY_OFF, s.Data[0] == 0);
                    }
                }
                _ => {}
            },
            _ => {}
        }
        DefSubclassProc(hwnd, msg, w, l)
    }
}

/// Keeps which window is in front, unless it is hers.
fn remember_front(hwnd: HWND, state: &State) {
    // SAFETY: a plain query.
    let front = unsafe { GetForegroundWindow() };
    if !front.is_null() && front != hwnd {
        state.front.set(front);
    }
}

/// She is in a GPUI window that never takes the keyboard, on top of the others, see-through, in neither the taskbar nor Alt+Tab,
/// and that lets every click through except where she is.
pub struct Panel {
    hwnd: HWND,
    state: Box<State>,
    through: Cell<bool>,
}

impl Panel {
    /// Makes GPUI's window hers: the system's side of it.
    pub fn of(window: &gpui::Window) -> Option<Panel> {
        let RawWindowHandle::Win32(h) = HasWindowHandle::window_handle(window).ok()?.as_raw() else { return None };
        let hwnd = h.hwnd.get() as HWND;
        let state = Box::new(State { tell: RefCell::new(None), front: Cell::new(null_mut()), away: Cell::new(0) });
        // SAFETY: the extra procedure is taken away in `drop`, before the state goes.
        unsafe {
            let ex = style(hwnd) | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
            SetWindowSubclass(hwnd, Some(procedure), SUBCLASS, (&raw const *state) as usize);
        }
        Some(Panel { hwnd, state, through: Cell::new(true) })
    }

    pub fn frame(&self) -> Rect {
        let mut r = RECT::default();
        // SAFETY: fills the rectangle.
        unsafe { GetWindowRect(self.hwnd, &mut r) };
        rect_of(r)
    }

    /// Over exactly `frame`; true if it had to move.
    pub fn set_frame(&self, frame: Rect) -> bool {
        if self.frame() == frame {
            return false;
        }
        let place = || {
            // SAFETY: a plain call on our window.
            unsafe { SetWindowPos(self.hwnd, null_mut(), frame.x as i32, frame.y as i32, frame.w as i32, frame.h as i32, SWP_NOACTIVATE | SWP_NOZORDER) };
        };
        place();
        // On its first move between screens of different scale the system may size it wrongly: again, once.
        if self.frame() != frame {
            place();
        }
        true
    }

    pub fn show(&self) {
        // For trying her without a window on the screen.
        if std::env::var_os("ORBITERM_HIDDEN").is_some() {
            return;
        }
        // SAFETY: a plain call on our window.
        unsafe { SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
    }

    pub fn hide(&self) {
        // SAFETY: a plain call on our window.
        unsafe { ShowWindow(self.hwnd, SW_HIDE) };
    }

    pub fn number(&self) -> i64 {
        self.hwnd as i64
    }

    pub fn set_click_through(&self, on: bool) {
        if self.through.replace(on) == on {
            return;
        }
        if !on {
            remember_front(self.hwnd, &self.state);
        }
        // Clicks go through a window that is layered and transparent, both; a layered one that takes them is hit by its alpha.
        let (ex, both) = (style(self.hwnd), WS_EX_TRANSPARENT | WS_EX_LAYERED);
        // SAFETY: a plain call on our window.
        unsafe { SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if on { ex | both } else { ex & !both } as isize) };
    }

    /// Whether clicks go through her window now.
    pub fn through(&self) -> bool {
        self.through.get()
    }

    /// How many device pixels are in a point of her window now.
    pub fn backing(&self) -> f64 {
        // SAFETY: a plain query.
        f64::from(unsafe { GetDpiForWindow(self.hwnd) }.max(48)) / 96.0
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        // SAFETY: our window's extra procedure, made in `of`; the window may be gone already, which only makes this fail.
        unsafe { RemoveWindowSubclass(self.hwnd, Some(procedure), SUBCLASS) };
    }
}

// ---------- the system's news ----------

/// Who hears that another window came to the front, and whether it was one of ours last time: the system's callback carries nothing
/// of the caller's.
static FRONT: Mutex<Option<(Tell, bool)>> = Mutex::new(None);

unsafe extern "system" fn front_changed(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    let active = app_active();
    let Ok(mut front) = FRONT.lock() else { return };
    let Some((tell, was)) = front.as_mut() else { return };
    let changed = std::mem::replace(was, active) != active;
    let tell = tell.clone();
    drop(front);
    tell(if changed { Note::Active(active) } else { Note::Front });
}

/// The system's news, for as long as this is kept; the panel must outlive it.
pub struct Notes {
    hwnd: HWND,
    power: HPOWERNOTIFY,
    hook: HWINEVENTHOOK,
}

impl Notes {
    pub fn new(panel: &Panel, tell: Tell) -> Notes {
        *panel.state.tell.borrow_mut() = Some(tell.clone());
        if let Ok(mut front) = FRONT.lock() {
            *front = Some((tell, app_active()));
        }
        // SAFETY: each is undone in `drop`. The hook is called by this thread's own message loop, nothing is put into other programs.
        unsafe {
            WTSRegisterSessionNotification(panel.hwnd, NOTIFY_FOR_THIS_SESSION);
            let power = RegisterPowerSettingNotification(panel.hwnd, &GUID_CONSOLE_DISPLAY_STATE, DEVICE_NOTIFY_WINDOW_HANDLE);
            let hook = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, null_mut(), Some(front_changed), 0, 0, WINEVENT_OUTOFCONTEXT);
            Notes { hwnd: panel.hwnd, power, hook }
        }
    }
}

impl Drop for Notes {
    fn drop(&mut self) {
        // SAFETY: undoes `new`, on the same thread.
        unsafe {
            if !self.hook.is_null() {
                UnhookWinEvent(self.hook);
            }
            if self.power != 0 {
                UnregisterPowerSettingNotification(self.power);
            }
            WTSUnRegisterSessionNotification(self.hwnd);
        }
        if let Ok(mut front) = FRONT.lock() {
            *front = None;
        }
    }
}
