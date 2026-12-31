//! The dialog frame today's pages draw for their small windows (`.pk`): a rounded glass panel with a lit edge, a title bar with
//! the logo, a body and a foot of buttons.

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::backdrop::{BackdropExt, DIALOG};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::notice::light;
use orbiterm_ui::scope::cpx;
use orbiterm_ui::{self as ui, c, ca, layer};
use std::time::Duration;

/// The frame: `width` in em. Put `pk_title`, a body, `pk_foot` and, over them, `pk_edge` in it.
pub fn pk(width: f32) -> Div {
    layer::dialog_ground(div(), cpx(12.0))
        .flex()
        .flex_col()
        .w(px(width * ui::TEXT * ui::scope::zoom()))
        .max_w_full()
        .max_h_full()
        .rounded(cpx(12.0))
        .shadow(vec![
            BoxShadow { color: black().opacity(0.6), offset: point(px(0.0), px(30.0)), blur_radius: px(90.0), spread_radius: px(0.0), inset: false },
            BoxShadow { color: ca("accent", 0.3), offset: point(px(0.0), px(0.0)), blur_radius: px(40.0), spread_radius: px(0.0), inset: false },
        ])
        .text_color(c("txt"))
        .line_height(relative(1.4))
}

/// A dialog as `layer::sheet_screen` takes it: in the font of the pages' dialogs, what lies behind it blurred.
pub fn framed(dialog: Stateful<Div>) -> impl IntoElement {
    ui::scope::dialog(dialog.backdrop(DIALOG.0, DIALOG.1, cpx(12.0)))
}

/// `.pk-border`: the frame's edge, whose colours turn round it.
pub fn pk_edge() -> Div {
    let z = ui::scope::zoom();
    ui::edge::over_border_turning(5.0, 12.0 * z, 2.0 * z, 0.0)
}

/// The title bar: the logo, the name in capitals, and what it is for (in `tint`, the accent's soft colour when None).
pub fn pk_title(name: impl Into<SharedString>, for_text: impl Into<SharedString>, tint: Option<Hsla>) -> Div {
    let for_text: SharedString = for_text.into();
    if hand::own() {
        let about = (!for_text.is_empty()).then(|| ui::one_line(for_text).text_color(tint.unwrap_or_else(|| c("txt3"))).into_any_element());
        return hand::window_title(None, None, &name.into(), about);
    }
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
                .rounded_t(cpx(12.0))
                .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(ca("accent", 0.0), 1.0)))
                .child(ui::chrome::title_grid(cpx(1.0))),
        )
        .children(ui::pictures::title_logo(16.0, cpx))
        .child(ui::shape::spaced(&crate::common::upper(&name.into()), 0.14).text_color(c("hi")).font_weight(FontWeight::BOLD))
        .when(!for_text.is_empty(), |d| d.child(ui::one_line(for_text).text_color(tint.unwrap_or_else(|| c("accent-soft")))))
}

/// The body's padding.
pub fn pk_body() -> Div {
    div().flex().flex_col().px(cpx(18.0)).pt(cpx(16.0)).pb(cpx(14.0))
}

/// The box round a field to write in (`.hk-field`), lit while the keys go there.
pub fn pk_field(focused: bool) -> Div {
    let light = |alpha: f32, blur: f32, inset: bool| BoxShadow { inset, ..light(ca("accent", alpha), blur) };
    if hand::own() {
        return div().relative().border_1().border_color(if focused { hand::on() } else { ui::line() }).as_field();
    }
    div()
        .relative()
        .border_1()
        .border_color(if focused { c("accent") } else { ca("accent", 0.4) })
        .bg(black().opacity(0.42))
        .when(focused, |d| d.shadow(vec![light(0.35, 16.0, false)]))
        .child(div().absolute().inset_0().when(focused, |d| d.shadow(vec![light(0.1, 14.0, true)])).transition(ui::motion::ms(200)))
        .transition(ui::motion::ms(200))
}

/// The dots after a wait: none to three of them, four steps in 1.2 s (cloud.css `hk-dots`); all three when motion is reduced.
pub fn waiting_dots(cx: &App) -> Div {
    let calm = cx.reduce_motion();
    div().flex().children((0..3usize).map(move |i| {
        let dot = div().child(".");
        if calm {
            return dot.into_any_element();
        }
        dot.with_animation(("hk-dot", i), Animation::new(Duration::from_millis(1200)).repeat().with_max_fps(10.0), move |d, k| d.opacity(if ((k * 4.0) as usize) > i { 1.0 } else { 0.0 })).into_any_element()
    }))
}

/// The foot: a note at the left (give it `flex_1`), buttons at the right.
pub fn pk_foot() -> Div {
    if hand::own() {
        return hand::window_foot();
    }
    div().flex().flex_none().items_center().gap(cpx(8.0)).h(cpx(44.0)).px(cpx(14.0)).border_t_1().border_color(hand::rim(0.3)).rounded_b(cpx(12.0)).bg(hand::well(0.3))
}

/// What the foot says before its buttons, cut where they begin.
pub fn pk_note(text: impl Into<SharedString>) -> Div {
    div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_color(c(hand::either("dim", "txt3"))).child(text.into())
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
        .map(|d| if main { d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD) } else { d.border_color(hand::rim(0.35)).text_color(c("txt")) })
        .when(hand::own(), |d| hand::foot_key(d, main))
        .child(label)
}

/// A foot button: a frame; `main` is the one thing to do.
pub fn pk_button(id: impl Into<ElementId>, label: impl Into<SharedString>, main: bool) -> Stateful<Div> {
    face(id, label, main).cursor(ui::shape::pointer()).hover(move |s| {
        if hand::own() {
            return hand::foot_key_over(s, main);
        }
        let s = s.border_color(c("accent")).shadow(vec![light(ca("accent", 0.45), 10.0)]);
        if main { s.bg(c("accent-soft")) } else { s.text_color(c("hi")) }
    })
}

/// The foot's main button while it can't be pressed.
pub fn pk_off(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    if hand::own() {
        return hand::foot_key(face(id, label, true), false).text_color(c("dim2")).cursor_default();
    }
    // (The ground lies under the border too.)
    ui::faded(face(id, label, true), c("accent"), c("ink"), c("panel"), 0.35).border_color(transparent_black()).cursor_default()
}
