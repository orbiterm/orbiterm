//! A project's tile, the invite hand-off, relative times and the orbit picture.
use super::*;

/// A project tile's looks after the first, which is the molten accent: a light colour, the tile's own, and where that stands.
const TILES: [(usize, usize, f32); 4] = [(11, 3, 0.42), (7, 6, 0.46), (13, 5, 0.46), (10, 2, 0.46)];

fn tile_stops(variant: usize) -> Vec<Stop> {
    if variant == 0 {
        return accent_stops().to_vec();
    }
    let (light, own, at) = TILES[(variant - 1) % 4];
    vec![(0.0, mix(ansi(light), white(), 0.2)), (at, ansi(own)), (1.0, mix(ansi(own), c("ink"), 0.45))]
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tile {
    Normal,
    /// Shared, but not linked to a folder here.
    Off,
    /// An invite.
    Waiting,
}

/// A colour with `k` of its saturation left, as css's `saturate` does it.
pub(super) fn paler(color: Hsla, k: f32) -> Hsla {
    let o = color.to_rgb();
    let luma = 0.213 * o.r + 0.715 * o.g + 0.072 * o.b;
    let mix = |v: f32| luma + (v - luma) * k;
    Hsla::from(Rgba { r: mix(o.r), g: mix(o.g), b: mix(o.b), a: o.a })
}

/// A tile that isn't linked here: paler and a little darker.
fn muted(color: Hsla) -> Hsla {
    orbiterm_ui::lit(paler(color, 0.35), 0.8)
}

/// The tile in the two themes: a square of one line in its own colour round the letter.
fn square(letter: &str, variant: usize, size: f32, mode: Tile) -> Div {
    let color = match (mode, variant.checked_sub(1)) {
        (Tile::Off, _) => c("txt3"),
        (Tile::Waiting, _) | (_, None) => c("accent"),
        (_, Some(n)) => ansi([11, 6, 13, 10][n % 4]),
    };
    let waits = mode == Tile::Waiting;
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(size))
        .border_1()
        .border_color(if waits { transparent_black() } else { color })
        .when(waits, |d| d.child(dashes(1.0, None, color, [3.0, 3.0])))
        .font_family(sans())
        .text_size(r(size * 0.42))
        .line_height(relative(1.0))
        .font_weight(FontWeight::BOLD)
        .text_color(color)
        .child(shape::upper(letter))
}

/// A project's tile: a squircle with its letter.
pub fn tile(letter: &str, variant: usize, size: f32, mode: Tile) -> Div {
    if hand::own() {
        return square(letter, variant, size, mode);
    }
    let corner = r(size * 0.3);
    let filled = |d: Div, off: bool| {
        let stops: Vec<Stop> = tile_stops(variant).into_iter().map(|(at, color)| (at, if off { muted(color) } else { color })).collect();
        let (top, low) = if off { (0.25, 0.0) } else { (0.42, 0.22) };
        d.bg(blend(stops[0].1, stops[stops.len() - 1].1))
            .text_color(if off { muted(c("ink")) } else { c("ink") })
            .child(molten(size, &stops).rounded(corner))
            .child(div().absolute().inset_0().rounded(corner).shadow(edges(white().opacity(top), low)))
    };
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(size))
        .rounded(corner)
        .font_family(sans())
        .text_size(r(size * 0.46))
        .line_height(relative(1.0))
        .font_weight(FontWeight::EXTRA_BOLD)
        .map(|d| match mode {
            Tile::Waiting => d.text_color(c("accent-soft")).child(dashes(1.5, Some(size * 0.3), ca("accent-soft", 0.7), [4.0, 3.0]).inset_0()),
            Tile::Off => filled(d, true),
            Tile::Normal => filled(d.shadow(vec![shade(ca("accent", 0.26), 0.375, 1.25)]), false),
        })
        .child(div().relative().child(shape::spaced(&shape::upper(letter), -0.04)))
}

