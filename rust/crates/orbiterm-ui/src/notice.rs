//! The cards in the screen's corner (messages.css `.mb`): how they come and go, their glass with its glow, its turning edge and
//! its scan lines, and the strip at their top with the slanted plate. A message, a moment and a new version all look like this.

use crate::ease::{bezier, ease_in, ease_out};
use crate::{c, ca, glyphs, hand, lit, mono, pt, shape};
use gpui::prelude::*;
use gpui::*;

mod own;

/// The room round a card for its glow, in points of a page.
pub const ROOM: f32 = 8.0;
/// How long one takes to come, and to go (its page takes it away a moment before the curve ends).
pub const IN_MS: f32 = 420.0;
pub const OUT_MS: f32 = 190.0;

/// Where a card that comes or goes is: how much of it shows, how far right of its place, its size and its light.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Stand {
    pub shown: f32,
    pub aside: f32,
    pub size: f32,
    pub light: f32,
}

impl Stand {
    pub const HERE: Stand = Stand { shown: 1.0, aside: 0.0, size: 1.0, light: 1.0 };

    /// `mb-in`, `ms` after it began.
    pub fn coming(ms: f32) -> Stand {
        let curve = |t: f32| bezier(0.2, 0.8, 0.25, 1.0, t.clamp(0.0, 1.0));
        let p = ms / IN_MS;
        let (far, bright) = (curve(p), curve(p / 0.6));
        let light = if p < 0.6 { 2.2 - 0.9 * bright } else { 1.3 - 0.3 * curve((p - 0.6) / 0.4) };
        Stand { shown: bright, aside: 40.0 * (1.0 - far), size: 0.96 + 0.04 * far, light }
    }

    /// `mb-out`.
    pub fn leaving(ms: f32) -> Stand {
        let p = ease_in((ms / 200.0).clamp(0.0, 1.0));
        Stand { shown: if ms < OUT_MS { 1.0 - p } else { 0.0 }, aside: 30.0 * p, size: 1.0 - 0.03 * p, light: 1.0 }
    }

    /// `mb-env-in`: a shared env's card springs in; with reduced motion it only fades.
    pub fn springing(ms: f32, still: bool) -> Stand {
        if still {
            return Stand { shown: ease_out((ms / 200.0).clamp(0.0, 1.0)), ..Stand::HERE };
        }
        let p = bezier(0.34, 1.36, 0.64, 1.0, (ms / 480.0).clamp(0.0, 1.0));
        Stand { shown: p.min(1.0), aside: 24.0 * (1.0 - p), size: 0.98 + 0.02 * p, light: 1.0 }
    }
}

/// css `0 0 <blur> <colour>`, as the pages show it: WebKit draws a shadow a little tighter than css says.
pub fn light(color: Hsla, blur: f32) -> BoxShadow {
    let blur = px(if cfg!(target_os = "macos") { blur * 0.85 } else { blur });
    BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: blur, spread_radius: px(0.0), inset: false }
}

/// messages.js `time`: the hour with two digits ("09:21 PM").
pub fn stamp(at: f64) -> String {
    let s = crate::fmt::time_of_day(at);
    if s.chars().nth(1) == Some(':') { format!("0{s}") } else { s }
}

/// A card's colours: its glow, those that go round its edge (none: accent, amber, cyan) in how many seconds, and its light.
#[derive(Clone)]
pub struct Look {
    pub glow: Hsla,
    pub edge: Vec<Hsla>,
    pub seconds: f32,
    pub light: f32,
    /// It waits for you, or something went wrong: the two themes with a hand of their own have its frame in its colour too.
    pub loud: bool,
    /// It is a strip and nothing under it.
    pub strip: bool,
}

impl Look {
    pub fn new(glow: Hsla) -> Look {
        Look { glow, edge: Vec::new(), seconds: 6.0, light: 1.0, loud: false, strip: false }
    }

    pub fn loud(self) -> Look {
        Look { loud: true, ..self }
    }

    pub fn strip(self) -> Look {
        Look { strip: true, ..self }
    }

