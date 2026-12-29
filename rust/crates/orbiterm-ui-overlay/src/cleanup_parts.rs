//! What Clean Up's page and sheet are drawn from: its sizes, small pictures and the sentence with numbers in it.

use crate::icons;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::tp;
use orbiterm_ui::controls::{Look, button};
use orbiterm_ui::shape;
use orbiterm_ui::{c, ca, em, mono};
use std::ops::Range;

/// The page's rem is 16 px where the app's text is 12.5.
pub(crate) fn r(n: f32) -> Rems {
    em(n * 1.28)
}

pub(crate) fn sans() -> SharedString {
    shape::ui_font().unwrap_or_else(|| shape::family_of("system"))
}

pub(crate) fn icon(svg: &'static str, size: f32, color: Hsla) -> Svg {
    orbiterm_ui::icon(svg, size * 1.28, color)
}

pub(crate) fn cream(a: f32) -> Hsla {
    Hsla::from(rgb(0xfff4e6)).opacity(a)
}

pub(crate) fn hair() -> Hsla {
    ca("accent", 0.14)
}

pub(crate) fn down(from: Hsla, to: Hsla) -> Background {
    linear_gradient(180.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0))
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
                font.family = mono();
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

/// The worktree sheets' button.
pub(crate) fn act(id: &'static str, label: String, look: Look) -> Stateful<Div> {
    button(id, label, look)
        .h(r(2.25))
        .px(r(1.125))
        .rounded(r(0.625))
        .text_size(r(0.875))
        .tab_index(0)
        .focus_visible(|s| s.border_color(c("hi")))
        .map(|d| match look {
            Look::Main => d.bg(down(c("accent-soft"), c("accent"))).shadow(vec![BoxShadow { color: ca("accent", 0.3), offset: point(px(0.0), px(4.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false }]),
            _ => d.border_color(ca("accent", 0.32)).bg(white().opacity(0.04)),
        })
}

pub(crate) fn link(id: impl Into<ElementId>, label: String) -> Stateful<Div> {
    div().id(id).role(Role::Button).aria_label(label.clone()).tab_index(0).flex_none().cursor_pointer().text_color(c("accent-soft")).underline().text_decoration_color(ca("accent-soft", 0.45)).hover(|d| d.text_color(c("hi")).text_decoration_color(c("hi"))).focus_visible(|d| d.text_color(c("hi"))).child(label)
}

pub(crate) fn check_box(on: bool, mixed: bool, disabled: bool) -> Div {
    let b = div().flex().flex_none().items_center().justify_center().size(r(1.125)).rounded(r(0.3)).border(px(1.5));
    match (on || mixed, disabled) {
        (true, false) => b.border_color(c("accent")).bg(c("accent")),
        (true, true) => b.border_color(ca("accent", 0.45)).bg(ca("accent", 0.35)),
        (false, true) => b.border_dashed().border_color(c("dim2")),
        (false, false) => b.border_color(c("txt3")).bg(black().opacity(0.34)),
    }
    .children(on.then(|| icon(icons::CHECK, 0.8, c("ink"))))
    .children(mixed.then(|| div().w(r(0.5)).h(px(2.0)).rounded(px(1.0)).bg(c("ink"))))
}

/// A bar where a number is still to come, a light going over it.
pub(crate) fn skeleton(turn: f32) -> Div {
    let light = |from: Hsla, to: Hsla| linear_gradient(90.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0));
    div().relative().w(r(3.5)).h(r(0.75)).rounded(r(0.25)).bg(cream(0.04)).overflow_hidden().child(
        div().absolute().top_0().left(relative(1.0 - 2.0 * turn)).size_full().flex().child(div().h_full().w_1_2().bg(light(cream(0.0), cream(0.1)))).child(div().h_full().w_1_2().bg(light(cream(0.1), cream(0.0)))),
    )
}

/// A row's step while it is being ended: a quarter of the ring goes round.
pub(crate) fn spinner(turn: f32) -> impl IntoElement {
    let (faint, lit) = (ca("accent", 0.3), c("accent"));
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let radius = f32::from(b.size.width) / 2.0 - 1.0;
            let mut arc = |from: f32, share: f32, color: Hsla| {
                let mut line = PathBuilder::stroke(px(1.5));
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
            arc(turn, 0.25, lit);
        },
    )
    .flex_none()
    .size(r(1.0))
}

/// Nothing to clean up: the planet with its star, an ember on its way round.
pub(crate) fn planet(turn: f32) -> impl IntoElement {
    let (line, dash) = (ca("accent", 0.35), ca("accent", 0.15));
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let k = f32::from(b.size.width) / 192.0;
            let at = |rx: f32, ry: f32, share: f32| {
                let a = share * std::f32::consts::TAU;
                b.center() + point(px(k * rx * a.cos()), px(k * ry * a.sin()))
            };
            let mut ellipse = |rx: f32, ry: f32, parts: usize, dashed: bool, color: Hsla| {
                let mut path = PathBuilder::stroke(px(if dashed { 1.0 } else { 1.5 } * k));
                for i in 0..parts {
                    path.move_to(at(rx, ry, i as f32 / parts as f32));
                    path.line_to(at(rx, ry, (i as f32 + if dashed { 0.4 } else { 1.05 }) / parts as f32));
                }
                if let Ok(p) = path.build() {
                    window.paint_path(p, color);
                }
            };
            ellipse(92.0, 34.0, 52, true, dash);
            ellipse(78.0, 26.0, 90, false, line);
            let mut ball = |mid: Point<Pixels>, size: f32, look: Background| {
                let half = px(size * k);
                window.paint_quad(fill(Bounds::from_corners(mid - point(half, half), mid + point(half, half)), look).corner_radii(half));
            };
            let tone = |n: u32| Hsla::from(rgb(n));
            ball(b.center(), 22.0, linear_gradient(145.0, linear_color_stop(tone(0xffd9a8), 0.0), linear_color_stop(tone(0xf88008), 0.85)));
            ball(at(78.0, 26.0, 0.5 + turn), 3.2, tone(0xffd23f).into());
            let mut star = PathBuilder::fill();
            for (i, (x, y)) in [(93.0, 50.0), (94.8, 55.2), (100.0, 57.0), (94.8, 58.8), (93.0, 64.0), (91.2, 58.8), (86.0, 57.0), (91.2, 55.2)].into_iter().enumerate() {
                let p = b.origin + point(px(x * k), px(y * k));
                if i == 0 { star.move_to(p) } else { star.line_to(p) }
            }
            star.close();
            if let Ok(p) = star.build() {
                window.paint_path(p, tone(0x1a0d00));
            }
        },
    )
    .w(r(12.0))
    .h(r(7.5))
}

pub(crate) fn ai_icon(key: &str) -> (&'static str, Hsla) {
    match key {
        "codex" => (icons::CODEX, c("txt")),
        "agy" => (icons::AGY, c("amber")),
        "cursor" => (icons::CURSOR, c("cyan")),
        _ => (icons::CLAUDE, c("accent-soft")),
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
