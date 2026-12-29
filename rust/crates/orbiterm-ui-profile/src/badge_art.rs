//! The badges' art, as badge-art.js: drawn as vectors in fixed colours (a coin struck in its tier's metal, a medal on a ribbon,
//! a few one-offs with colours of their own), or the picture from the API's catalog when it has one. Also the catalog: names,
//! "how", tier names.

use crate::common::{self, text_if};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, tp};
use orbiterm_ui::{em, pictures};
use serde_json::Value;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// [rim dark, rim, shine, field]
type Metal = [String; 4];

const METALS: [[&str; 4]; 5] = [
    ["#5c2f12", "#c98a55", "#f2c08d", "#7a4019"], // bronze
    ["#4f5963", "#c7d0d8", "#ffffff", "#7d8893"], // silver
    ["#7a5208", "#f2b93b", "#fff1a8", "#a36f0a"], // gold
    ["#0f5f80", "#59d0f5", "#e8fdff", "#1d86ad"], // diamond
    ["#3c1460", "#b061f0", "#f3d9ff", "#6a2aa0"], // legend
];
/// The Service Medal's levels, as CS:GO's.
const SERVICE: [&str; 6] = ["#8c959e", "#4fb35a", "#3f7fd6", "#8a5cf5", "#e8559c", "#e23b3b"];

fn solo(id: &str) -> Option<[&'static str; 4]> {
    Some(match id {
        "mac" => ["#2c3238", "#aab4bd", "#ffffff", "#11161b"],
        "windows" => ["#0d3d73", "#3d8fe6", "#cfe6ff", "#071b33"],
        "both" => ["#3a2a5c", "#9b86e8", "#efe9ff", "#140f22"],
        "founder" => ["#0b0b0b", "#d4a531", "#fff0b8", "#0d0a05"],
        "polyglot" => ["#6b2a0f", "#f08a2c", "#ffe1b3", "#1a0d05"],
        _ => return None,
    })
}

