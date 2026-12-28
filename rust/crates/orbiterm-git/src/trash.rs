//! The Trash (Mac) and the Recycle Bin (Windows): a folder or file goes there, never deleted for good.

use std::path::Path;

/// Why something isn't in the Trash.
#[derive(Debug, Clone)]
pub struct TrashError {
    /// The system's own words ("aborted" when the Recycle Bin can't take it).
    pub said: String,
    /// Its disk has no Trash.
    pub no_trash: bool,
}

/// Sends a file or folder to the Trash.
#[cfg(target_os = "macos")]
pub fn trash(path: &Path) -> Result<(), TrashError> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let Some(p) = path.to_str() else { return Err(TrashError { said: "not a UTF-8 path".into(), no_trash: false }) };
    let url = NSURL::fileURLWithPath(&NSString::from_str(p));
    NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error(&url, None).map_err(|e| {
        // NSFeatureUnsupportedError, NSFileWriteUnsupportedSchemeError
        TrashError { said: e.localizedDescription().to_string(), no_trash: matches!(e.code(), 3328 | 518) }
    })
}

/// Sends a file or folder to the Recycle Bin, the way Electron's `shell.trashItem` does: the shell says of each item whether
/// it can be recycled, and one that can't (a share, a stick, too big, a bin switched off) stops the delete instead of being
/// deleted for good.
#[cfg(windows)]
pub fn trash(path: &Path) -> Result<(), TrashError> {
    let path = path.to_path_buf();
    // A thread of its own: the shell needs COM set up its way, and the caller's thread may have it another.
    std::thread::spawn(move || recycle::item(&path)).join().unwrap_or_else(|_| Err(TrashError { said: "the shell failed".into(), no_trash: false }))
}

#[cfg(windows)]
mod recycle {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Foundation::E_ABORT;
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{
        FOF_ALLOWUNDO, FOF_NO_UI, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl, IShellItem, SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
    };
    use windows::core::{HRESULT, PCWSTR, Ref, Result, implement};

    use super::TrashError;

    /// COPYENGINE_E_USER_CANCELLED: what the shell answers when the object below stops it.
    const STOPPED: HRESULT = HRESULT(0x8027_0000_u32 as i32);

    pub fn item(path: &Path) -> std::result::Result<(), TrashError> {
        // The shell takes backslashes only.
        let wide: Vec<u16> = path.as_os_str().encode_wide().map(|c| if c == u16::from(b'/') { u16::from(b'\\') } else { c }).chain([0]).collect();
        // SAFETY: COM is set up on this thread before its first use and let go after the last object is dropped in `delete`.
        let done = unsafe {
            let up = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let done = if up.is_ok() { delete(&wide) } else { Err(up.into()) };
            if up.is_ok() {
                CoUninitialize();
            }
            done
        };
        match done {
            Ok(false) => Ok(()),
            Ok(true) => Err(TrashError { said: "aborted".into(), no_trash: false }),
            Err(e) if [E_ABORT, STOPPED].contains(&e.code()) => Err(TrashError { said: "aborted".into(), no_trash: false }),
            Err(e) => Err(TrashError { said: e.message(), no_trash: false }),
        }
    }

    /// Whether the shell stopped part of it.
    ///
    /// # Safety
    /// COM is set up on this thread, and `wide` ends with a nul.
    unsafe fn delete(wide: &[u16]) -> Result<bool> {
        unsafe {
            let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            op.SetOperationFlags(FOF_ALLOWUNDO | FOF_NO_UI | FOFX_RECYCLEONDELETE)?;
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)?;
            let only_recycle: IFileOperationProgressSink = OnlyRecycle.into();
            op.DeleteItem(&item, &only_recycle)?;
            op.PerformOperations()?;
            Ok(op.GetAnyOperationsAborted()?.as_bool())
        }
    }

    #[implement(IFileOperationProgressSink)]
    struct OnlyRecycle;

    impl IFileOperationProgressSink_Impl for OnlyRecycle_Impl {
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 { Err(E_ABORT.into()) } else { Ok(()) }
        }
        fn StartOperations(&self) -> Result<()> {
            Ok(())
        }
        fn FinishOperations(&self, _: HRESULT) -> Result<()> {
            Ok(())
        }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
            Ok(())
        }
        fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
            Ok(())
        }
        fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
            Ok(())
        }
        fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
            Ok(())
        }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> {
            Ok(())
        }
        fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> {
            Ok(())
        }
        fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> {
            Ok(())
        }
        fn ResetTimer(&self) -> Result<()> {
            Ok(())
        }
        fn PauseTimer(&self) -> Result<()> {
            Ok(())
        }
        fn ResumeTimer(&self) -> Result<()> {
            Ok(())
        }
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn trash(_path: &Path) -> Result<(), TrashError> {
    Err(TrashError { said: String::new(), no_trash: true })
}
