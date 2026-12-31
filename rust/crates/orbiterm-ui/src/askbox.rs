//! The pages' own small questions (`.mn-ask`): a box with a title, a sentence and its buttons. All sizes are CSS pixels.

use crate::backdrop::BackdropExt;
use crate::notice::light;
use crate::scope::{cpx, em_size, zoom};
use crate::hand::{self, Looks};
use crate::{c, ca, line, mono, shape};
use gpui::prelude::*;
use gpui::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Plain,
    /// Green: what the question is about.
    Go,
    /// Red: something goes.
    Danger,
    /// A paler red, for an account.
    Leave,
}

/// `.mn-btn`, with `.go`, `.danger` or `.acct-ask.danger`'s red.
pub fn button(id: &'static str, label: String, tone: Tone) -> Stateful<Div> {
    let (edge, ink) = match tone {
        Tone::Plain => (ca("accent", 0.35), c("txt")),
        Tone::Go => (ca("green", 0.6), c("green")),
        Tone::Danger => (c("red"), c("red")),
        Tone::Leave => (ca("red", 0.65), c("red")),
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(cpx(28.0))
        .h(cpx(26.0))
        .px(cpx(7.0))
        .rounded(cpx(4.0))
        .border_1()
        .border_color(edge)
        .text_color(ink)
        .cursor(shape::pointer())
        .when(hand::own(), |d| {
            let d = d.border_color(transparent_black()).font_weight(FontWeight::BOLD);
            if tone == Tone::Go { d.as_main_key() } else { d.text_color(c(if tone == Tone::Plain { "txt2" } else { "red" })).as_key() }
        })
        .hover(move |s| match tone {
            Tone::Go if hand::own() => s.as_main_key_over(),
            Tone::Plain if hand::own() => s.as_key_over(),
            _ if hand::own() => s.bg(ca("red", 0.12)).text_color(c("red-soft")),
            Tone::Plain => s.border_color(c("accent")).text_color(c("hi")).shadow(vec![light(ca("accent", 0.35), 10.0)]),
            Tone::Go => s.bg(c("green")).text_color(c("ink")),
            Tone::Danger => s.bg(c("red")).text_color(c("ink")).shadow(vec![light(ca("red", 0.45), 12.0)]),
            Tone::Leave => s.bg(ca("red", 0.16)).shadow(vec![light(ca("red", 0.35), 12.0)]),
        })
        .role(Role::Button)
        .tab_index(0)
        .focus_visible(|s| s.border_color(c("accent-pale")))
        .aria_label(label.clone())
        .child(label)
}

/// The buttons' row, at the right.
pub fn buttons() -> Div {
    div().flex().justify_end().gap(cpx(8.0))
}

/// The box itself: `edge` is its border colour, `glow` the colour of the light around it, `size` its text's.
pub fn shell(width: f32, edge: Hsla, glow: Hsla, size: f32) -> Div {
    div()
        .flex()
        .flex_col()
        .w(cpx(width))
        .max_w_full()
        .pt(cpx(16.0))
        .px(cpx(18.0))
        .pb(cpx(14.0))
        .rounded(cpx(8.0))
        .border_1()
        .border_color(edge)
        .bg(ca("surface", 0.8))
        .when(hand::own(), |d| d.as_sheet(if hand::characters() { line() } else { hand::on().opacity(0.6) }))
        .font_family(mono())
        .text_size(cpx(size))
        .text_color(c("txt"))
        .shadow(vec![light(glow, 22.0), BoxShadow::new(px(0.0), px(18.0), black().opacity(0.65)).blur_radius(px(44.0))])
}

/// The text's size of a question over the whole window: the dashboard's.
pub fn size(window: &Window) -> f32 {
    f32::from(em_size(window.viewport_size().width)) / zoom()
}

/// A question over the whole window (`.acct-ask`), with its title.
pub fn over(title: String, width: f32, window: &Window) -> Div {
    let size = size(window);
    shell(width, ca("accent", 0.55), ca("red", 0.18), size).child(head(title, size))
}

/// What dims the window behind such a question: its alpha and its blur.
pub const VEIL: (f32, f32) = (0.62, 3.0);

/// `VEIL` drawn by a question that a click beside it doesn't close.
pub fn veiled(question: impl IntoElement) -> impl IntoElement {
    div().size_full().flex().items_center().justify_center().p(cpx(16.0)).relative().bg(hand::dimmed(black().opacity(VEIL.0))).children(hand::veil()).child(question).backdrop(VEIL.1, 1.0, px(0.0))
}

pub fn head(title: String, size: f32) -> Div {
    div().text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).text_size(cpx(size * 1.08)).line_height(relative(1.35)).child(title)
}

pub fn text(body: String) -> Div {
    div().mt(cpx(8.0)).mb(cpx(14.0)).text_color(c(hand::either("dim", "txt2"))).line_height(relative(1.5)).child(body)
}