/// The emblems on a 24x24 grid; `class="s"` strokes and `class="f"` fills take the metal.
fn emblem(id: &str) -> &'static str {
    match id {
        "mac" => r#"<rect x="4" y="5" width="16" height="11" rx="1.6" class="s"/><path class="s" d="M2 18.5h20l-1.5 1.5h-17z"/>"#,
        "windows" => r#"<rect x="3.5" y="4.5" width="17" height="15" rx="1.6" class="s"/><path class="s" d="M3.5 8.5h17"/><circle cx="6" cy="6.5" r=".7" class="f"/><circle cx="8.2" cy="6.5" r=".7" class="f"/>"#,
        "both" => r#"<rect x="2.5" y="5" width="11" height="8" rx="1.2" class="s"/><path class="s" d="M1.5 15h13"/><rect x="11.5" y="9" width="10" height="10" rx="1.2" class="s"/><path class="s" d="M11.5 12h10"/>"#,
        "week" => r#"<rect x="3.5" y="5" width="17" height="15" rx="1.8" class="s"/><path class="s" d="M3.5 9.5h17M8 3v4M16 3v4"/><path class="f" d="M6 17h2v-3H6zM9.5 17h2v-4.5h-2zM13 17h2v-6h-2zM16.5 17h2v-7.5h-2z"/>"#,
        "streak" => r#"<path class="s" d="M3 18l4.5-5 3.5 3 4.5-6 2.5 2.5L21 8"/><path class="s" d="M17 8h4v4"/>"#,
        "fire" => r#"<path class="f" d="M12 2.5c.6 3.2-1.6 4.9-3 6.8C7.6 11.2 6.5 13 6.5 15.2c0 3.3 2.5 6.3 5.5 6.3s5.5-2.6 5.5-6.1c0-2.4-1.2-4.1-2.3-5.4.1 1.6-.4 2.9-1.6 3.6.4-3.8-.6-7.7-1.6-11.1z"/><path d="M12 13.5c1.6 1.4 2.4 2.7 2.4 4.1 0 1.6-1.1 2.8-2.4 2.8s-2.4-1.1-2.4-2.6c0-1.4.9-2.6 2.4-4.3z" fill="rgba(0,0,0,.35)"/>"#,
        "hours" => r#"<path class="s" d="M6.5 3h11M6.5 21h11M7.5 3c0 4.5 4.5 5.5 4.5 9s-4.5 4.5-4.5 9M16.5 3c0 4.5-4.5 5.5-4.5 9s4.5 4.5 4.5 9"/><path class="f" d="M9 19.5c1-1.6 2-2.3 3-2.3s2 .7 3 2.3z"/>"#,
        "claude" => r#"<path class="f" d="M12 2l1.4 6.2L18.4 4l-3.6 5.2 6.4-.4-5.9 2.4 5.9 2.4-6.4-.4 3.6 5.2-5-4.2L12 22l-1.4-6.2L5.6 20l3.6-5.2-6.4.4 5.9-2.4-5.9-2.4 6.4.4L5.6 4l5 4.2z"/>"#,
        "codex" => r#"<path class="s" d="M9 5c-2.5 0-3 1.2-3 3v1.8c0 1.2-.8 2.2-2.2 2.2 1.4 0 2.2 1 2.2 2.2V16c0 1.8.5 3 3 3M15 5c2.5 0 3 1.2 3 3v1.8c0 1.2.8 2.2 2.2 2.2-1.4 0-2.2 1-2.2 2.2V16c0 1.8-.5 3-3 3"/><circle cx="12" cy="12" r="1.3" class="f"/>"#,
        "gemini" => r#"<path class="f" d="M12 2c.7 5.3 4.7 9.3 10 10-5.3.7-9.3 4.7-10 10-.7-5.3-4.7-9.3-10-10 5.3-.7 9.3-4.7 10-10z"/>"#,
        "antigravity" => r#"<path class="s" d="M12 3v11"/><path class="s" d="M8 7l4-4 4 4"/><ellipse class="s" cx="12" cy="17.5" rx="8" ry="2.6"/>"#,
        "cursor" => r#"<path class="s" d="M12 2.8l8 4.6v9.2l-8 4.6-8-4.6V7.4z"/><path class="f" d="M12 2.8l8 4.6-8 4.6-8-4.6z"/><path class="s" d="M12 12v9.2"/>"#,
        "polyglot" => r#"<circle cx="9" cy="9.5" r="5" class="s"/><circle cx="15" cy="9.5" r="5" class="s"/><circle cx="12" cy="14.5" r="5" class="s"/>"#,
        "squad" => r#"<circle cx="9" cy="8" r="3" class="s"/><path class="s" d="M3.5 19c.5-3.4 2.7-5.5 5.5-5.5s5 2.1 5.5 5.5"/><circle cx="16.5" cy="9" r="2.5" class="s"/><path class="s" d="M15.5 13.6c2.8.1 4.5 2.1 5 5"/>"#,
        "voice" => r#"<path class="s" d="M12 2.5c3 2 4.5 5.2 4.5 9.2V16h-9v-4.3c0-4 1.5-7.2 4.5-9.2z"/><circle cx="12" cy="9.5" r="1.6" class="f"/><path class="s" d="M7.5 13.5L5 17l2.5 1M16.5 13.5L19 17l-2.5 1M10 19l2 2.5 2-2.5"/>"#,
        "idea" => r#"<path class="s" d="M12 3a6 6 0 0 0-3.6 10.8c.8.6 1.1 1.4 1.1 2.2v.5h5V16c0-.8.3-1.6 1.1-2.2A6 6 0 0 0 12 3z"/><path class="s" d="M9.8 19h4.4M10.5 21.5h3"/><path class="f" d="M11.3 9h1.4l-.3 4h-.8z"/>"#,
        "tenure" => r#"<path class="s" d="M12 2.5l7.5 3v6c0 4.5-3.2 8.3-7.5 10-4.3-1.7-7.5-5.5-7.5-10v-6z"/><path class="s" d="M8 11l4 2.5 4-2.5M8 14.5l4 2.5 4-2.5"/>"#,
        "founder" => r#"<path class="f" d="M3 18l1.2-10 4.6 4.5L12 5l3.2 7.5L19.8 8 21 18z"/><path class="s" d="M3 20.5h18"/>"#,
        _ => r#"<circle cx="12" cy="12" r="6" class="s"/>"#,
    }
}

/// A colour lighter (amount > 0) or darker.
fn shade(hex: &str, amount: f32) -> String {
    let v = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0);
    let ch = [(v >> 16) & 255, (v >> 8) & 255, v & 255].map(|c| {
        let c = c as f32;
        (if amount > 0.0 { c + (255.0 - c) * amount } else { c * (1.0 + amount) }).round().clamp(0.0, 255.0) as u32
    });
    format!("#{:02x}{:02x}{:02x}", ch[0], ch[1], ch[2])
}

