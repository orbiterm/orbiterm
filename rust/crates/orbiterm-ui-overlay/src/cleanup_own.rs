//! What LuNiZz and Marcus7z make of Clean Up: memory as a bar of characters, lists between lines of dashes, boxes as `[x]`.

use crate::cleanup_parts::{Kind, icon, inside, r};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::scope::cpx;
use orbiterm_ui::shape::{self, upper};
use orbiterm_ui::{c, hair, line};
use std::f32::consts::SQRT_2;

/// What a part of memory is drawn with, in its colour.
#[derive(Clone, Copy)]
pub(crate) enum Fill {
    /// █, a thin gap after each: this app, and what the ticks would free of it.
    Full(Hsla),
    /// ▒: the other apps.
    Half(Hsla),
    /// ░: the system.
    Light(Hsla),
    /// Dots far apart: nothing is there.
    Dots(Hsla),
    /// Stripes: what is on the disk.
    Slash(Hsla),
}

/// Fills the box it stands in.
pub(crate) fn filled(fill: Fill) -> impl IntoElement {
    hand::drawn(move |b, one, put| {
        let px = |n: f32| (n * one).round().max(1.0);
        // The first row of a checkerboard is a row of dots.
        let mut rows = |dot: f32, color: Hsla| {
            let mut y = 0.0;
            while y < b.height {
                put(0.0, y, b.width, dot.min(b.height - y), checkerboard(color, dot));
                y += dot * 2.0;
            }
        };
        match fill {
            Fill::Light(color) => rows(px(2.0), color),
            Fill::Dots(color) => rows(px(4.0), color),
            Fill::Half(color) => put(0.0, 0.0, b.width, b.height, checkerboard(color, px(2.0))),
            Fill::Slash(color) => put(0.0, 0.0, b.width, b.height, pattern_slash(color, 2.0 * one * SQRT_2, 4.0 * one * SQRT_2)),
            Fill::Full(color) => {
                let (block, step) = (px(7.0), px(8.0));
                let mut x = 0.0;
                while x < b.width {
                    put(x, 0.0, block.min(b.width - x), b.height, color.into());
                    x += step;
                }
            }
        }
    })
    .size_full()
}

/// Ours (what the ticks would free at its right end), the other apps, the system: a bar in a thin frame that stands off it.
pub(crate) fn ram_box(shares: [f32; 3], picked: f32) -> Div {
    let part = |share: f32, fill: Fill| div().relative().flex_none().h_full().w(relative(share)).bg(c("bg")).child(filled(fill));
    let free = div().absolute().top_0().bottom_0().right_0().w(relative(picked)).bg(c("bg")).child(filled(Fill::Full(c("amber"))));
    div()
        .relative()
        .flex()
        .flex_none()
        .gap(cpx(3.0))
        .h_full()
        .child(div().absolute().inset_0().child(filled(Fill::Dots(hand::tree()))))
        .child(part(shares[0], Fill::Full(c("accent"))).when(picked > 0.0, |d| d.child(free)))
        .child(part(shares[1], Fill::Half(c("txt3"))))
        .child(part(shares[2], Fill::Light(c("txt3"))))
        .child(div().absolute().inset(cpx(-3.0)).border_1().border_color(hair()))
}

/// What the ticks would free, over its part of the bar and tied to it.
pub(crate) fn pick_tag(text: String) -> Div {
    let tie = div().absolute().top(relative(1.0)).mt(cpx(1.0)).left(relative(0.5)).w(cpx(1.0)).h(cpx(7.0)).bg(c("amber"));
    div().relative().flex_none().mb(r(0.3)).text_color(c("amber")).text_size(r(0.75)).line_height(relative(1.2)).font_weight(FontWeight::BOLD).whitespace_nowrap().child(text).child(tie)
}

/// The box a list or the planet stands in.
pub(crate) fn boxed() -> Div {
    div().relative().shadow(vec![inside(hair(), 0.0, 1.0)])
}

