//! What the screens of this crate share: reading the server's JSON, loading states, error texts and pictures drawn from SVG.

use chrono::{Local, TimeZone};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, now_ms, t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::online::Online;
use orbiterm_ui::pages;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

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

/// How long ago an ISO time was, as the pages say it ("now", "5 min", "2 h", "3 d"), and the date after 10 days
/// (roadmap.js `ago`). Empty when it can't be read.
pub fn ago(iso: &str) -> String {
    let Some(ms) = iso_ms(iso) else { return String::new() };
    let m = ((now_ms() - ms) / 60000.0).round() as i64;
    let count = |k: &str, n: i64| tp(k, &[("count", &n.to_string())]);
    if m < 1 {
        t("common.time.now")
    } else if m < 60 {
        count("common.time.min", m)
    } else if m < 1440 {
        count("common.time.hour", m / 60)
    } else if m < 14400 {
        count("common.time.day", m / 1440)
    } else {
        date_of(iso)
    }
}

/// How long ago a time was, as the pages' `I18N.fmtRelative` says it: "3 min ago", "Yesterday", "5 Nov 2026" after a month.
pub fn relative(ms: f64) -> String {
    let count = |k: &str, n: i64| tp(k, &[("count", &n.to_string())]);
    let min = ((now_ms() - ms).max(0.0) / 60000.0) as i64;
    if min < 60 {
        return if min < 1 { t("common.time.now") } else { count("common.time.min", min) };
    }
    if min < 1440 {
        return count("common.time.hour", min / 60);
    }
    let day = |ms: f64| Local.timestamp_millis_opt(ms as i64).single().map(|d| d.date_naive()).unwrap_or_default();
    match (day(now_ms()) - day(ms)).num_days() {
        1 => t("common.time.yesterday"),
        n if n < 30 => count("common.time.day", n.max(1)),
        _ => date_of(&day(ms).to_string()),
    }
}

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

/// Whether the page with this key is the one in front. True when no window frame is known (a picture).
pub fn in_front(key: &str, cx: &App) -> bool {
    pages::frame(cx).is_none_or(|f| f.front_page(cx).is_some_and(|k| k == key))
}

// ---------- words ----------

/// In capitals as the app's language writes them: Turkish "i" becomes "İ".
pub fn upper(text: &str) -> String {
    if lang() == "tr" { text.replace('i', "İ").to_uppercase() } else { text.to_uppercase() }
}

/// The first letter in capitals.
pub fn cap(text: &str) -> String {
    let mut ch = text.chars();
    ch.next().map(|f| upper(&f.to_string()) + ch.as_str()).unwrap_or_default()
}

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

/// The pages' reading font: the system's, not the app's monospace.
pub fn read_font() -> SharedString {
    if cfg!(target_os = "macos") { ".SystemUIFont".into() } else { "Segoe UI".into() }
}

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

/// What a dialog puts first in itself while it may not be closed: it covers the window around it, so a click beside it does
/// nothing. (Esc: the dialog keeps the key to itself.)
pub fn shield() -> Div {
    div().absolute().top(px(-4000.0)).left(px(-4000.0)).size(px(9000.0)).occlude()
}
