//! A copy out of an env file: a secret. It is put on the clipboard with the marks clipboard managers and the system's own
//! clipboard history know, so that they leave it out.

use gpui::App;

#[cfg(target_os = "macos")]
pub fn copy(text: &str, _: &mut App) {
    use objc2::rc::{Allocated, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    const UTF8: usize = 4;
    let string = |s: &str| -> Option<Retained<AnyObject>> {
        // SAFETY: the bytes are read before the call returns, and are UTF-8.
        unsafe {
            let new: Allocated<AnyObject> = msg_send![class!(NSString), alloc];
            msg_send![new, initWithBytes: s.as_ptr().cast::<std::ffi::c_void>(), length: s.len(), encoding: UTF8]
        }
    };
    let (Some(text), Some(plain), Some(concealed)) = (string(text), string("public.utf8-plain-text"), string("org.nspasteboard.ConcealedType")) else { return };
    // SAFETY: plain calls of AppKit's pasteboard with objects that live until the end of this.
    unsafe {
        let board: Option<Retained<AnyObject>> = msg_send![class!(NSPasteboard), generalPasteboard];
        let empty: Option<Retained<AnyObject>> = msg_send![class!(NSData), data];
        let (Some(board), Some(empty)) = (board, empty) else { return };
        let _: isize = msg_send![&*board, clearContents];
        let _: bool = msg_send![&*board, setString: &*text, forType: &*plain];
        let _: bool = msg_send![&*board, setData: &*empty, forType: &*concealed];
    }
}

#[cfg(windows)]
pub fn copy(text: &str, cx: &mut App) {
    if put(text) {
        return;
    }
    // Another program holds the clipboard: tried again for a second, away from the window.
    let text = text.to_owned();
    let retry = async move {
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            if put(&text) {
                return;
            }
        }
        tracing::warn!("the clipboard is held by another program: nothing was copied");
    };
    cx.background_executor().spawn(retry).detach();
}

/// The marks and the text in one opening, the marks first: a clipboard program woken by the text finds them there.
#[cfg(windows)]
fn put(text: &str) -> bool {
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData};
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
    const UNICODE_TEXT: u32 = 13;
    const MARKS: [&str; 4] = ["ExcludeClipboardContentFromMonitorProcessing", "CanIncludeInClipboardHistory", "CanUploadToCloudClipboard", "Clipboard Viewer Ignore"];
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    // SAFETY: the memory is allocated as large as what is written to it; the clipboard owns it once it is set.
    let set = |format: u32, bytes: &[u8]| unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        if memory.is_null() {
            return false;
        }
        let at = GlobalLock(memory).cast::<u8>();
        if !at.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
            GlobalUnlock(memory);
            if !SetClipboardData(format, memory).is_null() {
                return true;
            }
        }
        GlobalFree(memory);
        false
    };
    // SAFETY: opened here, closed here.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return false;
        }
        EmptyClipboard();
        for mark in MARKS {
            let format = RegisterClipboardFormatW(wide(mark).as_ptr());
            if format != 0 {
                set(format, &0u32.to_ne_bytes());
            }
        }
        let text: Vec<u8> = wide(text).into_iter().flat_map(u16::to_ne_bytes).collect();
        let done = set(UNICODE_TEXT, &text);
        CloseClipboard();
        done
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn copy(text: &str, cx: &mut App) {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
}