/// The picture of memory: a frame with its name and its state in the top line, or a lighter box with both inside.
pub(crate) fn hero(name: &str, press: Option<Div>, k: Hsla, side: f32) -> Div {
    let title = |wide: f32| shape::spaced(&upper(name), wide).flex_none();
    let head = |d: Div| d.flex().items_center().text_size(r(0.75)).line_height(r(1.0)).font_weight(FontWeight::BOLD);
    if hand::blocks() {
        let head = press.map(|press| head(div()).mb(r(0.625)).gap(r(0.5)).text_color(c("hi")).child(title(0.14)).child(div().flex_1().h(cpx(1.0)).bg(line())).child(press));
        return div().relative().bg(c("panel")).shadow(vec![inside(line(), 0.0, 1.0)]).px(r(side)).pt(r(1.125)).pb(r(1.25)).children(head);
    }
    let Some(press) = press else { return div().relative().shadow(vec![inside(line(), 0.0, 1.0)]).px(r(side)).pt(r(1.375)).pb(r(1.25)) };
    let stroke = || div().h(cpx(1.0)).bg(line());
    let head = head(div())
        .absolute()
        .top(cpx(-8.0))
        .left_0()
        .right_0()
        .gap(r(0.5))
        .text_color(c("amber"))
        .child(stroke().flex_none().w(cpx(14.0)))
        .child(title(0.06))
        .child(stroke().flex_1())
        .child(press.text_color(k))
        .child(stroke().flex_none().w(cpx(14.0)));
    let frame = div().absolute().inset_0().border_1().border_t_0().border_color(line());
    div().relative().child(frame).child(head).px(r(side)).pt(r(1.25)).pb(r(1.25))
}

/// How memory stands, in words behind its sign.
pub(crate) fn press(word: String, fine: bool, k: Hsla) -> Div {
    let sign = if fine { "[ok]" } else if hand::blocks() { "!" } else { "[!]" };
    div().flex().flex_none().items_center().gap(cpx(6.0)).text_color(k).font_weight(FontWeight::BOLD).child(sign).child(word)
}

/// The tick box: `[x]`, `[-]` and `[ ]`, or a square that is full, half full or empty.
pub(crate) fn check_box(on: bool, mixed: bool, disabled: bool) -> Div {
    let signs = if hand::blocks() { ["\u{25a0}", "\u{25a3}", "\u{25a1}"] } else { ["[x]", "[-]", "[ ]"] };
    let (sign, color) = match (on, mixed, disabled) {
        (true, _, true) => (signs[0], c("accent").opacity(0.7)),
        (true, ..) => (signs[0], c("accent")),
        (_, true, false) => (signs[1], c("accent")),
        (.., true) => (signs[2], hand::tree()),
        _ => (signs[2], c("txt3")),
    };
    div().flex().flex_none().justify_center().w(cpx(24.0)).text_size(r(0.75)).line_height(relative(1.4)).font_weight(FontWeight::BOLD).whitespace_nowrap().text_color(color).child(sign)
}

/// A button's look over the page's own.
pub(crate) fn act(button: Stateful<Div>, kind: Kind) -> Stateful<Div> {
    let button = button.h(r(1.75)).px(r(0.75)).text_size(r(0.75)).font_weight(FontWeight::BOLD).border_color(transparent_black());
    match kind {
        Kind::Glass => button.text_color(c("txt2")).as_key().hover(|s| s.as_key_over()),
        Kind::Main => button.as_main_key().hover(|s| s.as_main_key_over()),
        Kind::Off => button.as_main_key().opacity(0.55).cursor_default(),
    }
}

/// How a row's step went: `[x]` and `[-]`, or a full square and a cross.
pub(crate) fn step(done: bool) -> Div {
    let (sign, color) = match (done, hand::blocks()) {
        (true, false) => ("[x]", "accent"),
        (true, true) => ("\u{25a0}", "accent"),
        (false, false) => ("[-]", "red"),
        (false, true) => ("\u{d7}", "red"),
    };
    div().flex_none().text_color(c(color)).font_weight(FontWeight::BOLD).child(sign)
}

/// The icon at a group's and the summary's head, in squares of its own.
pub(crate) fn badge(svg: &'static str) -> Div {
    div().flex().flex_none().items_center().justify_center().size(r(1.5)).child(icon(svg, 1.5, c("orange")))
}