fn clean_id(id: &str) -> String {
    id.to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(64).collect()
}

fn metal(id: &str, tier: i64) -> Metal {
    if id.starts_with("service-") {
        let c = SERVICE[(tier.max(1) - 1).clamp(0, 5) as usize];
        return [shade(c, -0.55), c.to_owned(), shade(c, 0.55), shade(c, -0.25)];
    }
    let pick = |i: usize| METALS[i].map(str::to_owned);
    if id.starts_with("season-") {
        return pick((tier.max(1) as usize).min(4) - 1);
    }
    if let Some(s) = solo(id) {
        return s.map(str::to_owned);
    }
    pick((tier.clamp(1, 5) - 1) as usize)
}

/// The rim's colour, for a badge's glow (--q in the CSS).
pub fn glow(id: &str, tier: i64) -> Hsla {
    let m = metal(&clean_id(id), tier);
    common::hex(&m[1]).unwrap_or_else(|| rgb(0x5a5f66).into())
}

/// The same a third brighter, for words in it on a dark ground.
pub fn bright(q: Hsla) -> Hsla {
    let c = Rgba::from(q);
    Rgba { r: (c.r * 1.35).min(1.0), g: (c.g * 1.35).min(1.0), b: (c.b * 1.35).min(1.0), a: c.a }.into()
}

/// A grand reveal: gold and up, a Service Medal, the Founder's, and the ones the catalog names (the hidden ones).
pub fn grand(id: &str, tier: i64) -> bool {
    let id = clean_id(id);
    tier >= 3 || id.starts_with("service-") || id == "founder" || names("grand", &id)
}

/// The grey of a badge that isn't earned.
pub fn grey() -> Hsla {
    rgb(0x5a5f66).into()
}

fn stops(m: &Metal, id: &str) -> String {
    format!(
        "<linearGradient id=\"{id}r\" x1=\"0\" y1=\"0\" x2=\"1\" y2=\"1\"><stop offset=\"0\" stop-color=\"{2}\"/><stop offset=\".35\" stop-color=\"{1}\"/><stop offset=\".7\" stop-color=\"{3}\"/><stop offset=\"1\" stop-color=\"{0}\"/></linearGradient>\
         <linearGradient id=\"{id}e\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop offset=\"0\" stop-color=\"{2}\"/><stop offset=\".55\" stop-color=\"{1}\"/><stop offset=\"1\" stop-color=\"{3}\"/></linearGradient>\
         <radialGradient id=\"{id}f\" cx=\".5\" cy=\".35\" r=\".75\"><stop offset=\"0\" stop-color=\"#2a1f16\" stop-opacity=\".9\"/><stop offset=\"1\" stop-color=\"#0a0705\"/></radialGradient>",
        m[0], m[1], m[2], m[3]
    )
}

/// A coin: a reeded rim in the metal, a dark field, the emblem struck in the metal, a shine across the top.
fn coin(emblem: &str, id: &str, sparkle: bool) -> String {
    let mut reeds = String::new();
    for i in 0..48 {
        let a = i as f32 / 48.0 * std::f32::consts::TAU;
        reeds += &format!("<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\"/>", 50.0 + 46.0 * a.cos(), 50.0 + 46.0 * a.sin(), 50.0 + 42.5 * a.cos(), 50.0 + 42.5 * a.sin());
    }
    format!(
        "<circle cx=\"50\" cy=\"50\" r=\"48\" fill=\"url(#{id}r)\"/><g stroke=\"rgba(0,0,0,.28)\" stroke-width=\"1.2\">{reeds}</g>\
         <circle cx=\"50\" cy=\"50\" r=\"40\" fill=\"url(#{id}f)\" stroke=\"url(#{id}e)\" stroke-width=\"3\"/>\
         <circle cx=\"50\" cy=\"50\" r=\"35.5\" fill=\"none\" stroke=\"rgba(255,255,255,.08)\" stroke-width=\"1\"/>\
         <g transform=\"translate(26 26) scale(2)\">{emblem}</g>\
         <path d=\"M14 38 A38 38 0 0 1 86 38 A44 30 0 0 0 14 38z\" fill=\"rgba(255,255,255,.12)\"/>{}",
        if sparkle {
            "<path d=\"M78 16l2 5 5 2-5 2-2 5-2-5-5-2 5-2z\" fill=\"#fff\"/><path d=\"M20 76l1.3 3.2 3.2 1.3-3.2 1.3-1.3 3.2-1.3-3.2-3.2-1.3 3.2-1.3z\" fill=\"#e8fdff\"/>"
        } else {
            ""
        }
    )
}

