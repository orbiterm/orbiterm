//! Pictures from the web (avatars, covers), read in the background, made as small as they are drawn and kept for the next
//! time on the disk.

use gpui::*;
use image::{DynamicImage, Frame, ImageDecoder, imageops::FilterType};
use orbiterm_base::paths;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use smallvec::SmallVec;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// Pictures kept in memory; the ones not drawn for the longest go first.
const KEPT: usize = 160;
const AGAIN: Duration = Duration::from_secs(300);

enum Picture {
    Coming,
    Here(Arc<RenderImage>),
    /// It couldn't be read then: asked again after `AGAIN`, the network may be back.
    Gone(Instant),
}

#[derive(Default)]
struct Pictures {
    all: HashMap<(String, u32), (Picture, u64)>,
    clock: u64,
}
impl Global for Pictures {}

/// The picture at `url`, at most `side` pixels on its longer side. None until it is there; the windows are drawn again then.
pub fn picture(url: &str, side: u32, cx: &mut App) -> Option<Arc<RenderImage>> {
    if !url.starts_with("http") {
        return None;
    }
    let pictures = cx.default_global::<Pictures>();
    pictures.clock += 1;
    let now = pictures.clock;
    let key = (url.to_owned(), side);
    match pictures.all.get_mut(&key) {
        Some((Picture::Gone(at), _)) if at.elapsed() > AGAIN => {}
        Some((picture, used)) => {
            *used = now;
            return match picture {
                Picture::Here(image) => Some(image.clone()),
                _ => None,
            };
        }
        None => {}
    }
    pictures.all.insert(key.clone(), (Picture::Coming, now));
    let old: Vec<Arc<RenderImage>> = if pictures.all.len() > KEPT {
        let mut by_use: Vec<_> = pictures.all.iter().filter(|(_, (p, _))| !matches!(p, Picture::Coming)).map(|(k, (_, used))| (*used, k.clone())).collect();
        by_use.sort_unstable_by_key(|(used, _)| *used);
        let drop = by_use.into_iter().take(KEPT / 4).filter_map(|(_, k)| pictures.all.remove(&k));
        drop.filter_map(|(p, _)| if let Picture::Here(image) = p { Some(image) } else { None }).collect()
    } else {
        Vec::new()
    };
    for image in old {
        cx.drop_image(image, None);
    }
    let url = key.0.clone();
    cx.spawn(async move |cx| {
        let read = cx.background_spawn(async move { load(&url, side) }).await;
        cx.update(|cx| {
            let picture = match read {
                Ok(image) => Picture::Here(Arc::new(image)),
                Err(e) => {
                    tracing::debug!("a picture could not be read: {e}");
                    Picture::Gone(Instant::now())
                }
            };
            let pictures = cx.default_global::<Pictures>();
            let used = pictures.clock;
            pictures.all.insert(key, (picture, used));
            cx.refresh_windows();
        });
    })
    .detach();
    None
}

fn file_of(url: &str) -> PathBuf {
    let hash = Sha256::digest(url.as_bytes());
    let name: String = hash.iter().take(16).map(|b| format!("{b:02x}")).collect();
    paths::data().join("Pictures").join(name)
}

fn load(url: &str, side: u32) -> Result<RenderImage, Box<dyn std::error::Error + Send + Sync>> {
    let file = file_of(url);
    // A kept file that is no picture (cut off, damaged) is read from the web again.
    if let Some(image) = std::fs::read(&file).ok().and_then(|bytes| decode(&bytes, side).ok()) {
        return Ok(image);
    }
    let bytes = orbiterm_cloud::pictures::fetch(url)?;
    let image = decode(&bytes, side)?;
    let _ = std::fs::create_dir_all(file.parent().unwrap_or(&file));
    let _ = paths::write_private(&file, &bytes);
    Ok(image)
}

/// A picture's bytes as something to draw, at most `side` pixels on its longer side.
pub fn decode(bytes: &[u8], side: u32) -> Result<RenderImage, Box<dyn std::error::Error + Send + Sync>> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    const MOST: u64 = 256 * 1024 * 1024;
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(12_000), Some(12_000), Some(MOST));
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    // A phone writes which way it was held beside the pixels.
    let held = decoder.orientation()?;
    if decoder.total_bytes() > MOST {
        return Err("too large a picture".into());
    }
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(held);
    let image = if image.width().max(image.height()) > side { image.resize(side, side, FilterType::Triangle) } else { image };
    let mut pixels = image.into_rgba8();
    // The windows draw blue first.
    for p in pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Ok(RenderImage::new(SmallVec::from_elem(Frame::new(pixels), 1)))
}