/// Who shares, an arc, and the project that waits: an invite in one picture.
pub fn handoff(from: &EnvPerson, letter: &str, variant: usize, size: f32, cx: &mut App) -> Div {
    if hand::own() {
        // A straight line of dashes, and the arrow's head at its end.
        let color = c("accent");
        let line = hand::drawn(move |b, one, put| {
            let (step, dash, thick) = ((10.0 * one).round(), (6.0 * one).round(), (2.0 * one).round());
            let mut x = 0.0;
            while x < b.width {
                put(x, ((b.height - thick) / 2.0).round(), dash.min(b.width - x), thick, color.into());
                x += step;
            }
        });
        let arrow = div().flex().flex_none().items_center().w(r(4.5)).h(r(1.0)).mx(r(0.25)).child(line.flex_1().h_full()).child(ic(icons::ARROW, 1.0, color));
        return div().flex().flex_none().items_center().child(face(from, size, cx)).child(arrow).child(tile(letter, variant, size, Tile::Waiting));
    }
    let art = |svg: &str| gpui::svg().data(svg.as_bytes()).absolute().inset_0().w(r(4.5)).h(r(2.5)).text_color(c("accent-soft"));
    // On Windows its dashes run to the project, seven units of the picture in 0.8 s.
    let arc = if cfg!(windows) {
        let flow = Animation::new(Duration::from_millis(800)).repeat().with_max_fps(20.0);
        div().absolute().inset_0().with_animation("hand-flow", flow, move |d, k| d.child(art(&icons::hand_arc((k * 14.0) as usize)))).into_any_element()
    } else {
        art(&icons::hand_arc(0)).into_any_element()
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .child(face(from, size, cx))
        .child(div().relative().flex_none().w(r(4.5)).h(r(2.5)).mx(r(-0.25)).child(arc).child(art(icons::HAND_HEAD)))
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
/// dashed). `lit`, `landing` and `stamp` are for the moment something was shared.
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
    /// The planet and its people come down to their places once, the stamp after them.
    pub landing: bool,
    pub ember: Lap,
}

/// The ember on a share's ring.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Lap {
    #[default]
    Off,
    /// It syncs with a folder here.
    Slow,
    /// Something is on its way now.
    Fast,
}

/// The curve of the landing, SwiftUI's and css's `--ev-pop` over 0.54 s.
const LAND: Move = Move::Pop(if cfg!(windows) { 0.37 } else { 0.54 });

/// Something that lands after `wait` seconds: from 0.6 of its size, `whole` rem, and unseen. `(x, y)`: where its middle comes to stand.
fn lands(id: impl Into<ElementId>, landing: bool, wait: f32, (x, y): (f32, f32), whole: f32, draw: impl FnOnce(f32, &mut App) -> Div + 'static) -> Moving {
    let from = if landing { 0.0 } else { 1.0 };
    moving(id, 1.0, LAND, move |k, cx| {
        let size = whole * (0.6 + 0.4 * k);
        div().absolute().left(r(x - size / 2.0)).top(r(y - size / 2.0)).child(draw(size, cx)).when(k < 1.0, |d| d.opacity(k)).into_any_element()
    })
    .from(from, wait)
}

