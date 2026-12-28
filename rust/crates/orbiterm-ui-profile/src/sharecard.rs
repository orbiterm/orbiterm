//! The share card: a 1200x1500 picture of your week (your place on the board, your level, the hours and a bar for each day),
//! made as an SVG and drawn to pixels by resvg with the app's bundled font, and the sheet that shows it with Copy image, Post
//! on X and Save image. Ports share-card.js and share-card.css.
//!
//! Where it differs from today's: the card's font is JetBrains Mono (the app's bundled font; the web page drew with Geist, which
//! comes as WOFF2 and can't be read here); the picture of your avatar, your badges and the app's mark are not drawn into it yet.

use crate::common::{self, Load};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, now_ms, paths, t, themes, tp};
use orbiterm_cloud::leaderboard::{self, BoardQuery};
use orbiterm_cloud::xp;
use orbiterm_ui::controls::{self};
use orbiterm_ui::{self as ui, c, ca, em, hair, icon, layer, online};
use serde_json::Value;
use std::sync::{Arc, OnceLock};

pub const W: u32 = 1200;
pub const H: u32 = 1500;
const P: f64 = 80.0;

/// What the card shows (share-card.js `data`).
#[derive(Clone, Debug, Default)]
pub struct CardData {
    /// The week's Monday, `YYYY-MM-DD`.
    pub key: String,
    pub live: bool,
    /// A past week that is written down.
    pub final_: bool,
    pub anon: bool,
    pub level: i64,
    pub rank_name: String,
    pub rc: (u8, u8, u8),
    pub best: bool,
    pub week_label: String,
    pub week_range: String,
    pub last: bool,
    /// Your place and how many are on the board; None: not ranked, the card shows the level.
    pub rank: Option<(i64, i64)>,
    pub name: String,
    pub tag: String,
    pub fire: i64,
    /// Seconds for each day, Monday first; None for days to come.
    pub days: Option<Vec<Option<i64>>>,
    pub today: i64,
    /// This week's seconds; None when you keep your hours to yourself.
    pub hours: Option<i64>,
    pub total_hours: i64,
    pub offline: bool,
}

impl CardData {
    /// Made-up numbers for pictures.
    pub fn sample() -> CardData {
        let level = 23;
        CardData {
            key: "2026-12-21".into(),
            live: true,
            final_: false,
            anon: false,
            level,
            rank_name: xp::rank(level).name(),
            rc: xp::rank(level).color,
            best: false,
            week_label: t("profile.share.thisWeek").to_uppercase(),
            week_range: "21 DEC - 27 DEC".into(),
            last: false,
            rank: Some((7, 412)),
            name: "owen watts".into(),
            tag: "#8049".into(),
            fire: 1,
            days: Some(vec![Some(9 * 3600), Some(6 * 3600 + 1200), Some(4 * 3600), Some(0), Some(5 * 3600 + 600), None, None]),
            today: 4,
            hours: Some(24 * 3600 + 2400),
            total_hours: 380 * 3600,
            offline: false,
        }
    }

    fn up(s: &str) -> String {
        s.to_uppercase()
    }

    /// The text "Post on X" puts in the post.
    pub fn caption(&self) -> String {
        let url = "https://orbiterm.dev/?ref=card";
        let line = if let Some((pos, total)) = self.rank {
            let n = tp("profile.share.cap.place", &[("pos", &i18n::grouped(pos)), ("total", &i18n::grouped(total))]);
            if self.live {
                tp("profile.share.cap.live", &[("n", &n)]) + if self.fire > 0 { " 🔥" } else { "" }
            } else {
                let date = chrono::NaiveDate::parse_from_str(&self.key, "%Y-%m-%d").map(ui::fmt::day).unwrap_or_default();
                tp(if self.last { "profile.share.cap.finishedLast" } else { "profile.share.cap.finishedWeek" }, &[("n", &n), ("date", &date)])
            }
        } else {
            tp("profile.share.cap.level", &[("level", &self.level.to_string()), ("rank", &self.rank_name)])
        };
        let hours = match self.hours {
            None => String::new(),
            Some(h) if h >= 60 => tp("profile.share.cap.hours", &[("dur", &dur(h))]),
            Some(_) => tp("profile.share.cap.hoursAll", &[("dur", &dur(self.total_hours))]),
        };
        format!("{line}{}\n\n{url}", if hours.is_empty() { String::new() } else { format!("\n{hours}") })
    }

    pub fn file_name(&self) -> String {
        format!("orbiterm-week-{}.png", self.key)
    }
}

fn dur_parts(s: i64) -> Vec<(i64, String)> {
    let m = s.max(0) / 60;
    let (h, mi) = (t("profile.share.unit.h"), t("profile.share.unit.m"));
    if m < 60 {
        vec![(m, mi)]
    } else if m % 60 != 0 {
        vec![(m / 60, h), (m % 60, mi)]
    } else {
        vec![(m / 60, h)]
    }
}

