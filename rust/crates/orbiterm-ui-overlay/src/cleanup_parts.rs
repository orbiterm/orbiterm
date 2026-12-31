//! What Clean Up's page and sheet are drawn from: its sizes, small pictures and the sentence with numbers in it.

use crate::cleanup_own as own;
use crate::icons;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::tp;
use orbiterm_ui::gradient::{Far, ground, radial};
use orbiterm_ui::hand;
use orbiterm_ui::motion::Shine;
use orbiterm_ui::scope::{cpx, zoom};
use orbiterm_ui::{c, ca, em, mix, shape, sysmono};
use std::ops::Range;
use std::time::Duration;

/// The page's rem is 16 px where the app's text is 12.5.
pub(crate) fn r(n: f32) -> Rems {
    em(n * 1.28)
}

pub(crate) use orbiterm_ui::{down, shape::sans};

pub(crate) fn icon(svg: &'static str, size: f32, color: Hsla) -> Svg {
    orbiterm_ui::icon(svg, size * 1.28, color)
}

pub(crate) fn cream(a: f32) -> Hsla {
    Hsla::from(rgb(0xfff4e6)).opacity(a)
}

pub(crate) fn hair() -> Hsla {
    if hand::own() {
        return orbiterm_ui::hair();
    }
    ca("accent", 0.14)
}

/// A sentence with some of its words in another colour, wrapped as one text.
#[derive(Default)]
pub(crate) struct Words {
    text: String,
    marks: Vec<(Range<usize>, HighlightStyle)>,
    /// Which marks are numbers (`.cu-num`): mono, 600.
    nums: Vec<Range<usize>>,
}

impl Words {
    pub(crate) fn add(mut self, text: &str) -> Self {
        self.text.push_str(text);
        self
    }

    pub(crate) fn mark(mut self, text: &str, color: Hsla, weight: Option<FontWeight>) -> Self {
        let from = self.text.len();
        self.text.push_str(text);
        self.marks.push((from..self.text.len(), HighlightStyle { color: Some(color), font_weight: weight, ..Default::default() }));
        self
    }

    /// A catalogue text with a number where `{size}` stands, in the number's colour.
    pub(crate) fn sized(self, key: &str, params: &[(&str, &str)], size: &str, color: Hsla) -> Self {
        let mut all = params.to_vec();
        all.push(("size", "\u{1}"));
        let text = tp(key, &all);
        match text.split_once('\u{1}') {
            Some((a, b)) => self.add(a).num(size, color).add(b),
            None => self.add(&text),
        }
    }

    /// A catalogue text with `<b>` pieces.
    pub(crate) fn html(mut self, text: &str, color: Hsla) -> Self {
        for (i, part) in text.split("<b>").enumerate() {
            self = match part.split_once("</b>").filter(|_| i > 0) {
                Some((b, rest)) => self.mark(b, color, Some(FontWeight::SEMIBOLD)).add(rest),
                None => self.add(part),
            };
        }
        self
    }

    pub(crate) fn num(mut self, text: &str, color: Hsla) -> Self {
        let from = self.text.len();
        self = self.mark(text, color, Some(FontWeight::SEMIBOLD));
        self.nums.push(from..self.text.len());
        self
    }

    pub(crate) fn el(self) -> StyledText {
        StyledText::new(self.text).with_highlights(self.marks)
    }

    /// Word by word, for a line that something else goes on with (a link): the caller's box wraps them.
    pub(crate) fn flow(self) -> Vec<StyledText> {
        let mut at = 0;
        self.text
            .split_inclusive(' ')
            .map(|word| {
                let here = at..at + word.len();
                at = here.end;
                let marks = self.marks.iter().filter(|(m, _)| m.start < here.end && m.end > here.start);
                StyledText::new(word.to_owned()).with_highlights(marks.map(|(m, style)| (m.start.max(here.start) - here.start..m.end.min(here.end) - here.start, *style)).collect::<Vec<_>>())
            })
            .collect()
    }