/// The ring behind the planet, the dashed one round it and the ring's near half. A stroke is 1 pt at any width in SwiftUI; css's
/// grows with the picture.
fn rings(w: f32) -> [String; 3] {
    let k = if cfg!(windows) { 1.0 } else { w / 11.0 };
    let svg = |body: String| format!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {} {}" fill="none" stroke="#000">{body}</svg>"##, 176.0 * k, 112.0 * k);
    let oval = |rx: f32, ry: f32, more: &str| svg(format!(r#"<ellipse cx="{}" cy="{}" rx="{}" ry="{}"{more}/>"#, 88.0 * k, 56.0 * k, rx * k, ry * k));
    if hand::own() {
        // Dots all round: the two halves of the ring don't lie over each other.
        let half = |x: f32, to: f32| svg(format!(r#"<path stroke-dasharray="2 4" d="M{} {}a{} {} 0 0 1 {} 0"/>"#, x * k, 56.0 * k, 78.0 * k, 42.0 * k, to * k));
        return [half(10.0, 156.0), oval(86.0, 51.0, r#" stroke-dasharray="1 6""#), half(166.0, -156.0)];
    }
    let near = format!(r#"<path d="M{} {}a{} {} 0 0 1-{} 0"/>"#, 166.0 * k, 56.0 * k, 78.0 * k, 42.0 * k, 156.0 * k);
    [oval(78.0, 42.0, ""), oval(86.0, 51.0, r#" stroke-dasharray="2 5""#), svg(near)]
}

impl Orbit<'_> {
    pub fn draw(self) -> Stateful<Div> {
        let w = self.width;
        let h = w * 112.0 / 176.0;
        let [far, dashed, near] = rings(w);
        let art = |svg: String, color: Hsla| gpui::svg().data(svg.as_bytes()).absolute().inset_0().w(r(w)).h(r(h)).text_color(color);
        let own = hand::own();
        let ring = hand::either(ca("accent-soft", if self.lit { 0.7 } else { 0.34 }), orbiterm_ui::line());
        let planet = w * if self.empty { 0.22 } else { 0.25 };
        let seat = w * if self.seats.len() > 6 { 0.15 } else { 0.17 };
        let n = self.seats.len().max(1) as f32;
        let (letter, variant, empty, lit, landing) = (self.letter.to_owned(), self.variant, self.empty, self.lit, self.landing && !own);
        let body = lands("orbit-planet", landing, 0.0, (w / 2.0, h / 2.0), planet, move |planet, _| {
            if own {
                let sign = empty.then(|| ic(icons::DOC, 1.0, c("accent")).absolute());
                return tile(if empty { "" } else { &letter }, variant, planet, Tile::Normal).bg(win_top()).children(sign);
            }
            // SF's sign is 0.84 by 1.045 of its font size, and that is 0.42 of the planet.
            let sign = if cfg!(windows) { ic(icons::DOC, planet * 0.46, c("ink")) } else { ic(icons::DOC_MAC, planet, c("ink")).w(r(planet * 0.353)).h(r(planet * 0.439)) };
            let body = if empty { tile("", variant, planet, Tile::Normal).opacity(0.9).child(sign.relative()) } else { tile(&letter, variant, planet, Tile::Normal) };
            if lit { body.shadow(vec![shade(ca("accent", 0.75), 0.0, 2.25)]) } else { body }
        });
        div()
            .id("orbit")
            .relative()
            .flex_none()
            .w(r(w))
            .h(r(h))
            .child(div().absolute().left(r(w * 28.0 / 176.0)).top(r(h * 12.0 / 112.0)).w(r(w * 120.0 / 176.0)).h(r(h * 88.0 / 112.0)).when(!own, |d| d.child(bloom(0.32))))
            .child(art(dashed, hand::either(ca("accent", 0.22), hair())))
            .child(art(far, ring))
            .child(body)
            .child(art(near, ring))
            .when(self.ember != Lap::Off, |d| d.child(Ember { w, fast: self.ember == Lap::Fast }))
            .children(self.seats.iter().enumerate().map(|(i, (p, waiting))| {
                let a = (-90.0 + 360.0 / n * i as f32).to_radians();
                let at = (w * (0.5 + 0.443 * a.cos()), h * (0.5 + 0.375 * a.sin()));
                let (p, waiting) = (p.clone(), *waiting);
                lands(("orbit-seat", i), landing, 0.25 + 0.07 * i as f32, at, seat, move |size, cx| {
                    let face = if waiting { face_waiting_of(&p, size, seat, cx) } else { face_of(&p, size, seat, cx) };
                    face.when(own, |d| d.bg(win_top()))
                })
            }))
            .when(self.stamp, |d| {
                let s = 1.375;
                d.child(lands("orbit-stamp", landing, 0.55, (w * 0.64 - s / 2.0, h * 0.26 + s / 2.0), s, move |s, _| {
                    if own {
                        return div().flex().items_center().justify_center().size(r(s)).border_1().border_color(c("accent")).bg(win_top()).child(ic(icons::CHECK_HEAVY, 0.75, c("accent")));
                    }
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .size(r(s))
                        .rounded_full()
                        .bg(c("accent-pale"))
                        .shadow(vec![shade(ca("accent", 0.9), 0.0, 1.0), BoxShadow { spread_radius: px(2.0), ..shade(win_top(), 0.0, 0.0) }])
                        .child(ic(icons::CHECK_HEAVY, s * 0.6, c("ink")))
                }))
            })
    }
}
