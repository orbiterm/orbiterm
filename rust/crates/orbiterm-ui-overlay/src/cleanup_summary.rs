//! The summary Clean Up shows before it ends anything (cleanup.css `.cu-sheet`).

use crate::cleanup_page::{CleanupPage, Section, SheetText};
use crate::cleanup_parts::*;
use crate::icons;
use crate::motion::{bezier, part};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_engine::cleanup::RunItem;
use orbiterm_ui::gradient::ground;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::{self, upper};
use orbiterm_ui::{c, ca, mono, one_line, sysmono};
use std::time::Instant;

/// Every item by name, before anything happens. Esc or a click beside it cancels; Enter starts only from the button itself.
pub(crate) struct Summary {
    page: WeakEntity<CleanupPage>,
    text: SheetText,
    /// What it names: this and nothing else is ended.
    items: Vec<RunItem>,
    focus: FocusHandle,
    go: FocusHandle,
    opened: Instant,
}

impl Summary {
    pub(crate) fn new(page: WeakEntity<CleanupPage>, text: SheetText, items: Vec<RunItem>, cx: &mut Context<Self>) -> Self {
        Summary { page, text, items, focus: cx.focus_handle(), go: cx.focus_handle().tab_index(0).tab_stop(true), opened: Instant::now() }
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

fn head(text: &SheetText) -> Div {
    div().relative().flex().flex_none().items_center().gap(r(0.75)).mb(r(1.0)).child(badge(icons::SPARKLE_BOLD)).child(
        div()
            .flex_1()
            .min_w_0()
            .map(|d| {
                if !hand::own() {
                    return d.child(tight(&text.title, -0.005).text_color(c("hi")).text_size(r(0.9375)).font_weight(FontWeight(650.0)));
                }
                // The title in a line that runs to the edge.
                let title = div().flex().items_center().gap(r(0.5)).text_color(hand::heading(c("hi"))).text_size(r(0.8125)).font_weight(FontWeight::BOLD).child(text.title.clone());
                d.child(title.when(hand::characters(), |d| d.child(div().flex_1().min_w(r(0.5)).h(px(1.0)).bg(orbiterm_ui::line()))))
            })
            .child(one_line(text.sub.clone()).mt(r(0.1)).text_color(c("txt3"))),
    )
}

fn section(s: &Section) -> Div {
    let line = |(name, about, size): &(String, String, String), warn: bool| {
        div()
            .flex()
            .items_baseline()
            .gap(r(0.5))
            .min_w_0()
            .line_height(relative(1.55))
            .child(one_line(name.clone()).text_color(c("txt")).font_weight(FontWeight::SEMIBOLD))
            .child(div().flex_none().text_size(r(0.75)).text_color(c(if warn { hand::either("amber", "warn") } else { "txt3" })).child(about.clone()))
            .child(div().flex_none().ml_auto().text_size(r(0.75)).font_family(sysmono()).text_color(c("txt3")).child(size.clone()))
    };
    let head = div()
        .flex()
        .items_baseline()
        .gap(r(0.5))
        .font_family(sysmono())
        .text_size(r(hand::either(0.6875, 0.75)))
        .line_height(relative(1.2))
        .child(div().text_color(hand::heading(c("txt2"))).font_weight(FontWeight::BOLD).child(shape::spaced(&upper(&s.title), if hand::characters() { 0.04 } else { hand::either(0.12, 0.14) })))
        .child(div().flex_none().ml_auto().text_color(c(hand::either("accent-soft", "accent"))).font_weight(FontWeight::SEMIBOLD).child(s.sum.clone()));
    let items = s.items.iter().zip(&s.warn).map(|(item, warn)| line(item, *warn));
    let list = div().flex().flex_col().gap(r(0.1875)).px(r(0.75)).py(r(0.375)).rounded(r(0.5)).border_1().border_color(hand::rim(0.18)).bg(hand::well(0.22)).when(hand::own(), |d| d.pl(r(0.75)).pr_0().py(r(0.25)).border_0().border_l_1().border_color(orbiterm_ui::line())).children(items);
    div().relative().flex().flex_col().flex_none().gap(r(0.375)).child(head).child(list)
}

fn notes(text: &SheetText) -> Div {
    let note = |(svg, text, warn): &(&'static str, String, bool)| {
        let (ink, color, strong) = match (*warn, hand::own()) {
            (true, false) => ("amber", "amber", "amber"),
            (true, true) => ("warn", "warn", "warn"),
            (_, own) => (if own { "sky" } else { "accent-soft" }, "txt3", "txt2"),
        };
        div().flex().items_start().gap(r(0.5)).text_size(r(0.75)).text_color(c(color)).child(icon(svg, hand::either(0.875, 1.0), c(ink)).mt(r(0.1))).child(div().flex_1().min_w_0().child(Words::default().html(text, c(strong)).el()))
    };
    let line = |d: Div| if hand::own() { d.child(div().absolute().top_0().left_0().right_0().child(hand::dashes())) } else { d.border_t_1().border_color(hand::rim(0.18)) };
    line(div().relative().flex().flex_col().flex_none().gap(r(0.375)).mt(r(1.0)).pt(r(0.75))).children(text.notes.iter().map(note))
}

impl Render for Summary {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let go = act("cu-run", None, t("cleanup.sheet.run"), Kind::Main, false).track_focus(&self.go).child(div().font_family(mono()).font_weight(FontWeight::NORMAL).text_size(r(0.75)).opacity(0.7).child("↩")).on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
            // Enter has its own rule, below: a held one never starts it.
            if !matches!(ev, ClickEvent::Keyboard(k) if k.button == KeyboardButton::Enter) {
                this.run(window, cx);
            }
        }));
        let cancel = act("cu-cancel", None, t("cleanup.cancel"), Kind::Glass, false).on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)));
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
            .relative()
            .flex()
            .flex_col()
            .w(r(34.0))
            .max_w_full()
            .max_h_full()
            .min_h_0()
            .px(r(1.25))
            .pt(r(1.125))
            .pb(r(1.0))
            .rounded(r(0.875))
            .border_1()
            .border_color(hand::rim(0.42))
            .font_family(sans())
            .text_size(r(hand::either(0.8125, 0.75)))
            .line_height(relative(1.45))
            .map(|d| {
                if hand::own() {
                    return d.border_color(orbiterm_ui::line()).as_float();
                }
                d.shadow(vec![drop(black().opacity(0.62), 26.0, 60.0), drop(ca("accent", 0.2), 0.0, 32.0), inside(white().opacity(0.05), 2.0, 0.0)])
                    .child(ground(170.0, &[(ca("glass-top", 0.97), 0.0), (ca("surface", 0.98), 0.55), (ca("bg", 0.98), 1.0)], r(0.8125)))
            })
            .child(head(&self.text))
            .child(div().id("cu-list").flex().flex_col().gap(r(0.875)).min_h_0().mx(r(-1.25)).px(r(1.25)).overflow_y_scroll().contain_scroll().children(self.text.sections.iter().map(section)))
            .child(notes(&self.text))
            .child(div().relative().flex().flex_none().justify_end().gap(r(0.5)).mt(r(1.125)).child(cancel).child(go));
        // It comes down into its place (`wt-pop`).
        let came = if cx.reduce_motion() { 1.0 } else { bezier(0.22, 1.0, 0.36, 1.0, part(self.opened, 0.0, 280.0)) };
        if came < 1.0 {
            window.request_animation_frame();
        }
        let card = card.opacity(came).top(r(-0.75 * (1.0 - came)));
        gpui_base::FocusTrapElement::focus_trap(card, "cu-trap", &trap)
    }
}
