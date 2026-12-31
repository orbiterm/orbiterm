//! The corner's cards in LuNiZz and Marcus7z: a double frame whose top line the words of the strip cut, or a panel with a filled tag.

use super::{Look, Tag};
use crate::hand::{self, Looks};
use crate::{c, line, mono, pt};
use gpui::prelude::*;
use gpui::*;

/// The frame says what waits for you in its colour; the others' is the page's own line, lit under the pointer.
pub fn card(look: Look, inside: impl IntoElement) -> Div {
    let Look { glow, light, loud, strip, .. } = look;
    let color = match () {
        _ if loud => glow,
        _ if light > 1.12 => hand::on(),
        _ if hand::blocks() => glow.opacity(0.6),
        _ => line(),
    };
    let top = pt(if hand::characters() && !strip { 12.0 } else { 0.0 });
    let frame = div().absolute().left_0().right_0().bottom_0().top(top).border_1().as_sheet(color).bg(transparent_black());
    div()
        .relative()
        .flex()
        .flex_col()
        .min_w_0()
        .overflow_hidden()
        .bg(ground())
        .font_family(mono())
        .text_size(pt(12.0))
        .line_height(relative(1.4))
        .text_color(c("txt"))
        .child(frame)
        .child(inside)
}

fn ground() -> Hsla {
    c(if hand::characters() { "bg" } else { "panel" })
}

/// A piece of the strip: LuNiZz's cuts the line it stands in.
pub fn cut(piece: Div) -> Div {
    if hand::characters() { piece.h(pt(20.0)).px(pt(5.0)).bg(c("bg")) } else { piece }
}

pub fn head(tag: Tag, rest: impl IntoIterator<Item = AnyElement>) -> Div {
    let Tag { text, glow, alone, .. } = tag;
    let word = div().relative().flex().flex_none().items_center().gap(pt(6.0)).font_weight(FontWeight::BOLD).whitespace_nowrap().child(text);
    let word = if hand::characters() { cut(word).text_color(glow) } else { word.px(pt(6.0)).mr(pt(8.0)).bg(glow).text_color(c("ink")) };
    let row = div().relative().flex().flex_none().items_center().px(pt(9.0));
    let row = if alone { row.min_h(pt(32.0)).py(pt(5.0)) } else { row.h(pt(28.0)).when(hand::blocks(), |d| d.pt(pt(4.0))) };
    row.child(word).children(rest)
}

/// A button of the strip: its sign alone.
pub fn button(button: Stateful<Div>) -> Stateful<Div> {
    let button = button.size(pt(24.0)).text_color(c("txt2")).font_weight(FontWeight::BOLD);
    if hand::characters() { button.bg(c("bg")) } else { button }
}
