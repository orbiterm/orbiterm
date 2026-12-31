//! What the two themes put round the parts of a page: a column with its title in its frame, the line between rows, a person's square.

use super::{dashes, on, own, round_light};
use crate::scope::cpx;
use crate::shape::{self, Hand, hand};
use crate::{c, ca, hair, line, mono};
use gpui::prelude::*;
use gpui::*;

/// `usual`, or what the two themes have instead of it.
pub fn either<T>(usual: T, own_: T) -> T {
    if own() { own_ } else { usual }
}

/// A colour that was made to be seen on black, as letters: a little lighter in the two themes, where red words are too dark.
pub fn letters(color: Hsla) -> Hsla {
    if own() { c("hi").blend(color.opacity(0.78)) } else { color }
}

/// The line between two rows in one box, laid over the lower one's top.
pub fn parting() -> Option<Div> {
    own().then(|| dashes().absolute().top_0().left_0())
}

/// The line under a row, laid over the row's foot: dashes in LuNiZz. Marcus7z's rows are tiles, so there is none.
pub fn under_row() -> Option<Div> {
    (hand() == Hand::Characters).then(|| dashes().absolute().bottom_0().left_0())
}

/// The same over the row's top.
pub fn over_row() -> Option<Div> {
    (hand() == Hand::Characters).then(|| dashes().absolute().top_0().left_0())
}

/// A part of a page with its title in its own frame. LuNiZz: the title stands in the frame's top line, whose middle is half of the
/// title's height below the box's top. Marcus7z: white capitals behind a light, under a line in the title's colour.
pub struct Column {
    /// The title's colour, or that of its light.
    pub color: Hsla,
    /// The frame's.
    pub line: Hsla,
    /// How high the title's row is, and how far the box's own padding is inside of the frame, in css px.
    pub high: f32,
    pub inset: f32,
    /// How far apart the letters are in LuNiZz.
    pub wide: f32,
}

impl Column {
    pub fn new(color: Hsla, inset: f32) -> Column {
        Column { color, line: hair(), high: 18.0, inset, wide: 0.04 }
    }

    /// One of the boxes a page is made of (a profile's): in the panels' own lines, its title a little larger. `color` is the title's
    /// in LuNiZz; Marcus7z's lights are all of one.
    pub fn of_page(color: Hsla) -> Column {
        Column { color: if hand() == Hand::Blocks { c("violet") } else { color }, line: line(), high: 26.0, inset: 20.0, wide: 0.04 }
    }

    /// The box itself, for `head_with` as the first thing in it. LuNiZz's begins half a title over its frame: that much less is
    /// between it and what stands before it.
    pub fn boxed(&self) -> Div {
        let whole = div().relative().flex().flex_col().min_w_0();
        if hand() == Hand::Blocks { whole.pt(cpx(8.0)).border_1().border_color(self.line).bg(page_box()) } else { whole.mt(cpx(-self.high / 2.0)).child(self.frame()) }
    }

    /// The title with what stands before it, and right after it.
    pub fn head(&self, before: Option<AnyElement>, title: &str, after: Option<AnyElement>) -> Div {
        let row = div().relative().flex().items_center().font_family(mono()).font_weight(FontWeight::BOLD);
        if hand() == Hand::Blocks {
            return row.gap(cpx(8.0)).text_color(c("hi")).child(round_light(cpx(7.0), self.color)).child(shape::spaced(&shape::upper(title), 0.12)).children(after);
        }
        let stroke = || div().h(cpx(1.0)).bg(self.line);
        row.h(cpx(self.high))
            .mx(cpx(-self.inset))
            .gap(cpx(7.0))
            .text_color(self.color)
            .child(stroke().flex_none().w(cpx(8.0)))
            .children(before)
            .child(shape::spaced(title, self.wide).flex_none())
            .children(after)
            .child(stroke().flex_1().min_w(cpx(8.0)))
    }

    /// The title with `end` at the other end of its row: LuNiZz's line goes on between the two.
    pub fn head_to(&self, title: &str, end: Option<AnyElement>) -> Div {
        self.head_with(title, None, end)
    }

