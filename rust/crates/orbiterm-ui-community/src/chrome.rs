//! The dialog frame today's pages draw for their small windows (`.pk`): a rounded glass panel with a lit edge, a title bar with
//! the logo, a body and a foot of buttons.

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::notice::light;
use orbiterm_ui::scope::cpx;
use orbiterm_ui::{self as ui, c, ca, em, layer};

/// The frame: `width` in em. Put `pk_title`, a body and `pk_foot` in it.
pub fn pk(width: f32) -> Div {
    layer::dialog_ground(div())
        .flex()
        .flex_col()
        .w(px(width * ui::TEXT * ui::scope::zoom()))
        .max_w(relative(0.92))
        .max_h_full()
        .rounded(px(12.0))
        .border_2()
        .border_color(transparent_black())
        .child(ui::edge::over_border_turning(5.0, 12.0, 2.0, 2.0))
        .shadow(vec![
            BoxShadow { color: black().opacity(0.6), offset: point(px(0.0), px(30.0)), blur_radius: px(90.0), spread_radius: px(0.0), inset: false },
            BoxShadow { color: ca("accent", 0.3), offset: point(px(0.0), px(0.0)), blur_radius: px(40.0), spread_radius: px(0.0), inset: false },
        ])
        .text_color(c("txt"))
}

/// The title bar: the logo, the name in capitals, and what it is for (in `tint`, the accent's soft colour when None).
pub fn pk_title(name: impl Into<SharedString>, for_text: impl Into<SharedString>, tint: Option<Hsla>) -> Div {
    let for_text: SharedString = for_text.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(cpx(9.0))
        .h(cpx(34.0))
        .px(cpx(14.0))
        .relative()
        .child(
            div()
                .absolute()
                .inset_0()
                .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(ca("accent", 0.0), 1.0)))
                .child(ui::chrome::title_grid()),
        )
        .children(ui::pictures::title_logo(16.0, cpx))
        .child(ui::shape::spaced(&crate::common::upper(&name.into()), 0.14, em(1.0)).text_color(c("hi")).font_weight(FontWeight::BOLD))
        .when(!for_text.is_empty(), |d| d.child(ui::one_line(for_text).text_color(tint.unwrap_or_else(|| c("accent-soft")))))
}

/// The body's padding.
pub fn pk_body() -> Div {
    div().flex().flex_col().px(cpx(18.0)).pt(cpx(16.0)).pb(cpx(14.0))
}

/// The foot: a note at the left (give it `flex_1`), buttons at the right.
pub fn pk_foot() -> Div {
    div().flex().flex_none().items_center().gap(cpx(8.0)).h(cpx(44.0)).px(cpx(14.0)).border_t_1().border_color(ca("accent", 0.3)).bg(black().opacity(0.3))
}

fn face(id: impl Into<ElementId>, label: impl Into<SharedString>, main: bool) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(cpx(24.0))
        .px(cpx(9.0))
        .border_1()
        .whitespace_nowrap()
        .role(Role::Button)
        .aria_label(label.clone())
        .map(|d| if main { d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD) } else { d.border_color(ca("accent", 0.35)).text_color(c("txt")) })
        .child(label)
}

/// A foot button: a frame; `main` is the one thing to do.
pub fn pk_button(id: impl Into<ElementId>, label: impl Into<SharedString>, main: bool) -> Stateful<Div> {
    face(id, label, main).cursor(ui::shape::pointer()).hover(move |s| {
        let s = s.border_color(c("accent")).shadow(vec![light(ca("accent", 0.45), 10.0)]);
        if main { s.bg(c("accent-soft")) } else { s.text_color(c("hi")) }
    })
}

/// The foot's main button while it can't be pressed.
pub fn pk_off(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    ui::faded(face(id, label, true), c("accent"), c("ink"), c("panel"), 0.35).border_color(ca("accent", 0.35)).cursor_default()
}
