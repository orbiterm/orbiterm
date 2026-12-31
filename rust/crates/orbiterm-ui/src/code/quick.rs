//! Monaco's quick input: the box at the top of an editor, a field with its rows under it. The command palette and go to line are
//! such boxes.
use super::*;
use crate::hand::{self, Looks};
use crate::{pt, shape};

/// The text of Monaco's own widgets: its dark theme's, which today's app builds every theme on.
pub(super) fn widget_fg() -> Hsla {
    hand::either(rgb(0xcccccc).into(), c("txt"))
}

pub(super) const ROW_H: f32 = 22.0;

/// The box. `sign` stands in front of what is typed: ">" for commands, ":" for a line.
pub(super) fn quick(sign: &'static str, input: &Entity<InputState>, rows: impl IntoElement) -> Div {
    let field = div()
        .flex()
        .items_center()
        .h(pt(26.0))
        .px(pt(6.0))
        .border_1()
        .border_color(if hand::own() { hand::on() } else { hand::rim(0.53) })
        .as_field()
        .child(div().text_color(if hand::own() { c("orange") } else { widget_fg() }).child(sign))
        .child(div().flex_1().min_w_0().child(Input::new(input)));
    let card = div()
        .w(relative(0.62))
        .max_w(pt(600.0))
        .bg(c("code-bg"))
        .text_color(widget_fg())
        .when(hand::own(), |d| d.border_1().as_float())
        .font_family(shape::system())
        .text_size(pt(13.0))
        .line_height(pt(ROW_H))
        .occlude()
        .child(div().p(pt(6.0)).child(field))
        .child(div().px(pt(6.0)).pb(pt(7.0)).child(rows));
    div().absolute().top_0().left_0().right_0().flex().justify_center().child(card)
}

/// One of its rows; `on`: the one Enter takes.
pub(super) fn quick_row(on: bool) -> Div {
    div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .h(pt(ROW_H))
        .pl(pt(11.0))
        .pr(pt(18.0))
        .rounded(pt(3.0))
        .whitespace_nowrap()
        .when(on, |d| d.bg(hand::pick(0.2)).text_color(chosen_fg()))
        .when(on, |d| d.children(chosen_edge()))
}

/// The words of the row in front.
pub(super) fn chosen_fg() -> Hsla {
    hand::either(white(), c("hi"))
}

/// The bright edge the two themes with a hand of their own give that row.
pub(super) fn chosen_edge() -> Option<Div> {
    hand::own().then(|| div().absolute().left_0().top_0().bottom_0().w(pt(2.0)).bg(hand::on()))
}
