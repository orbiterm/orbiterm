//! What the screens of this crate share: reading the server's JSON, loading states, error texts and pictures drawn from SVG.

use gpui::*;
use orbiterm_base::{i18n, t};
use orbiterm_cloud::xp;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

/// A string field, empty when it isn't one.
pub fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// A number field (integers and floats), 0 when it isn't one.
pub fn n(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

pub fn int(v: &Value, key: &str) -> i64 {
    v.get(key).and_then(|x| x.as_i64().or_else(|| x.as_f64().map(|f| f as i64))).unwrap_or(0)
}

pub fn b(v: &Value, key: &str) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(false)
}

/// A field that is a non-empty string.
pub fn opt(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

pub fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// What a screen shows while it asks the server.
#[derive(Clone)]
pub enum Load<T> {
    Loading,
    Ready(T),
    /// The API's code (`offline`, `rate_limited`...): `error_text` says it in words.
    Failed(String),
}

impl<T> Load<T> {
    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(t) => Some(t),
            _ => None,
        }
    }
}

/// The words for an API's error code: `errors.<code>` when the catalogs have it, else the generic line.
pub fn error_text(code: &str) -> String {
    let key = format!("errors.{code}");
    let found = t(&key);
    if found == key { t("common.error.generic") } else { found }
}

/// A rank's colour (`xp::RANKS`) as a GPUI colour.
pub fn rank_color(level: i64) -> Hsla {
    let (r, g, b) = xp::rank(level).color;
    rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32).into()
}

/// An `#rrggbb` string as a colour.
pub fn hex(s: &str) -> Option<Hsla> {
    orbiterm_base::color::Rgb::parse(s).map(|c| rgb(c.to_u32()).into())
}

/// "#0427".
pub fn tag(tag: i64) -> String {
    xp::tag_text(Some(tag))
}

/// Tokens as "1.2M", "850K" (profile.js `tok`).
pub fn tokens(n: f64) -> String {
    let n = n.max(0.0).floor();
    let (d, unit) = if n >= 1e9 {
        (1e9, "B")
    } else if n >= 1e6 {
        (1e6, "M")
    } else if n >= 1e3 {
        (1e3, "K")
    } else {
        (1.0, "")
    };
    if unit.is_empty() {
        return format!("{n:.0}");
    }
    let v = n / d;
    let text = if v >= 100.0 { format!("{v:.0}") } else { format!("{:.*}", if v >= 10.0 { 1 } else { 2 }, v) };
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text };
    format!("{text}{unit}")
}

/// An ISO date or time as the language writes it ("5 Nov 2026").
pub fn date_of(iso: &str) -> String {
    let day = iso.get(..10).unwrap_or(iso);
    match chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") {
        Ok(d) => {
            use chrono::Datelike;
            format!("{} {} {}", d.day(), orbiterm_ui::fmt::month(d), d.year())
        }
        Err(_) => String::new(),
    }
}

/// Pictures made from SVG text, by the text and the side in pixels: badge art, flames, QR-like marks. Rendered once.
#[derive(Default)]
struct Rendered(HashMap<(u64, u32), Option<Arc<RenderImage>>>);
impl Global for Rendered {}

/// The SVG as a picture `side` pixels wide (its height follows its aspect ratio), colours kept. None when it can't be read.
/// The SVG must not hold text (no fonts are loaded). Cached by its text.
pub fn svg_picture(svg: &str, side: u32, cx: &mut App) -> Option<Arc<RenderImage>> {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    svg.hash(&mut h);
    let key = (h.finish(), side);
    if let Some(found) = cx.default_global::<Rendered>().0.get(&key) {
        return found.clone();
    }
    let made = rasterize(svg, side).map(Arc::new);
    // A page can draw many; the oldest are not tracked: art is small and the set of badge/flame texts is bounded.
    cx.default_global::<Rendered>().0.insert(key, made.clone());
    made
}

fn rasterize(svg: &str, side: u32) -> Option<RenderImage> {
    use image::Frame;
    let tree = resvg::usvg::Tree::from_str(svg, &resvg::usvg::Options::default()).ok()?;
    let size = tree.size();
    let scale = side as f32 / size.width().max(1.0);
    let (w, h) = ((size.width() * scale).ceil().max(1.0) as u32, (size.height() * scale).ceil().max(1.0) as u32);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w, h)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    // The windows draw blue first.
    let mut bytes = pixmap.take();
    for p in bytes.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(w, h, bytes)?;
    Some(RenderImage::new(smallvec::SmallVec::from_elem(Frame::new(buffer), 1)))
}

/// Picture bytes (PNG, JPEG...) as something to draw, at most `side` pixels on the longer side.
pub fn picture_of(bytes: &[u8], side: u32) -> Option<Arc<RenderImage>> {
    orbiterm_ui::pictures::decode(bytes, side).ok().map(Arc::new)
}

/// The app's language code ("en", "tr").
pub fn lang() -> &'static str {
    i18n::lang()
}

/// A size written in the pages' CSS pixels (13px text) as em of the app's text.
pub fn u(css_px: f32) -> Rems {
    rems(css_px / 12.5)
}

/// The font the pages' content is set in (their `--font-sans`); names and small capitals stay in `ui::mono()`.
pub fn sans() -> SharedString {
    if cfg!(windows) { "Segoe UI".into() } else { ".SystemUIFont".into() }
}