fn dur(s: i64) -> String {
    dur_parts(s).iter().map(|(n, u)| format!("{n}{u}")).collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------------------------------------------------
// The picture

struct Palette {
    bg: String,
    panel: String,
    deep: String,
    hi: String,
    txt2: String,
    txt3: String,
    soft: String,
    soft_rgb: String,
    accent: String,
    amber: String,
    amber_rgb: String,
    amber_pale: String,
    anon_bg: String,
}

fn palette() -> Palette {
    let th = themes::current();
    let rgb = |k: &str| th.rgb(k);
    let amber = rgb("amber");
    let white = orbiterm_base::color::Rgb::WHITE;
    Palette {
        bg: rgb("bg").hex(),
        panel: rgb("panel").hex(),
        deep: rgb("deep").hex(),
        hi: rgb("hi").hex(),
        txt2: rgb("txt2").hex(),
        txt3: rgb("txt3").hex(),
        soft: rgb("accent-soft").hex(),
        soft_rgb: rgb("accent-soft").triplet(),
        accent: rgb("accent").triplet(),
        amber: amber.hex(),
        amber_rgb: amber.triplet(),
        amber_pale: amber.mix(white, 0.75).hex(),
        anon_bg: rgb("panel").mix(rgb("accent-soft"), 0.07).hex(),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

struct Svg {
    out: String,
    defs: String,
    n: usize,
}

impl Svg {
    fn id(&mut self) -> String {
        self.n += 1;
        format!("g{}", self.n)
    }

    fn glow(&mut self, cx: f64, cy: f64, r: f64, rgb: &str, a: f64) {
        let id = self.id();
        self.defs.push_str(&format!(r#"<radialGradient id="{id}" gradientUnits="userSpaceOnUse" cx="{cx}" cy="{cy}" r="{r}"><stop offset="0" stop-color="rgb({rgb})" stop-opacity="{a}"/><stop offset="1" stop-color="rgb({rgb})" stop-opacity="0"/></radialGradient>"#));
        self.out.push_str(&format!(r#"<rect x="{}" y="{}" width="{}" height="{}" fill="url(#{id})"/>"#, cx - r, cy - r, r * 2.0, r * 2.0));
    }

    fn vgrad(&mut self, y0: f64, y1: f64, stops: &[(f64, String, f64)]) -> String {
        let id = self.id();
        let s: String = stops.iter().map(|(o, col, a)| format!(r#"<stop offset="{o}" stop-color="{col}" stop-opacity="{a}"/>"#)).collect();
        self.defs.push_str(&format!(r#"<linearGradient id="{id}" gradientUnits="userSpaceOnUse" x1="0" y1="{y0}" x2="0" y2="{y1}">{s}</linearGradient>"#));
        format!("url(#{id})")
    }

    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, s: &str, x: f64, y: f64, size: f64, bold: bool, fill: &str, track: f64, anchor: &str) {
        self.out.push_str(&format!(
            r#"<text x="{x}" y="{y}" font-family="JetBrains Mono" font-size="{size}" font-weight="{}" fill="{fill}" letter-spacing="{}" text-anchor="{anchor}">{}</text>"#,
            if bold { 700 } else { 400 },
            track * size,
            esc(s)
        ));
    }
}

const FLAME: &str = "M5 0c.4 2.2 3.8 3.6 3.8 7.2A3.8 3.8 0 0 1 1.2 7.2c0-1.6.8-2.6 1.6-3.2-.1 1.2.4 2 1.1 2.4C3.6 4.2 4.2 2 5 0z";
const CROWN: &str = "M2 16h20l1.2-11-5.6 4.6L12 1 6.4 9.6.8 5z";

/// The pill inside the step: none for #1 (the crown says it), TOP x% when it is 10% or better, else BEST RANK YET, else TOP x% up to 50%.
fn pill_text(d: &CardData) -> String {
    let Some((pos, total)) = d.rank.filter(|(pos, _)| *pos != 1) else { return String::new() };
    let pct = ((100.0 * pos as f64) / total.max(1) as f64).ceil().max(1.0) as i64;
    if pct <= 10 {
        return CardData::up(&tp("profile.share.top", &[("pct", &pct.to_string())]));
    }
    if d.best {
        return CardData::up(&t("profile.share.bestRank"));
    }
    if pct <= 50 { CardData::up(&tp("profile.share.top", &[("pct", &pct.to_string())])) } else { String::new() }
}

fn metal(pos: i64) -> Option<(&'static str, [&'static str; 3])> {
    Some(match pos {
        1 => ("242, 185, 59", ["#fff1a8", "#f2b93b", "#a36f0a"]),
        2 => ("199, 208, 216", ["#ffffff", "#c7d0d8", "#7d8893"]),
        3 => ("201, 138, 85", ["#f2c08d", "#c98a55", "#7a4019"]),
        _ => return None,
    })
}

/// The card as SVG text, 1200x1500.
pub fn card_svg(d: &CardData) -> String {
    let k = palette();
    let mut s = Svg { out: String::new(), defs: String::new(), n: 0 };
    let ranked = d.rank.is_some();
    let m = d.rank.and_then(|(pos, _)| metal(pos));
    let rc = format!("{}, {}, {}", d.rc.0, d.rc.1, d.rc.2);
    let m_rgb = m.map(|m| m.0.to_owned()).unwrap_or_else(|| if ranked { k.accent.clone() } else { rc.clone() });
    let fire = if d.live { d.fire } else { 0 };
    let blue = fire == 2;
    let show_hours = d.hours.is_some();
    let (sx, sw, top) = (300.0, 600.0, 420.0);
    let floor = if show_hours { 1070.0 } else { 1240.0 };
    let (w, h) = (W as f64, H as f64);

    // 1. ground
    s.out.push_str(&format!(r#"<rect width="{w}" height="{h}" fill="{}"/>"#, k.bg));
    s.glow(160.0, -40.0, 900.0, &k.soft_rgb, 0.07);
    s.glow(600.0, floor, 760.0, &m_rgb, 0.2);
    if fire > 0 {
        s.glow(600.0, floor, 460.0, if blue { "90, 160, 255" } else { "255, 120, 10" }, 0.26);
    }
    s.out.push_str(&format!(
        r#"<g transform="translate(600 {}) rotate(-9.2)"><ellipse rx="540" ry="150" fill="none" stroke="rgb({})" stroke-opacity="0.11" stroke-width="2"/><ellipse rx="700" ry="232" fill="none" stroke="rgb({})" stroke-opacity="0.07" stroke-width="2" stroke-dasharray="3 14"/><circle cx="{}" cy="{}" r="6.5" fill="{}"/></g>"#,
        top + 320.0,
        k.soft_rgb,
        k.soft_rgb,
        540.0 * (-2.55f64).cos(),
        150.0 * (-2.55f64).sin(),
        k.soft
    ));
    let vig = s.id();
    s.defs.push_str(&format!(r##"<radialGradient id="{vig}" gradientUnits="userSpaceOnUse" cx="600" cy="720" r="1060"><stop offset="0.3" stop-color="#000" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity="0.5"/></radialGradient>"##));
    s.out.push_str(&format!(r##"<rect width="{w}" height="{h}" fill="url(#{vig})"/>"##));

    // 2. top line: which week, then FINAL or the flame
    let range = if d.week_range.is_empty() { String::new() } else { format!(" · {}", d.week_range) };
    s.text(&d.week_label, P, 112.0, 26.0, true, &k.soft, 0.16, "start");
    if !range.is_empty() {
        let at = P + (d.week_label.chars().count() as f64) * (26.0 * 0.6 + 26.0 * 0.16);
        s.text(&range, at, 112.0, 26.0, true, &k.txt3, 0.16, "start");
    }
    if !d.live && d.final_ {
        let label = CardData::up(&t("profile.share.final"));
        let wd = 22.0 + 24.0 + 12.0 + label.chars().count() as f64 * (24.0 * 0.6 + 24.0 * 0.14) + 24.0;
        let l = w - P - wd;
        s.out.push_str(&format!(r#"<rect x="{l}" y="76" width="{wd}" height="52" rx="26" fill="rgb({})" fill-opacity="0.12" stroke="rgb({})" stroke-opacity="0.55" stroke-width="2"/>"#, k.amber_rgb, k.amber_rgb));
        s.out.push_str(&format!(r#"<path d="M{} 103 L{} 111 L{} 93" fill="none" stroke="{}" stroke-width="4" stroke-linecap="round" stroke-linejoin="round"/>"#, l + 23.0, l + 31.0, l + 46.0, k.amber));
        s.text(&label, l + 58.0, 111.0, 24.0, true, &k.amber, 0.14, "start");
    }
    if fire > 0 {
        let label = CardData::up(&t(if blue { "profile.share.hottest" } else { "profile.share.onFire" }));
        let (col, fill, stroke) = if blue { ("#9fd0ff", "rgba(90,160,255,0.14)", "rgba(159,208,255,0.55)") } else { ("#ff9a1f", "rgba(255,120,10,0.14)", "rgba(255,154,31,0.55)") };
        let wd = 22.0 + 22.0 + 12.0 + label.chars().count() as f64 * (24.0 * 0.6 + 24.0 * 0.14) + 24.0;
        let l = w - P - wd;
        s.out.push_str(&format!(r#"<rect x="{l}" y="76" width="{wd}" height="52" rx="26" fill="{fill}" stroke="{stroke}" stroke-width="2"/>"#));
        s.out.push_str(&format!(r#"<path transform="translate({} 89) scale(2.2)" d="{FLAME}" fill="{col}"/>"#, l + 22.0));
        s.text(&label, l + 56.0, 111.0, 24.0, true, col, 0.14, "start");
    }

    // 3. who: the picture's frame (the first letter), the name, LEVEL · RANK
    let (av, ay) = (136.0, 176.0);
    s.out.push_str(&format!(r#"<rect x="{}" y="{}" width="{}" height="{}" rx="9" fill="rgb({rc})"/>"#, P - 6.0, ay - 6.0, av + 12.0, av + 12.0));
    s.out.push_str(&format!(r#"<rect x="{}" y="{}" width="{}" height="{}" rx="6" fill="{}"/>"#, P - 3.0, ay - 3.0, av + 6.0, av + 6.0, k.panel));
    if d.anon {
        s.out.push_str(&format!(r#"<rect x="{P}" y="{ay}" width="{av}" height="{av}" rx="4" fill="{}"/>"#, k.anon_bg));
        s.text("?", P + av / 2.0, ay + av / 2.0 + 23.0, 64.0, true, &k.txt3, 0.0, "middle");
    } else {
        let g = s.id();
        s.defs.push_str(&format!(r#"<linearGradient id="{g}" gradientUnits="userSpaceOnUse" x1="{P}" y1="{ay}" x2="{}" y2="{}"><stop offset="0" stop-color="rgb({rc})" stop-opacity="0.6"/><stop offset="1" stop-color="rgb({rc})" stop-opacity="0.2"/></linearGradient>"#, P + av, ay + av));
        s.out.push_str(&format!(r##"<rect x="{P}" y="{ay}" width="{av}" height="{av}" rx="4" fill="url(#{g})"/>"##));
        let letter = d.name.trim().chars().next().map_or("?".to_owned(), |c| c.to_uppercase().to_string());
        s.text(&letter, P + av / 2.0, ay + av / 2.0 + 23.0, 64.0, true, &k.hi, 0.0, "middle");
    }
    let nx = P + av + 36.0;
    let nmax = w - P - nx;
    let name = if d.anon { t("profile.share.anonymous") } else { d.name.clone() };
    let tag = if d.anon || d.name.is_empty() { String::new() } else { d.tag.clone() };
    let tag_w = if tag.is_empty() { 0.0 } else { tag.chars().count() as f64 * 40.0 * 0.6 + 6.0 };
    let max_chars = (((nmax - tag_w) / (58.0 * 0.6)).floor() as usize).max(2);
    let shown = common_clip(&name, max_chars);
    s.text(&shown, nx, ay + 64.0, 58.0, true, if d.anon { &k.txt2 } else { &k.hi }, 0.0, "start");
    if !tag.is_empty() {
        s.text(&tag, nx + shown.chars().count() as f64 * 58.0 * 0.6 + 6.0, ay + 64.0, 40.0, false, &k.txt3, 0.0, "start");
    }
    let level_line = format!("{} · {}", CardData::up(&tp("profile.share.level", &[("level", &d.level.to_string())])), CardData::up(&d.rank_name));
    s.text(&level_line, nx, ay + 114.0, 24.0, true, &format!("rgb({rc})"), 0.14, "start");

    // 4. the step
    let sh = floor - top;
    let step = format!("M{sx} {} V{} a40 40 0 0 1 40 -40 H{} a40 40 0 0 1 40 40 V{} Z", floor + 2.0, top + 40.0, sx + sw - 40.0, floor + 2.0);
    let sg = s.vgrad(top, floor, &[(0.0, format!("rgb({m_rgb})"), 0.3), (1.0, format!("rgb({m_rgb})"), 0.05)]);
    s.out.push_str(&format!(r#"<path d="{step}" fill="{}"/><path d="{step}" fill="{sg}"/>"#, k.panel));
    s.glow(600.0, floor, 340.0, &m_rgb, 0.3);
    s.out.push_str(&format!(r##"<rect x="{sx}" y="{top}" width="{sw}" height="2" fill="#fff" fill-opacity="0.24"/><path d="{step}" fill="none" stroke="rgb({m_rgb})" stroke-opacity="0.34" stroke-width="2"/>"##));
    let _ = sh;

    // the numeral: "#7" or "LV 23"
    let (pre, big) = match d.rank {
        Some((pos, _)) => ("#".to_owned(), i18n::grouped(pos)),
        None => (t("profile.share.lv").to_uppercase(), d.level.to_string()),
    };
    let mut size = 320.0;
    let widths = |size: f64| -> f64 {
        let pre_size = if ranked { size * 0.46 } else { size * 0.2 };
        let pw = pre.chars().count() as f64 * (pre_size * 0.6 + if ranked { 0.0 } else { pre_size * 0.14 });
        let bw = big.chars().count() as f64 * (size * 0.6 - size * 0.04);
        pw + size * 0.04 + bw
    };
    while widths(size) > sw - 96.0 && size > 120.0 {
        size -= 8.0;
    }
    let pre_size = if ranked { size * 0.46 } else { size * 0.2 };
    let pw = pre.chars().count() as f64 * (pre_size * 0.6 + if ranked { 0.0 } else { pre_size * 0.14 });
    let total = widths(size);
    let left = 600.0 - total / 2.0;
    let cap = size * 0.73;
    let base = top + 92.0 + cap;
    let stops: Vec<(f64, String, f64)> = match m {
        Some((_, g)) => g.iter().enumerate().map(|(i, c)| (i as f64 / 2.0, (*c).to_owned(), 1.0)).collect(),
        None => {
            let a = themes::current().rgb("amber");
            let ac = themes::current().rgb("accent");
            let white = orbiterm_base::color::Rgb::WHITE;
            let black = orbiterm_base::color::Rgb::BLACK;
            [a.mix(white, 0.6), a, ac.mix(a, 0.25), ac.mix(black, 0.2)].iter().enumerate().map(|(i, c)| (i as f64 / 3.0, c.hex(), 1.0)).collect()
        }
    };
    let ng = s.vgrad(base - cap, base, &stops);
    s.text(&pre, left, base - cap + pre_size * 0.73, pre_size, true, &ng, if ranked { 0.0 } else { 0.14 }, "start");
    s.text(&big, left + pw + size * 0.04, base, size, true, &ng, -0.04, "start");
    if let Some((1, _)) = d.rank {
        s.out.push_str(&format!(r##"<path transform="translate({} {}) scale(4)" d="{CROWN}" fill="#f2b93b"/>"##, 600.0 - 48.0, top - 60.0));
    }
    let sub = match d.rank {
        Some((_, total)) => tp("profile.share.ofHackers", &[("total", &i18n::grouped(total))]),
        None => d.rank_name.clone(),
    };
    s.text(&sub, 600.0, base + 78.0, 34.0, false, &k.txt2, 0.0, "middle");
    let pill = pill_text(d);
    if !pill.is_empty() {
        let wd = pill.chars().count() as f64 * (24.0 * 0.6 + 24.0 * 0.14) + 48.0;
        let py = base + 112.0;
        s.out.push_str(&format!(r#"<rect x="{}" y="{py}" width="{wd}" height="50" rx="25" fill="{}" fill-opacity="0.62" stroke="rgb({})" stroke-opacity="0.55" stroke-width="2"/>"#, 600.0 - wd / 2.0, k.deep, k.amber_rgb));
        s.text(&pill, 600.0, py + 34.0, 24.0, true, &k.amber, 0.14, "middle");
    }

    // the floor: the podium's glowing line
    let lg = s.id();
    s.defs.push_str(&format!(r#"<linearGradient id="{lg}" gradientUnits="userSpaceOnUse" x1="0" y1="0" x2="{w}" y2="0"><stop offset="0" stop-color="rgb({0})" stop-opacity="0"/><stop offset="0.16" stop-color="rgb({0})" stop-opacity="0.55"/><stop offset="0.84" stop-color="rgb({0})" stop-opacity="0.55"/><stop offset="1" stop-color="rgb({0})" stop-opacity="0"/></linearGradient>"#, k.soft_rgb));
    s.out.push_str(&format!(r##"<rect x="0" y="{}" width="{w}" height="2" fill="url(#{lg})"/>"##, floor - 1.0));

    // 5. the week: the hours (left) and a bar a day, Monday first (right)
    if let Some(hours) = d.hours {
        let hy = floor + 168.0;
        let week = hours >= 60;
        let parts = dur_parts(if week { hours } else { d.total_hours });
        let mut hx = P;
        for (n, u) in &parts {
            let ns = n.to_string();
            s.text(&ns, hx, hy, 128.0, true, &k.hi, -0.04, "start");
            hx += ns.chars().count() as f64 * (128.0 * 0.6 - 128.0 * 0.04) + 4.0;
            s.text(u, hx, hy, 60.0, true, &k.txt2, 0.0, "start");
            hx += u.chars().count() as f64 * 60.0 * 0.6 + 26.0;
        }
        let key = if week {
            if d.live { "profile.share.codedThisWeek" } else if d.last { "profile.share.codedLastWeek" } else { "profile.share.codedThatWeek" }
        } else {
            "profile.share.codedAll"
        };
        s.text(&t(key), P, hy + 54.0, 32.0, false, &k.txt2, 0.0, "start");
        if let (true, Some(days)) = (week, &d.days) {
            let (bx, col, bh) = (652.0, (w - P - 652.0) / 7.0, 118.0);
            let topv = days.iter().flatten().copied().fold(8 * 3600, i64::max) as f64;
            let today = if d.live { d.today as usize } else { days.iter().enumerate().max_by_key(|(_, v)| v.unwrap_or(0)).map_or(0, |(i, _)| i) };
            s.out.push_str(&format!(r#"<rect x="{bx}" y="{}" width="{}" height="2" fill="rgb({})" fill-opacity="0.28"/>"#, hy + 2.0, w - P - bx, k.accent));
            let dow = ["M", "T", "W", "T", "F", "S", "S"];
            let dow_tr = ["P", "S", "Ç", "P", "C", "C", "P"];
            for (i, v) in days.iter().enumerate() {
                let cx = bx + col * i as f64 + col / 2.0;
                let bw = (col * 0.56).round();
                let label = if i18n::lang() == "tr" { dow_tr[i] } else { dow[i] };
                s.text(label, cx, hy + 54.0, 22.0, true, if i == today { &k.hi } else { &k.txt3 }, 0.0, "middle");
                let Some(sec) = v else {
                    s.out.push_str(&format!(r#"<circle cx="{cx}" cy="{}" r="4" fill="rgb({})" fill-opacity="0.35"/>"#, hy - 10.0, k.accent));
                    continue;
                };
                let bar = if *sec > 0 { (bh * *sec as f64 / topv).max(10.0) } else { 5.0 };
                if *sec > 0 {
                    let g = s.vgrad(hy - bar, hy, &[(0.0, k.amber_pale.clone(), 1.0), (0.4, k.amber.clone(), 1.0), (1.0, k.amber.clone(), 0.55)]);
                    s.out.push_str(&format!(r#"<path d="M{} {} v-{} a8 8 0 0 1 8 -8 h{} a8 8 0 0 1 8 8 v{} z" fill="{g}"/>"#, cx - bw / 2.0, hy, bar - 8.0, bw - 16.0, bar - 8.0));
                } else {
                    s.out.push_str(&format!(r#"<rect x="{}" y="{}" width="{bw}" height="{bar}" rx="2" fill="rgb({})" fill-opacity="0.18"/>"#, cx - bw / 2.0, hy - bar, k.amber_rgb));
                }
                if *sec >= 5 * 3600 {
                    s.out.push_str(&format!(r##"<path transform="translate({} {}) scale(1.6)" d="{FLAME}" fill="#ff9a1f"/>"##, cx - 8.0, hy - bar - 30.0));
                }
            }
        }
    }

    // 6. the signature
    let fy = h - 68.0;
    s.text("ORBITERM", P, fy, 28.0, true, &k.hi, 0.2, "start");
    let word_end = P + 8.0 * (28.0 * 0.6 + 28.0 * 0.2);
    s.text("orbiterm.dev", w - P, fy, 28.0, true, &k.soft, 0.0, "end");
    let tagline = t("profile.share.tagline");
    let room = w - P - 12.0 * 28.0 * 0.6 - 28.0 - (word_end + 22.0);
    let ts = (room / (tagline.chars().count() as f64 * 0.6)).clamp(18.0, 24.0);
    s.text(&tagline, word_end + 22.0, fy, ts, false, &k.txt3, 0.0, "start");

    format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}"><defs>{}</defs>{}</svg>"#, s.defs, s.out)
}

fn common_clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_owned() } else { s.chars().take(n.saturating_sub(1)).chain(['…']).collect() }
}

fn fonts() -> Arc<usvg::fontdb::Database> {
    static DB: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_font_data(include_bytes!("../../orbiterm-term/assets/JetBrainsMono-Regular.ttf").to_vec());
        db.load_font_data(include_bytes!("../../orbiterm-term/assets/JetBrainsMono-Bold.ttf").to_vec());
        db.set_monospace_family("JetBrains Mono");
        Arc::new(db)
    })
    .clone()
}

/// The SVG as pixels `width` wide, premultiplied RGBA as resvg makes them.
pub fn rasterize(svg: &str, width: u32) -> Option<resvg::tiny_skia::Pixmap> {
    let opt = usvg::Options { fontdb: fonts(), font_family: "JetBrains Mono".into(), ..Default::default() };
    let tree = usvg::Tree::from_str(svg, &opt).ok()?;
    let scale = width as f32 / tree.size().width();
    let mut pixmap = resvg::tiny_skia::Pixmap::new(width, (tree.size().height() * scale).ceil() as u32)?;
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    Some(pixmap)
}

/// The picture as PNG bytes and a small copy to show.
pub fn make(d: &CardData, preview_width: u32) -> Option<(Vec<u8>, image::RgbaImage)> {
    let svg = card_svg(d);
    let full = rasterize(&svg, W)?;
    let small = rasterize(&svg, preview_width)?;
    let png = to_png(&full)?;
    Some((png, unpremultiplied(&small)))
}

fn unpremultiplied(p: &resvg::tiny_skia::Pixmap) -> image::RgbaImage {
    let mut bytes = p.data().to_vec();
    for px in bytes.chunks_exact_mut(4) {
        let a = px[3] as u32;
        if a != 0 && a != 255 {
            for ch in &mut px[..3] {
                *ch = ((*ch as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    image::RgbaImage::from_raw(p.width(), p.height(), bytes).unwrap_or_default()
}

fn to_png(p: &resvg::tiny_skia::Pixmap) -> Option<Vec<u8>> {
    let img = unpremultiplied(p);
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn render_image(img: image::RgbaImage) -> Arc<RenderImage> {
    let mut img = img;
    // The windows draw blue first.
    for p in img.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    Arc::new(RenderImage::new(smallvec::SmallVec::from_elem(image::Frame::new(img), 1)))
}

// ---------------------------------------------------------------------------------------------------------------------
// The data

/// Monday of this week, `YYYY-MM-DD`.
fn local_monday() -> String {
    leaderboard::week_start(chrono::Local::now().date_naive()).format("%Y-%m-%d").to_string()
}

fn add_days(start: &str, n: i64) -> String {
    chrono::NaiveDate::parse_from_str(start, "%Y-%m-%d").map(|d| (d + chrono::Duration::days(n)).format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn range_text(start: &str) -> String {
    let (Ok(a), Ok(b)) = (chrono::NaiveDate::parse_from_str(start, "%Y-%m-%d"), chrono::NaiveDate::parse_from_str(&add_days(start, 6), "%Y-%m-%d")) else { return String::new() };
    format!("{} - {}", ui::fmt::day(a), ui::fmt::day(b)).to_uppercase()
}

/// Monday to Sunday from the API's rolling seven days, ending on `days_end`: days to come are None.
fn live_days(days: &[Value], days_end: Option<&str>) -> (Vec<Option<i64>>, i64) {
    use chrono::Datelike;
    let since = days_end.and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()).map_or(7, |d| d.weekday().number_from_monday() as usize);
    let vals: Vec<Option<i64>> = days.iter().map(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).collect();
    let mut out: Vec<Option<i64>> = vals[vals.len().saturating_sub(since)..].to_vec();
    while out.len() < 7 {
        out.push(None);
    }
    out.truncate(7);
    (out, (since as i64 - 1).min(6))
}

/// What the card needs from the server, for one week (`None`: this one). Blocks: call it off the window's thread.
pub fn fetch(c: &orbiterm_cloud::Client, week: Option<&str>, me: &MeInfo) -> CardData {
    let weeks = leaderboard::weeks(c, "xp", false).ok();
    let cur = weeks.as_ref().and_then(|w| common::opt(w, "current")).unwrap_or_else(local_monday);
    let live = week.is_none_or(|w| w >= cur.as_str());
    let start = if live { cur.clone() } else { week.unwrap_or_default().to_owned() };
    let q = BoardQuery { all_time: false, friends: false, week: (!live).then(|| start.clone()) };
    let board = leaderboard::board(c, &q).ok();
    let row = board.as_ref().and_then(|b| b.me.clone()).filter(|m| common::int(m, "pos") > 0);
    let level = row.as_ref().map(|m| common::int(m, "level")).filter(|l| *l > 0).unwrap_or(me.level.max(1));
    let rk = xp::rank(level);
    let last = start == add_days(&cur, -7);
    let anon = row.as_ref().map_or(me.listed == Some(false), |m| common::b(m, "anon"));
    let (days, today) = match row.as_ref().and_then(|m| m.get("days").and_then(Value::as_array).map(|a| (a, common::opt(m, "daysEnd")))) {
        Some((a, end)) if live => {
            let (d, t) = live_days(a, end.as_deref());
            (Some(d), t)
        }
        Some((a, _)) => (Some(a.iter().take(7).map(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).collect()), -1),
        None => (None, -1),
    };
    let finals: Vec<i64> = weeks.as_ref().map(|w| common::list(w, "weeks").iter().filter(|w| common::b(w, "final") && common::int(w, "place") > 0 && common::s(w, "week") < start).map(|w| common::int(w, "place")).collect()).unwrap_or_default();
    let best = row.as_ref().is_some_and(|m| finals.len() >= 2 && common::int(m, "pos") < *finals.iter().min().unwrap_or(&i64::MAX));
    let who = (!me.name.is_empty()).then(|| (me.name.clone(), me.tag)).or_else(|| row.as_ref().map(|m| (common::s(m, "name"), common::int(m, "tag")))).unwrap_or_default();
    let hours = if me.show_hours { Some(days.as_ref().map_or(0, |d| d.iter().flatten().sum())) } else { None };
    let label = if row.is_some() {
        let l = if live { t("profile.share.thisWeek") } else if last { t("profile.share.lastWeek") } else { tp("profile.share.weekOf", &[("date", &chrono::NaiveDate::parse_from_str(&start, "%Y-%m-%d").map(ui::fmt::day).unwrap_or_default())]) };
        l.to_uppercase()
    } else {
        t("profile.share.allTime").to_uppercase()
    };
    CardData {
        key: start.clone(),
        live: live || row.is_none(),
        final_: !live && board.is_some(),
        anon,
        level,
        rank_name: rk.name(),
        rc: rk.color,
        best,
        week_label: label,
        week_range: if row.is_some() && (live || last) { range_text(&start) } else { String::new() },
        last,
        rank: row.as_ref().map(|m| (common::int(m, "pos"), board.as_ref().map_or(0, |b| b.total).max(common::int(m, "pos")))),
        name: who.0,
        tag: xp::tag_text(Some(who.1)),
        fire: if live { row.as_ref().map_or(0, |m| common::int(m, "fire")) } else { 0 },
        days,
        today,
        hours,
        total_hours: me.total,
        offline: row.is_none() && board.is_none(),
    }
}

/// What the card takes from this computer's own state.
#[derive(Clone, Default)]
pub struct MeInfo {
    pub name: String,
    pub tag: i64,
    pub level: i64,
    pub total: i64,
    pub show_hours: bool,
    pub listed: Option<bool>,
}

fn me_info(cx: &App) -> MeInfo {
    let Some(on) = online::Online::global(cx) else { return MeInfo { show_hours: true, ..Default::default() } };
    let s = &on.read(cx).state;
    let x = s.xp.clone().unwrap_or_default();
    MeInfo { name: s.hacker_name.clone().unwrap_or_default(), tag: s.tag.unwrap_or(0), level: x.level, total: x.total, show_hours: x.show || s.xp.is_none(), listed: x.board }
}

// ---------------------------------------------------------------------------------------------------------------------
// The sheet

#[derive(Clone, PartialEq)]
enum Hint {
    None,
    Copied,
    Posted,
    Saved(String),
    CopyFail,
    SaveFail,
    MakeFail,
}

struct Made {
    d: CardData,
    png: Arc<Vec<u8>>,
    shown: Arc<RenderImage>,
}

pub struct ShareSheet {
    /// Last week, this week: set when the picture can switch.
    weeks: Option<[String; 2]>,
    start: String,
    made: Load<Made>,
    hint: Hint,
    copied: bool,
    seq: u64,
    focus: FocusHandle,
    /// A picture of one screen (no server): nothing is asked.
    seeded: Option<CardData>,
}

impl ShareSheet {
    fn new(week: Option<String>, from_bell: bool, seeded: Option<CardData>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = ShareSheet { weeks: None, start: week.clone().unwrap_or_default(), made: Load::Loading, hint: Hint::None, copied: false, seq: 0, focus: cx.focus_handle(), seeded };
        if this.seeded.is_some() {
            this.paint(None, window, cx);
            return this;
        }
        match week {
            Some(w) => this.paint(Some(w), window, cx),
            None => {
                // Last week | This week when last week has your place; opens on Last week on Mondays and Tuesdays.
                let task = online::ask(cx, |c| leaderboard::weeks(c, "xp", false));
                cx.spawn_in(window, async move |this, cx| {
                    let got = task.await.ok();
                    let _ = this.update_in(cx, |this, window, cx| {
                        let cur = got.as_ref().and_then(|w| common::opt(w, "current")).unwrap_or_else(local_monday);
                        let last = add_days(&cur, -7);
                        let has = got.as_ref().is_some_and(|w| common::list(w, "weeks").iter().any(|r| common::s(r, "week") == last && common::int(r, "place") > 0));
                        if has {
                            use chrono::Datelike;
                            let early = matches!(chrono::Local::now().weekday(), chrono::Weekday::Mon | chrono::Weekday::Tue);
                            this.start = if from_bell || early { last.clone() } else { cur.clone() };
                            this.weeks = Some([last, cur]);
                        } else {
                            this.start = cur;
                        }
                        let start = this.start.clone();
                        this.paint(Some(start), window, cx);
                    });
                })
                .detach();
            }
        }
        this
    }

    fn paint(&mut self, week: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.seq += 1;
        let my = self.seq;
        self.made = Load::Loading;
        self.hint = Hint::None;
        self.copied = false;
        if let Some(w) = &week {
            self.start = w.clone();
        }
        let me = me_info(cx);
        let seeded = self.seeded.clone();
        let client = online::Online::global(cx).map(|o| o.read(cx).cloud.client().clone());
        let task = cx.background_spawn(async move {
            let d = match (seeded, client) {
                (Some(d), _) => d,
                (None, Some(c)) => fetch(&c, week.as_deref(), &me),
                (None, None) => CardData { offline: true, level: me.level.max(1), rank_name: xp::rank(me.level.max(1)).name(), rc: xp::rank(me.level.max(1)).color, week_label: t("profile.share.allTime").to_uppercase(), live: true, name: me.name.clone(), tag: xp::tag_text(Some(me.tag)), total_hours: me.total, hours: me.show_hours.then_some(0), ..Default::default() },
            };
            let made = make(&d, 352 * 2);
            (d, made)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (d, made) = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.seq != my {
                    return;
                }
                this.made = match made {
                    Some((png, small)) => Load::Ready(Made { d, png: Arc::new(png), shown: render_image(small) }),
                    None => Load::Failed("make".into()),
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn copy(&mut self, post: bool, cx: &mut Context<Self>) {
        let Some(m) = self.made.ready() else { return };
        cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, m.png.as_ref().clone())));
        self.hint = if post { Hint::Posted } else { Hint::Copied };
        self.copied = !post;
        cx.notify();
        if post {
            let url = format!("https://x.com/intent/tweet?text={}", percent(&m.d.caption()));
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(600)).await;
                cx.update(|cx| cx.open_url(&url));
            })
            .detach();
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(m) = self.made.ready() else { return };
        let dir = paths::home().join("Downloads");
        let _ = std::fs::create_dir_all(&dir);
        let name = m.d.file_name();
        let mut path = dir.join(&name);
        let mut n = 1;
        while path.exists() {
            n += 1;
            path = dir.join(name.replace(".png", &format!(" ({n}).png")));
        }
        self.hint = match std::fs::write(&path, m.png.as_ref()) {
            Ok(()) => Hint::Saved(path.to_string_lossy().into_owned()),
            Err(e) => {
                tracing::warn!("the share card could not be saved: {e}");
                Hint::SaveFail
            }
        };
        cx.notify();
    }

    fn note(&self) -> String {
        match self.made.ready() {
            Some(m) if m.d.anon => t("profile.share.note.anon"),
            Some(m) if m.d.rank.is_none() => t(if m.d.offline { "profile.share.note.offline" } else { "profile.share.note.nobody" }),
            Some(m) if m.d.hours.is_none() => t("profile.share.note.hidden"),
            _ => t("profile.share.note.normal"),
        }
    }
}

fn percent(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Text with `<b>`, `<kbd>` and `<em>` as pieces (text, marked).
pub fn rich(s: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(open) = rest.find('<') {
        if open > 0 {
            out.push((rest[..open].to_owned(), false));
        }
        let after = &rest[open..];
        let Some(close) = after.find('>') else { break };
        let tag = &after[1..close];
        let end = format!("</{tag}>");
        let inner = &after[close + 1..];
        match inner.find(&end) {
            Some(at) if !tag.starts_with('/') => {
                out.push((inner[..at].to_owned(), true));
                rest = &inner[at + end.len()..];
            }
            _ => rest = &after[close + 1..],
        }
    }
    if !rest.is_empty() {
        out.push((rest.to_owned(), false));
    }
    out
}

fn rich_line(s: &str, size: f32, color: Hsla) -> Div {
    div().flex().flex_wrap().items_baseline().text_size(em(size)).text_color(color).children(rich(s).into_iter().flat_map(|(text, marked)| {
        text.split(' ').map(|w| w.to_owned()).collect::<Vec<_>>().into_iter().map(move |w| div().mr(em(0.28)).text_color(if marked { c("txt") } else { c("txt3") }).font_weight(if marked { FontWeight::SEMIBOLD } else { FontWeight::NORMAL }).child(w))
    }))
}

impl Focusable for ShareSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub const SHARE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M8 10.25V1.75M5.25 4.5 8 1.75l2.75 2.75"/><path d="M5.75 6.75H4.5a1.25 1.25 0 0 0-1.25 1.25v5a1.25 1.25 0 0 0 1.25 1.25h7a1.25 1.25 0 0 0 1.25-1.25V8a1.25 1.25 0 0 0-1.25-1.25h-1.25"/></svg>"##;
const COPY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><rect x="5.25" y="5.25" width="8.5" height="8.5" rx="1.5"/><path d="M10.75 5.25V3.75a1.5 1.5 0 0 0-1.5-1.5h-5.5a1.5 1.5 0 0 0-1.5 1.5v5.5a1.5 1.5 0 0 0 1.5 1.5h1.5"/></svg>"##;
const CHECK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m3.25 8.5 3 3 6.5-7"/></svg>"##;
const SAVE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M8 2v8.25M4.75 7 8 10.25 11.25 7"/><path d="M2.75 11v1.75a1.25 1.25 0 0 0 1.25 1.25h8a1.25 1.25 0 0 0 1.25-1.25V11"/></svg>"##;
const X_LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="#000" d="M12.2 1.5h2.2L9.6 7l5.6 7.5h-4.4L7.4 10l-3.9 4.5H1.3l5.2-5.9L1.1 1.5h4.5l3.1 4.1zm-.8 11.7h1.2L5 2.7H3.7z"/></svg>"##;

fn pill_button(id: &'static str, label: String, mark: &'static str, primary: bool, enabled: bool) -> Stateful<Div> {
    let col = if primary { c("ink") } else { c("txt") };
    let b = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(em(0.5))
        .h(em(3.0))
        .px(em(1.2))
        .rounded_full()
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
                .text_color(col)
        .map(|d| if primary { d.bg(c("accent")).hover(|s| s.bg(c("accent-soft"))) } else { d.bg(black().opacity(0.28)).border_1().border_color(ca("accent", 0.25)).hover(|s| s.border_color(ca("accent", 0.55)).text_color(c("hi"))) })
        .child(icon(mark, 0.95, col))
        .child(label);
    if enabled { b } else { controls::off(b) }
}

impl Render for ShareSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.made.ready().is_some();
        let (pw, ph) = (em(26.0), em(32.5));
        let pre = div().relative().w(pw).h(ph).flex_none().overflow_hidden().rounded(em(1.0)).bg(c("bg")).border_1().border_color(ca("accent", 0.24)).map(|d| match &self.made {
            Load::Ready(m) => d.child(img(m.shown.clone()).size_full().object_fit(ObjectFit::Cover)),
            Load::Loading => d.child(div().size_full().bg(white().opacity(0.04))),
            Load::Failed(_) => d,
        });
        let seg = self.weeks.clone().map(|weeks| {
            let start = self.start.clone();
            let items: Vec<(String, SharedString)> = vec![(weeks[0].clone(), t("profile.share.lastWeekBtn").into()), (weeks[1].clone(), t("profile.share.thisWeekBtn").into())];
            div().mt(em(0.9)).child(controls::segments("which", &start, &items, {
                let this = cx.weak_entity();
                move |week, window, cx| {
                    let week = week.clone();
                    let _ = this.update(cx, |t, cx| t.paint(Some(week), window, cx));
                }
            }))
        });
        let copy_label = if self.copied { format!("✓ {}", t("common.copied")) } else { t("profile.share.copyImage") };
        let mut copy = pill_button("copy", copy_label, if self.copied { CHECK } else { COPY }, true, ready);
        let mut post = pill_button("post", t("profile.share.postX"), X_LOGO, false, ready);
        let mut save = pill_button("save", t("profile.share.saveImage"), SAVE, false, ready);
        if ready {
            copy = copy.on_click(cx.listener(|this, _, _, cx| this.copy(false, cx)));
            post = post.on_click(cx.listener(|this, _, _, cx| this.copy(true, cx)));
            save = save.on_click(cx.listener(|this, _, _, cx| this.save(cx)));
        }
        let key = if cfg!(target_os = "macos") { "⌘V" } else { "Ctrl+V" };
        let hint: Option<(Div, bool)> = match &self.hint {
            Hint::None => None,
            Hint::Copied => Some((rich_line(&tp("profile.share.hint.copy", &[("key", key)]), 0.93, c("amber")), false)),
            Hint::Posted => Some((rich_line(&tp("profile.share.hint.x", &[("key", key)]), 0.93, c("amber")), false)),
            Hint::Saved(path) => {
                let path = path.clone();
                let reveal = t(if cfg!(target_os = "macos") { "profile.share.hint.finder" } else { "profile.share.hint.folder" });
                Some((
                    div()
                        .flex()
                        .gap(em(0.5))
                        .text_color(c("amber"))
                        .child(t("profile.share.hint.saved"))
                        .child(div().id("reveal").cursor_pointer().text_color(c("accent-soft")).underline().child(reveal).on_click(move |_, _, cx| cx.reveal_path(std::path::Path::new(&path)))),
                    false,
                ))
            }
            Hint::CopyFail => Some((div().text_color(c("red")).child(t("profile.share.hint.fail")), true)),
            Hint::SaveFail => Some((div().text_color(c("red")).child(t("profile.share.hint.saveFail")), true)),
            Hint::MakeFail => None,
        };
        let failed = matches!(self.made, Load::Failed(_));
        let side = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(em(20.0))
            .child(div().mr(em(2.5)).text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.7)).child(t("profile.share.title")))
            .children(seg)
            .child(div().mt(em(0.6)).text_color(c("txt2")).child(t("profile.share.sub")))
            .child(div().flex().flex_col().gap(em(0.6)).mt(em(1.4)).child(copy).child(post).child(save))
            .child(div().min_h(em(3.0)).mt(em(0.8)).text_size(em(0.93)).children(hint.map(|h| h.0)).when(failed, |d| {
                d.child(div().flex().gap(em(0.5)).text_color(c("red")).child(t("profile.share.hint.makeFail")).child(div().id("retry").cursor_pointer().text_color(c("accent-soft")).underline().child(t("common.retry")).on_click(cx.listener(|this, _, window, cx| {
                    let start = this.start.clone();
                    this.paint((!start.is_empty()).then_some(start), window, cx);
                }))))
            }))
            .child(div().mt_auto().pt(em(1.0)).border_t_1().border_color(hair()).child(rich_line(&self.note(), 0.85, c("txt3"))));
        div()
            .id("share-sheet")
            .track_focus(&self.focus)
            .relative()
            .flex()
            .gap(em(2.0))
            .p(em(2.0))
            .rounded(em(1.0))
            .border_1()
            .border_color(ca("accent", 0.4))
            .bg(c("panel"))
            .shadow_lg()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let m = &ev.keystroke.modifiers;
                if ev.keystroke.key == "c" && (m.platform || m.control) || ev.keystroke.key == "enter" {
                    this.copy(false, cx);
                    cx.stop_propagation();
                }
            }))
            .child(pre)
            .child(side)
            .child(div().absolute().top(em(0.9)).right(em(0.9)).child(ui::icon_button("x", ui::icons::CLOSE, t("common.close")).on_click(|_, window, cx| layer::close_sheet(window, cx))))
    }
}

/// Share your week: Last week | This week when last week has your place. `from_bell`: opened from the inbox (opens on last week).
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| ShareSheet::new(None, false, None, window, cx));
    layer::sheet(view, window, cx);
}

/// The card of one week (a Monday) with no switch: the board's own week.
pub fn open_week(week: &str, window: &mut Window, cx: &mut App) {
    let week = week.to_owned();
    let view = cx.new(|cx| ShareSheet::new(Some(week), false, None, window, cx));
    layer::sheet(view, window, cx);
}

/// The sheet over numbers that are given (pictures of one screen).
pub fn open_with(d: CardData, weeks: Option<[String; 2]>, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let mut s = ShareSheet::new(None, false, Some(d), window, cx);
        s.start = s.seeded.as_ref().map(|d| d.key.clone()).unwrap_or_default();
        s.weeks = weeks;
        s
    });
    layer::sheet(view, window, cx);
}

/// A button's mark, for the profile's and the leaderboard's Share buttons.
pub const ICON: &str = SHARE;

/// How long the card is kept; unused but keeps `now_ms` honest for callers that cache a card per minute.
pub fn stamp() -> f64 {
    now_ms()
}
