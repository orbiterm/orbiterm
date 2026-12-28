//! One app at a time over the same data: a second would take over the first one's terminals and write over its settings and tabs.

use orbiterm_base::paths;
use std::fs::{File, OpenOptions, TryLockError};
use std::sync::OnceLock;
use std::time::Duration;

/// Holds the data folder for as long as this process runs. False: another Orbiterm has it, and on Windows its window came to
/// the front (the Mac starts an app only once by itself).
pub fn only_one() -> bool {
    static HELD: OnceLock<File> = OnceLock::new();
    let pid = paths::data().join("app.pid");
    let Ok(file) = OpenOptions::new().create(true).truncate(false).write(true).open(paths::data().join("app.lock")) else { return true };
    // One that is quitting still ends its terminals: that takes a few seconds.
    for _ in 0..40 {
        match file.try_lock() {
            Err(TryLockError::WouldBlock) => {}
            _ => {
                let _ = paths::write_private(&pid, std::process::id().to_string().as_bytes());
                let _ = HELD.set(file);
                return true;
            }
        }
        #[cfg(windows)]
        if std::fs::read_to_string(&pid).ok().and_then(|p| p.trim().parse().ok()).is_some_and(show) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    false
}

/// The frontmost window of the app that runs as `pid`, to the front. False: it has none now.
#[cfg(windows)]
pub(crate) fn show(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow};
    unsafe extern "system" fn look(window: HWND, found: LPARAM) -> i32 {
        let found = unsafe { &mut *(found as *mut (u32, HWND)) };
        let mut owner = 0;
        unsafe { GetWindowThreadProcessId(window, &mut owner) };
        // Viktoria's overlay and the menus have no title.
        if owner != found.0 || unsafe { IsWindowVisible(window) == 0 || GetWindowTextLengthW(window) == 0 } {
            return 1;
        }
        found.1 = window;
        0
    }
    let mut found: (u32, HWND) = (pid, std::ptr::null_mut());
    unsafe {
        EnumWindows(Some(look), &raw mut found as LPARAM);
        if found.1.is_null() {
            return false;
        }
        if IsIconic(found.1) != 0 {
            ShowWindow(found.1, SW_RESTORE);
        }
        SetForegroundWindow(found.1) != 0
    }
}
