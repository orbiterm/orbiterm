//! What the screens of this crate share: loading states, error texts and pictures drawn from SVG.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t};
pub use orbiterm_base::json::{int, is_true as b, list, number as n, opt, string as s};
use orbiterm_cloud::xp;
use orbiterm_ui::online::Online;
use std::sync::Arc;
use std::time::Duration;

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

/// "#0427".
pub fn tag(tag: i64) -> String {
    xp::tag_text(Some(tag))
}

pub use orbiterm_ui::fmt::tokens_fine as tokens;

/// An ISO date or time as the language writes it ("Nov 5, 2026").
pub fn date_of(iso: &str) -> String {
    let day = iso.get(..10).unwrap_or(iso);
    match chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d") {
        Ok(d) => orbiterm_ui::fmt::day_year(d),
        Err(_) => String::new(),
    }
}

/// The app's language code ("en", "tr").
pub fn lang() -> &'static str {
    i18n::lang()
}

/// "name#0427" as the pages write a person.
pub fn handle(name: &str, tag: i64) -> String {
    format!("{name}#{tag:04}")
}

/// An ISO time as milliseconds since 1970.
pub fn iso_ms(iso: &str) -> Option<f64> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|d| d.timestamp_millis() as f64)
}

pub use orbiterm_ui::fmt::since;

/// Opens a web address in the browser, when it is one that is safe to open.
pub fn open_url(url: &str, cx: &mut App) {
    if orbiterm_cloud::safeopen::web(url) {
        cx.open_url(url);
    }
}

/// The version of the running app, as the server is told it.
pub fn app_version(cx: &App) -> String {
    Online::global(cx).map(|o| o.read(cx).cloud.client().about().app_version.clone()).unwrap_or_default()
}

pub use orbiterm_ui::pages::in_front;

// ---------- words ----------

pub use orbiterm_ui::shape::upper;

pub use orbiterm_ui::shape::capital as cap;

/// A name's first letter, for a picture that isn't there.
pub fn letter(name: &str) -> String {
    name.trim().chars().next().map_or_else(|| "?".into(), |l| upper(&l.to_string()))
}

/// "Ada", "Ada and Lin", "Ada, Lin, and Sam" (the pages' `Intl.ListFormat`).
pub fn people(names: &[String]) -> String {
    let (and, comma) = if lang() == "tr" { ("ve", "") } else { ("and", ",") };
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} {and} {b}"),
        [all @ .., last] => format!("{}{comma} {and} {last}", all.join(", ")),
    }
}

/// A catalog text with `<b>…</b>` (or `<em>`) in it as a wrapping text, those words in `look`.
pub fn marked(text: &str, look: HighlightStyle) -> StyledText {
    let text = text.replace("<em>", "<b>").replace("</em>", "</b>");
    let (mut out, mut marks, mut rest) = (String::new(), Vec::new(), text.as_str());
    while let Some((before, after)) = rest.split_once("<b>") {
        let (bold, after) = after.split_once("</b>").unwrap_or((after, ""));
        out.push_str(before);
        marks.push((out.len()..out.len() + bold.len(), look));
        out.push_str(bold);
        rest = after;
    }
    out.push_str(rest);
    StyledText::new(out).with_highlights(marks)
}

/// Bold words in a colour, for `marked`.
pub fn bold(color: Hsla) -> HighlightStyle {
    HighlightStyle { color: Some(color), font_weight: Some(FontWeight::BOLD), ..Default::default() }
}

// ---------- drawing ----------

pub use orbiterm_ui::shape::sans as read_font;

/// A coloured drawing from SVG text. The same text is the same picture (gpui keeps it), so it can be made in every `render`.
pub fn drawing(svg: String) -> Img {
    img(Arc::new(Image::from_bytes(ImageFormat::Svg, svg.into_bytes())))
}

/// "#ff8800" for an SVG.
pub fn hex(color: Hsla) -> String {
    let c = Rgba::from(color);
    format!("#{:02x}{:02x}{:02x}", (c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8, (c.b * 255.0).round() as u8)
}

/// Something new coming in: it fades in and rises into its place once, `wait` ms after the first draw. Its `id` names the
/// arrival: another id plays it again.
pub fn arrive(id: impl Into<ElementId>, wait: u64, el: Div) -> AnimationElement<Div> {
    let (total, wait) = ((wait + 260) as f32, wait as f32);
    el.with_animation(id, Animation::new(Duration::from_millis(total as u64)), move |el, d| {
        let d = 1.0 - (1.0 - ((d * total - wait) / 260.0).clamp(0.0, 1.0)).powi(3);
        el.opacity(d).relative().top(px(8.0 * (1.0 - d)))
    })
}
