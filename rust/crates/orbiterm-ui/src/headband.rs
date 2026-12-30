//! The ninja's headband of the friends page and the level-up (xp.js `headband`), drawn once per level.

use gpui::*;
use orbiterm_cloud::xp;
use smallvec::SmallVec;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// The ninja's headband in the rank's colour, the app's logo engraved on its plate (xp.js `headband`).
pub fn headband(level: i64, cx: &App) -> Option<Arc<RenderImage>> {
    thread_local!(static KEPT: RefCell<HashMap<i64, Arc<RenderImage>>> = RefCell::new(HashMap::new()));
    if let Some(done) = KEPT.with(|k| k.borrow().get(&level).cloned()) {
        return Some(done);
    }
    let made = draw(level, cx)?;
    KEPT.with(|k| k.borrow_mut().insert(level, made.clone()));
    Some(made)
}

fn draw(level: i64, cx: &App) -> Option<Arc<RenderImage>> {
    const LOGO: &[u8] = include_bytes!("../../../../mac/Resources/web/logo.png");
    let (r, g, b) = xp::rank(level).color;
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="640" height="256" viewBox="0 0 160 64"><g fill="rgb({r},{g},{b})"><path opacity=".7" d="M146 26c8 4 12 12 11 24h-6c0-10-3-16-9-19z"/><path opacity=".7" d="M144 31c6 7 7 16 4 27l-6-2c3-9 2-16-3-21z"/><path d="M4 22Q80 14 156 22v20Q80 34 4 42z"/></g><path fill="#000" fill-opacity=".24" d="M4 34Q80 26 156 34v8Q80 34 4 42z"/><path fill="none" stroke="#fff" stroke-opacity=".3" stroke-width=".8" stroke-dasharray="3 2.5" d="M6 25.5Q80 17.5 154 25.5M6 39Q80 31 154 39"/><rect x="36" y="10" width="88" height="42" rx="5" fill="#aeb8c3" stroke="#4b545e" stroke-width="1.5"/><rect x="38" y="12" width="84" height="17" rx="4" fill="#fff" fill-opacity=".45"/><rect x="38" y="36" width="84" height="14" rx="4" fill="#000" fill-opacity=".14"/><path d="M60 12h15L55 50H40z" fill="#fff" fill-opacity=".14"/><rect x="39.5" y="13.5" width="81" height="35" rx="3.5" fill="none" stroke="#fff" stroke-opacity=".5" stroke-width=".8"/><g fill="#6c7681"><circle cx="42" cy="16" r="1.8"/><circle cx="118" cy="16" r="1.8"/><circle cx="42" cy="46" r="1.8"/><circle cx="118" cy="46" r="1.8"/></g></svg>"##
    );
    let drawn = Image::from_bytes(ImageFormat::Svg, svg.into_bytes()).to_image_data(cx.svg_renderer()).ok()?;
    let whole = drawn.size(0);
    let (w, h) = (whole.width.0 as u32, whole.height.0 as u32);
    let mut plate = image::RgbaImage::from_raw(w, h, drawn.as_bytes(0)?.to_vec())?;
    // The logo's shape cut into the metal: dark, over a light edge a little lower.
    let s = w as f32 / 160.0;
    let mark = image::load_from_memory(LOGO).ok()?.resize((38.0 * s) as u32, (30.0 * s) as u32, image::imageops::FilterType::Triangle).into_rgba8();
    let (x, y) = (61.0 * s + (38.0 * s - mark.width() as f32) / 2.0, 16.0 * s + (30.0 * s - mark.height() as f32) / 2.0);
    for (dx, dy, color, strength) in [(0.8 * s, 0.9 * s, [255.0; 3], 0.7), (0.0, 0.0, [74.0, 64.0, 56.0], 1.0)] {
        for (px, py, p) in mark.enumerate_pixels() {
            let (px, py) = ((x + dx) as u32 + px, (y + dy) as u32 + py);
            if let Some(on) = plate.get_pixel_mut_checked(px, py) {
                let a = p[3] as f32 / 255.0 * strength;
                for i in 0..3 {
                    on[i] = (on[i] as f32 * (1.0 - a) + color[i] * a) as u8;
                }
            }
        }
    }
    Some(Arc::new(RenderImage::new(SmallVec::from_elem(image::Frame::new(plate), 1))))
}
