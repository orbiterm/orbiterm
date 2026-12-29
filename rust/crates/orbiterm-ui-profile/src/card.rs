//! The share card's picture: 1200x1500, your week (place, level, hours and a bar a day) in the colours of the theme you wear.
//! share-card.js drew it on a canvas; here it is an SVG that resvg turns into pixels, with the same two fonts, so the picture is
//! the same on the Mac and on Windows. The flame, the podium's metals, the badges and the rank's colour are not a theme's.

use crate::common::upper;
use crate::sharecard::CardData;
use image::RgbaImage;
use orbiterm_base::color::Rgb;
use orbiterm_base::{i18n, t, themes, tp};
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;
use std::fmt::Write;
use std::sync::{Arc, OnceLock};
use usvg::fontdb;

pub const W: u32 = 1200;
pub const H: u32 = 1500;
const P: f64 = 80.0;

const LOGO: &[u8] = include_bytes!("../../../../mac/Resources/web/logo.png");
const FLAME: &str = "M5 0c.4 2.2 3.8 3.6 3.8 7.2A3.8 3.8 0 0 1 1.2 7.2c0-1.6.8-2.6 1.6-3.2-.1 1.2.4 2 1.1 2.4C3.6 4.2 4.2 2 5 0z";
const CROWN: &str = "M2 16h20l1.2-11-5.6 4.6L12 1 6.4 9.6.8 5z";

// ---------- fonts ----------

struct Font {
    family: &'static str,
    weight: u32,
    bytes: &'static [u8],
}

static MEDIUM: Font = Font { family: "Geist", weight: 500, bytes: include_bytes!("../assets/fonts/Geist-Medium.ttf") };
static BOLD: Font = Font { family: "Geist", weight: 700, bytes: include_bytes!("../assets/fonts/Geist-Bold.ttf") };
static HEAVY: Font = Font { family: "Geist", weight: 800, bytes: include_bytes!("../assets/fonts/Geist-ExtraBold.ttf") };
static MONO: Font = Font { family: "Geist Mono SemiBold", weight: 600, bytes: include_bytes!("../../orbiterm-ui/assets/fonts/GeistMono-SemiBold.ttf") };

impl Font {
    fn face(&self) -> Option<ttf_parser::Face<'static>> {
        ttf_parser::Face::parse(self.bytes, 0).ok()
    }

    fn has(&self, c: char) -> bool {
        self.face().is_some_and(|f| f.glyph_index(c).is_some())
    }

    /// How far each letter goes, for text `size` pixels big. A letter another font will draw is taken for a square.
    fn advances(&self, s: &str, size: f64) -> Vec<f64> {
        let Some(face) = self.face() else { return s.chars().map(|_| size * 0.6).collect() };
        let unit = size / f64::from(face.units_per_em());
        s.chars().map(|c| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).map_or(size, |a| f64::from(a) * unit)).collect()
    }

    fn width(&self, s: &str, size: f64) -> f64 {
        self.advances(s, size).iter().sum()
    }

    /// The width of a tracked text (`em` between its letters).
    fn tracked(&self, s: &str, em: f64, size: f64) -> f64 {
        self.width(s, size) + em * size * (s.chars().count().max(1) - 1) as f64
    }

    /// How high a letter stands over the line.
    fn rise(&self, c: char, size: f64) -> f64 {
        let Some(face) = self.face() else { return size * 0.71 };
        let top = face.glyph_index(c).and_then(|g| face.glyph_bounding_box(g)).map_or(0, |b| b.y_max);
        f64::from(top) * size / f64::from(face.units_per_em())
    }

    /// The text, or as much of it as fits in `max` with "…".
    fn fit(&self, s: &str, size: f64, max: f64) -> String {
        if self.width(s, size) <= max {
            return s.to_owned();
        }
        let mut cut: Vec<char> = s.chars().collect();
        while cut.len() > 1 && self.width(&cut.iter().chain(&['…']).collect::<String>(), size) > max {
            cut.pop();
        }
        format!("{}…", cut.iter().collect::<String>().trim_end())
    }
}

/// The card's fonts; `all`: the computer's own too, for a name in letters they don't have. Those are only looked up then.
fn fonts(all: bool) -> Arc<fontdb::Database> {
    static OWN: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    static ALL: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    let own = || {
        let mut db = fontdb::Database::new();
        for f in [&MEDIUM, &BOLD, &HEAVY, &MONO] {
            db.load_font_data(f.bytes.to_vec());
        }
        db
    };
    let cell = if all { &ALL } else { &OWN };
    cell.get_or_init(|| {
        let mut db = own();
        if all {
            db.load_system_fonts();
        }
        Arc::new(db)
    })
    .clone()
}

// ---------- colours ----------

fn mix(a: Rgb, b: Rgb, k: f64) -> Rgb {
    Rgb { r: a.r + (b.r - a.r) * k, g: a.g + (b.g - a.g) * k, b: a.b + (b.b - a.b) * k }
}

fn css(c: Rgb, a: f64) -> String {
    let (r, g, b) = c.bytes();
    format!("rgba({r},{g},{b},{a})")
}