/// The app's own logo (`web/logo.png`), decoded once.
pub fn logo() -> Option<Arc<RenderImage>> {
    const LOGO: &[u8] = include_bytes!("../../../../mac/Resources/web/logo.png");
    static KEPT: LazyLock<Option<Arc<RenderImage>>> = LazyLock::new(|| decode(LOGO, 96).ok().map(Arc::new));
    KEPT.clone()
}

/// The logo at its own size (404 x 320), for the places that draw it large.
pub fn logo_large() -> Option<Arc<RenderImage>> {
    const LOGO: &[u8] = include_bytes!("../../../../mac/Resources/web/logo.png");
    static KEPT: LazyLock<Option<Arc<RenderImage>>> = LazyLock::new(|| decode(LOGO, 404).ok().map(Arc::new));
    KEPT.clone()
}

/// How far a logo shadow of `shadow()` reaches past the logo on every side, in the logo's own pixels.
pub const SHADOW_PAD: u32 = 48;

/// `filter: drop-shadow(0 0 <blur>px rgba(<rgb>, <alpha>))` of the large logo: the blurred shape of it in one colour, on a canvas
/// `SHADOW_PAD` larger on every side (blur is CSS's, a Gaussian of half that sigma).
pub fn logo_shadow(blur: f32, alpha: f32, rgb: (u8, u8, u8)) -> Option<Arc<RenderImage>> {
    let logo = logo_large()?;
    let (src, size) = (logo.as_bytes(0)?, logo.size(0));
    let (w, h) = (size.width.0 as usize, size.height.0 as usize);
    let pad = SHADOW_PAD as usize;
    let (cw, ch) = (w + 2 * pad, h + 2 * pad);
    let mut a = vec![0f32; cw * ch];
    for y in 0..h {
        for x in 0..w {
            a[(y + pad) * cw + x + pad] = src[(y * w + x) * 4 + 3] as f32 / 255.0;
        }
    }
    soften(&mut a, cw, ch, blur * 0.5);
    a.iter_mut().for_each(|a| *a *= alpha);
    stain(&a, cw, ch, rgb)
}

/// The logo in a sheet's title bar, with the glow main gives it there (`drop-shadow(0 0 6px rgba(logo, .8))`), `h` high.
pub fn title_logo<L: Clone + Into<Length>>(h: f32, unit: impl Fn(f32) -> L) -> Option<Div> {
    logo_glowing(h, 6.0, 0.8, unit)
}

/// The logo `h` high with `filter: drop-shadow(0 0 <blur>px rgba(logo, <alpha>))` (css px, a Gaussian of half that sigma).
pub fn logo_glowing<L: Clone + Into<Length>>(h: f32, blur: f32, alpha: f32, unit: impl Fn(f32) -> L) -> Option<Div> {
    const PAD: usize = 40;
    static GLOWS: LazyLock<Mutex<HashMap<[u32; 3], Option<Arc<RenderImage>>>>> = LazyLock::new(Default::default);
    let logo = logo()?;
    let width = h * 404.0 / 320.0;
    let key = [(blur * 100.0) as u32, (alpha * 100.0) as u32, (width * 100.0) as u32];
    let glow = GLOWS
        .lock()
        .entry(key)
        .or_insert_with(|| {
            let (src, size) = (logo.as_bytes(0)?, logo.size(0));
            let (w, hh) = (size.width.0 as usize, size.height.0 as usize);
            let (cw, ch) = (w + 2 * PAD, hh + 2 * PAD);
            let mut a = vec![0f32; cw * ch];
            for y in 0..hh {
                for x in 0..w {
                    a[(y + PAD) * cw + x + PAD] = src[(y * w + x) * 4 + 3] as f32 / 255.0;
                }
            }
            // The sigma is half the css blur, taken in the pixels the logo is decoded at.
            soften(&mut a, cw, ch, blur * 0.5 * w as f32 / width);
            a.iter_mut().for_each(|a| *a *= alpha);
            stain(&a, cw, ch, (255, 136, 0))
        })
        .clone()?;
    let per = 96.0 / width;
    let (gw, gh) = (glow.size(0).width.0 as f32 / per, glow.size(0).height.0 as f32 / per);
    let pad = PAD as f32 / per;
    Some(
        div()
            .relative()
            .flex_none()
            .w(unit(width))
            .h(unit(h))
            .child(img(glow).absolute().left(unit(-pad)).top(unit(-pad)).w(unit(gw)).h(unit(gh)))
            .child(img(logo).absolute().top_0().left_0().w(unit(width)).h(unit(h))),
    )
}

