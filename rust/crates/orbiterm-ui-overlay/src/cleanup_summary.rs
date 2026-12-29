//! The summary Clean Up shows before it ends anything (cleanup.css `.cu-sheet`).

use crate::cleanup_parts::*;
use crate::cleanup_view::tile_box;
use crate::cleanup_page::{CleanupPage, SheetText};
use crate::icons;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_engine::cleanup::RunItem;
use orbiterm_ui::controls::Look;
use orbiterm_ui::shape::upper;
use orbiterm_ui::{c, ca, mono, one_line};

/// Every item by name, before anything happens. Esc or a click beside it cancels; Enter starts only from the button itself.
pub(crate) struct Summary {
    page: WeakEntity<CleanupPage>,
    text: SheetText,
    /// What it names: this and nothing else is ended.
    items: Vec<RunItem>,
    focus: FocusHandle,
    go: FocusHandle,
}

impl Summary {
    pub(crate) fn new(page: WeakEntity<CleanupPage>, text: SheetText, items: Vec<RunItem>, cx: &mut Context<Self>) -> Self {
        Summary { page, text, items, focus: cx.focus_handle(), go: cx.focus_handle().tab_index(0).tab_stop(true) }
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.page.update(cx, |p, cx| p.close_sheet(window, cx));
    }

    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = std::mem::take(&mut self.items);
        let _ = self.page.update(cx, |p, cx| p.run(items, window, cx));
    }
}

impl Focusable for Summary {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.go.clone()
    }
}

impl Render for Summary {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = |(name, about, size): &(String, String, String), warn: bool| {
            div()
                .flex()
                .items_baseline()
                .gap(r(0.5))
                .min_w_0()
                .text_size(r(0.8125))
                .child(one_line(name.clone()).text_color(c("txt")).font_weight(FontWeight::SEMIBOLD))
                .child(div().flex_none().text_size(r(0.75)).text_color(c(if warn { "amber" } else { "txt3" })).child(about.clone()))
                .child(div().flex_1())
                .child(div().flex_none().text_size(r(0.75)).font_family(mono()).text_color(c("txt3")).child(size.clone()))
        };
        let list = div().id("cu-list").flex().flex_col().gap(r(0.875)).min_h_0().overflow_y_scroll().children(self.text.sections.iter().map(|s| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(r(0.375))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .font_family(mono())
                        .text_size(r(0.6875))
                        .child(div().text_color(c("txt2")).font_weight(FontWeight::BOLD).child(upper(&s.title)))
                        .child(div().text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).child(s.sum.clone())),
                )
                .child(div().flex().flex_col().gap(r(0.1875)).px(r(0.75)).py(r(0.375)).rounded(r(0.5)).border_1().border_color(ca("accent", 0.18)).bg(black().opacity(0.22)).children(s.items.iter().zip(&s.warn).map(|(item, warn)| line(item, *warn))))
        }));
        let notes = div().flex().flex_col().flex_none().gap(r(0.375)).mt(r(1.0)).pt(r(0.75)).border_t_1().border_color(ca("accent", 0.18)).children(self.text.notes.iter().map(|(svg, text, warn)| {
            let (ink, color) = if *warn { (c("amber"), c("amber")) } else { (c("accent-soft"), c("txt3")) };
            let strong = if *warn { c("hi") } else { c("txt2") };
            div().flex().items_start().gap(r(0.5)).text_size(r(0.75)).text_color(color).child(icon(svg, 0.875, ink).mt(r(0.1))).child(div().flex_1().min_w_0().child(Words::default().html(text, strong).el()))
        }));
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(r(0.75))
            .mb(r(1.0))
            .child(tile_box(2.25).rounded(r(0.7)).bg(linear_gradient(155.0, linear_color_stop(c("accent-soft"), 0.1), linear_color_stop(c("accent"), 0.9))).child(icon(icons::SPARKLE, 1.2, c("ink"))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_color(c("hi")).text_size(r(0.9375)).font_weight(FontWeight::SEMIBOLD).child(self.text.title.clone()))
                    .child(one_line(self.text.sub.clone()).mt(r(0.1)).text_size(r(0.8125)).text_color(c("txt3"))),
            );
        let go = act("cu-run", t("cleanup.sheet.run"), Look::Main).track_focus(&self.go).child(div().font_family(mono()).text_size(r(0.75)).opacity(0.7).child("↩")).on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
            // Enter has its own rule, below: a held one never starts it.
            if !matches!(ev, ClickEvent::Keyboard(k) if k.button == KeyboardButton::Enter) {
                this.run(window, cx);
            }
        }));
        let (focus, trap) = (self.focus.clone(), self.focus.clone());
        let card = div()
            .id("cu-sheet")
            .role(Role::Dialog)
            .aria_label(self.text.title.clone())
            .track_focus(&focus)
            .key_context("CleanupSheet")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.key == "enter" && this.go.is_focused(window) {
                    cx.stop_propagation();
                    if !ev.is_held && !k.modifiers.modified() {
                        this.run(window, cx);
                    }
                }
            }))
            .flex()
            .flex_col()
            .w(r(34.0))
            .max_w_full()
            .max_h_full()
            .min_h_0()
            .px(r(1.25))
            .pt(r(1.125))
            .pb(r(1.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(ca("accent", 0.42))
            .bg(c("panel"))
            .shadow_lg()
            .font_family(sans())
            .line_height(relative(1.35))
            .child(head)
            .child(list)
            .child(notes)
            .child(div().flex().flex_none().justify_end().gap(r(0.5)).mt(r(1.125)).child(act("cu-cancel", t("cleanup.cancel"), Look::Plain).on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)))).child(go));
        gpui_base::FocusTrapElement::focus_trap(card, "cu-trap", &trap)
    }
}