    pub fn edge(self, colors: impl IntoIterator<Item = Hsla>, seconds: f32) -> Look {
        Look { edge: colors.into_iter().collect(), seconds, ..self }
    }
}

/// A card round `inside`.
pub fn card(look: Look, inside: impl IntoElement) -> Div {
    if hand::own() {
        return own::card(look, inside);
    }
    let Look { glow, edge, seconds, light, .. } = look;
    let glass = |token: &str| lit(ca(token, 0.8), light);
    let colors = if edge.is_empty() { vec![c("accent"), c("amber"), c("cyan"), c("accent")] } else { edge };
    let colors: Vec<Hsla> = colors.into_iter().map(|c| lit(c, light)).collect();
    let sheen = linear_gradient(135.0, linear_color_stop(white().opacity(0.07), 0.0), linear_color_stop(white().opacity(0.0), 0.3));
    div()
        .relative()
        .flex()
        .flex_col()
        .min_w_0()
        .overflow_hidden()
        .rounded(pt(10.0))
        .bg(linear_gradient(170.0, linear_color_stop(glass("glass-top"), 0.0), linear_color_stop(glass("surface"), 0.45)))
        .shadow(vec![self::light(lit(glow, light).opacity(0.32), 26.0)])
        .font_family(mono())
        .text_size(pt(12.0))
        .line_height(relative(1.4))
        .text_color(c("txt"))
        .child(div().absolute().inset_0().rounded(pt(10.0)).bg(sheen))
        .child(inside)
        .child(scan_lines())
        .child(
            // Turned by the window itself, with reduced motion too, as the pages do.
            canvas(|_, _, _| {}, move |b, _, window, _| {
                let one = pt(1.0).to_pixels(window.rem_size());
                window.paint_ring(b, one * 10.0, one * 1.5, &colors, 0.0, seconds, 30.0);
            })
            .absolute()
            .inset_0()
            .size_full(),
        )
}

/// `.mb::after`: a faint line in every third point, from the bottom up, inside the round corners.
fn scan_lines() -> impl IntoElement {
    canvas(|_, _, _| {}, |b, _, window, _| {
        let one = pt(1.0).to_pixels(window.rem_size()).as_f32();
        let (w, h, r) = (b.size.width.as_f32(), b.size.height.as_f32(), 10.0 * one);
        let mut y = h - one;
        while y > -one {
            // How far from the nearer of the top and the bottom, and so how much of the line a round corner takes.
            let end = (y + one / 2.0).min(h - y - one / 2.0).max(0.0);
            let cut = if end < r { r - (r * r - (r - end).powi(2)).max(0.0).sqrt() } else { 0.0 };
            window.paint_quad(fill(Bounds::new(b.origin + point(px(cut), px(y)), size(px((w - 2.0 * cut).max(0.0)), px(one))), white().opacity(0.025)));
            y -= 3.0 * one;
        }
    })
    .absolute()
    .inset_0()
    .size_full()
}

/// What a card is, on the slanted plate at the left of its strip.
pub struct Tag {
    text: AnyElement,
    /// Along the plate: one colour, or three with the middle one at 55 %, or two.
    ground: Vec<Hsla>,
    ink: Hsla,
    glow: Hsla,
    alone: bool,
    light: f32,
}

impl Tag {
    pub fn new(text: impl IntoElement, color: Hsla) -> Tag {
        Tag { text: text.into_any_element(), ground: vec![color], ink: c("ink"), glow: color, alone: false, light: 1.0 }
    }

    /// The strip is all there is of the card.
    pub fn strip(text: impl IntoElement, color: Hsla) -> Tag {
        Tag { alone: true, ..Tag::new(text, color) }
    }

    pub fn ground(self, colors: impl IntoIterator<Item = Hsla>) -> Tag {
        Tag { ground: colors.into_iter().collect(), ..self }
    }

    pub fn ink(self, ink: Hsla) -> Tag {
        Tag { ink, ..self }
    }