    /// The same, with the numbers in the mono face: a highlight can't change the family, so the text goes as runs.
    /// `family`, `weight` and `color` are those of the text round it.
    pub(crate) fn el_runs(self, family: SharedString, weight: FontWeight, color: Hsla) -> StyledText {
        let base = Font { family, features: FontFeatures::default(), fallbacks: None, weight, style: FontStyle::Normal };
        let run = |len: usize, font: Font, color: Hsla| TextRun { len, font, color, background_color: None, underline: None, strikethrough: None };
        let mut runs = Vec::new();
        let mut at = 0;
        let mut marks = self.marks.clone();
        marks.sort_by_key(|m| m.0.start);
        for (range, style) in marks {
            if range.start > at {
                runs.push(run(range.start - at, base.clone(), color));
            }
            let mut font = base.clone();
            if let Some(w) = style.font_weight {
                font.weight = w;
            }
            if self.nums.contains(&range) {
                font.family = sysmono();
            }
            runs.push(run(range.len(), font, style.color.unwrap_or(color)));
            at = range.end;
        }
        if at < self.text.len() {
            runs.push(run(self.text.len() - at, base, color));
        }
        StyledText::new(self.text).with_runs(runs)
    }
}

/// A light or a line inside a box's edge (css's inset shadow without a blur).
pub(crate) fn inside(color: Hsla, down: f32, spread: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(down)), blur_radius: px(0.0), spread_radius: px(spread), inset: true }
}

/// A light or a shadow round it.
pub(crate) fn drop(color: Hsla, down: f32, blur: f32) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), cpx(down)), blur_radius: cpx(blur), spread_radius: px(0.0), inset: false }
}

/// The ground of the picture of memory and of a group (`--cu-raise`, `--cu-edge`, `--cu-hair`), its frame taking no room.
pub(crate) fn raised(round: f32) -> Div {
    if hand::own() {
        return own::boxed();
    }
    div().relative().rounded(r(round)).bg(cream(0.035)).shadow(vec![inside(hair(), 0.0, 1.0), inside(cream(0.07), 1.0, 0.0)])
}

/// A heading with its letters closer together, broken between words.
pub(crate) fn tight(text: &str, by: f32) -> Div {
    div().flex().flex_wrap().children(text.split_inclusive(' ').map(|w| shape::spaced(w, by)))
}

/// The lit square with an icon at a group's and the summary's head (`.wt-ico`).
pub(crate) fn badge(svg: &'static str) -> Div {
    if hand::own() {
        return own::badge(svg);
    }
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(2.25))
        .rounded(r(0.7))
        .shadow(vec![drop(ca("accent", 0.35), 4.0, 16.0)])
        .child(ground(155.0, &[(c("accent-pale"), 0.0), (c("accent-soft"), 0.32), (c("accent"), 0.68), (mix(c("accent"), black(), 0.38), 1.0)], r(0.7)))
        .child(div().absolute().inset_0().rounded(r(0.7)).shadow(vec![inside(white().opacity(0.35), 1.0, 0.0)]))
        .child(icon(svg, 1.2, c("ink")))
}

/// `outline: 2px solid; outline-offset: 2px`, the gap in the colour of what lies under it.
pub(crate) fn focus_ring(ground: &str) -> Vec<BoxShadow> {
    let ring = |color, wide| BoxShadow { color, offset: Point::default(), blur_radius: px(0.0), spread_radius: cpx(wide), inset: false };
    vec![ring(c("accent-soft"), 4.0), ring(c(ground), 2.0)]
}

/// How a button looks (`.wt-btn`).
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    Glass,
    Main,
    /// The main one while it can't be pressed.
    Off,
}

