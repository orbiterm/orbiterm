//! The Trash (Mac) and the Recycle Bin (Windows): a folder or file goes there, never deleted for good.

use std::path::Path;

/// Sends a file or folder to the Trash. Err is the system's own words.
#[cfg(target_os = "macos")]
pub fn trash(path: &Path) -> Result<(), String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let p = NSString::from_str(&path.to_string_lossy());
    let url = NSURL::fileURLWithPath(&p);
    let fm = NSFileManager::defaultManager();
    fm.trashItemAtURL_resultingItemURL_error(&url, None).map_err(|e| e.localizedDescription().to_string())
}

/// Sends a file or folder to the Recycle Bin. Err is the system's own words ("aborted" when the bin can't take it).
#[cfg(windows)]
pub fn trash(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, SHFILEOPSTRUCTW, SHFileOperationW};
    // The path ends with two nul characters.
    let mut from: Vec<u16> = path.as_os_str().encode_wide().collect();
    from.extend([0, 0]);
    let mut op: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    op.wFunc = FO_DELETE;
    op.pFrom = from.as_ptr();
    op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
    // SAFETY: `op` points at a nul-terminated list that lives through the call.
    let code = unsafe { SHFileOperationW(&mut op) };
    if code != 0 {
        return Err(format!("Recycle Bin error {code:#x}"));
    }
    if op.fAnyOperationsAborted != 0 {
        return Err("aborted".into());
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn trash(_path: &Path) -> Result<(), String> {
    Err("no trash on this system".into())
}
