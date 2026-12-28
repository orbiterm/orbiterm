//! Windows' side of the map window: whether it can be seen, and the battery.

use std::ffi::c_void;
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic, IsWindowVisible};

/// What the window shows of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub visible: bool,
    pub focused: bool,
}

/// What the window shows now (`hwnd` is its handle). Fully covered is not told by the system cheaply: only minimised and hidden.
pub fn seen(hwnd: *mut c_void) -> Seen {
    // SAFETY: plain queries about a window handle.
    unsafe { Seen { visible: IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0, focused: GetForegroundWindow() == hwnd } }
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