fn of((r, g, b): (u8, u8, u8)) -> Rgb {
    Rgb::from_u32(u32::from_be_bytes([0, r, g, b]))
}

/// The theme's colours, each one for text pushed until it reads (4.5:1) on the card's ground.
pub struct Palette {
    bg: Rgb,
    lit: Rgb,
    dark: bool,
    panel: Rgb,
    deep: Rgb,
    hi: Rgb,
    txt2: Rgb,
    txt3: Rgb,
    soft: Rgb,
    soft_text: Rgb,
    accent: Rgb,
    amber: Rgb,
    amber_text: Rgb,
    molten: [Rgb; 4],
}

impl Palette {
    /// The shown theme's. On the window's thread, which may put another one on for a moment.
    pub fn now() -> Palette {
        let th = themes::current();
        let (bg, soft, amber, accent) = (th.rgb("bg"), th.rgb("accent-soft"), th.rgb("amber"), th.rgb("accent"));
        // Text sits on the ground and, in places, on a glow of the accent over it: the lighter of the two is what counts.
        let mut k = Palette { bg, lit: mix(bg, soft, 0.22), dark: bg.luminance() < 0.4, panel: th.rgb("panel"), deep: th.rgb("deep"), hi: bg, txt2: bg, txt3: bg, soft, soft_text: bg, accent, amber, amber_text: bg, molten: [bg; 4] };
        k.hi = k.legible(th.rgb("hi"), 7.0);
        k.txt2 = k.legible(th.rgb("txt2"), 4.5);
        k.txt3 = k.legible(th.rgb("txt3"), 4.5);
        k.soft_text = k.legible(soft, 4.5);
        k.amber_text = k.legible(amber, 4.5);
        k.molten = [mix(amber, Rgb::WHITE, 0.6), amber, mix(accent, amber, 0.25), mix(accent, Rgb::BLACK, 0.2)].map(|c| k.legible(c, 3.0));
        k
    }

    fn legible(&self, c: Rgb, min: f64) -> Rgb {
        let mut out = c;
        for _ in 0..25 {
            if out.contrast(self.lit) >= min {
                break;
            }
            out = mix(out, if self.dark { Rgb::WHITE } else { Rgb::BLACK }, 0.08);
        }
        out
    }
}

/// The podium's metals (the badges' own): gold, silver, bronze; light, mid and dark.
fn metal(place: i64) -> Option<(Rgb, [Rgb; 3])> {
    let m = |c: [u32; 3]| c.map(Rgb::from_u32);
    Some(match place {
        1 => (of((242, 185, 59)), m([0xfff1a8, 0xf2b93b, 0xa36f0a])),
        2 => (of((199, 208, 216)), m([0xffffff, 0xc7d0d8, 0x7d8893])),
        3 => (of((201, 138, 85)), m([0xf2c08d, 0xc98a55, 0x7a4019])),
        _ => return None,
    })
}

// ---------- drawing ----------

#[derive(Default)]
struct Svg {
    out: String,
    defs: String,
    n: usize,
    pictures: HashMap<String, Arc<Vec<u8>>>,
    /// A letter the card's fonts don't have was written.
    foreign: bool,
}

/// Where a text stands on its `x`.
#[derive(Clone, Copy, PartialEq)]
enum At {
    Start,
    Middle,
    End,
}

struct Ink<'a> {
    font: &'a Font,
    size: f64,
    fill: String,
    /// A shadow's or a glow's `filter`, empty without one.
    filter: String,
}

fn ink(font: &Font, size: f64, fill: Rgb) -> Ink<'_> {
    Ink { font, size, fill: css(fill, 1.0), filter: String::new() }
}

impl Ink<'_> {
    fn lit(mut self, filter: &str) -> Self {
        self.filter = format!(r##" filter="url(#{filter})""##);
        self
    }
}

