//! What LuNiZz and Marcus7z make of the page: titles and tabs that stand in a card's top line, a tree's lines where the files' pictures
//! are, plain words in place of the badges.

use crate::look::{self, cpx, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::codicon::ci_sized;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::{self, Hand, hand};
use orbiterm_ui::{c, em, glyphs, hair, line};

/// How far below the card's edge LuNiZz's top line is.
const TOP: f32 = 12.0;

/// One of the page's two panels: its ground, and its frame laid over that. `open`: a row of the card's own draws the top line.
pub fn card(open: bool) -> Div {
    let whole = !open && hand() == Hand::Characters;
    div()
        .relative()
        .flex()
        .min_w_0()
        .min_h_0()
        .border_1()
        .border_color(transparent_black())
        .bg(look::card())
        .child(hand::frame_under(line(), TOP))
        .when(whole, |d| d.child(div().absolute().top(cpx(TOP)).left(px(-1.0)).right(px(-1.0)).h(cpx(1.0)).bg(line())))
}

/// A card's first row: what stands at its left, and its buttons. LuNiZz: ── CHANGES ───────── … ──, the card's top line.
pub fn top_row(first: impl IntoElement, tools: impl IntoElement) -> Div {
    let row = div().relative().flex().flex_none();
    if hand() == Hand::Blocks {
        return row.items_center().h(u(32.0)).pt(u(4.0)).child(first).child(div().flex_1()).child(tools);
    }
    let stroke = || div().h(cpx(1.0)).mt(cpx(TOP)).bg(line());
    row.items_start()
        .h(u(28.0))
        .child(stroke().flex_none().w(u(9.0)))
        .child(first)
        .child(stroke().flex_1().min_w(u(10.0)))
        .child(div().flex().flex_none().items_center().h(u(24.0)).pl(u(4.0)).child(tools))
        .child(stroke().flex_none().w(u(10.0)))
}

/// The side bar's name.
pub fn title(text: &str) -> Div {
    let title = div().flex().items_center().min_w_0().font_weight(FontWeight::BOLD).text_size(u(12.0));
    if hand() == Hand::Blocks {
        return title.gap(u(8.0)).pl(u(17.0)).text_color(c("hi")).child(hand::round_light(cpx(7.0), c("violet"))).child(shape::spaced(&shape::upper(text), 0.16));
    }
    title.h(u(24.0)).px(u(7.0)).text_color(c("accent")).child(shape::spaced(&shape::upper(text), 0.06))
}

/// The name of one of its two lists.
pub fn part(text: &str) -> Div {
    let name = div().flex_none().text_size(u(12.0)).font_weight(FontWeight::BOLD);
    if hand() == Hand::Blocks {
        return name.text_color(c("hi")).child(shape::spaced(&shape::upper(text), 0.1));
    }
    name.text_color(c("amber")).group_hover("part", |s| s.text_color(c("hi"))).child(text.to_string())
}

/// Where a file's picture stands: ├─ and └─ of a tree in LuNiZz, nothing in Marcus7z.
pub fn twig(last: bool) -> Div {
    let place = div().relative().flex_none().w(u(16.0)).h(u(22.0)).mr(u(6.0));
    if hand() != Hand::Characters {
        return place;
    }
    let bar = || div().absolute().left(u(3.0)).bg(hand::tree());
    place.child(bar().top_0().w(cpx(1.0)).h(relative(if last { 0.5 } else { 1.0 }))).child(bar().top(relative(0.5)).w(u(14.0)).h(cpx(1.0)))
}

/// A file's letter, in the colour of what was done to it.
pub fn letter(status: &str) -> Div {
    let color = c(match status {
        "A" | "U" => "green",
        "D" => "red",
        "R" => "sky",
        _ => "warn",
    });
    div().flex_none().ml(u(5.0)).mr(u(4.0)).text_size(u(12.0)).font_weight(FontWeight::BOLD).text_color(color).child(status.to_string())
}

/// The sign for a file an AI wrote in.
pub fn edited() -> Div {
    glyphs::sign("sparkle", "\u{2726}", 8.0).text_color(c("amber"))
}

/// What stands before the words of the message.
pub fn prompt() -> Option<Div> {
    hand::prompt(false).map(|sign| if hand::characters() { sign.text_color(c("orange")) } else { sign })
}

/// A part of the button that commits, publishes or syncs.
pub fn key(part: Stateful<Div>, off: bool) -> Stateful<Div> {
    if off {
        return part.text_color(c("txt2")).as_key();
    }
    part.as_main_key().cursor_pointer().hover(|s| s.as_main_key_over())
}

/// A tab's own look: words, those of the one in front on a band of their own.
pub fn tab(tab: Stateful<Div>, on: bool) -> Stateful<Div> {
    let tab = tab.h(u(if hand::characters() { 24.0 } else { 28.0 }));
    if on { tab.as_chosen_word().text_color(tab_ink()).font_weight(FontWeight::BOLD) } else { tab.text_color(c("txt2")).hover(|s| s.bg(look::hover())) }
}

/// The words of the tab in front.
pub fn tab_ink() -> Hsla {
    if hand::blocks() { c("ink") } else { hand::on() }
}

/// What parts two names of a path.
pub fn chevron() -> Div {
    div().flex().flex_none().items_center().px(u(4.0)).child(ci_sized("chevron-right", 8.0, hand::tree()))
}

/// The status bar's items with a line between each and the next.
pub fn parted(items: Vec<Stateful<Div>>) -> Vec<Stateful<Div>> {
    let between = |i: usize, item: Stateful<Div>| {
        let bar = div().absolute().left_0().top(relative(0.5)).mt(u(-5.0)).w(cpx(1.0)).h(u(10.0)).bg(hair());
        item.relative().when(i > 0, |d| d.child(bar))
    };
    items.into_iter().enumerate().map(|(i, item)| between(i, item)).collect()
}

/// A key's name in the words of a page: `[ N ]`.
pub fn cap(text: String) -> Div {
    div().px(u(7.0)).text_color(c("amber")).text_size(em(1.0)).line_height(u(20.0)).as_key().child(text)
}
