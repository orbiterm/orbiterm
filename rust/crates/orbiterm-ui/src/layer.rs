//! What lies over a window: a sheet with a screen of its own in the middle, and short notes at the bottom.

use super::{c, ca, em, mono};
use gpui::prelude::*;
use gpui::*;
use std::time::Duration;

struct Sheet {
    window: WindowId,
    view: AnyView,
    before: Option<FocusHandle>,
    /// A view that fills the window and keeps its own keys and closing (the Ring, the folder picker): no dim, no padding.
    bare: bool,
}

struct Toast {
    id: usize,
    text: SharedString,
    bad: bool,
}

#[derive(Default)]
struct Layers {
    sheets: Vec<Sheet>,
    toasts: Vec<Toast>,
    next: usize,
}

struct Global_(Entity<Layers>);
impl Global for Global_ {}

pub fn init(cx: &mut App) {
    let layers = cx.new(|_| Layers::default());
    cx.set_global(Global_(layers));
}

/// Shows a view over the window, with the rest behind it dimmed. The view draws its own frame and closes with `close_sheet`; a
/// click beside it or Esc closes it too.
pub fn sheet<V: Render + Focusable>(view: Entity<V>, window: &mut Window, cx: &mut App) {
    let layers = cx.global::<Global_>().0.clone();
    let before = window.focused(cx);
    let focus = view.focus_handle(cx);
    let sheet = Sheet { window: window.window_handle().window_id(), view: view.into(), before, bare: false };
    layers.update(cx, |l, cx| {
        l.sheets.push(sheet);
        cx.notify();
    });
    window.focus(&focus, cx);
    window.refresh();
}

/// Shows a view that covers the whole window and brings its own dimming, keys and closing (it ends with `close_sheet`).
pub fn sheet_bare<V: Render + Focusable>(view: Entity<V>, window: &mut Window, cx: &mut App) {
    let layers = cx.global::<Global_>().0.clone();
    let before = window.focused(cx);
    let focus = view.focus_handle(cx);
    let sheet = Sheet { window: window.window_handle().window_id(), view: view.into(), before, bare: true };
    layers.update(cx, |l, cx| {
        l.sheets.push(sheet);
        cx.notify();
    });
    window.focus(&focus, cx);
    window.refresh();
}

/// Closes the sheet on top.
pub fn close_sheet(window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let layers = cx.global::<Global_>().0.clone();
    let gone = layers.update(cx, |l, cx| {
        cx.notify();
        let at = l.sheets.iter().rposition(|s| s.window == id)?;
        Some(l.sheets.remove(at))
    });
    if let Some(before) = gone.and_then(|s| s.before) {
        window.focus(&before, cx);
    }
    window.refresh();
}

/// A short note at the bottom of the window that goes away by itself.
pub fn toast(text: impl Into<SharedString>, cx: &mut App) {
    note(text.into(), false, cx);
}

/// The same for something that went wrong.
pub fn toast_error(text: impl Into<SharedString>, cx: &mut App) {
    note(text.into(), true, cx);
}

fn note(text: SharedString, bad: bool, cx: &mut App) {
    let layers = cx.global::<Global_>().0.clone();
    let id = layers.update(cx, |l, cx| {
        l.next += 1;
        l.toasts.retain(|t| t.text != text);
        l.toasts.push(Toast { id: l.next, text, bad });
        if l.toasts.len() > 3 {
            l.toasts.remove(0);
        }
        cx.notify();
        l.next
    });
    cx.refresh_windows();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(if bad { 6000 } else { 3200 })).await;
        cx.update(|cx| {
            layers.update(cx, |l, _| l.toasts.retain(|t| t.id != id));
            cx.refresh_windows();
        });
    })
    .detach();
}

/// Whether a sheet is open over this window.
pub fn has_sheet(window: &Window, cx: &App) -> bool {
    let id = window.window_handle().window_id();
    cx.global::<Global_>().0.read(cx).sheets.iter().any(|s| s.window == id)
}

/// Everything to draw over this window: call it last in the window's own `render`.
pub fn layers(window: &Window, cx: &App) -> Vec<AnyElement> {
    let id = window.window_handle().window_id();
    let l = cx.global::<Global_>().0.read(cx);
    let mut out: Vec<AnyElement> = Vec::new();
    for s in l.sheets.iter().filter(|s| s.window == id) {
        if s.bare {
            out.push(deferred(div().id("sheet-bare").absolute().inset_0().occlude().font_family(mono()).child(s.view.clone())).with_priority(1).into_any_element());
            continue;
        }
        out.push(
            deferred(
                div()
                    .id("sheet")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .p(em(2.0))
                    .bg(black().opacity(0.5))
                    .font_family(mono())
                    .on_click(|_, window, cx| close_sheet(window, cx))
                    .on_key_down(|ev, window, cx| {
                        if ev.keystroke.key == "escape" {
                            cx.stop_propagation();
                            close_sheet(window, cx);
                        }
                    })
                    // A click inside is the view's.
                    .child(div().id("sheet-body").max_h_full().max_w_full().flex().flex_col().on_click(|_, _, cx| cx.stop_propagation()).child(s.view.clone())),
            )
            .with_priority(1)
            .into_any_element(),
        );
    }
    if !l.toasts.is_empty() {
        let notes = l.toasts.iter().map(|t| {
            div()
                .px(em(1.1))
                .py(em(0.6))
                .rounded(em(0.5))
                .border_1()
                .border_color(if t.bad { ca("red", 0.7) } else { ca("accent", 0.55) })
                .bg(c("panel"))
                .text_color(if t.bad { c("red") } else { c("hi") })
                .shadow_lg()
                .child(t.text.clone())
        });
        out.push(
            deferred(div().absolute().bottom(em(2.4)).left_0().right_0().flex().flex_col().items_center().gap(em(0.5)).font_family(mono()).children(notes))
                .with_priority(4)
                .into_any_element(),
        );
    }
    out
}

/// A sheet's frame: a title, what is in it, its buttons at the bottom right.
pub fn frame(title: impl Into<SharedString>, width: f32) -> Div {
    div()
        .flex()
        .flex_col()
        .w(em(width))
        .max_h_full()
        .p(em(1.5))
        .gap(em(0.8))
        .rounded(em(0.8))
        .border_1()
        .border_color(ca("accent", 0.55))
        .bg(c("panel"))
        .shadow_lg()
        .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.2)).child(title.into()))
}
