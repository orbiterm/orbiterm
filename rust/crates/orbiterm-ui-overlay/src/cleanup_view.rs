//! How Clean Up is drawn (cleanup.css): its frame, the bar at the bottom and what it shows with nothing to clean up. The picture of
//! memory is in `cleanup_hero`, the groups in `cleanup_rows`. Sizes are the style sheet's rem.

use crate::cleanup_page::{CleanupPage, Phase, fmt, tm, trash};
use crate::cleanup_parts::*;
use crate::host::host;
use crate::icons;
use crate::motion::{bezier, mix, out, part, slowly};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::hand;
use orbiterm_ui::scope::cpx;
use orbiterm_ui::{c, ca, layer, panel_numbered};
use std::time::{Duration, Instant};

impl CleanupPage {
    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev.keystroke.key.as_str() {
            "escape" => {
                if self.sheet {
                    self.close_sheet(window, cx);
                } else if self.phase != Phase::Run {
                    self.back(window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// How far something that takes `seconds` a turn is. Still without movement.
    pub(crate) fn turn(&self, seconds: f32, cx: &App) -> f32 {
        if cx.reduce_motion() { 0.0 } else { (self.opened.elapsed().as_secs_f32() / seconds).fract() }
    }

    fn empty(&self, cx: &App) -> Div {
        raised(1.0)
            .flex()
            .flex_col()
            .items_center()
            .gap(r(0.5))
            .px(r(1.0))
            .pt(r(2.5))
            .pb(r(3.0))
            .text_center()
            .child(planet(cx.reduce_motion()))
            .child(div().mt(r(0.5)).text_color(c(hand::either("hi", "accent"))).text_size(r(hand::either(1.375, 1.0))).font_weight(FontWeight(750.0)).child(t("cleanup.empty.title")))
            .child(div().max_w(r(30.0)).text_color(c("txt2")).text_size(r(hand::either(0.9375, 0.8125))).child(tm("cleanup.empty.text", &[])))
    }

    fn bar(&self, narrow: bool, cx: &mut Context<Self>) -> Div {
        let failed = |id: &String| self.steps.get(id).filter(|s| s.state == "bad" || s.state == "use");
        let bold = |text: String| Words::default().mark(&text, c("hi"), Some(FontWeight(650.0))).add(" ");
        let mut share = 0.0;
        let (words, acts) = match self.phase {
            Phase::Run => {
                let done = self.plan.iter().filter(|id| self.steps.get(*id).is_some_and(|s| s.state != "now")).count();
                share = done as f32 / self.plan.len().max(1) as f32;
                let halt = act("cu-halt", None, t("cleanup.bar.halt"), Kind::Glass, true).on_click(cx.listener(|this, _, _, _| {
                    if let Some(e) = &this.engine {
                        e.halt();
                    }
                }));
                (bold(t("cleanup.bar.cleaning")).add(&tp("cleanup.bar.progress", &[("done", &done.to_string()), ("total", &self.plan.len().to_string())])), vec![halt, act("cu-busy", None, t("cleanup.bar.cleaningBtn"), Kind::Off, true)])
            }
            Phase::Done => {
                let bad = self.plan.iter().filter(|id| failed(id).is_some()).count();
                let good = (self.plan.len() - bad).to_string();
                let words = if bad > 0 {
                    let why = self.plan.iter().filter_map(failed).find(|s| !s.text.is_empty()).map_or_else(|| t("cleanup.tryLater"), |s| s.text.clone());
                    bold(tp("cleanup.bar.partial", &[("ok", &good), ("total", &self.plan.len().to_string())])).add(&why)
                } else {
                    bold(t("cleanup.bar.done")).add(&tp("cleanup.bar.doneRest", &[("count", &good)]))
                };
                let log = act("cu-log", Some(icons::LOG), t("cleanup.bar.showLog"), Kind::Glass, true).on_click(cx.listener(|_, _, _, cx| host(cx).show_log(&orbiterm_engine::cleanup::log_file())));
                let back = act("cu-back", None, t("cleanup.bar.back"), if bad > 0 { Kind::Glass } else { Kind::Main }, true).on_click(cx.listener(|this, _, window, cx| this.back(window, cx)));
                let again = (bad > 0).then(|| act("cu-retry", None, t("cleanup.tryAgain"), Kind::Main, true).on_click(cx.listener(|this, _, _, cx| this.retry(cx))));
                (words, [Some(log), Some(back), again].into_iter().flatten().collect())
            }
            Phase::Pick => {
                let (mem, disk, n) = self.totals();
                let trash = trash();
                let ws = self.picked().2;
                let words = if n > 0 {
                    let mut words = Words::default().mark(&tp("cleanup.bar.ticked", &[("count", &n.to_string())]), c("hi"), Some(FontWeight(650.0)));
                    if mem > 0.0 {
                        words = words.add(" · ").sized("cleanup.bar.frees", &[], &fmt(mem, false), c("accent-soft"));
                    }
                    if ws.iter().any(|w| w.size.is_none()) {
                        words = words.add(" · ").add(&tp("cleanup.bar.wtsMeasuring", &[("count", &ws.len().to_string()), ("trash", &trash)]));
                    } else if !ws.is_empty() {
                        words = words.add(" · ").sized("cleanup.bar.wtsTrash", &[("trash", &trash)], &fmt(disk, true), c("accent-soft"));
                    }
                    words
                } else {
                    bold(t("cleanup.bar.nothing")).add(&t("cleanup.bar.tickHint"))
                };
                let go = act("cu-confirm", None, t("cleanup.cleanUp"), if n > 0 { Kind::Main } else { Kind::Off }, true);
                (words, vec![go.when(n > 0, |d| d.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))))])
            }
        };
        let veil = |a: f32| ca("panel", a);
        let glow = BoxShadow { color: ca("accent", 0.6), offset: Point::default(), blur_radius: cpx(8.0), spread_radius: px(0.0), inset: false };
        let words = div().min_w_0().text_size(r(hand::either(0.875, 0.75))).line_height(relative(1.4)).text_color(c("txt2")).child(words.el_runs(sans(), FontWeight::NORMAL, c("txt2")));
        let acts = div().flex().flex_none().gap(r(0.5)).children(acts);
        let row = div().w_full().max_w(r(68.0)).mx_auto().flex().py(r(0.75));
        div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .justify_center()
            .min_h(r(4.0))
            .pt(px(1.0))
            .bg(hand::either(veil(0.72), c("bg")))
            // Its top line lies under the fade.
            .child(div().absolute().left_0().right_0().top_0().map(|d| if hand::own() { d.child(hand::dashes()) } else { d.h(px(1.0)).bg(hair()) }))
            .when(!hand::own(), |d| d.child(div().absolute().left_0().right_0().bottom(relative(1.0)).mb(px(-1.0)).h(r(1.5)).bg(down(veil(0.0), veil(0.7)))))
            .children((share > 0.0).then(|| div().absolute().left_0().top_0().h(cpx(2.0)).w(relative(share)).map(|d| if hand::own() { return d.bg(c("amber")) } else { d }).bg(linear_gradient(90.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0))).shadow(vec![glow])))
            .child(if narrow {
                row.flex_col().gap(r(0.5)).px(r(1.0)).child(words).child(acts.justify_end())
            } else {
                row.items_center().gap(r(1.0)).px(r(2.25)).child(words.flex_1()).child(acts)
            })
    }
}