/// A medal on a ribbon. Its label (Q1, the level) and the year are text, which `art_view` puts over it.
fn medal(ribbon: [&str; 2], id: &str) -> String {
    format!(
        "<path d=\"M30 2h16l6 30-14 6z\" fill=\"{0}\"/><path d=\"M54 2h16L62 38l-14-6z\" fill=\"{1}\"/>\
         <path d=\"M30 2h16l2 9H32z\" fill=\"rgba(0,0,0,.25)\"/><path d=\"M54 2h16l-2 9H52z\" fill=\"rgba(0,0,0,.25)\"/>\
         <circle cx=\"50\" cy=\"62\" r=\"34\" fill=\"url(#{id}r)\"/>\
         <circle cx=\"50\" cy=\"62\" r=\"27\" fill=\"url(#{id}f)\" stroke=\"url(#{id}e)\" stroke-width=\"2.5\"/>\
         <path d=\"M50 41l4.6 9.4 10.4 1.5-7.5 7.3 1.8 10.3L50 64.6l-9.3 4.9 1.8-10.3-7.5-7.3 10.4-1.5z\" fill=\"url(#{id}e)\" opacity=\".22\"/>\
         <path d=\"M24 52 A28 28 0 0 1 76 52 A32 22 0 0 0 24 52z\" fill=\"rgba(255,255,255,.12)\"/>",
        ribbon[0], ribbon[1]
    )
}

/// What a drawn medal says: its level or quarter, and its year.
fn medal_text(id: &str, tier: i64) -> Option<(String, String)> {
    if let Some(year) = id.strip_prefix("service-") {
        return Some((tier.max(1).to_string(), year.to_owned()));
    }
    let (year, quarter) = id.strip_prefix("season-")?.split_once('-')?;
    Some((format!("Q{quarter}"), year.to_owned()))
}

/// The badge drawn as SVG (no text). `veiled`: a tier nobody holds yet, a dark coin without emblem.
pub fn draw(id: &str, tier: i64, veiled: bool) -> String {
    let id = clean_id(id);
    let m = metal(&id, tier);
    let uid = "g";
    let body = if id.starts_with("service-") {
        medal([&shade(&m[1], -0.15), &shade(&m[1], -0.4)], uid)
    } else if id.starts_with("season-") {
        medal(["#c2410c", "#7c2d12"], uid)
    } else if veiled {
        coin("", uid, false)
    } else {
        coin(emblem(&id), uid, tier >= 4 && solo(&id).is_none())
    };
    // The classes of the emblems become plain attributes, which every renderer takes.
    let body = body
        .replace("class=\"s\"", &format!("fill=\"none\" stroke=\"url(#{uid}e)\" stroke-width=\"1.8\" stroke-linecap=\"round\" stroke-linejoin=\"round\""))
        .replace("class=\"f\"", &format!("fill=\"url(#{uid}e)\""));
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 100 100\" width=\"100\" height=\"100\"><defs>{}</defs>{body}</svg>", stops(&m, uid))
}

// ---------- the catalog ----------

#[derive(Default)]
struct Catalog {
    value: Option<Arc<Value>>,
    asked: Option<Instant>,
    read_disk: bool,
    /// The drawn ones, by badge, tier, pixels and veil.
    drawn: HashMap<(String, i64, u32, bool), Option<Arc<RenderImage>>>,
}

thread_local!(static CATALOG: RefCell<Catalog> = RefCell::default());

const ART_BASE: &str = "https://orbiterm-files.s3.eu-central-1.amazonaws.com/public/badges/";

fn file() -> std::path::PathBuf {
    orbiterm_base::paths::data().join("badgeCatalog2.json")
}

/// The catalog the last start left, or the one fetched since. Only the windows' thread asks.
fn cat() -> Option<Arc<Value>> {
    CATALOG.with_borrow_mut(|c| {
        if !c.read_disk {
            c.read_disk = true;
            c.value = std::fs::read(file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).map(Arc::new);
        }
        c.value.clone()
    })
}

