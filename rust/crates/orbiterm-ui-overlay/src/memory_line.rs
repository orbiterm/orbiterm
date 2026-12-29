//! The line on the map that says memory is short (cleanup.css `.cu-strip`), with a way to Clean Up.

use crate::cleanup_page::{GIB, fmt, tm};
use crate::cleanup_parts::{Words, cream, down, drop, focus_ring, icon, inside, r, sans};
use crate::icons;
use crate::motion::{bezier, out, part};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::gradient::{Far, radial};
use orbiterm_ui::scope::base;
use orbiterm_ui::{c, ca, shape, tip};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Line {
    /// Almost out, not only low.
    pub(crate) out: bool,
    pub(crate) swap: f64,
    pub(crate) reclaim: f64,
}

/// Its x was pressed (`Watch` keeps it away then).
pub(crate) struct Dismissed;

#[derive(Default)]
pub struct MemoryLine {
    shown: Option<Line>,
    since: Option<Instant>,
    /// The one on its way out.
    leaving: Option<(Line, Instant)>,
}

impl EventEmitter<Dismissed> for MemoryLine {}

impl MemoryLine {
    pub(crate) fn set(&mut self, next: Option<Line>, cx: &mut Context<Self>) {
        match (self.shown, next) {
            (None, Some(_)) => (self.since, self.leaving) = (Some(Instant::now()), None),
            (Some(old), None) => self.leaving = Some((old, Instant::now())),
            _ => {}
        }
        self.shown = next;
        cx.notify();
    }

    /// LOOK_O: only for the throwaway pictures, goes again.
    pub fn look(&mut self, s: Option<(bool, f64, f64)>, cx: &mut Context<Self>) {
        self.set(s.map(|(out, swap, reclaim)| Line { out, swap, reclaim }), cx);
    }

    fn bar(&self, s: Line, cx: &mut Context<Self>) -> AnyElement {
        let k = c(if s.out { "red" } else { "amber" });
        let gone = self.leaving.map_or(0.0, |(_, at)| out(part(at, 0.0, 160.0)));
        let came = if cx.reduce_motion() { 1.0 } else { self.since.map_or(1.0, |at| part(at, 0.0, 420.0)) };
        let spoken = tm(if s.out { "cleanup.strip.sayOut" } else { "cleanup.strip.sayLow" }, &[("size", &fmt(s.reclaim, false))]);
        let words = if s.swap >= GIB { Words::default().sized("cleanup.strip.swap", &[], &fmt(s.swap, false), k).add(" ") } else { Words::default() };
        let words = words.sized("cleanup.strip.hold", &[], &fmt(s.reclaim, false), k);
        let x = div()
            .id("strip-x")
            .role(Role::Button)
            .tab_index(0)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(r(1.75))
            .rounded_full()
            .cursor(shape::pointer())
            .bg(cream(0.06))
            .hover(|d| d.bg(cream(0.12)))
            .focus_visible(|d| d.shadow(focus_ring("panel")))
            .tooltip(tip(t("cleanup.strip.hideTip")))
            .aria_label(t("cleanup.strip.hide"))
            .on_click(cx.listener(|line, _, _, cx| {
                line.set(None, cx);
                cx.emit(Dismissed);
            }))
            .child(icon(icons::CROSS, 0.625, c("txt3")));
        let light = move |blur: f32, a: f32| vec![inside(rgb(0xfff0d2).alpha(0.5).into(), 1.0, 0.0), drop(ca("accent", a), 6.0, blur)];
        let go = div()
            .id("strip-go")
            .role(Role::Button)
            .tab_index(0)
            .flex()
            .flex_none()
            .items_center()
            .h(r(2.25))
            .px(r(1.125))
            .rounded_full()
            .cursor(shape::pointer())
            .bg(down(c("accent-soft"), c("accent")))
            .shadow(light(16.0, 0.3))
            .hover(move |d| d.shadow(light(20.0, 0.5)))
            .focus_visible(|d| d.shadow(focus_ring("panel")))
            .text_size(r(0.8125))
            .text_color(c("ink"))
            .font_weight(FontWeight(650.0))
            .aria_label(t("cleanup.cleanUp"))
            .on_click(cx.listener(|_, _, window, cx| crate::open_cleanup(window, cx)))
            .child(t("cleanup.cleanUp"));
        let chip = div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(r(2.125))
            .rounded_full()
            .shadow(vec![inside(k.opacity(0.55), 0.0, 1.0)])
            .child(radial((0.35, 0.3), Far::Corner, vec![(0.0, k.opacity(0.34)), (1.0, k.opacity(0.1))], 17.0))
            .child(icon(icons::CHIP, 1.125, k));
        let text = div()
            .min_w_0()
            .pr(r(0.25))
            .line_height(relative(1.3))
            .child(div().text_size(r(0.875)).text_color(c("hi")).font_weight(FontWeight(650.0)).child(tm(if s.out { "cleanup.strip.out" } else { "cleanup.strip.low" }, &[])))
            .child(div().text_size(r(0.8125)).text_color(c("txt2")).child(words.el_runs(sans(), FontWeight::NORMAL, c("txt2"))));
        div()
            .id("strip")
            .role(Role::Status)
            .aria_label(spoken)
            .occlude()
            .font_family(sans())
            .mt(r(-0.5 * (1.0 - bezier(0.34, 1.4, 0.64, 1.0, came))))
            .opacity(came.min(1.0 - gone))
            .flex()
            .items_center()
            .gap(r(0.625))
            .min_h(r(3.0))
            .p(r(0.375))
            .rounded(r(1.5))
            .bg(ca("glass-top", 0.62))
            .shadow(vec![inside(rgb(0xffecd6).alpha(0.13).into(), 1.0, 0.0), inside(k.opacity(0.42), 0.0, 1.0), drop(black().opacity(0.45), 12.0, 32.0), drop(k.opacity(0.14), 0.0, 24.0)])
            .child(x)
            .child(chip)
            .child(text)
            .child(go)
            .backdrop(20.0, 1.6, r(1.5))
            .into_any_element()
    }
}

impl Render for MemoryLine {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let over = |since: Option<Instant>, ms: u64| since.is_none_or(|s| s.elapsed() > Duration::from_millis(ms));
        if over(self.leaving.map(|l| l.1), 160) {
            self.leaving = None;
        }
        if self.leaving.is_some() || !over(self.since, 420) {
            window.request_animation_frame();
        }
        let line = self.shown.or(self.leaving.map(|l| l.0)).map(|s| self.bar(s, cx));
        // Empty space while there is nothing to say: no hit area either. The map around it is drawn in the dashboard's em.
        base(div().absolute().inset_0().children(line.map(|l| div().absolute().top(r(2.75)).left_0().right_0().px(r(1.0)).flex().justify_center().child(l))))
    }
}
