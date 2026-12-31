//! Windows' clipboard.

use crate::native::clipboard::Found;
use orbiterm_ui::system::wide;
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};

/// Each format and its bytes, in the order they were put there.
pub type Items = Vec<(u32, Vec<u8>)>;

/// CF_UNICODETEXT.
const TEXT: u32 = 13;
/// CF_BITMAP, CF_METAFILEPICT, CF_PALETTE, CF_ENHMETAFILE: handles of the system's, not bytes. A picture is there as CF_DIB too.
const HANDLES: [u32; 4] = [2, 3, 9, 14];
/// From CF_OWNERDISPLAY to CF_GDIOBJLAST: another program's own, and handles again.
const PRIVATE: std::ops::RangeInclusive<u32> = 0x80..=0x3ff;
/// OLE's own (Office, Explorer): they lead to the program that copied, which has the clipboard no more once it is put back.
const OLE: [&str; 7] = ["DataObject", "Ole Private Data", "Object Descriptor", "Link Source Descriptor", "Embed Source", "Embedded Object", "Link Source"];
/// How a program asks clipboard programs to leave its copy alone, as password managers do (and the env files' own copy).
const SECRET: [&str; 2] = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"];

/// The clipboard while it is open here: closed at the end, whatever happens.
struct Open;

impl Open {
    fn now() -> Option<Open> {
        // SAFETY: no window owns it, as in the app's other copies.
        (unsafe { OpenClipboard(std::ptr::null_mut()) } != 0).then_some(Open)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by `now`.
        unsafe { CloseClipboard() };
    }
}

pub fn changes() -> isize {
    // SAFETY: takes nothing.
    unsafe { GetClipboardSequenceNumber() as isize }
}

fn number(name: &str) -> u32 {
    // SAFETY: the name ends with a zero and lives through the call.
    unsafe { RegisterClipboardFormatW(wide(name).as_ptr()) }
}

/// The bytes of a format, None when it has none.
fn bytes(format: u32) -> Option<Vec<u8>> {
    // SAFETY: the clipboard is open; the memory is the clipboard's and is copied while it is locked.
    unsafe {
        let memory = GetClipboardData(format);
        let size = if memory.is_null() { 0 } else { GlobalSize(memory) };
        if size == 0 {
            return None;
        }
        let at = GlobalLock(memory).cast::<u8>();
        if at.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(at, size).to_vec();
        GlobalUnlock(memory);
        Some(bytes)
    }
}

/// One look at it, and its change.
pub fn take(only_text: bool) -> (isize, Found) {
    let Some(_open) = Open::now() else { return (changes(), Found::Busy) };
    let now = changes();
    // SAFETY: the clipboard is open.
    let has = |format: u32| format != 0 && unsafe { IsClipboardFormatAvailable(format) } != 0;
    if SECRET.iter().any(|name| has(number(name))) {
        return (now, Found::Secret);
    }
    if only_text {
        return (now, Found::Items(if has(TEXT) { bytes(TEXT).map(|b| (TEXT, b)).into_iter().collect() } else { Vec::new() }));
    }
    let ole = OLE.map(number);
    // SAFETY: as above.
    let next = |format: &u32| Some(unsafe { EnumClipboardFormats(*format) }).filter(|f| *f != 0);
    let formats: Vec<u32> = std::iter::successors(next(&0), next).collect();
    let kept = formats.iter().filter(|f| !HANDLES.contains(f) && !PRIVATE.contains(f) && !ole.contains(f));
    let items: Items = kept.filter_map(|f| Some((*f, bytes(*f)?))).collect();
    (now, if items.is_empty() && !formats.is_empty() { Found::Busy } else { Found::Items(items) })
}

pub fn text(items: &Items) -> Option<String> {
    let (_, bytes) = items.iter().find(|i| i.0 == TEXT)?;
    let units: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|u| *u != 0).collect();
    Some(String::from_utf16_lossy(&units)).filter(|t| !t.is_empty())
}

/// False when another program holds it, or nothing could be set.
pub fn put(items: &Items) -> bool {
    let Some(_open) = Open::now() else { return false };
    // SAFETY: the memory is as large as what is written to it, and the clipboard's once it is set.
    let set = |format: u32, bytes: &[u8]| unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len());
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
    // SAFETY: the clipboard is open.
    if unsafe { EmptyClipboard() } == 0 {
        return false;
    }
    let done = items.iter().filter(|(format, bytes)| set(*format, bytes)).count();
    done > 0 || items.is_empty()
}
