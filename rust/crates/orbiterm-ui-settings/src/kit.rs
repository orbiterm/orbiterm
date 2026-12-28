//! The parts Settings' panes are made of: a group's heading and box, a line of settings, the notes, the fold.

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::{c, ca, em, hair, icon, icons};

/// A group: its heading (accent, small capitals) over a box with its rows.
pub fn group(title: impl Into<SharedString>, rows: Vec<AnyElement>) -> Div {
    let title: SharedString = title.into();
    let n = rows.len();
    div()
        .flex()
        .flex_col()
        .mb(em(1.6))
        .child(heading(title))
        .child(
            div()
                .flex()
                .flex_col()
                .px(em(1.3))
                .rounded(em(0.8))
                .border_1()
                .border_color(ca("accent", 0.2))
                .bg(black().opacity(0.24))
                .children(rows.into_iter().enumerate().map(move |(i, r)| div().when(i + 1 < n, |d| d.border_b_1().border_color(ca("accent", 0.11))).child(r))),
        )
}

pub fn heading(title: impl Into<SharedString>) -> Div {
    let title: SharedString = title.into();
    div().mb(em(0.55)).text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(em(0.88)).child(SharedString::from(title.to_uppercase()))
}

/// One line: what it is and what it does at the left, its control at the right.
pub fn line(title: impl Into<SharedString>, hint: impl Into<SharedString>, control: impl IntoElement) -> Div {
    let hint: SharedString = hint.into();
    div()
        .flex()
        .items_center()
        .gap(em(1.5))
        .min_h(em(4.1))
        .py(em(0.55))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_color(c("txt")).child(title.into()))
                .when(!hint.is_empty(), |d| d.child(div().mt(em(0.2)).text_color(c("txt3")).text_size(em(0.9)).child(hint))),
        )
        .child(div().flex_none().flex().items_center().gap(em(0.6)).child(control))
}

/// A line that belongs to the one above: indented, with a thin rule at its left.
pub fn sub(inner: impl IntoElement) -> Div {
    div().ml(em(1.0)).pl(em(1.0)).border_l_2().border_color(ca("accent", 0.3)).child(inner)
}

/// A small note under a line or at the end of a group.
pub fn note(text: impl Into<SharedString>) -> Div {
    div().py(em(0.7)).text_color(c("txt3")).text_size(em(0.9)).child(text.into())
}

/// The pane's name and its first sentence.
pub fn title(name: impl Into<SharedString>, lead: impl Into<SharedString>) -> Div {
    let lead: SharedString = lead.into();
    div()
        .flex()
        .flex_col()
        .gap(em(0.4))
        .mb(em(1.6))
        .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.5)).child(name.into()))
        .when(!lead.is_empty(), |d| d.child(div().text_color(c("txt3")).child(lead)))
}

/// A fold: a title with a small "what's inside" that opens the rest. `toggle` is told the new state.
pub fn fold(id: &'static str, title: impl Into<SharedString>, what: impl Into<SharedString>, open: bool, toggle: impl Fn(bool, &mut Window, &mut App) + 'static, inner: Vec<AnyElement>) -> Div {
    let (title, what): (SharedString, SharedString) = (title.into(), what.into());
    div()
        .flex()
        .flex_col()
        .mb(em(1.0))
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(em(0.6))
                .py(em(0.5))
                .cursor_pointer()
                .text_color(c("txt3"))
                .hover(|s| s.text_color(c("hi")))
                .aria_label(title.clone())
                .on_click(move |_, window, cx| toggle(!open, window, cx))
                .child(icon(if open { icons::CHEVRON_DOWN } else { icons::CHEVRON_RIGHT }, 0.8, c("accent-soft")))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().text_size(em(0.88)).text_color(c("dim")).child(what)),
        )
        .when(open, |d| d.children(inner))
}

/// A thin rule between the parts of a line.
pub fn rule() -> Div {
    div().h(px(1.0)).w_full().bg(hair())
}

/// A link in the text's colour of links.
pub fn link(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text: SharedString = text.into();
    div().id(id).cursor_pointer().text_color(c("accent-soft")).hover(|s| s.text_color(c("hi"))).aria_label(text.clone()).child(text)
}
