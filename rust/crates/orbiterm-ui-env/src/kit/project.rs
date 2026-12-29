//! A project's tile, the invite hand-off, relative times and the orbit picture.
use super::*;

/// A project tile's looks; variant 0 is the molten accent.
pub(super) const TILES: [(usize, usize); 4] = [(11, 3), (7, 6), (13, 5), (10, 2)];

#[derive(Clone, Copy, PartialEq)]
pub enum Tile {
    Normal,
    /// Shared, but not linked to a folder here.
    Off,
    /// An invite.
    Waiting,
}

/// What SwiftUI's `.saturation(0.35)` and `.colorMultiply(white 0.8)` make of a colour.
pub(super) fn muted(color: Hsla) -> Hsla {
    let o = color.to_rgb();
    let luma = 0.213 * o.r + 0.715 * o.g + 0.072 * o.b;
    let mix = |v: f32| (luma + (v - luma) * 0.35) * 0.8;
    Hsla::from(Rgba { r: mix(o.r), g: mix(o.g), b: mix(o.b), a: o.a })
}

/// A project's tile: a squircle with its letter.
pub fn tile(letter: &str, variant: usize, size: f32, mode: Tile) -> Div {
    let (a, b) = match variant {
        0 => (c("accent-pale"), c("accent")),
        v => (ansi(TILES[(v - 1) % 4].0), ansi(TILES[(v - 1) % 4].1)),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(size))
        .rounded(r(size * 0.3))
        .font_family(sans())
        .text_size(r(size * 0.46))
        .line_height(relative(1.0))
        .font_weight(FontWeight::EXTRA_BOLD)
        .map(|d| match mode {
            Tile::Waiting => d.border(px(1.5)).border_dashed().border_color(ca("accent-soft", 0.7)).text_color(c("accent-soft")),
            Tile::Off => d.bg(blend(muted(a), muted(b))).text_color(c("ink")),
            Tile::Normal => d.bg(blend(a, b)).text_color(c("ink")).shadow(vec![glow(0.26, 20.0, 6.0)]),
        })
        .child(shape::spaced(&shape::upper(letter), -0.04, r(size * 0.46)))
}

/// Who shares, an arc, and the project that waits: an invite in one picture.
pub fn handoff(from: &EnvPerson, letter: &str, variant: usize, size: f32, cx: &mut App) -> Div {
    let art = |svg: &'static str| gpui::svg().data(svg.as_bytes()).absolute().inset_0().w(r(4.5)).h(r(2.5)).text_color(c("accent-soft"));
    div()
        .flex()
        .flex_none()
        .items_center()
        .child(face(from, size, cx))
        .child(div().relative().flex_none().w(r(4.5)).h(r(2.5)).mx(r(-0.25)).child(art(icons::HAND_ARC)).child(art(icons::HAND_HEAD)))
        .child(tile(letter, variant, size, Tile::Waiting))
}

/// "5m ago" / "5 dk. önce": the system's abbreviated relative time, as Swift's RelativeDateTimeFormatter gives it.
/// `at`: seconds since 1970.
pub fn ago(at: f64) -> String {
    let age = (chrono::Utc::now().timestamp() - at as i64).max(0);
    let tr = orbiterm_base::i18n::lang() == "tr";
    let (n, en, tr_unit) = match age {
        0 => return if tr { "\u{15f}imdi" } else { "now" }.to_owned(),
        1..=59 => (age, "s", "sn."),
        60..=3599 => (age / 60, "m", "dk."),
        3600..=86399 => (age / 3600, "h", "sa."),
        86400..=604_799 => (age / 86400, "d", "g\u{fc}n"),
        604_800..=2_591_999 => (age / 604_800, "w", "hf."),
        2_592_000..=31_535_999 => (age / 2_592_000, "mo", "ay"),
        _ => (age / 31_536_000, "y", "y\u{131}l"),
    };
    if tr { format!("{n} {tr_unit} \u{f6}nce") } else { format!("{n}{en} ago") }
}

/// `blur` as css's: twice the radius the Swift app writes.
pub(super) fn glow(alpha: f32, blur: f32, y: f32) -> BoxShadow {
    BoxShadow { color: ca("accent", alpha), offset: point(px(0.0), px(y)), blur_radius: px(blur), spread_radius: px(0.0), inset: false }
}

/// A share as the app draws its sessions: the project is a planet and its people ride the ring (who has not answered yet is
/// dashed). Nothing in it moves. `lit` and `stamp` are for the moment something was shared.
#[derive(Default)]
pub struct Orbit<'a> {
    pub letter: &'a str,
    pub variant: usize,
    pub seats: &'a [(EnvPerson, bool)],
    pub width: f32,
    pub lit: bool,
    pub stamp: bool,
    /// Nothing is shared yet: a document instead of a letter.
    pub empty: bool,
    /// A share that syncs has an ember on its ring.
    pub ember: bool,
}

impl Orbit<'_> {
    pub fn draw(self, cx: &mut App) -> Div {
        let w = self.width;
        let h = w * 112.0 / 176.0;
        let art = |svg: &'static str, color: Hsla| gpui::svg().data(svg.as_bytes()).absolute().inset_0().w(r(w)).h(r(h)).text_color(color);
        let ring = ca("accent-soft", if self.lit { 0.7 } else { 0.34 });
        let planet = w * if self.empty { 0.22 } else { 0.25 };
        let seat = w * if self.seats.len() > 6 { 0.15 } else { 0.17 };
        let n = self.seats.len().max(1) as f32;
        let body = if self.empty {
            tile("", self.variant, planet, Tile::Normal).opacity(0.9).child(ic(icons::DOC, planet * 0.46, c("ink")))
        } else {
            tile(self.letter, self.variant, planet, Tile::Normal)
        };
        let body = if self.lit { body.shadow(vec![glow(0.75, 36.0, 0.0)]) } else { body };
        div()
            .relative()
            .flex_none()
            .w(r(w))
            .h(r(h))
            .child(art(icons::ORBIT_OUTER, ca("accent", 0.22)))
            .child(art(icons::ORBIT_RING, ring))
            .child(div().absolute().left(r((w - planet) / 2.0)).top(r((h - planet) / 2.0)).child(body))
            .child(art(icons::ORBIT_NEAR, ring))
            .when(self.ember, |d| {
                let dot = w * 5.2 / 176.0;
                d.child(div().absolute().left(r(w * 10.0 / 176.0 - dot / 2.0)).top(r((h - dot) / 2.0)).size(r(dot)).rounded_full().bg(c("accent-pale")).shadow(vec![glow(0.9, 12.0, 0.0)]))
            })
            .children(self.seats.iter().enumerate().map(|(i, (p, waiting))| {
                let a = (-90.0 + 360.0 / n * i as f32).to_radians();
                let (x, y) = (w * (0.5 + 0.443 * a.cos()), h * (0.5 + 0.375 * a.sin()));
                let f = if *waiting { face_waiting(p, seat, cx).bg(c("bg")) } else { face(p, seat, cx) };
                div().absolute().left(r(x - seat / 2.0)).top(r(y - seat / 2.0)).child(f)
            }))
            .when(self.stamp, |d| {
                let s = 1.375;
                d.child(
                    div()
                        .absolute()
                        .left(r(w * 0.64 - s))
                        .top(r(h * 0.26))
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(r(s))
                        .rounded_full()
                        .bg(c("accent-pale"))
                        .shadow(vec![glow(0.9, 16.0, 0.0)])
                        .child(ic(icons::CHECK, s * 0.6, c("ink"))),
                )
            })
    }
}
