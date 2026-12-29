//! The window's own minimise, maximise and close, for the windows whose system title bar is hidden (Windows: the app draws them).
//! They look as the system's: 46 by 32, the glyphs of Segoe Fluent Icons or Segoe MDL2 Assets (drawn lines where neither is
//! installed), a red close on hover, dimmed while the window isn't the active one. Each tells the system which of them it is
//! (`WindowControlArea`), so Windows 11's snap layouts open over the maximise button.

use super::{c, ca};
use gpui::prelude::*;
use gpui::*;
use std::sync::OnceLock;

pub const WIDTH: f32 = 46.0;
pub const HEIGHT: f32 = 32.0;

/// Which of the three the window has.
#[derive(Clone, Copy)]
pub struct Controls {
    pub minimize: bool,
    pub maximize: bool,
}

impl Controls {
    pub const ALL: Controls = Controls { minimize: true, maximize: true };
}

// The glyphs of the system's icon fonts.
const MINIMIZE: &str = "\u{e921}";
const MAXIMIZE: &str = "\u{e922}";
const RESTORE: &str = "\u{e923}";
const CLOSE: &str = "\u{e8bb}";

// The same drawn, where the fonts aren't there.
const LINE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" fill="none" stroke="#000" stroke-width="1"><path d="M0 5.5h10"/></svg>"##;
const BOX: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" fill="none" stroke="#000" stroke-width="1"><rect x=".5" y=".5" width="9" height="9"/></svg>"##;
const BOXES: &str =
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" fill="none" stroke="#000" stroke-width="1"><rect x=".5" y="2.5" width="7" height="7"/><path d="M2.5 2.5v-2h7v7h-2"/></svg>"##;
const CROSS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10" fill="none" stroke="#000" stroke-width="1"><path d="M0 0l10 10M10 0 0 10"/></svg>"##;

/// The icon font this system has: Windows 11's, else Windows 10's.
fn font(cx: &App) -> Option<&'static str> {
    static FONT: OnceLock<Option<&'static str>> = OnceLock::new();
    *FONT.get_or_init(|| {
        let names = cx.text_system().all_font_names();
        ["Segoe Fluent Icons", "Segoe MDL2 Assets"].into_iter().find(|f| names.iter().any(|n| n == f))
    })
}

/// Only so that a change of the window (it is made active, or maximised) draws the buttons again.
struct Watch {
    _subs: [Subscription; 2],
}

impl Watch {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Watch { _subs: [cx.observe_window_activation(window, |_, _, cx| cx.notify()), cx.observe_window_bounds(window, |_, _, cx| cx.notify())] }
    }
}

struct Look<'a> {
    font: Option<&'static str>,
    ink: Hsla,
    window: &'a Window,
}

fn button(id: &'static str, area: WindowControlArea, glyph: &'static str, drawn: &'static str, look: &Look) -> Stateful<Div> {
    let close = area == WindowControlArea::Close;
    let red: Hsla = rgb(0xc42b1c).into();
    let hover = if close { red } else { ca("hi", 0.1) };
    let pressed = if close { red.opacity(0.85) } else { ca("hi", 0.06) };
    let ink = look.ink;
    div()
        .id(id)
        .window_control_area(area)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .text_color(ink)
        .hover(move |s| s.bg(hover).text_color(if close { white() } else { ink }))
        .active(move |s| s.bg(pressed).text_color(if close { white() } else { ink }))
        .child(match look.font {
            Some(font) => div().font_family(font).text_size(px(10.0)).line_height(px(10.0)).child(glyph).into_any_element(),
            // A picture takes no colour from what it sits in: without its own it isn't drawn.
            None => svg().data(drawn.as_bytes()).size(px(10.0)).flex_none().text_color(ink).into_any_element(),
        })
        .when(!look.window.is_window_active(), |d| d.opacity(0.55))
}

/// The three buttons in a row, or nothing where the system draws them (or the window is full screen).
pub fn buttons(controls: Controls, window: &mut Window, cx: &mut App) -> Option<Div> {
    if !cfg!(windows) || window.is_fullscreen() {
        return None;
    }
    window.use_keyed_state("caption-watch", cx, |window, cx| Watch::new(window, cx));
    let look = Look { font: font(cx), ink: c("hi"), window };
    let maximized = window.is_maximized();
    let (maximize, restore) = (button("caption-max", WindowControlArea::Max, MAXIMIZE, BOX, &look), button("caption-max", WindowControlArea::Max, RESTORE, BOXES, &look));
    Some(
        div()
            .flex()
            .flex_none()
            .h(px(HEIGHT))
            .when(controls.minimize, |d| d.child(button("caption-min", WindowControlArea::Min, MINIMIZE, LINE, &look)))
            .when(controls.maximize, |d| d.child(if maximized { restore } else { maximize }))
            .child(button("caption-close", WindowControlArea::Close, CLOSE, CROSS, &look)),
    )
}

/// A window's top: its `bar`, which moves the window and holds what the window has to show, and the buttons at the right end, under
/// them the bar's own colour. The bar keeps its own place in the row: the system must not take the buttons for a part of it.
pub fn with_buttons(bar: impl IntoElement, controls: Controls, window: &mut Window, cx: &mut App) -> Div {
    let row = div().flex().w_full().child(bar);
    let Some(buttons) = buttons(controls, window, cx) else { return row };
    row.child(
        div()
            .flex()
            .flex_col()
            .flex_none()
            .h_full()
            .border_b_1()
            .border_color(super::line())
            .bg(c("panel"))
            .child(buttons)
            .child(div().flex_1().window_control_area(WindowControlArea::Drag)),
    )
}