/// Takes the API's catalog (`GET v1/badges/catalog`); kept for the next start.
pub fn set_catalog(value: Value, cx: &mut App) {
    if value.get("art").is_none() || value.get("base").is_none() {
        return;
    }
    if let Ok(bytes) = serde_json::to_vec(&value) {
        let _ = std::fs::create_dir_all(orbiterm_base::paths::data());
        let _ = std::fs::write(file(), bytes);
    }
    CATALOG.with_borrow_mut(|c| (c.read_disk, c.value) = (true, Some(Arc::new(value))));
    cx.refresh_windows();
}

/// Asks for the catalog (at most once a minute), when a badge is not in the one kept.
pub fn refresh(cx: &mut App) {
    let due = CATALOG.with_borrow_mut(|c| {
        let due = c.asked.is_none_or(|a| a.elapsed() > Duration::from_secs(60));
        if due {
            c.asked = Some(Instant::now());
        }
        due
    });
    if !due {
        return;
    }
    let task = orbiterm_ui::online::ask(cx, orbiterm_cloud::badges::catalog);
    cx.spawn(async move |cx| {
        if let Ok(v) = task.await {
            cx.update(|cx| set_catalog(v, cx));
        }
    })
    .detach();
}

/// Whether the catalog's list `key` names the badge.
fn names(key: &str, id: &str) -> bool {
    cat().is_some_and(|c| c.get(key).and_then(Value::as_array).is_some_and(|a| a.iter().any(|x| x.as_str() == Some(id))))
}

/// Whether the catalog knows the badge (its name, its pictures).
pub fn known(id: &str) -> bool {
    let id = clean_id(id);
    cat().is_some_and(|c| id.starts_with("season-") || id.starts_with("service-") || c.get("names").and_then(|n| n.get(&id)).is_some())
}

fn art_key(id: &str, cat: &Value) -> String {
    if id.starts_with("season-") {
        return "season".into();
    }
    if id.starts_with("service-") {
        let years: Vec<i64> = cat.get("serviceYears").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_i64).collect()).unwrap_or_default();
        let y: i64 = id.strip_prefix("service-").unwrap_or_default().parse().unwrap_or(0);
        let y = years.iter().rev().find(|x| **x <= y).or(years.first()).copied().unwrap_or(y);
        return format!("service-{y}");
    }
    id.to_owned()
}

/// Whether somebody holds this tier, so its picture may show (tier 0 always).
pub fn revealed(id: &str, tier: i64) -> bool {
    let id = clean_id(id);
    match cat() {
        Some(cat) => tier <= cat.get("reached").and_then(|r| r.get(art_key(&id, &cat))).and_then(Value::as_i64).unwrap_or(0),
        None => false,
    }
}

fn catalog_url(id: &str, tier: i64) -> Option<String> {
    let cat = cat()?;
    let key = art_key(id, &cat);
    let t = tier.max(1);
    let art = cat.get("art")?;
    let file = art.get(format!("{key}-{t}")).or_else(|| if tier == 0 { art.get(format!("{key}-1")) } else { None })?.as_str()?;
    let ok = file.len() > 5 && file.ends_with(".webp") && file[..file.len() - 5].bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c));
    (ok && cat.get("base")?.as_str()? == ART_BASE).then(|| format!("{ART_BASE}{file}"))
}

fn drawn(id: &str, tier: i64, px: u32, veil: bool, cx: &mut App) -> Option<Arc<RenderImage>> {
    let key = (id.to_owned(), tier, px, veil);
    if let Some(p) = CATALOG.with_borrow(|c| c.drawn.get(&key).cloned()) {
        return p;
    }
    let made = common::svg_picture(&draw(id, tier, veil), px, cx);
    CATALOG.with_borrow_mut(|c| c.drawn.insert(key, made.clone()));
    made
}

/// The badge `id` at `tier` (0: not earned), `side` points wide, as something to draw: the catalog's picture, else the vector
/// coin. `veil`: a tier nobody holds yet is a dark silhouette. The bool: it is drawn here (a medal then lacks its words).
pub fn art(id: &str, tier: i64, side: u32, veil: bool, cx: &mut App) -> (Option<Arc<RenderImage>>, bool) {
    let id = clean_id(id);
    let tier = tier.clamp(0, 99);
    let out = revealed(&id, tier);
    if !known(&id) || !out && !veil && tier > 0 {
        refresh(cx);
    }
    // Twice the points, for a sharp edge on a retina screen.
    let px = side * 2;
    if veil && !out {
        return (drawn(&id, tier, px, true, cx), false);
    }
    match catalog_url(&id, tier).and_then(|url| pictures::picture(&url, px, cx)) {
        Some(p) => (Some(p), false),
        None => (drawn(&id, tier, px, false, cx), true),
    }
}

