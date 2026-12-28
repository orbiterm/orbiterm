//! The small pieces the screens share: action labels, file icons, the card with its lit corners.

use crate::codicon::ci;
use crate::look::{self, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::{c, ca, hair, line, tip};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// An action label of the toolbars: an icon with the tooltip that names it. Give it `.on_click`.
pub fn al(id: impl Into<ElementId>, name: &str, label: String) -> Stateful<Div> {
    let label = SharedString::from(label);
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .p(u(3.0))
        .rounded(u(6.0))
        .cursor_pointer()
        .aria_label(label.clone())
        .tooltip(tip(label))
        .hover(|s| s.bg(look::tool_hover()))
        .child(ci(name, look::icon_color()))
}

/// A toggle: an action label whose icon turns the accent colour while it is on.
pub fn al_toggle(id: impl Into<ElementId>, name: &str, label: String, on: bool) -> Stateful<Div> {
    let label = SharedString::from(label);
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .p(u(3.0))
        .rounded(u(6.0))
        .cursor_pointer()
        .aria_label(label.clone())
        .tooltip(tip(label))
        .when(on, |d| d.bg(look::selected()))
        .hover(|s| s.bg(look::tool_hover()))
        .child(ci(name, if on { c("accent") } else { look::icon_color() }))
}

thread_local! {
    static ICONS: RefCell<HashMap<&'static str, Arc<Image>>> = RefCell::new(HashMap::new());
}

/// A file's icon of the Material Icon Theme, 16 px.
pub fn file_icon(path: &str) -> impl IntoElement {
    let name = orbiterm_git::file_icons::icon_for(path);
    let image = ICONS.with(|m| {
        m.borrow_mut()
            .entry(name)
            .or_insert_with(|| Arc::new(Image::from_bytes(ImageFormat::Svg, orbiterm_git::file_icons::svg(name).unwrap_or("").as_bytes().to_vec())))
            .clone()
    });
    div().flex_none().w(u(16.0)).h(u(22.0)).mr(u(6.0)).flex().items_center().child(img(image).size(u(16.0)))
}

/// One of the window's two panels: its frame, with the lit corners the dashboard has.
pub fn card() -> Div {
    let corner = || div().absolute().size(px(8.0)).border_color(c("accent"));
    div()
        .relative()
        .flex()
        .min_w_0()
        .min_h_0()
        .border_1()
        .border_color(line())
        .child(corner().top(px(-1.0)).left(px(-1.0)).border_t_2().border_l_2())
        .child(corner().bottom(px(-1.0)).right(px(-1.0)).border_b_2().border_r_2())
}

/// A count in a round badge (Changes: 12).
pub fn count_badge(n: usize) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(u(19.0))
        .h(u(19.0))
        .px(u(6.0))
        .rounded_full()
        .bg(c("accent"))
        .text_color(c("ink"))
        .text_size(u(10.0))
        .font_weight(FontWeight::SEMIBOLD)
        .child(n.to_string())
}

/// The line between two parts (`--border-soft`).
pub fn soft_line() -> Hsla {
    hair()
}

pub fn dim() -> Hsla {
    ca("txt", 0.7)
}
