//! The bell for the top bar: an icon with the number of what you haven't seen. A click opens the inbox.

use super::model::{Model, ModelEvent};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::{c, em, icon, icons};

pub struct Bell {
    model: Entity<Model>,
    _sub: Subscription,
}

impl Bell {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = Model::global(cx);
        let sub = cx.subscribe(&model, |_, _, _: &ModelEvent, cx| cx.notify());
        Bell { model, _sub: sub }
    }
}

impl Render for Bell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let n = self.model.read(cx).bell_count();
        let label = if n > 0 { tp("inbox.meta.new", &[("k", &n.to_string()), ("n", &n.to_string())]) } else { t("inbox.title") };
        let tip = SharedString::from(t("inbox.title"));
        div()
            .id("nf-bell")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(em(2.0))
            .rounded(em(0.3))
            .cursor_pointer()
            .text_color(c("txt3"))
            .hover(|s| s.bg(c("accent").opacity(0.16)).text_color(c("hi")))
            .aria_label(label)
            .tooltip(orbiterm_ui::tip(tip))
            .child(icon(icons::BELL, 1.1, c("txt3")))
            .when(n > 0, |d| {
                d.child(
                    div()
                        .absolute()
                        .top(em(0.1))
                        .right(em(0.1))
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(em(1.0))
                        .h(em(1.0))
                        .px(em(0.2))
                        .rounded_full()
                        .bg(c("accent"))
                        .text_color(c("ink"))
                        .text_size(em(0.65))
                        .font_weight(FontWeight::BOLD)
                        .child(n.min(99).to_string()),
                )
            })
            .on_click(|_, window, cx| super::open(window, cx))
    }
}