/// Whether the catalog has a picture for it, so that a drawn one (`art`) only stands in until it is here.
pub fn pictured(id: &str, tier: i64) -> bool {
    catalog_url(&clean_id(id), tier.clamp(0, 99)).is_some()
}

/// An element showing the badge, `side` em wide; grey when `tier` is 0.
pub fn view(id: &str, tier: i64, side: f32, cx: &mut App) -> Div {
    art_view(id, tier, side, false, cx)
}

/// The same; with `veil` a tier nobody holds yet is a dark silhouette.
pub fn art_view(id: &str, tier: i64, side: f32, veil: bool, cx: &mut App) -> Div {
    let (picture, here) = art(id, tier, (side * 14.0).ceil() as u32, veil, cx);
    let frame = div().relative().flex_none().size(em(side));
    let Some(picture) = picture else { return frame };
    let words = here.then(|| medal_text(&clean_id(id), tier)).flatten().map(|(label, year)| {
        let shine = common::hex(&metal(&clean_id(id), tier)[2]).unwrap_or_else(white);
        let line = |text: String, top: f32, size: f32| div().absolute().left_0().right_0().top(em(side * top)).flex().justify_center().text_color(shine).font_weight(FontWeight::EXTRA_BOLD).text_size(em(side * size)).line_height(relative(1.0)).child(text);
        let size = if label.chars().count() > 2 { 0.17 } else { 0.22 };
        div().absolute().inset_0().child(line(label, 0.66 - size * 0.86, size).font_family(common::sans())).child(line(year, 0.72, 0.09).font_family(orbiterm_ui::mono()))
    });
    frame.child(img(picture).size_full()).children(words).when(tier == 0, |d| d.opacity(0.45))
}

// ---------- names and texts ----------

fn key_of(id: &str) -> &str {
    if id.starts_with("season-") {
        "season"
    } else if id.starts_with("service-") {
        "service"
    } else {
        id
    }
}

/// A badge's name in the app's language; the API's English one when there is no translation.
pub fn name(id: &str, fallback: &str, _: &mut App) -> String {
    name_of(id, fallback)
}

fn name_of(id: &str, fallback: &str) -> String {
    let id = clean_id(id);
    if let Some(name) = text_if(&format!("badges.{}.name", key_of(&id))) {
        return name;
    }
    if !fallback.is_empty() {
        return fallback.to_owned();
    }
    cat().and_then(|c| c.get("names").and_then(|n| n.get(&id)).and_then(Value::as_str).map(str::to_owned)).unwrap_or_default()
}

fn total() -> String {
    i18n::grouped(1000)
}

fn first_number(s: &str) -> Option<i64> {
    let digits: String = s.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == ',').filter(|c| *c != ',').collect();
    digits.parse().ok()
}

/// What a badge is for, in the app's language.
pub fn how(id: &str, text: &str) -> String {
    let id = clean_id(id);
    if id == "founder" {
        let rest = text.trim_start_matches("You're ");
        if rest.starts_with('#')
            && rest.contains(" of")
            && let Some(no) = first_number(rest)
            && text_if("badges.founder.how_me").is_some()
        {
            let k = if text.starts_with("You") { "badges.founder.how_me" } else { "badges.founder.how_them" };
            return tp(k, &[("no", &no.to_string()), ("total", &total())]);
        }
        if text.ends_with(" left")
            && let Some(left) = text.rsplit(": ").next().and_then(first_number)
            && text_if("badges.founder.how_left").is_some()
        {
            return tp("badges.founder.how_left", &[("left", &i18n::grouped(left)), ("total", &total())]);
        }
        if text.starts_with("All ") && text_if("badges.founder.how_all").is_some() {
            return tp("badges.founder.how_all", &[("total", &total())]);
        }
    }
    if (id == "shark" || id == "reaper") && (text.contains("pull request") || text.contains("security report")) && let Some(n) = first_number(text) {
        let base = format!("badges.{id}.how_{}", if text.contains(" of yours ") { "me" } else { "them" });
        if text_if(&base).is_some() {
            return tp(&base, &[("count", &n.to_string())]);
        }
    }
    let k = format!("badges.{}.how", key_of(&id));
    if text_if(&k).is_some() { tp(&k, &[("total", &total())]) } else { text.to_owned() }
}