impl Render for CleanupPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Its tab came to the front again.
        self.look(true);
        // A summary closed by a click beside it.
        if self.sheet && !layer::has_sheet(window, cx) {
            self.sheet_closed(cx);
        }
        let frame = div()
            .id("cleanup")
            .size_full()
            .track_focus(&self.focus)
            .key_context("Cleanup")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key(ev, window, cx)))
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                if this.moved.elapsed() > Duration::from_secs(10) {
                    this.moved = Instant::now();
                    cx.notify();
                }
            }))
            .font_family(sans());
        let Some(d) = self.data.clone() else {
            return frame.child(panel_numbered(t("cleanup.tag"), "…", Some(1)).size_full()).into_any_element();
        };
        let share = if self.phase == Phase::Pick && d.mem.orb > 0.0 { (self.totals().0.min(d.mem.orb) / d.mem.orb) as f32 } else { 0.0 };
        if share != self.pick.1 {
            let now = mix(self.pick.0, self.pick.1, out(part(self.pick.2, 0.0, 220.0)));
            self.pick = (if cx.reduce_motion() { share } else { now }, share, Instant::now());
        }
        let empty = self.phase == Phase::Pick && !d.chats.iter().any(Self::chat_free) && d.programs.is_empty() && d.worktrees.is_empty();
        let measuring = d.worktrees.iter().any(|w| w.state != "gone" && w.size.is_none());
        let ms = |i: Instant| i.elapsed().as_millis();
        if !cx.reduce_motion() {
            if ms(self.opened) < 400 || ms(self.pick.2) < 220 || (self.phase == Phase::Done && ms(self.done_at) < 1000) || self.steps.values().any(|s| ms(s.at) < 240) {
                window.request_animation_frame();
            } else if window.is_window_active() && (self.phase == Phase::Run || (measuring && ms(self.moved) < 20_000)) {
                self.tick = Some(slowly(cx));
            }
        }
        let narrow = self.width > px(0.0) && self.width < r(46.0).to_pixels(window.rem_size());
        let mut parts = vec![self.hero(&d.mem, narrow, window, cx)];
        if empty { parts.push(self.empty(cx)) } else { parts.extend(self.groups(&d, narrow, cx)) }
        let parts = parts.into_iter().enumerate().map(|(i, el)| {
            let up = if cx.reduce_motion() { 1.0 } else { bezier(0.22, 1.0, 0.36, 1.0, part(self.opened, i as f32 * 40.0, 260.0)) };
            div().relative().top(r(0.5 * (1.0 - up))).opacity(up).when(i > 0, |d| d.mt(r(1.25))).child(el)
        });
        let status = if d.mem.pressure == "fine" { t("cleanup.meta.fine") } else { tp("cleanup.meta.swap", &[("size", &fmt(d.mem.swap, false))]) };
        let listed = d.chats.len() + d.programs.len() + d.worktrees.len();
        let meta = if empty { t("cleanup.meta.tidy") } else { tp("cleanup.meta.listed", &[("count", &listed.to_string()), ("status", &status)]) };
        let page = cx.weak_entity();
        let measure = canvas(
            move |b, _, cx| {
                let _ = page.update(cx, |p, cx| {
                    if p.width != b.size.width {
                        p.width = b.size.width;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| (),
        );
        let (side, top, foot) = if narrow { (1.0, 1.25, 2.0) } else { (2.25, 1.75, 2.5) };
        let inner = div().w_full().max_w(r(68.0)).mx_auto().px(r(side)).pt(r(top)).pb(r(foot)).text_size(r(0.875)).line_height(relative(1.35)).children(parts);
        let scroll = div().id("cu-scroll").flex_1().min_h_0().overflow_y_scroll().contain_scroll().track_scroll(&self.scroll).child(inner);
        let bar = (!empty).then(|| self.bar(narrow, cx));
        frame
            .child(
                panel_numbered(t("cleanup.tag"), meta, Some(1))
                    .size_full()
                    .child(div().relative().flex().flex_col().flex_1().min_h_0().child(measure.absolute().size_full()).child(scroll).children(bar))
                    .child(div().id("cu-live").role(Role::Status).aria_label(self.said.text()).absolute().size(px(1.0))),
            )
            .into_any_element()
    }
}