/// The worktree sheets' button; `big` on the page's bar.
pub(crate) fn act(id: &'static str, svg: Option<&'static str>, label: String, kind: Kind, big: bool) -> Stateful<Div> {
    let size = if big { [2.25, 1.125, 0.625, 0.875] } else { [2.0, 0.875, 0.5, 0.8125] };
    // The light is inside the frame, which GPUI draws over it.
    let lit = |a: f32, blur: f32| vec![drop(ca("accent", a), 4.0, blur), inside(white().opacity(0.35), 2.0, 0.0)];
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(r(0.45))
        .h(r(size[0]))
        .px(r(size[1]))
        .rounded(r(size[2]))
        .text_size(r(size[3]))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .border_1()
        .map(|d| match kind {
            _ if hand::own() => own::act(d, kind),
            Kind::Glass => d.border_color(hand::rim(0.32)).bg(white().opacity(0.04)).text_color(c("txt")).hover(|s| s.border_color(c("accent-soft")).text_color(c("hi"))),
            Kind::Main => d.border_color(c("accent")).bg(down(c("accent-soft"), c("accent"))).text_color(c("ink")).shadow(lit(0.3, 16.0)).hover(move |s| s.shadow(lit(0.5, 20.0))),
            // Faded as one picture: the ground must not shine through the letters.
            Kind::Off => d.border_color(hand::rim(0.42)).bg(down(ca("accent-soft", 0.42), ca("accent", 0.42))).text_color(mix(mix(c("panel"), c("accent"), 0.42), c("ink"), 0.42)).cursor_default(),
        })
        .when(kind != Kind::Off, |d| d.cursor(shape::pointer()).tab_index(0).focus_visible(move |s| s.shadow(focus_ring(if big { "panel" } else { "bg" }))))
        .children(svg.map(|s| if hand::own() { icon(s, 1.0, c("txt2")) } else { icon(s, 0.8, c("txt")) }))
        .child(label)
}

pub(crate) fn link(id: impl Into<ElementId>, label: String) -> Stateful<Div> {
    let (tone, over) = (hand::either("accent-soft", "sky"), if hand::own() { hand::on() } else { c("hi") });
    div().id(id).role(Role::Button).aria_label(label.clone()).tab_index(0).flex_none().cursor(shape::pointer()).text_color(c(tone)).underline().text_decoration_color(ca(tone, hand::either(0.45, 1.0))).hover(move |d| d.text_color(over).text_decoration_color(over)).focus_visible(|d| d.text_color(c("hi"))).child(label)
}

/// The tick box (`.cu-cb`).
pub(crate) fn check_box(on: bool, mixed: bool, disabled: bool) -> Div {
    if hand::own() {
        return own::check_box(on, mixed, disabled);
    }
    let line = 1.5;
    let b = div().relative().flex().flex_none().items_center().justify_center().size(r(1.125)).rounded(r(0.3)).border(cpx(line));
    match (on || mixed, disabled) {
        (true, false) => b.border_color(c("accent")).bg(c("accent")),
        (true, true) if on => b.border_color(hand::rim(0.45)).bg(hand::pick(0.35)),
        (_, true) => b.border_dashed().border_color(c("dim2")),
        (false, false) => b.border_color(c("txt3")).bg(hand::well(0.34)),
    }
    .children(on.then(|| div().absolute().top(cpx(-line)).left(cpx(-line)).child(icon(icons::TICK, 1.125, c("ink")))))
    .children((mixed && !disabled).then(|| div().w(r(0.5)).h(cpx(2.0)).rounded(cpx(1.0)).bg(c("ink"))))
}

/// Its frame when the keys are on it, two px away from the box; it takes no room.
pub(crate) fn tickable(id: impl Into<ElementId>, state: Toggled, label: String, tick: Div, press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::CheckBox)
        .aria_toggled(state)
        .aria_label(label)
        .flex_none()
        .m(cpx(-4.0))
        .p(cpx(2.0))
        .border(cpx(2.0))
        .border_color(transparent_black())
        .rounded(r(0.55))
        .tab_index(0)
        .cursor(shape::pointer())
        .focus_visible(|d| d.border_color(c("accent-soft")))
        .on_click(press)
        .child(tick)
}

/// A bar where a number is still to come, a light going over it.
pub(crate) fn skeleton(cx: &App) -> Div {
    if hand::own() {
        return div().flex().items_center().w(r(3.5)).h(r(0.75)).child(hand::dashes());
    }
    let light = Shine { color: cream(0.083), part: 2.0, apart: 2.0, way: (0.0, 2.0), period: Duration::from_millis(1200), easing: Easing::Linear };
    light.through(div().w(r(3.5)).h(r(0.75)).rounded(r(0.25)).bg(cream(0.04)), cx)
}

