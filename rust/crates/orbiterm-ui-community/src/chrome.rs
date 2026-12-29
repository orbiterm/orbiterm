//! The dialog frame today's pages draw for their small windows (`.pk`): a rounded glass panel with a lit edge, a title bar with
//! the logo, a body and a foot of buttons. The edge's colours turn round on the page; here it stays still (nothing moves that
//! tells nothing).

use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::{self as ui, c, ca, em, layer};
use std::sync::Arc;

const LOGO: &[u8] = include_bytes!("../../../../mac/Resources/web/logo.png");

struct Logo(Option<Arc<RenderImage>>);
impl Global for Logo {}

/// The app's logo as a picture, decoded once.
pub fn logo(cx: &mut App) -> Option<Arc<RenderImage>> {
    if cx.try_global::<Logo>().is_none() {
        let made = orbiterm_ui::pictures::decode(LOGO, 96).ok().map(Arc::new);
        cx.set_global(Logo(made));
    }
    cx.global::<Logo>().0.clone()
}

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
pub fn pk_title(name: impl Into<SharedString>, for_text: impl Into<SharedString>, tint: Option<Hsla>, cx: &mut App) -> Div {
    let for_text: SharedString = for_text.into();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(9.0))
        .h(px(34.0))
        .px(px(14.0))
        .relative()
        .child(
            div()
                .absolute()
                .inset_0()
                .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.14), 0.0), linear_color_stop(ca("accent", 0.0), 1.0)))
                .child(ui::chrome::title_grid()),
        )
        .children(logo(cx).map(|l| img(l).h(px(16.0)).w(px(16.0 * 404.0 / 320.0)).flex_none()))
        .child(ui::shape::spaced(&crate::common::upper(&name.into()), 0.14, em(1.0)).text_color(c("hi")).font_weight(FontWeight::BOLD))
        .when(!for_text.is_empty(), |d| d.child(ui::one_line(for_text).text_color(tint.unwrap_or_else(|| c("accent-soft")))))
}

/// The body's padding.
pub fn pk_body() -> Div {
    div().flex().flex_col().px(px(18.0)).pt(px(16.0)).pb(px(14.0))
}

/// The foot: a note at the left (give it `flex_1`), buttons at the right.
pub fn pk_foot() -> Div {
    div().flex().flex_none().items_center().gap(px(8.0)).h(px(44.0)).px(px(14.0)).border_t_1().border_color(ca("accent", 0.3)).bg(black().opacity(0.3))
}

/// A foot button: a frame; `main` is the one thing to do.
pub fn pk_button(id: impl Into<ElementId>, label: impl Into<SharedString>, main: bool) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(px(24.0))
        .px(px(9.0))
        .border_1()
        .cursor_pointer()
        .whitespace_nowrap()
        .aria_label(label.clone())
        .map(|d| {
            if main {
                d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD).hover(|s| s.bg(c("accent-soft")))
            } else {
                d.border_color(ca("accent", 0.35)).text_color(c("txt")).hover(|s| s.border_color(c("accent")).text_color(c("hi")))
            }
        })
        .child(label)
}

/// A foot button that can't be pressed now (leave out its `on_click`).
pub fn pk_off(button: Stateful<Div>) -> Stateful<Div> {
    button.opacity(0.35).cursor_default()
}

/// A dialog that can't be closed while it is `busy`: the window dimmed behind it, a click beside it or Esc closes it otherwise.
/// Its view goes up with `layer::sheet_bare`.
pub fn held(busy: bool, dialog: impl IntoElement) -> Stateful<Div> {
    div()
        .id("held")
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .p(em(2.0))
        .bg(black().opacity(0.5))
        .when(!busy, |d| d.on_click(|_, window, cx| layer::close_sheet(window, cx)))
        .on_key_down(move |ev, window, cx| {
            if ev.keystroke.key == "escape" {
                cx.stop_propagation();
                if !busy {
                    layer::close_sheet(window, cx);
                }
            }
        })
        .child(div().id("held-body").max_h_full().max_w_full().flex().flex_col().on_click(|_, _, cx| cx.stop_propagation()).child(dialog))
}