    /// The card's own glow, when it isn't the plate's colour.
    pub fn glow(self, glow: Hsla) -> Tag {
        Tag { glow, ..self }
    }

    pub fn light(self, light: f32) -> Tag {
        Tag { light, ..self }
    }
}

/// `.mb-who`: who or what a card is about, cut where the strip ends.
pub fn whose() -> Div {
    own::cut(div().relative().flex().items_center().gap(pt(6.0)).min_w_0().overflow_hidden().whitespace_nowrap().text_color(c("hi")).font_weight(FontWeight::BOLD))
}

/// When it was, at the strip's right end.
pub fn clock(at: f64) -> Div {
    let clock = div().relative().ml_auto().flex_none().whitespace_nowrap().text_size(pt(10.8)).text_color(c("dim")).child(stamp(at));
    if hand::own() { own::cut(clock.flex().items_center()).text_size(pt(12.0)).text_color(c("txt3")) } else { clock }
}

/// `.mb-actions button`: one of a card's answers, `main` the one to press; `glow` is the card's.
pub fn action(id: &'static str, label: String, main: bool, glow: Hsla) -> Stateful<Div> {
    let key = div().id(id).role(Role::Button).aria_label(label.clone()).flex().flex_none().items_center().h(pt(26.0)).px(pt(12.0)).rounded(pt(4.0)).border_1().whitespace_nowrap();
    let key = if main { key.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD) } else { key.border_color(hand::either(glow.opacity(0.5), hand::rim(0.5))).text_color(c("txt")) };
    let key = if hand::own() { hand::foot_key(key, main).font_weight(FontWeight::BOLD) } else { key };
    key.cursor(shape::pointer())
        .hover(move |s| {
            if hand::own() {
                return hand::foot_key_over(s, main);
            }
            let s = s.border_color(c("accent")).shadow(vec![light(glow.opacity(0.4), 10.0)]);
            if main { s.bg(c("accent-soft")) } else { s.text_color(c("hi")) }
        })
        .child(label)
}

/// The words of a plate: `letter-spacing: .1em`.
pub fn tag_words(text: &str) -> Div {
    // A rocket before them is one more of the theme's icons where it has its own.
    if hand::own()
        && let Some(rest) = text.strip_prefix('\u{1F680}')
    {
        return div().flex().items_center().gap(pt(8.0)).child(glyphs::sign("rocket", "\u{1F680}", 16.0)).child(shape::spaced(rest.trim_start(), 0.1));
    }
    shape::spaced(text, 0.1)
}

/// The strip at a card's top: the plate, then what `rest` puts beside it.
pub fn head(tag: Tag, rest: impl IntoIterator<Item = AnyElement>) -> Div {
    if hand::own() {
        return own::head(tag, rest);
    }
    let Tag { text, ground, ink, glow, alone, light } = tag;
    let ground: Vec<Hsla> = ground.into_iter().map(|c| lit(c, light)).collect();
    let glow = lit(glow, light);
    let corner = pt(if alone { 10.0 } else { 0.0 });
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(pt(8.0))
        .h(pt(28.0))
        .pr(pt(if alone { 12.0 } else { 6.0 }))
        .rounded_t(pt(10.0))
        .rounded_b(corner)
        .bg(linear_gradient(180.0, linear_color_stop(glow.opacity(0.16), 0.0), linear_color_stop(glow.opacity(0.0), 1.0)))
        .child(upright_lines(glow.opacity(0.07)))
        .child(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .h_full()
                .pl(pt(9.0))
                .pr(pt(14.0))
                .text_size(pt(10.32))
                .font_weight(FontWeight::BOLD)
                .text_color(ink)
                .child(plate(ground, alone))
                .child(div().relative().flex().items_center().gap(pt(6.0)).whitespace_nowrap().child(text)),
        )
        .children(rest)
}

