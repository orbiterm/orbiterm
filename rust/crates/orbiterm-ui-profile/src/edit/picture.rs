//! Reading a picture file: the bytes, HEIC, the way up.
use super::*;

pub(super) type Opened = (DynamicImage, Arc<RenderImage>);

pub(super) fn read_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|_| "bad_image")?.len();
    if size > api::AVATAR_FILE_MAX as u64 {
        return Err("too_large".into());
    }
    std::fs::read(path).map_err(|_| "bad_image".into())
}

pub(super) fn open_picture(bytes: Vec<u8>) -> Result<Opened, String> {
    if bytes.is_empty() {
        return Err("bad_image".into());
    }
    if bytes.len() > api::AVATAR_FILE_MAX {
        return Err("too_large".into());
    }
    let bytes = heic_to_jpeg(bytes);
    let kind = image::guess_format(&bytes).map_err(|_| "bad_type")?;
    if !matches!(kind, image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP | image::ImageFormat::Gif) {
        return Err("bad_type".into());
    }
    // A GIF's first frame: a picture moving on every card is too much.
    let img = upright(&bytes, kind).map_err(|_| "bad_image")?;
    let small = if img.width().max(img.height()) > 900 { img.resize(900, 900, image::imageops::FilterType::Triangle) } else { img.clone() };
    Ok((img, Arc::new(common::drawable(small.into_rgba8()))))
}

/// A phone writes which way it was held beside the pixels.
pub(super) fn upright(bytes: &[u8], kind: image::ImageFormat) -> image::ImageResult<DynamicImage> {
    let mut decoder = image::ImageReader::with_format(std::io::Cursor::new(bytes), kind).into_decoder()?;
    let held = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(held);
    Ok(img)
}

/// An iPhone's HEIC/HEIF as a JPEG: today's Mac app opens it through WebKit, so here the system's `sips` does (a temporary
/// file, then gone). Windows has no decoder in the app today (Chromium can't open HEIC): the file reaches the check as it is and
/// is turned down as "must be a PNG, JPEG, WebP or GIF", as today. Anything that isn't HEIC is returned untouched.
pub(super) fn heic_to_jpeg(bytes: Vec<u8>) -> Vec<u8> {
    let heic = bytes.len() > 12 && &bytes[4..8] == b"ftyp" && matches!(&bytes[8..12], b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1");
    if !heic {
        return bytes;
    }
    #[cfg(target_os = "macos")]
    {
        let dir = std::env::temp_dir().join(format!("orbiterm-heic-{}", std::process::id()));
        let (src, out) = (dir.join("in.heic"), dir.join("out.jpg"));
        let done = std::fs::create_dir_all(&dir).is_ok()
            && std::fs::write(&src, &bytes).is_ok()
            && std::process::Command::new("/usr/bin/sips").args(["-s", "format", "jpeg", "-s", "formatOptions", "90"]).arg(&src).arg("--out").arg(&out).output().is_ok_and(|o| o.status.success());
        let jpeg = if done { std::fs::read(&out).ok() } else { None };
        let _ = std::fs::remove_dir_all(&dir);
        if let Some(j) = jpeg {
            return j;
        }
    }
    bytes
}
