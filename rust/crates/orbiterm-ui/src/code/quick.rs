//! Monaco's quick input: the box at the top of an editor, a field with its rows under it. The command palette and go to line are
//! such boxes.
use super::*;
use crate::{pt, shape};

/// The text of Monaco's own widgets: its dark theme's, which today's app builds every theme on.
pub(super) fn widget_fg() -> Hsla {
    rgb(0xcccccc).into()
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
        .border_color(ca("accent", 0.53))
        .child(sign)
        .child(div().flex_1().min_w_0().child(Input::new(input)));
    let card = div()
        .w(relative(0.62))
        .max_w(pt(600.0))
        .bg(c("code-bg"))
        .text_color(widget_fg())
        .font_family(shape::family_of("system"))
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
        .flex()
        .flex_none()
        .items_center()
        .h(pt(ROW_H))
        .pl(pt(11.0))
        .pr(pt(18.0))
        .rounded(pt(3.0))
        .whitespace_nowrap()
        .when(on, |d| d.bg(ca("accent", 0.2)).text_color(white()))
}