/// A metal's name ("Gold"), for a tier of the badges that go by metals.
pub fn metal_name(tier: i64) -> String {
    if (1..=4).contains(&tier) { t(&format!("badges.tier.{tier}")) } else { String::new() }
}

/// Whether the badge has more than one tier: the catalog's list, or what the caller knows.
pub fn is_tiered(id: &str, hint: Option<bool>) -> bool {
    let id = clean_id(id);
    hint == Some(true) || names("tiered", &id) || cat().is_some_and(|c| c.get("tiers").and_then(|t| t.get(&id)).and_then(Value::as_i64).unwrap_or(0) > 1)
}

/// "Gold", a medal's level, a named step ("1 year"), or nothing for a one-off.
pub fn tier_name(id: &str, tier: i64, tiered: Option<bool>, _: &mut App) -> String {
    tier_of(id, tier, tiered)
}

fn tier_of(id: &str, tier: i64, tiered: Option<bool>) -> String {
    let id = clean_id(id);
    let tier = tier.clamp(0, 99);
    if let Some(year) = id.strip_prefix("service-") {
        return tp("badges.level", &[("level", &tier.to_string()), ("year", year)]);
    }
    if let Some(period) = id.strip_prefix("season-") {
        let (year, quarter) = (period.get(..4).unwrap_or(""), period.get(5..).unwrap_or(""));
        return format!("{} · {}", metal_name(tier), tp("badges.season.period", &[("year", year), ("quarter", quarter)]));
    }
    if id == "tenure" || id == "idea" {
        return text_if(&format!("badges.{id}.tier.{tier}"))
            .or_else(|| cat()?.get("tierNames")?.get(&id)?.get((tier - 1).max(0) as usize)?.as_str().map(str::to_owned))
            .unwrap_or_default();
    }
    if !is_tiered(&id, tiered) {
        return String::new();
    }
    let m = metal_name(tier);
    if m.is_empty() { tp("badges.tier.n", &[("n", &tier.to_string())]) } else { m }
}

// ---------- the badge moments (the reveal, the strip in the corner) ----------

/// This art for `orbiterm_ui_moments`.
struct Moments;

#[derive(IntoElement)]
struct Art {
    id: String,
    tier: i64,
    /// The size its picture is asked at (and so cached at).
    size: Pixels,
    /// The size it is drawn at.
    shown: Pixels,
    /// 1: as it is; more: lit up (the slam's white heat).
    bright: f32,
    /// How far a gleam has crossed it (0..1), when one does.
    gleam: Option<f32>,
}

impl RenderOnce for Art {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let side = self.size / em(1.0).to_pixels(window.rem_size());
        let plain = view(&self.id, self.tier, side, cx).size(self.shown);
        if self.bright <= 1.01 && self.gleam.is_none() {
            return plain;
        }
        // Only a picture of the catalog is lit and gleams (badge-art.js `gleam`: nothing for a drawn one).
        let (picture, here) = art(&self.id, self.tier, (side * 14.0).ceil() as u32, false, cx);
        let Some(picture) = picture.filter(|_| !here) else { return plain };
        let lit = lit(&picture);
        let heat = ((self.bright - 1.0) / (HEAT - 1.0)).clamp(0.0, 1.0);
        let over = |part: f32| div().absolute().inset_0().opacity(part);
        plain
            .when(heat > 0.0, |d| d.children(lit.hot().map(|hot| over(heat).child(img(hot).size_full()))))
            .when_some(self.gleam.and_then(|k| Some((k, lit.gleam()?))), |d, (k, bright)| {
                d.children((0..STEPS).map(move |step| {
                    let bright = bright.clone();
                    // The steps lie over each other: each adds what is missing to its own strength (0.85 in the stripe's middle).
                    let strength = |step: usize| 0.85 * (step as f32 + 0.5) / STEPS as f32;
                    let below = if step == 0 { 0.0 } else { strength(step - 1) };
                    over((strength(step) - below) / (1.0 - below)).child(
                        canvas(|_, _, _| {}, move |b, _, window, _| {
                            // The stripe leans 20 degrees: rows thin enough that its edge has no stairs.
                            let (w, h) = (b.size.width.as_f32(), b.size.height.as_f32());
                            let rows = (h / 1.5).ceil().clamp(1.0, 400.0) as usize;
                            let (mid, half) = (w * (-0.5 + 2.0 * k), 0.24 * w + 0.0291 * h);
                            let reach = half * (1.0 - step as f32 / STEPS as f32);
                            for row in 0..rows {
                                let (y0, y1) = (h * row as f32 / rows as f32, h * (row + 1) as f32 / rows as f32);
                                let x = mid - 0.364 * ((y0 + y1) / 2.0 - h / 2.0);
                                let slice = Bounds::from_corners(b.origin + point(px(x - reach), px(y0)), b.origin + point(px(x + reach), px(y1))).intersect(&b);
                                if slice.size.width > px(0.0) {
                                    let _ = window.paint_image(slice, b, Corners::default(), bright.clone(), 0, false);
                                }
                            }
                        })
                        .size_full(),
                    )
                }))
            })
    }
}