    /// The same with a `note` in quiet letters right after the title.
    pub fn head_with(&self, title: &str, note: Option<AnyElement>, end: Option<AnyElement>) -> Div {
        let row = div().relative().flex().flex_none().items_center().font_family(mono()).font_weight(FontWeight::BOLD);
        let note = note.map(|n| div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(c("txt3")).font_weight(FontWeight::NORMAL).text_size(cpx(12.0)).child(n));
        if hand() == Hand::Blocks {
            return row.min_h(cpx(self.high)).gap(cpx(8.0)).text_color(c("hi")).child(round_light(cpx(7.0), self.color)).child(shape::spaced(&shape::upper(title), 0.16).flex_none()).children(note).child(div().flex_1()).children(end);
        }
        let last = end.is_some();
        let stroke = || div().h(cpx(1.0)).bg(self.line);
        row.h(cpx(self.high))
            .mx(cpx(-self.inset))
            .gap(cpx(8.0))
            .text_color(self.color)
            .child(stroke().flex_none().w(cpx(10.0)))
            .child(shape::spaced(&shape::upper(title), self.wide).flex_none())
            .children(note)
            .child(stroke().flex_1().min_w(cpx(10.0)))
            .children(end)
            .when(last, |d| d.child(stroke().flex_none().w(cpx(10.0))))
    }

    /// The frame, laid over the box: it needs `relative()`.
    pub fn frame(&self) -> Div {
        let over = div().absolute().left_0().right_0();
        match hand() {
            Hand::Blocks => over.top_0().h(cpx(2.0)).bg(self.color),
            _ => over.top(cpx((self.high / 2.0).floor())).bottom_0().border_1().border_t_0().border_color(self.line),
        }
    }
}

/// The ground of a page's boxes: a shade lighter than the page in Marcus7z.
pub fn page_box() -> Hsla {
    if hand() == Hand::Blocks { ca("rule", 0.05) } else { transparent_black() }
}

/// More of what the two themes make of a screen's pieces; nothing in the others.
pub trait Pieces: Styled + Sized {
    /// A small label with a ground or a frame of its own: only its words, bold and in their colour.
    fn as_word(self, color: Hsla) -> Self {
        if own() { self.p_0().h_auto().border_0().bg(transparent_black()).text_color(letters(color)).font_weight(FontWeight::BOLD) } else { self }
    }

    /// A person's picture, or the letter in its place: a thin square in `color`.
    fn as_face(self, color: Hsla) -> Self {
        if own() { self.bg(transparent_black()).border_1().border_color(color).text_color(letters(color)).font_family(mono()) } else { self }
    }

    /// A row of a list: a tile in Marcus7z, without a ground between two lines of dashes in LuNiZz (`under_row`).
    fn as_row(self) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.bg(transparent_black()).border_0().shadow(Vec::new()),
            Hand::Blocks => self.bg(ca("rule", 0.07)).border_0().shadow(Vec::new()),
        }
    }

    /// The same under the pointer.
    fn as_row_over(self) -> Self {
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.bg(super::touch(0.0)),
            Hand::Blocks => self.bg(ca("rule", 0.16)),
        }
    }

    /// The row that is yours, or that is open: a warm band with a line at its right, or a thin frame.
    fn as_your_row(self) -> Self {
        let edge = |x: f32, spread: f32| vec![BoxShadow { color: on(), offset: point(cpx(x), px(0.0)), blur_radius: px(0.0), spread_radius: cpx(spread), inset: true }];
        match hand() {
            Hand::Usual => self,
            Hand::Characters => self.bg(super::pick(0.0)).border_0().shadow(edge(-2.0, 0.0)),
            Hand::Blocks => self.bg(super::pick(0.0)).border_0().shadow(edge(0.0, 1.0)),
        }
    }
}

impl<E: Styled> Pieces for E {}

/// The line at the left of what is quoted or warned of, laid over its box: a double one in LuNiZz. The box needs `relative()`.
pub fn beside(color: Hsla) -> impl Iterator<Item = Div> {
    beside_at().iter().map(move |x| div().absolute().top_0().bottom_0().left(px(*x)).w(px(1.0)).bg(color))
}

/// Where that line is drawn, in px from the box's left.
pub fn beside_at() -> &'static [f32] {
    match hand() {
        Hand::Characters => &[0.0, 2.0],
        _ => &[0.0],
    }
}

/// A button that can't be pressed now: its words, dim, without a frame.
pub fn resting<E: Styled>(button: E) -> E {
    if own() { button.border_0().bg(transparent_black()).text_color(c("txt3")) } else { button }
}
