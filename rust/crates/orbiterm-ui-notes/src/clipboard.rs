//! The page a browser put on the clipboard: GPUI hands over text and pictures only, so the HTML is asked of the system.

/// The clipboard's HTML (Mac: `public.html`; Windows: "HTML Format", of which the copied part is taken).
#[cfg(target_os = "macos")]
pub fn html() -> Option<String> {
    use objc2::msg_send;
    use objc2::runtime::AnyObject;
    use std::ffi::{CStr, c_char};
    unsafe {
        let board: *mut AnyObject = msg_send![objc2::class!(NSPasteboard), generalPasteboard];
        let kind: *mut AnyObject = msg_send![objc2::class!(NSString), stringWithUTF8String: c"public.html".as_ptr()];
        if board.is_null() || kind.is_null() {
            return None;
        }
        let text: *mut AnyObject = msg_send![board, stringForType: kind];
        if text.is_null() {
            return None;
        }
        let bytes: *const c_char = msg_send![text, UTF8String];
        (!bytes.is_null()).then(|| CStr::from_ptr(bytes).to_string_lossy().into_owned())
    }
}

#[cfg(windows)]
pub fn html() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    let name: Vec<u16> = "HTML Format\0".encode_utf16().collect();
    unsafe {
        let format = RegisterClipboardFormatW(name.as_ptr());
        if format == 0 || OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut out = None;
        let handle = GetClipboardData(format);
        if !handle.is_null() {
            let data = GlobalLock(handle).cast::<u8>();
            if !data.is_null() {
                out = fragment(std::slice::from_raw_parts(data, GlobalSize(handle)));
                GlobalUnlock(handle);
            }
        }
        CloseClipboard();
        out
    }
}

/// The part of Windows' clipboard HTML between its StartFragment and EndFragment offsets (bytes, UTF-8), or all after the header.
#[cfg(windows)]
fn fragment(data: &[u8]) -> Option<String> {
    let data = &data[..data.iter().position(|b| *b == 0).unwrap_or(data.len())];
    let text = String::from_utf8_lossy(data);
    let number = |key: &str| text.find(key).and_then(|i| text[i + key.len()..].split(['\r', '\n']).next()?.trim().parse::<usize>().ok());
    match (number("StartFragment:"), number("EndFragment:")) {
        (Some(s), Some(e)) if s < e && e <= data.len() => Some(String::from_utf8_lossy(&data[s..e]).into_owned()),
        _ => text.find("<html").or_else(|| text.find('<')).map(|i| text[i..].to_owned()),
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn html() -> Option<String> {
    None
}