/// A one-colour icon (its svg text, drawn in `#000`) `wide` by `tall` css pixels with css `filter: drop-shadow(0 0 soft light)`
/// round it, in the room of the icon alone.
pub fn shining(glyph: &str, (wide, tall): (f32, f32), ink: u32, soft: f32, light: u32, strength: f32, cx: &mut App) -> Div {
    let edge = (soft * 3.0).ceil();
    let (w, h) = (wide + 2.0 * edge, tall + 2.0 * edge);
    let inside = glyph.replacen("<svg ", &format!(r#"<svg x="{edge}" y="{edge}" width="{wide}" height="{tall}" "#), 1).replace("#000", &format!("#{ink:06x}"));
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}"><filter id="s" filterUnits="userSpaceOnUse" x="0" y="0" width="{w}" height="{h}"><feDropShadow dx="0" dy="0" stdDeviation="{soft}" flood-color="#{light:06x}" flood-opacity="{strength}"/></filter><g filter="url(#s)">{inside}</g></svg>"##
    );
    let picture = match cx.default_global::<Shining>().0.get(&svg) {
        Some(kept) => kept.clone(),
        None => {
            let made = cx.svg_renderer().render_single_frame(svg.as_bytes(), 3.0).ok();
            cx.default_global::<Shining>().0.insert(svg, made.clone());
            made
        }
    };
    let u = crate::pt;
    div().relative().flex_none().w(u(wide)).h(u(tall)).children(picture.map(|p| img(p).absolute().left(u(-edge)).top(u(-edge)).w(u(w)).h(u(h))))
}

/// The icons of `shining`, by their svg text: a few of the app's own.
#[derive(Default)]
struct Shining(HashMap<String, Option<Arc<RenderImage>>>);
impl Global for Shining {}

/// A Gaussian blur of a picture's strengths, `sigma` in its own pixels, with nothing around it: three box passes make one.
pub fn soften(a: &mut [f32], w: usize, h: usize, sigma: f32) {
    // Odd widths only, so that nothing moves: some passes the one below the ideal width, the others the one above it.
    let ideal = 4.0 * sigma * sigma + 1.0;
    let low = ((ideal.sqrt() as usize).max(1) - 1) / 2 * 2 + 1;
    let l = low as f32;
    let lows = ((3.0 * l * l + 12.0 * l + 9.0 - 12.0 * sigma * sigma) / (4.0 * l + 4.0)).round();
    let mut tmp = vec![0f32; a.len()];
    for pass in 0..3 {
        let width = if (pass as f32) < lows { low } else { low + 2 };
        box_pass(a, &mut tmp, w, h, width, true);
        box_pass(&tmp, a, w, h, width, false);
    }
}

/// One colour in these strengths (0 to 1), as a picture.
pub fn stain(a: &[f32], w: usize, h: usize, rgb: (u8, u8, u8)) -> Option<Arc<RenderImage>> {
    let pixels = a.iter().flat_map(|a| [rgb.2, rgb.1, rgb.0, (a * 255.0).round().clamp(0.0, 255.0) as u8]).collect();
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(Frame::new(image::RgbaImage::from_raw(w as u32, h as u32, pixels)?), 1))))
}

fn box_pass(from: &[f32], to: &mut [f32], w: usize, h: usize, width: usize, along_x: bool) {
    let (lines, len, step, jump) = if along_x { (h, w, 1, w) } else { (w, h, w, 1) };
    let back = (width / 2) as isize;
    for l in 0..lines {
        let base = l * jump;
        let at = |i: isize| if i < 0 || i >= len as isize { 0.0 } else { from[base + i as usize * step] };
        let mut sum: f32 = (-back..width as isize - back).map(at).sum();
        for i in 0..len as isize {
            to[base + i as usize * step] = sum / width as f32;
            sum += at(i + width as isize - back) - at(i - back);
        }
    }
}

/// Forgets the files of pictures not used for a month. Called once after the app started.
pub fn clean() {
    let month = Duration::from_secs(30 * 86_400);
    let Ok(dir) = std::fs::read_dir(paths::data().join("Pictures")) else { return };
    for file in dir.flatten() {
        let old = file.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age > month);
        if old {
            let _ = std::fs::remove_file(file.path());
        }
    }
}