/// `repeating-linear-gradient(90deg, … 0 1px, transparent 1px 18px)`.
fn upright_lines(color: Hsla) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let one = pt(1.0).to_pixels(window.rem_size());
        let mut x = px(0.0);
        while x < b.size.width {
            window.paint_quad(fill(Bounds::new(b.origin + point(x, px(0.0)), size(one, b.size.height)), color));
            x += one * 18.0;
        }
    })
    .absolute()
    .inset_0()
    .size_full()
}

/// A round button of the strip (`.mb-x`): its mark goes light under the pointer. `glow`: the card's.
pub fn button(id: &'static str, label: String, glow: Hsla, mark: impl IntoElement) -> Stateful<Div> {
    round(id, label.clone(), glow, mark).tooltip(crate::tip(label))
}

fn round(id: &'static str, label: String, glow: Hsla, mark: impl IntoElement) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(20.0))
        .rounded(pt(4.0))
        .cursor(shape::pointer())
        .text_color(c("dim"))
        .text_size(pt(14.0))
        .line_height(relative(1.0))
        .when(hand::own(), own::button)
        .hover(move |s| if hand::own() { s.text_color(hand::on()) } else { s.bg(glow.opacity(0.2)).text_color(c("hi")) })
        .aria_label(label)
        .child(mark)
}

/// The strip's ×. Without a tooltip: in the corner's small window it would lie over the strip.
pub fn close(label: String, glow: Hsla) -> Stateful<Div> {
    round("close", label, glow, "\u{d7}")
}

fn plate(ground: Vec<Hsla>, alone: bool) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let one = pt(1.0).to_pixels(window.rem_size());
        let (r, slant) = (one * 10.0, one * 8.0);
        let flow = |a: Hsla, b: Hsla| linear_gradient(90.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0));
        let (first, rest) = match ground[..] {
            [a] => (Background::from(a), Background::from(a)),
            [a, b] => {
                let mid = crate::mix(a, b, 0.55);
                (flow(a, mid), flow(mid, b))
            }
            [a, b, c, ..] => (flow(a, b), flow(b, c)),
            [] => return,
        };
        // Its left part has the card's round corners, its right part the slant.
        let split = window.pixel_snap(b.size.width * 0.55);
        let left = Bounds::new(b.origin, size(split, b.size.height));
        window.paint_quad(fill(left, first).corner_radii(Corners { top_left: r, bottom_left: if alone { r } else { px(0.0) }, ..Default::default() }));
        let mut path = PathBuilder::fill();
        path.move_to(left.top_right());
        path.line_to(b.top_right());
        path.line_to(b.bottom_right() - point(slant, px(0.0)));
        path.line_to(left.bottom_right());
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, rest);
        }
    })
    .absolute()
    .inset_0()
    .size_full()
}

/// `child` at a part of its size, right and down to where it stands, in room as large as it is at its own size (known once it was
/// drawn; until then it isn't seen). For the moment a card comes or goes.
pub struct Coming {
    whole: std::rc::Rc<std::cell::Cell<Option<Size<Pixels>>>>,
}

impl Default for Coming {
    fn default() -> Self {
        Self { whole: Default::default() }
    }
}

impl Coming {
    /// A new card: its size isn't known yet.
    pub fn forget(&self) {
        self.whole.set(None);
    }

    pub fn place(&self, stand: Stand, card: Stateful<Div>) -> Div {
        let kept = self.whole.clone();
        match self.whole.get().filter(|_| stand.size != 1.0) {
            Some(whole) => {
                let small = whole.map(|v| v * stand.size);
                div().relative().flex_none().w(whole.width).h(whole.height).opacity(stand.shown).child(
                    div().absolute().bottom_0().right(pt(-stand.aside)).w(small.width).h(small.height).child(crate::scope::scaled(card.size_full(), stand.size)),
                )
            }
            None => {
                let unseen = stand.size != 1.0;
                let measure = canvas(move |b, _, _| kept.set(Some(b.size)), |_, _, _, _| {}).absolute().inset_0().size_full();
                div().relative().min_w_0().right(pt(-stand.aside)).opacity(if unseen { 0.0 } else { stand.shown }).child(card).child(measure)
            }
        }
    }
}
