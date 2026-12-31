//! A window over the page in the two themes. LuNiZz: `╔═[x]═ TITLE ═══╗` on the plain ground, its frame half a character inside of
//! it. Marcus7z: a panel with a thin frame and a title bar, whose close is a square with an × in it.

use super::{Looks, close_box, dashes, on, own};
use crate::scope::cpx;
use crate::shape::{self, Hand, hand};
use crate::{c, hair, line};
use gpui::prelude::*;
use gpui::*;

/// The window's ground and its frame, with room for them round what stands in it. Give it `window_title` first.
pub fn window_ground<D: Styled + ParentElement>(d: D) -> D {
    let frame = div().absolute().border_1();
    match hand() {
        Hand::Usual => d,
        Hand::Characters => d.bg(c("bg")).px(cpx(9.0)).pb(cpx(8.0)).child(frame.top(cpx(8.0)).left(cpx(4.0)).right(cpx(4.0)).bottom(cpx(4.0)).border_color(line()).rim(Rim::Double)),
        Hand::Blocks => d.bg(c("panel")).p(px(1.0)).child(frame.inset_0().border_color(on().opacity(0.6))),
    }
}

/// The close of such a window: `[x]`, or a square with an ×. What a press does and its tip are the screen's.
pub fn window_close(id: impl Into<ElementId>) -> Stateful<Div> {
    let close = close_box().unwrap_or_else(|| {
        div().h(cpx(19.0)).px(cpx(3.0)).text_size(cpx(12.0)).line_height(cpx(19.0)).font_weight(FontWeight::BOLD).text_color(c("red")).hover(|s| s.text_color(on())).child("[x]")
    });
    close.id(id).cursor(shape::pointer())
}

/// The title: its close first, where it has one, then its name and what it is for.
pub fn window_title(close: Option<Stateful<Div>>, icon: Option<AnyElement>, name: &str, about: Option<AnyElement>) -> Div {
    let row = div().relative().flex().flex_none().items_center().font_family(crate::mono());
    let name = |wide: f32| shape::spaced_line(&shape::upper(name), wide);
    if hand() == Hand::Blocks {
        let line = div().absolute().left_0().right_0().bottom_0().h(px(1.0)).bg(hair());
        return row.h(cpx(32.0)).mb(cpx(8.0)).px(cpx(16.0)).gap(cpx(9.0)).child(line).children(close).children(icon).child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).child(name(0.1))).children(about);
    }
    // The frame's line runs behind it: each word cuts it, on a piece of the ground.
    let cut = || div().flex().flex_none().items_center().h_full().bg(c("bg"));
    row.h(cpx(19.0))
        .mb(cpx(7.0))
        .px(cpx(11.0))
        .children(close.map(|x| cut().mr(cpx(6.0)).child(x)))
        .children(icon.map(|i| cut().pl(cpx(7.0)).child(i)))
        .child(cut().px(cpx(7.0)).text_color(c("amber")).font_weight(FontWeight::BOLD).child(name(0.08)))
        .children(about.map(|a| cut().flex_shrink(1.0).min_w_0().pr(cpx(7.0)).text_color(c("txt3")).child(a)))
}

/// The row of buttons at its foot, under a line of dashes.
pub fn window_foot() -> Div {
    div().relative().flex().flex_none().items_center().gap(cpx(7.0)).h(cpx(42.0)).mx(cpx(9.0)).child(dashes().absolute().top_0().left_0())
}

/// One of those buttons.
pub fn foot_key(key: Stateful<Div>, main: bool) -> Stateful<Div> {
    let key = key.border_color(transparent_black());
    if main { key.font_weight(FontWeight::BOLD).as_main_key() } else { key.text_color(c("txt2")).as_key() }
}

/// The same under the pointer.
pub fn foot_key_over<S: Styled>(key: S, main: bool) -> S {
    if main { key.as_main_key_over() } else { key.as_key_over() }
}

/// The page behind a window, in LuNiZz dimmed as ▒ does it. Laid over the page, before the window; None in the other themes.
pub fn veil() -> Option<Div> {
    let over = div().absolute().inset_0();
    match hand() {
        Hand::Usual => None,
        Hand::Characters => Some(over.bg(c("bg").opacity(0.62)).child(div().size_full().bg(checkerboard(c("bg").opacity(0.63), cpx(2.0).as_f32())))),
        Hand::Blocks => Some(over.bg(super::scrim(black()))),
    }
}

/// `usual` where there is no `veil`.
pub fn dimmed(usual: Hsla) -> Hsla {
    if own() { transparent_black() } else { usual }
}