/// A row's step while it is being ended: a quarter of the ring goes round.
pub(crate) fn spinner(turn: f32) -> impl IntoElement {
    let (faint, lit) = (ca("accent", 0.3), c("accent"));
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let radius = f32::from(b.size.width) / 2.0 - 0.75 * zoom();
            let mut arc = |from: f32, share: f32, color: Hsla| {
                let mut line = PathBuilder::stroke(cpx(1.5));
                for i in 0..=24 {
                    let a = (from + share * i as f32 / 24.0) * std::f32::consts::TAU;
                    let p = b.center() + point(px(radius * a.cos()), px(radius * a.sin()));
                    if i == 0 { line.move_to(p) } else { line.line_to(p) }
                }
                if let Ok(p) = line.build() {
                    window.paint_path(p, color);
                }
            };
            arc(0.0, 1.0, faint);
            arc(0.625 + turn, 0.25, lit);
        },
    )
    .flex_none()
    .size(r(1.0))
}

/// Nothing to clean up: the planet with its star, an ember on its way round.
pub(crate) fn planet(still: bool) -> Div {
    let at = |x: f32, y: f32, size: f32| div().absolute().left(r((x - size / 2.0) / 16.0)).top(r((y - size / 2.0) / 16.0)).size(r(size / 16.0));
    let rings = canvas(
        |_, _, _| (),
        |b, _, window, _| {
            let k = f32::from(b.size.width) / 192.0;
            let mut ellipse = |rx: f32, ry: f32, width: f32, dash: Option<[f32; 2]>, color: Hsla| {
                let mut path = PathBuilder::stroke(px(width * k));
                if let Some([on, off]) = dash {
                    path = path.dash_array(&[px(on * k), px(off * k)]);
                }
                let (radii, half) = (point(px(rx * k), px(ry * k)), point(px(rx * k), px(0.0)));
                path.move_to(b.center() + half);
                path.arc_to(radii, px(0.0), false, true, b.center() - half);
                path.arc_to(radii, px(0.0), false, true, b.center() + half);
                if let Ok(p) = path.build() {
                    window.paint_path(p, color);
                }
            };
            if hand::own() {
                // In dots, as its planet.
                ellipse(78.0, 26.0, 2.0, Some([2.0, 6.0]), orbiterm_ui::line());
                ellipse(92.0, 34.0, 2.0, Some([2.0, 6.0]), orbiterm_ui::line());
                return ellipse(22.0, 22.0, 3.0, Some([3.0, 3.0]), c("orange"));
            }
            ellipse(78.0, 26.0, 1.5, None, rgb(0xf88008).alpha(0.35).into());
            ellipse(92.0, 34.0, 1.0, Some([3.0, 5.0]), rgb(0xf88008).alpha(0.15).into());
        },
    );
    let ball = radial((0.35, 0.3), Far::Parts(0.5, 0.5), vec![(0.0, rgb(0xffd9a8).into()), (0.45, rgb(0xffb057).into()), (1.0, rgb(0xf88008).into())], 22.0);
    let ember = svg().data(icons::EMBER.as_bytes()).size_full().text_color(hand::either(rgb(0xffd23f).into(), c("accent")));
    let ember = if still { ember } else { ember.with_timed_transformation(TimedTransformation::new(Duration::from_secs(9)).round_ellipse(cpx(78.0), cpx(26.0))) };
    div()
        .relative()
        .flex_none()
        .w(r(12.0))
        .h(r(7.5))
        .child(rings.absolute().size_full())
        .when(!hand::own(), |d| d.child(at(96.0, 60.0, 44.0).child(ball)))
        .child(at(93.0, 57.0, 14.0).child(svg().data(icons::STAR.as_bytes()).size_full().text_color(hand::either(rgb(0x1a0d00).into(), c("amber")))))
        .child(at(18.0, 60.0, 6.4).child(ember))
}

pub(crate) fn ai_icon(key: &str) -> (&'static str, Hsla) {
    match key {
        "codex" => (icons::CODEX, c("txt")),
        "agy" => (icons::AGY, c("amber")),
        "cursor" => (icons::CURSOR, c("cyan")),
        _ => (icons::CLAUDE, c(hand::either("accent-soft", "orange"))),
    }
}

pub(crate) fn prog_icon(kind: &str) -> &'static str {
    match kind {
        "test" => icons::TEST,
        "server" => icons::SERVER,
        "browser" => icons::BROWSER,
        "flame" => icons::FLAME,
        _ => icons::GEAR,
    }
}