fn esc(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

impl Svg {
    fn put(&mut self, s: impl AsRef<str>) {
        self.out.push_str(s.as_ref());
    }

    fn id(&mut self) -> String {
        self.n += 1;
        format!("g{}", self.n)
    }

    /// A round glow, brightest in its middle.
    fn glow(&mut self, cx: f64, cy: f64, r: f64, c: Rgb, a: f64) {
        let (id, x, y, d) = (self.id(), cx - r, cy - r, r * 2.0);
        let _ = write!(self.defs, r#"<radialGradient id="{id}" gradientUnits="userSpaceOnUse" cx="{cx}" cy="{cy}" r="{r}"><stop offset="0" stop-color="{}"/><stop offset="1" stop-color="{}"/></radialGradient>"#, css(c, a), css(c, 0.0));
        self.put(format!(r##"<rect x="{x}" y="{y}" width="{d}" height="{d}" fill="url(#{id})"/>"##));
    }

    /// A gradient along the line from `a` to `b`, as a fill.
    fn gradient(&mut self, a: (f64, f64), b: (f64, f64), stops: &[(f64, String)]) -> String {
        let id = self.id();
        let stops: String = stops.iter().map(|(at, c)| format!(r#"<stop offset="{at}" stop-color="{c}"/>"#)).collect();
        let _ = write!(self.defs, r#"<linearGradient id="{id}" gradientUnits="userSpaceOnUse" x1="{}" y1="{}" x2="{}" y2="{}">{stops}</linearGradient>"#, a.0, a.1, b.0, b.1);
        format!("url(#{id})")
    }

    /// A canvas's shadow of blur `blur` in the colour `c`, `dy` lower, for what is drawn inside `x, y, w, h`. Returns its id.
    fn shadow(&mut self, blur: f64, c: String, dy: f64, (x, y, w, h): (f64, f64, f64, f64)) -> String {
        let (id, room) = (self.id(), blur * 1.6 + dy);
        let _ = write!(
            self.defs,
            r#"<filter id="{id}" filterUnits="userSpaceOnUse" color-interpolation-filters="sRGB" x="{}" y="{}" width="{}" height="{}"><feDropShadow dx="0" dy="{dy}" stdDeviation="{}" flood-color="{c}"/></filter>"#,
            x - room,
            y - room,
            w + room * 2.0,
            h + room * 2.0,
            blur / 2.0
        );
        id
    }

    fn text(&mut self, s: &str, x: f64, y: f64, at: At, k: &Ink) {
        self.foreign |= s.chars().any(|c| !c.is_whitespace() && !k.font.has(c));
        let anchor = ["start", "middle", "end"][at as usize];
        self.put(format!(r#"<text x="{x}" y="{y}" text-anchor="{anchor}" font-family="{}" font-weight="{}" font-size="{}" fill="{}"{}>{}</text>"#, k.font.family, k.font.weight, k.size, k.fill, k.filter, esc(s)));
    }

    /// Text with `em` between its letters, each put in its place. Returns its width.
    fn track(&mut self, s: &str, x: f64, y: f64, em: f64, at: At, k: &Ink) -> f64 {
        let w = k.font.tracked(s, em, k.size);
        let mut cx = match at {
            At::Start => x,
            At::Middle => x - w / 2.0,
            At::End => x - w,
        };
        let mut places = String::new();
        for a in k.font.advances(s, k.size) {
            let _ = write!(places, "{cx:.2} ");
            cx += a + em * k.size;
        }
        self.put(format!(r#"<text xml:space="preserve" x="{places}" y="{y}" font-family="{}" font-weight="{}" font-size="{}" fill="{}"{}>{}</text>"#, k.font.family, k.font.weight, k.size, k.fill, k.filter, esc(s)));
        w
    }

    fn picture(&mut self, png: Arc<Vec<u8>>, (x, y, w, h): (f64, f64, f64, f64), more: &str) {
        let name = format!("p{}", self.pictures.len());
        self.put(format!(r#"<image href="{name}" x="{x}" y="{y}" width="{w}" height="{h}" preserveAspectRatio="xMidYMid slice"{more}/>"#));
        self.pictures.insert(name, png);
    }

    /// One pill with its words, its right end at `right` (the top line's); `mark` draws its icon from the pill's left end.
    fn pill(&mut self, right: f64, label: &str, c: Rgb, edge: Rgb, wash: f64, mark: impl FnOnce(&mut Svg, f64)) {
        let k = ink(&MONO, 24.0, c);
        let w = 22.0 + 24.0 + 12.0 + MONO.tracked(label, 0.14, 24.0) + 24.0;
        let l = right - w;
        self.put(format!(r#"<rect x="{l}" y="76" width="{w}" height="52" rx="26" fill="{}" stroke="{}" stroke-width="2"/>"#, css(edge, wash), css(c, 0.55)));
        mark(self, l);
        self.track(label, l + 57.0, 111.0, 0.14, At::Start, &k);
    }
}

fn num(n: i64) -> String {
    i18n::grouped(n)
}

/// 2h 40m, 2h, 45m as pieces, the units in the app's language.
pub fn dur_parts(s: i64) -> Vec<(i64, String)> {
    let m = s.max(0) / 60;
    let (h, mi) = (t("profile.share.unit.h"), t("profile.share.unit.m"));
    match (m / 60, m % 60) {
        (0, m) => vec![(m, mi)],
        (hours, 0) => vec![(hours, h)],
        (hours, m) => vec![(hours, h), (m, mi)],
    }
}

/// The one pill inside the step: none for #1 (the crown says it); TOP x% when it is 10% or better, else BEST RANK YET, else
/// TOP x% up to 50%.
fn pill_text(d: &CardData) -> Option<String> {
    let (pos, total) = d.rank.filter(|(pos, _)| *pos != 1)?;
    let pct = ((100.0 * pos as f64) / total.max(1) as f64).ceil().max(1.0) as i64;
    let top = || upper(&tp("profile.share.top", &[("pct", &pct.to_string())]));
    match pct {
        ..=10 => Some(top()),
        _ if d.best => Some(upper(&t("profile.share.bestRank"))),
        11..=50 => Some(top()),
        _ => None,
    }
}

/// The card as SVG, with the pictures it names.
fn draw(d: &CardData, k: &Palette) -> Svg {
    let mut s = Svg::default();
    let (w, h) = (f64::from(W), f64::from(H));
    let rc = of(d.rc);
    let medal = d.rank.and_then(|(pos, _)| metal(pos));
    let ranked = d.rank.is_some();
    let m = medal.map_or(if ranked { k.accent } else { rc }, |m| m.0);
    let fire = if d.live { d.fire } else { 0 };
    let blue = fire == 2;
    let (flame, flame_glow) = if blue { (of((159, 208, 255)), of((90, 160, 255))) } else { (of((255, 154, 31)), of((255, 120, 10))) };
    // The stage: the step stands on the floor line; with the hours kept off the card, it takes their place.
    let (sx, sw, top) = (300.0, 600.0, 420.0);
    let floor = if d.hours.is_some() { 1070.0 } else { 1240.0 };

    // 1. ground: a stage light from below the step, a wash from the top left, the orbit around the step, scan lines, a vignette
    s.put(format!(r#"<rect width="{w}" height="{h}" fill="{}"/>"#, css(k.bg, 1.0)));
    s.glow(160.0, -40.0, 900.0, k.soft, 0.07);
    s.glow(600.0, floor, 760.0, m, 0.2);
    if fire > 0 {
        s.glow(600.0, floor, 460.0, flame_glow, 0.26);
    }
    let planet = (540.0 * (-2.55f64).cos(), 150.0 * (-2.55f64).sin());
    let halo = s.shadow(18.0, css(k.accent, 0.95), 0.0, (planet.0 - 7.0, planet.1 - 7.0, 14.0, 14.0));
    s.put(format!(
        r##"<g transform="translate(600 {}) rotate(-9.167)" fill="none" stroke-width="2"><ellipse rx="540" ry="150" stroke="{}"/><ellipse rx="700" ry="232" stroke="{}" stroke-dasharray="3 14"/><circle cx="{}" cy="{}" r="6.5" fill="{}" filter="url(#{halo})"/></g>"##,
        top + 320.0,
        css(k.soft, 0.11),
        css(k.soft, 0.07),
        planet.0,
        planet.1,
        css(k.soft_text, 1.0)
    ));
    s.defs.push_str(r##"<pattern id="scan" patternUnits="userSpaceOnUse" width="30" height="3"><rect width="30" height="1" fill="#fff" fill-opacity="0.016"/></pattern><radialGradient id="dark" gradientUnits="userSpaceOnUse" cx="600" cy="720" r="1060"><stop offset="0.302" stop-color="#000" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity="0.5"/></radialGradient>"##);
    s.put(format!(r##"<rect width="{w}" height="{h}" fill="url(#scan)"/><rect width="{w}" height="{h}" fill="url(#dark)"/>"##));

    // 2. top line: which week (left); FINAL for a week that is written down, or the flame (right)
    let week = s.track(&d.week_label, P, 112.0, 0.16, At::Start, &ink(&MONO, 26.0, k.soft_text));
    if !d.week_range.is_empty() {
        s.track(&format!(" · {}", d.week_range), P + week, 112.0, 0.16, At::Start, &ink(&MONO, 26.0, k.txt3));
    }
    if !d.live && d.is_final {
        s.pill(w - P, &upper(&t("profile.share.final")), k.amber_text, k.amber, 0.12, |s, l| {
            let glow = s.shadow(8.0, css(k.amber, 0.7), 0.0, (l + 20.0, 90.0, 30.0, 24.0));
            s.put(format!(r##"<path d="M{} 103L{} 111L{} 93" fill="none" stroke="{}" stroke-width="4" stroke-linecap="round" stroke-linejoin="round" filter="url(#{glow})"/>"##, l + 23.0, l + 31.0, l + 46.0, css(k.amber_text, 1.0)));
        });
    }
    if fire > 0 {
        s.pill(w - P, &upper(&t(if blue { "profile.share.hottest" } else { "profile.share.onFire" })), flame, flame_glow, 0.14, |s, l| {
            let glow = s.shadow(8.0, css(flame_glow, 0.9), 0.0, (l + 22.0, 89.0, 22.0, 26.0));
            s.put(format!(r##"<g filter="url(#{glow})"><path transform="translate({} 89) scale(2.2)" d="{FLAME}" fill="{}"/></g>"##, l + 22.0, css(flame, 1.0)));
        });
    }

    // 3. who: the picture in its rank-coloured frame, the name and tag, LEVEL · RANK; the top three badges on the right
    let (av, ay) = (136.0, 176.0);
    let mid = (P + av / 2.0, ay + av / 2.0 + 23.0);
    let ring = s.shadow(40.0, css(rc, 0.45), 0.0, (P - 6.0, ay - 6.0, av + 12.0, av + 12.0));
    s.put(format!(r##"<rect x="{}" y="{}" width="{side}" height="{side}" rx="9" fill="{}" filter="url(#{ring})"/>"##, P - 6.0, ay - 6.0, css(rc, 1.0), side = av + 12.0));
    s.put(format!(r#"<rect x="{}" y="{}" width="{av3}" height="{av3}" rx="6" fill="{}"/>"#, P - 3.0, ay - 3.0, css(k.panel, 1.0), av3 = av + 6.0));
    let square = |fill: &str| format!(r#"<rect x="{P}" y="{ay}" width="{av}" height="{av}" rx="4" fill="{fill}"/>"#);
    if d.anon {
        s.put(square(&css(mix(k.panel, k.soft, 0.07), 1.0)));
        s.text("?", mid.0, mid.1, At::Middle, &ink(&BOLD, 64.0, k.txt3));
    } else if let Some(p) = &d.art.avatar {
        let _ = write!(s.defs, r#"<clipPath id="face">{}</clipPath>"#, square("#000"));
        s.picture(p.clone(), (P, ay, av, av), r##" clip-path="url(#face)""##);
    } else {
        let wash = s.gradient((P, ay), (P + av, ay + av), &[(0.0, css(rc, 0.6)), (1.0, css(rc, 0.2))]);
        s.put(square(&wash));
        let under = s.shadow(16.0, "rgba(0,0,0,0.45)".into(), 4.0, (P, ay, av, av));
        let letter = d.name.trim().chars().next().map_or("?".to_owned(), |c| c.to_uppercase().to_string());
        s.text(&letter, mid.0, mid.1, At::Middle, &ink(&BOLD, 64.0, k.hi).lit(&under));
    }
    let (side, gap) = (104.0, 14.0);
    let badges = d.art.badges.len() as f64;
    let row = if badges > 0.0 { badges * side + (badges - 1.0) * gap } else { 0.0 };
    for (i, (rim, png)) in d.art.badges.iter().enumerate() {
        let (x, y) = (w - P - row + i as f64 * (side + gap), ay + (av - side) / 2.0);
        s.glow(x + side / 2.0, y + side / 2.0, 74.0, of(*rim), 0.3);
        if let Some(png) = png {
            s.picture(png.clone(), (x, y, side, side), "");
        }
    }
    let nx = P + av + 36.0;
    let room = w - P - if row > 0.0 { row + 32.0 } else { 0.0 } - nx;
    // The #tag always shows whole: when the two don't fit, the name gives way.
    let tag = if d.anon || d.name.is_empty() { "" } else { d.tag.as_str() };
    let tag_room = if tag.is_empty() { 0.0 } else { MEDIUM.width(tag, 40.0) + 6.0 };
    let name = BOLD.fit(&if d.anon { t("profile.share.anonymous") } else { d.name.clone() }, 58.0, room - tag_room);
    s.foreign |= name.chars().any(|c| !c.is_whitespace() && !BOLD.has(c));
    let span = if tag.is_empty() { String::new() } else { format!(r#"<tspan dx="6" font-weight="500" font-size="40" fill="{}">{}</tspan>"#, css(k.txt3, 1.0), esc(tag)) };
    s.put(format!(r#"<text x="{nx}" y="{}" font-family="Geist" font-weight="700" font-size="58" fill="{}">{}{span}</text>"#, ay + 64.0, css(if d.anon { k.txt2 } else { k.hi }, 1.0), esc(&name)));
    let level = format!("{} · {}", upper(&tp("profile.share.level", &[("level", &d.level.to_string())])), upper(&d.rank_name));
    s.track(&level, nx, ay + 114.0, 0.14, At::Start, &ink(&MONO, 24.0, k.legible(rc, 4.5)));

    // 4. the step: the podium's, struck in the metal, standing on the floor; the flame burns inside it from its foot
    let sh = floor - top;
    let step = format!("M{sx} {0}V{1}a40 40 0 0 1 40 -40H{2}a40 40 0 0 1 40 40V{0}Z", floor + 2.0, top + 40.0, sx + sw - 40.0);
    let _ = write!(s.defs, r#"<clipPath id="step"><path d="{step}"/></clipPath>"#);
    let aura = s.shadow(70.0, css(m, 0.3), 0.0, (sx, top, sw, sh + 2.0));
    let wash = s.gradient((0.0, top), (0.0, floor), &[(0.0, css(m, 0.3)), (1.0, css(m, 0.05))]);
    s.put(format!(r##"<path d="{step}" fill="{}" filter="url(#{aura})"/><path d="{step}" fill="{wash}"/><g clip-path="url(#step)">"##, css(k.panel, 1.0)));
    if fire > 0 {
        if let Some(png) = png(&still(sw as u32, sh as u32, blue, d.moment)) {
            s.picture(Arc::new(png), (sx, top, sw, sh), "");
        }
    } else {
        s.glow(600.0, floor, 340.0, m, 0.3);
    }
    s.put(format!(r##"<rect x="{sx}" y="{top}" width="{sw}" height="2" fill="#fff" fill-opacity="0.24"/></g><path d="{step}" fill="none" stroke="{}" stroke-width="2"/>"##, css(m, 0.34)));

    // the numeral: "#7" (ranked) or "LV 23" (not ranked this week); white over a flame, metal or molten without one
    let (pre, big) = match d.rank {
        Some((pos, _)) => ("#".to_owned(), num(pos)),
        None => (upper(&t("profile.share.lv")), d.level.to_string()),
    };
    let (pre_font, pre_part, pre_em) = if ranked { (&HEAVY, 0.46, 0.0) } else { (&MONO, 0.2, 0.14) };
    let widths = |size: f64| (pre_font.tracked(&pre, pre_em, size * pre_part), HEAVY.tracked(&big, -0.04, size));
    let mut size = 320.0;
    while size > 120.0 && widths(size).0 + size * 0.04 + widths(size).1 > sw - 96.0 {
        size -= 8.0;
    }
    let (pw, bw) = widths(size);
    let left = 600.0 - (pw + size * 0.04 + bw) / 2.0;
    let cap = HEAVY.rise('8', size);
    let base = top + 92.0 + cap;
    let around = (left, base - cap, pw + size * 0.04 + bw, cap);
    let (fill, lights) = if fire > 0 {
        let soft = s.shadow(30.0, "rgba(40,12,0,0.85)".into(), 8.0, around);
        (css(Rgb::WHITE, 1.0), vec![soft, s.shadow(3.0, "rgba(40,12,0,1)".into(), 0.0, around)])
    } else {
        let stops: &[Rgb] = medal.as_ref().map_or(&k.molten, |m| &m.1);
        let stops: Vec<_> = stops.iter().enumerate().map(|(i, c)| (i as f64 / (stops.len() - 1) as f64, css(*c, 1.0))).collect();
        (s.gradient((0.0, base - cap), (0.0, base), &stops), vec![s.shadow(48.0, css(m, 0.45), 0.0, around)])
    };
    for light in lights {
        let paint = |font, size| Ink { font, size, fill: fill.clone(), filter: String::new() }.lit(&light);
        let pre_size = size * pre_part;
        s.track(&pre, left, base - cap + pre_font.rise(if ranked { '#' } else { 'L' }, pre_size), pre_em, At::Start, &paint(pre_font, pre_size));
        s.track(&big, left + pw + size * 0.04, base, -0.04, At::Start, &paint(&HEAVY, size));
    }
    if d.rank.is_some_and(|(pos, _)| pos == 1) {
        let gold = s.gradient((0.0, 0.0), (0.0, 18.0), &[(0.0, "#fff1a8".into()), (0.5, "#f2b93b".into()), (1.0, "#a36f0a".into())]);
        let glow = s.shadow(6.0, "rgba(242,185,59,0.75)".into(), 0.0, (552.0, top - 60.0, 96.0, 72.0));
        s.put(format!(r##"<g filter="url(#{glow})"><path transform="translate(552 {}) scale(4)" d="{CROWN}" fill="{gold}"/></g>"##, top - 60.0));
    }
    let sub = d.rank.map_or(d.rank_name.clone(), |(_, total)| tp("profile.share.ofHackers", &[("total", &num(total))]));
    if fire > 0 {
        let under = s.shadow(10.0, "rgba(40,12,0,0.95)".into(), 0.0, (sx, base + 40.0, sw, 50.0));
        s.text(&sub, 600.0, base + 78.0, At::Middle, &Ink { fill: "rgba(255,248,240,0.95)".into(), ..ink(&MEDIUM, 34.0, k.hi) }.lit(&under));
    } else {
        s.text(&sub, 600.0, base + 78.0, At::Middle, &ink(&MEDIUM, 34.0, k.txt2));
    }
    if let Some(pill) = pill_text(d) {
        let (pw, y) = (MONO.tracked(&pill, 0.14, 24.0) + 48.0, base + 112.0);
        s.put(format!(r#"<rect x="{}" y="{y}" width="{pw}" height="50" rx="25" fill="{}" stroke="{}" stroke-width="2"/>"#, 600.0 - pw / 2.0, css(k.deep, 0.62), css(k.amber, 0.55)));
        s.track(&pill, 600.0, y + 34.0, 0.14, At::Middle, &ink(&MONO, 24.0, k.amber_text));
    }

    // the floor: the podium's glowing line
    let line = s.gradient((0.0, 0.0), (w, 0.0), &[(0.0, css(k.soft, 0.0)), (0.16, css(k.soft, 0.55)), (0.84, css(k.soft, 0.55)), (1.0, css(k.soft, 0.0))]);
    let glow = s.shadow(24.0, css(k.accent, 0.6), 0.0, (0.0, floor - 1.0, w, 2.0));
    s.put(format!(r##"<rect y="{}" width="{w}" height="2" fill="{line}" filter="url(#{glow})"/>"##, floor - 1.0));

    // 5. the week: the hours (left) and a bar a day, Monday first (right). Not ranked and no hours this week: all time.
    if let Some(hours) = d.hours {
        week_part(&mut s, k, d, hours, floor + 168.0);
    }

    // 6. the signature: the app's mark and name, what it's for, where to get it
    let y = h - 68.0;
    let glow = s.shadow(12.0, "rgba(255,136,0,0.6)".into(), 0.0, (P, y - 33.0, 48.0, 38.0));
    s.picture(Arc::new(LOGO.to_vec()), (P, y - 33.0, 48.0, 38.0), &format!(r##" filter="url(#{glow})""##));
    let glow = s.shadow(14.0, css(k.accent, 0.55), 0.0, (P + 64.0, y - 24.0, 240.0, 30.0));
    let word = s.track("ORBITERM", P + 64.0, y, 0.2, At::Start, &ink(&MONO, 28.0, k.hi).lit(&glow));
    let (tagline, x) = (t("profile.share.tagline"), P + 64.0 + word + 22.0);
    let room = w - P - MONO.width("orbiterm.dev", 28.0) - 28.0 - x;
    let mut size = 24.0;
    while size > 19.0 && MEDIUM.width(&tagline, size) > room {
        size -= 1.0;
    }
    s.text(&tagline, x, y, At::Start, &ink(&MEDIUM, size, k.txt3));
    s.text("orbiterm.dev", w - P, y, At::End, &ink(&MONO, 28.0, k.soft_text));
    s
}

fn week_part(s: &mut Svg, k: &Palette, d: &CardData, hours: i64, y: f64) {
    let week = hours >= 60;
    let mut x = P;
    for (n, unit) in dur_parts(if week { hours } else { d.total_hours }) {
        x += s.track(&n.to_string(), x, y, -0.04, At::Start, &ink(&HEAVY, 128.0, k.hi)) + 4.0;
        s.text(&unit, x, y, At::Start, &ink(&BOLD, 60.0, k.txt2));
        x += BOLD.width(&unit, 60.0) + 26.0;
    }
    let words = match (week, d.live, d.last) {
        (false, ..) => "profile.share.codedAll",
        (_, true, _) => "profile.share.codedThisWeek",
        (_, _, true) => "profile.share.codedLastWeek",
        _ => "profile.share.codedThatWeek",
    };
    s.text(&t(words), P, y + 54.0, At::Start, &ink(&MEDIUM, 32.0, k.txt2));
    let Some(days) = d.days.as_ref().filter(|_| week) else { return };

    let (left, high) = (652.0, 118.0);
    let wide = f64::from(W) - P - left;
    let col = wide / 7.0;
    let most = days.iter().flatten().copied().fold(8 * 3600, i64::max) as f64;
    // A past week has no today; its best day glows instead.
    let lit = if d.live { d.today.max(0) as usize } else { (0..days.len()).rev().max_by_key(|i| days[*i].unwrap_or(0)).unwrap_or(0) };
    s.put(format!(r#"<rect x="{left}" y="{}" width="{wide}" height="2" fill="{}"/>"#, y + 2.0, css(k.accent, 0.28)));
    // One letter a weekday, Monday first.
    let names = if i18n::lang() == "tr" { ["P", "S", "Ç", "P", "C", "C", "P"] } else { ["M", "T", "W", "T", "F", "S", "S"] };
    for (i, (day, name)) in days.iter().zip(names).enumerate() {
        let (cx, bar) = (left + col * (i as f64 + 0.5), (col * 0.56).round());
        s.text(name, cx, y + 54.0, At::Middle, &ink(&MONO, 22.0, if i == lit { k.hi } else { k.txt3 }));
        let Some(seconds) = *day else {
            s.put(format!(r#"<circle cx="{cx}" cy="{}" r="4" fill="{}"/>"#, y - 10.0, css(k.accent, 0.35)));
            continue;
        };
        let tall = if seconds > 0 { (high * seconds as f64 / most).max(10.0) } else { 5.0 };
        let r = tall.min(8.0);
        let (x, over) = (cx - bar / 2.0, y - tall);
        let shape = format!("M{x} {y}V{}a{r} {r} 0 0 1 {r} -{r}H{}a{r} {r} 0 0 1 {r} {r}V{y}Z", over + r, x + bar - r);
        if seconds > 0 {
            let fill = s.gradient((0.0, over), (0.0, y), &[(0.0, css(mix(k.amber, Rgb::WHITE, 0.75), 1.0)), (0.4, css(k.amber_text, 1.0)), (1.0, css(k.amber, 0.55))]);
            let glow = if i == lit { format!(r##" filter="url(#{})""##, s.shadow(20.0, css(k.accent, 0.75), 0.0, (x, over, bar, tall))) } else { String::new() };
            s.put(format!(r#"<path d="{shape}" fill="{fill}"{glow}/>"#));
        } else {
            s.put(format!(r#"<path d="{shape}" fill="{}"/>"#, css(k.amber, 0.18)));
        }
        // Five hours make a day on fire.
        if seconds >= 5 * 3600 {
            let glow = s.shadow(6.0, "rgba(255,120,10,0.9)".into(), 0.0, (cx - 8.0, over - 30.0, 16.0, 20.0));
            s.put(format!(r##"<g filter="url(#{glow})"><path transform="translate({} {}) scale(1.6)" d="{FLAME}" fill="#ff9a1f"/></g>"##, cx - 8.0, over - 30.0));
        }
    }
}

// ---------- the flame ----------

/// One moment of the fire along the lower edge of a `w`x`h` picture: fire.js's shader, run here once for every pixel. It fades
/// out towards the top. `moment`: seconds into its burning.
fn still(w: u32, h: u32, blue: bool, moment: f32) -> RgbaImage {
    fn hash(x: f32, y: f32) -> f32 {
        let (x, y) = ((x * 123.34).rem_euclid(1.0), (y * 456.21).rem_euclid(1.0));
        let d = x * (x + 45.32) + y * (y + 45.32);
        ((x + d) * (y + d)).rem_euclid(1.0)
    }
    fn noise(x: f32, y: f32) -> f32 {
        let (ix, iy) = (x.floor(), y.floor());
        let ease = |f: f32| f * f * (3.0 - 2.0 * f);
        let (ux, uy) = (ease(x - ix), ease(y - iy));
        let row = |y: f32| hash(ix, y) + (hash(ix + 1.0, y) - hash(ix, y)) * ux;
        row(iy) + (row(iy + 1.0) - row(iy)) * uy
    }
    fn fbm(mut x: f32, mut y: f32) -> f32 {
        let (mut v, mut a) = (0.0, 0.5);
        for _ in 0..3 {
            v += a * noise(x, y);
            (x, y, a) = (x * 2.1 + 13.1, y * 2.1 + 13.1, a * 0.5);
        }
        v
    }
    let step = |a: f32, b: f32, x: f32| {
        let p = ((x - a) / (b - a)).clamp(0.0, 1.0);
        p * p * (3.0 - 2.0 * p)
    };
    let blend = |a: [f32; 3], b: [f32; 3], k: f32| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
    let (pal, share): ([[f32; 3]; 6], f32) = if blue {
        ([[0.16, 0.48, 1.0], [0.42, 0.72, 1.0], [0.66, 0.86, 1.0], [0.95, 0.98, 1.0], [0.78, 0.9, 1.0], [0.82, 0.93, 1.0]], 0.22)
    } else {
        ([[0.92, 0.14, 0.0], [1.0, 0.47, 0.02], [1.0, 0.64, 0.06], [1.0, 0.96, 0.74], [1.0, 0.82, 0.4], [1.0, 0.85, 0.45]], 0.12)
    };
    const REACH: f32 = 360.0;
    const SCALE: f32 = 44.0;
    let tongues = |x: f32, y: f32, d: f32, speed: f32| {
        let (x, y) = (x + (y * 0.8 - moment * 6.0).sin() * 0.1, y * 0.42 - moment * speed);
        fbm(x + fbm(x * 0.7 + moment * 0.5, y * 0.7 + moment * 0.5) * 0.9, y) * 1.5 - d - 0.05
    };
    RgbaImage::from_fn(w, h, |x, row| {
        // The shader counts from the foot.
        let (x, y) = (x as f32 + 0.5, (h - row) as f32 - 0.5);
        let d = y / REACH;
        if d > 1.5 {
            return image::Rgba([0; 4]);
        }
        let (qx, qy) = (x / SCALE, y / SCALE);
        let back = tongues(qx, qy, d, 2.7);
        let front = tongues(qx * 1.3 + 7.3, qy * 1.3 + 7.3, d * 1.5, 3.5);
        let (a_back, a_front) = (step(0.0, 0.06, back), step(0.0, 0.06, front));
        let mut c = blend(pal[0], pal[1], step(0.0, 0.45, back));
        c = blend(c, blend(pal[2], pal[3], step(0.05, 0.5, front)), a_front);
        let mut a = (a_back * 0.9).max(a_front);
        // A hot line along the burning edge, then embers rising past the flames.
        let hot = 1.0 - step(0.0, 0.22, d);
        c = blend(c, pal[4], hot * (1.0 - a_front) * 0.6);
        a = a.max(hot * 0.75);
        let (ex, ey) = (x / (SCALE * 0.85), (y - moment * SCALE * 2.4) / (SCALE * 0.85));
        let (ix, iy) = (ex.floor(), ey.floor());
        if hash(ix, iy) >= 1.0 - share {
            let (ox, oy) = (hash(ix + 3.1, iy + 3.1) - 0.5, hash(ix + 7.7, iy + 7.7) - 0.5);
            let far = (ex - ix - 0.5 + ox * 0.6).hypot(ey - iy - 0.5 + oy * 0.6);
            let ember = (1.0 - step(0.0, 0.13, far)) * (1.5 - d).clamp(0.0, 1.0);
            c = blend(c, pal[5], ember);
            a = a.max(ember);
        }
        let fade = ((row as f32 + 0.5) / (h as f32 * 0.45)).min(1.0) * 0.9;
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        image::Rgba([byte(c[0]), byte(c[1]), byte(c[2]), byte(a * fade)])
    })
}

// ---------- pixels ----------

pub fn png(p: &RgbaImage) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    p.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// The whole picture. Takes a moment: not on the window's thread.
pub fn paint(d: &CardData, look: &Palette) -> Option<RgbaImage> {
    let s = draw(d, look);
    let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}"><defs>{}</defs>{}</svg>"#, s.defs, s.out);
    let mut opt = usvg::Options { fontdb: fonts(s.foreign), font_family: "Geist".into(), ..Default::default() };
    let pictures = s.pictures;
    opt.image_href_resolver.resolve_string = Box::new(move |name, _| pictures.get(name).cloned().map(usvg::ImageKind::PNG));
    let tree = usvg::Tree::from_str(&svg, &opt).inspect_err(|e| tracing::warn!("the share card can't be drawn: {e}")).ok()?;
    let mut pixels = tiny_skia::Pixmap::new(W, H)?;
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut pixels.as_mut());
    // The ground covers every pixel, so there is no transparency to undo.
    RgbaImage::from_raw(W, H, pixels.take())
}
