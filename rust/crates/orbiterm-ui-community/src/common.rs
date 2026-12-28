//! What the screens of this crate share: reading the server's JSON, loading states, error texts and pictures drawn from SVG.

use orbiterm_base::{i18n, t};
use orbiterm_cloud::xp;
use serde_json::Value;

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
    let m = ((orbiterm_base::now_ms() - ms) / 60000.0).round() as i64;
    let count = |k: &str, n: i64| orbiterm_base::tp(k, &[("count", &n.to_string())]);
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

/// Opens a web address in the browser, when it is one that is safe to open.
pub fn open_url(url: &str, cx: &mut gpui::App) {
    if orbiterm_cloud::safeopen::web(url) {
        cx.open_url(url);
    }
}