/// How many steps of light the gleam's stripe has from its edge to its middle.
const STEPS: usize = 20;
/// How much brighter the slam starts.
const HEAT: f32 = 2.6;

/// A badge's picture lit up, and the gleam's copy of it: each made when the reveal first shows it.
struct Lit {
    from: Arc<RenderImage>,
    hot: OnceCell<Option<Arc<RenderImage>>>,
    gleam: OnceCell<Option<Arc<RenderImage>>>,
}

impl Lit {
    fn hot(&self) -> Option<Arc<RenderImage>> {
        self.hot.get_or_init(|| bake(&self.from, HEAT, 1.0)).clone()
    }

    fn gleam(&self) -> Option<Arc<RenderImage>> {
        self.gleam.get_or_init(|| bake(&self.from, 2.4, 0.4)).clone()
    }
}

thread_local!(static LIT: RefCell<Option<Rc<Lit>>> = const { RefCell::new(None) });

/// brightness(`mul`), then saturate(`sat`).
fn bake(from: &RenderImage, mul: f32, sat: f32) -> Option<Arc<RenderImage>> {
    let size = from.size(0);
    let mut pixels = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, from.as_bytes(0)?.to_vec())?;
    for p in pixels.chunks_exact_mut(4) {
        // Blue, green, red, alpha.
        let lit = [p[0], p[1], p[2]].map(|c| (c as f32 * mul).min(255.0));
        let luma = 0.2126 * lit[2] + 0.7152 * lit[1] + 0.0722 * lit[0];
        for i in 0..3 {
            p[i] = (luma + sat * (lit[i] - luma)).clamp(0.0, 255.0).round() as u8;
        }
    }
    Some(Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(pixels), 1))))
}

fn lit(picture: &Arc<RenderImage>) -> Rc<Lit> {
    LIT.with_borrow_mut(|slot| match slot {
        Some(lit) if Arc::ptr_eq(&lit.from, picture) => lit.clone(),
        _ => slot.insert(Rc::new(Lit { from: picture.clone(), hot: OnceCell::new(), gleam: OnceCell::new() })).clone(),
    })
}

impl orbiterm_ui_moments::Badges for Moments {
    fn name(&self, id: &str) -> String {
        name_of(id, "")
    }

    fn tier_name(&self, id: &str, tier: i64, tiers: i64) -> String {
        tier_of(id, tier, Some(tiers > 1))
    }

    fn grand(&self, id: &str, tier: i64) -> bool {
        grand(id, tier)
    }

    fn glow(&self, id: &str, tier: i64) -> ((u8, u8, u8), (u8, u8, u8)) {
        let m = metal(&clean_id(id), tier);
        let of = |hex: &str| orbiterm_base::color::Rgb::parse(hex).map_or((201, 138, 85), |c| {
            let v = c.to_u32();
            ((v >> 16) as u8, (v >> 8) as u8, v as u8)
        });
        (of(&m[1]), of(&m[2]))
    }

    fn known(&self, id: &str) -> bool {
        known(id)
    }

    fn art(&self, id: &str, tier: i64, size: Pixels) -> AnyElement {
        Art { id: id.to_owned(), tier, size, shown: size, bright: 1.0, gleam: None }.into_any_element()
    }

    fn art_fx(&self, id: &str, tier: i64, size: Pixels, shown: Pixels, bright: f32, gleam: Option<f32>) -> AnyElement {
        Art { id: id.to_owned(), tier, size, shown, bright, gleam }.into_any_element()
    }

    fn rest(&self) {
        LIT.with_borrow_mut(|slot| *slot = None);
    }
}

/// Gives the badge moments this art.
pub fn hook() {
    orbiterm_ui_moments::set_hooks(Arc::new(Moments));
}
