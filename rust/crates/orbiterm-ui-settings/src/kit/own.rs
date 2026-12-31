//! What a settings pane is made of in the two themes. LuNiZz: groups in a thin frame with their name standing in its top line, a
//! setting under a setting as a branch, switches as `[x]`. Marcus7z: tinted boxes under white capitals, a violet bar before what
//! belongs to the line above, tracks with a square in them.

use super::{Look, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::{c, ca, hair, mono, shape};

/// A group: its name and its box. `loud`: the colour of one that deletes something.
pub fn group(title: &str, bx: Div, loud: Option<Hsla>) -> Div {
    let name = |color, wide| shape::spaced(&shape::upper(title), wide).flex_none().font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(12.0)).line_height(relative(1.2)).text_color(color);
    let whole = div().relative().flex().flex_col().mt(u(if loud.is_some() { 28.0 } else { 18.0 }));
    if hand::blocks() {
        let bx = bx.when_some(loud, |d, color| d.bg(color.opacity(0.08)));
        let light = loud.is_none().then(|| hand::round_light(orbiterm_ui::scope::cpx(7.0), c("violet")));
        return whole.child(div().flex().items_center().gap(u(8.0)).mb(u(6.0)).children(light).child(name(loud.unwrap_or_else(|| c("hi")), 0.16))).child(bx);
    }
    let bx = bx.mt(u(7.2)).when_some(loud, |d, color| d.border_color(color.opacity(0.5)));
    // Over the frame's line, on the page's own ground.
    whole.child(bx).child(div().absolute().top_0().left(u(10.0)).px(u(6.0)).bg(c("bg")).child(name(loud.unwrap_or_else(|| c("amber")), 0.06)))
}

/// The box's ground and frame.
pub(crate) fn ground(bx: Div) -> Div {
    let bx = bx.bg(hand::wash(0.0));
    if hand::blocks() { bx.border_color(transparent_black()) } else { bx.border_color(hair()) }
}

/// A setting that belongs to the one above.
pub(super) fn branch(label: Div) -> Div {
    let label = label.relative();
    if hand::blocks() {
        return label.pl(u(14.0)).child(div().absolute().left_0().top(u(4.0)).bottom(u(4.0)).w(px(3.0)).bg(c("violet")));
    }
    label.pl(u(24.0)).child(div().absolute().left(u(4.0)).top_0().font_family(mono()).text_size(u(14.0)).line_height(relative(1.45)).text_color(hand::tree()).child("\u{2514}\u{2500}"))
}

/// The pane's name.
pub(super) fn title(name: &str) -> Div {
    let row = div().flex().font_family(mono()).font_weight(FontWeight::BOLD).line_height(relative(1.25)).text_color(hand::heading(c("hi")));
    if hand::blocks() {
        return row.text_size(u(17.0)).child(shape::spaced(&shape::upper(name), 0.2));
    }
    row.text_size(u(16.0)).child(div().flex_none().text_color(c("txt3")).child("#\u{a0}")).child(shape::spaced(&shape::upper(name), 0.06))
}

/// A word beside a title: `(rtk)`, or filled.
pub(super) fn tag(tag: Div, text: SharedString) -> Div {
    let tag = tag.border_0();
    if hand::blocks() { tag.px(u(5.0)).bg(c("violet")).text_color(c("ink")).font_weight(FontWeight::BOLD).child(text) } else { tag.p_0().text_color(c("violet")).font_weight(FontWeight::NORMAL).child(format!("({text})")) }
}

/// A switch, as high as the usual one so that lines keep their height.
pub(super) fn switch(switch: Stateful<Div>, high: f32, on: bool, able: bool) -> Stateful<Div> {
    let sign = hand::switch_in(on, c("accent"));
    let row = switch.flex().items_center().justify_end().min_w(u(38.4)).h(u(high)).text_size(u(14.0));
    if hand::blocks() {
        return row.children(sign).when(!able, |d| d.opacity(0.4));
    }
    let color = if !able { c("dim2") } else if on { c("accent") } else { c("txt2") };
    row.font_family(mono()).font_weight(FontWeight::BOLD).text_color(color).child(if on { "[x]" } else { "[ ]" }).when(able, |d| d.hover(|s| s.text_color(hand::on())))
}

/// One of a few: between two of them a thin line, the picked one in brackets on its band, or filled.
pub(crate) fn segment(choice: Stateful<Div>, on: bool, first: bool) -> Stateful<Div> {
    let choice = choice.font_family(mono()).text_size(u(13.0)).border_color(hair()).when(!first, |d| d.border_l_1());
    if on { choice.border_color(transparent_black()).as_chosen() } else { choice.bg(transparent_black()).font_weight(FontWeight::NORMAL).text_color(c("txt2")) }
}

/// A button: `[ ]` or a thin box in the colour of what it does.
pub(super) fn key(d: Stateful<Div>, look: Look) -> Stateful<Div> {
    let d = d.border_color(transparent_black()).font_family(mono()).text_size(u(12.0));
    match look {
        Look::Main => d.font_weight(FontWeight::BOLD).as_main_key(),
        Look::Danger => d.font_weight(FontWeight::NORMAL).text_color(c("red")).as_key(),
        Look::Plain => d.font_weight(FontWeight::NORMAL).text_color(c("txt2")).as_key(),
    }
}

pub(super) fn key_over(s: StyleRefinement, look: Look) -> StyleRefinement {
    match look {
        Look::Main => s.as_main_key_over(),
        Look::Danger => s.bg(ca("red", 0.12)).text_color(c("red-soft")),
        Look::Plain => s.as_key_over(),
    }
}

/// The same while it can't be pressed.
pub(super) fn resting(d: Stateful<Div>) -> Stateful<Div> {
    d.bg(transparent_black()).as_key().text_color(c("dim2"))
}

/// A part of Settings in the list at the left.
pub(crate) fn part(row: Stateful<Div>, on: bool) -> Stateful<Div> {
    let row = row.border_0();
    match (hand::blocks(), on) {
        (true, true) => row.bg(hand::on()).text_color(c("ink")).font_weight(FontWeight::BOLD),
        (true, false) => row.bg(ca("rule", 0.08)).text_color(c("txt2")).hover(|s| s.bg(ca("rule", 0.18)).text_color(hand::on())),
        (false, true) => row.bg(hand::pick(0.0)).text_color(hand::on()).font_weight(FontWeight::BOLD).child(div().absolute().left(u(6.0)).font_family(mono()).text_size(u(14.0)).child("\u{203a}")),
        (false, false) => row.text_color(c("sky")).hover(|s| s.bg(hand::touch(0.0)).text_color(hand::on())),
    }
}
