//! A video's still picture, as the system makes it for its own file windows: Quick Look on the Mac, the shell on Windows.
//! None for what the system can't read (a WebM): the tile shows the file's type then.

use super::files::THUMB;
use gpui::RenderImage;
use std::path::Path;
use std::sync::Arc;

#[cfg(target_os = "macos")]
pub fn still(path: &Path) -> Option<Arc<RenderImage>> {
    let dir = super::files::temp_dir().join("stills");
    std::fs::create_dir_all(&dir).ok()?;
    let quiet = std::process::Stdio::null;
    let mut look = std::process::Command::new("/usr/bin/qlmanage").args(["-t", "-s", &THUMB.to_string(), "-o"]).arg(&dir).arg(path).stdout(quiet()).stderr(quiet()).spawn().ok()?;
    // It takes a fifth of a second.
    let start = std::time::Instant::now();
    while look.try_wait().ok()?.is_none() {
        if start.elapsed().as_secs() >= 3 {
            let _ = look.kill();
            let _ = look.wait();
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let made = dir.join(format!("{}.png", path.file_name()?.to_string_lossy()));
    let picture = super::files::small(&made);
    let _ = std::fs::remove_file(made);
    picture
}

#[cfg(windows)]
pub fn still(path: &Path) -> Option<Arc<RenderImage>> {
    let path = path.to_path_buf();
    // A thread of its own: the shell needs COM set up its way, and the caller's thread may have it another.
    let (w, h, pixels) = std::thread::spawn(move || shell::thumbnail(&path)).join().ok()??;
    let picture = image::RgbaImage::from_raw(w, h, pixels)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(picture)])))
}

#[cfg(windows)]
mod shell {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
    use windows::Win32::UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY};
    use windows::core::PCWSTR;

    /// Width, height and the pixels, blue first, from the top.
    type Pixels = (u32, u32, Vec<u8>);

    pub fn thumbnail(path: &Path) -> Option<Pixels> {
        // The shell takes backslashes only.
        let wide: Vec<u16> = path.as_os_str().encode_wide().map(|c| if c == u16::from(b'/') { u16::from(b'\\') } else { c }).chain([0]).collect();
        // SAFETY: COM is set up on this thread before its first use and let go after the last object is dropped in `ask`; the
        // bitmap is ours to delete.
        unsafe {
            if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
                return None;
            }
            let bitmap = ask(&wide);
            let pixels = bitmap.and_then(|b| read(b));
            if let Some(b) = bitmap {
                let _ = DeleteObject(b.into());
            }
            CoUninitialize();
            pixels
        }
    }

    /// # Safety
    /// COM is set up on this thread, and `wide` ends with a nul.
    unsafe fn ask(wide: &[u16]) -> Option<HBITMAP> {
        let side = super::THUMB as i32;
        unsafe {
            let item: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None).ok()?;
            item.GetImage(SIZE { cx: side, cy: side }, SIIGBF_THUMBNAILONLY).ok()
        }
    }

    /// # Safety
    /// `bitmap` is a bitmap nobody deletes meanwhile.
    unsafe fn read(bitmap: HBITMAP) -> Option<Pixels> {
        let mut shape = BITMAP::default();
        if unsafe { GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut shape).cast::<c_void>())) } == 0 {
            return None;
        }
        let (w, h) = (u32::try_from(shape.bmWidth).ok()?, u32::try_from(shape.bmHeight).ok()?);
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        // A negative height: the rows from the top.
        let header = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: shape.bmWidth, biHeight: -shape.bmHeight, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() };
        let mut info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let rows = unsafe {
            let screen = GetDC(None);
            let rows = GetDIBits(screen, bitmap, 0, h, Some(pixels.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
            ReleaseDC(None, screen);
            rows
        };
        if rows as u32 != h {
            return None;
        }
        // A frame of a video has no holes, whatever the fourth byte says.
        pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255);
        Some((w, h, pixels))
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn still(_: &Path) -> Option<Arc<RenderImage>> {
    None
}
