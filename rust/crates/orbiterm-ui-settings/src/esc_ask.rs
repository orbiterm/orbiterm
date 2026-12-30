//! The question before Esc and the close shortcut swap, inside the Settings window.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::askbox::{self, Tone};
use orbiterm_ui::{c, ca, layer};

/// The window's text.
const TEXT: f32 = 12.0;

type Swap = Box<dyn FnOnce(&mut App)>;

struct EscAsk {
    /// The close shortcut, or "" when it has no keys.
    close: String,
    swap: Option<Swap>,
    /// Cancel has the keys: a stray Return doesn't turn it on.
    focus: FocusHandle,
}

/// Asks, and runs `swap` on yes.
pub(crate) fn ask(close: String, window: &mut Window, cx: &mut App, swap: impl FnOnce(&mut App) + 'static) {
    let region = crate::page::bounds(window);
    let view = cx.new(|cx| EscAsk { close, swap: Some(Box::new(swap)), focus: cx.focus_handle() });
    layer::sheet_deep_in(view, (0.6, 3.0), region, window, cx);
}

impl Focusable for EscAsk {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for EscAsk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cmd = if self.close.is_empty() { t("cloud.keys.close") } else { self.close.clone() };
        let send = if self.close.is_empty() { t("cloud.keys.swapNone") } else { tp("cloud.keys.askSend", &[("cmd", &cmd)]) };
        let title = tp("cloud.keys.askTitle", &[("cmd", &cmd)]);
        askbox::shell(400.0, ca("accent", 0.55), ca("accent", 0.2), TEXT)
            .id("esc-ask")
            .role(Role::AlertDialog)
            .aria_label(title.clone())
            .child(askbox::head(title, TEXT))
            .child(askbox::text(format!("{} {send}", tp("cloud.keys.askBody", &[("cmd", &cmd)]))).text_color(c("txt2")))
            .child(
                askbox::buttons()
                    .child(askbox::button("no", t("common.cancel"), Tone::Plain).track_focus(&self.focus).on_click(|_, window, cx| layer::close_sheet(window, cx)))
                    .child(askbox::button("yes", t("cloud.keys.askSwap"), Tone::Go).on_click(cx.listener(|this, _, window, cx| {
                        layer::close_sheet(window, cx);
                        if let Some(swap) = this.swap.take() {
                            swap(cx);
                        }
                    }))),
            )
    }
}
