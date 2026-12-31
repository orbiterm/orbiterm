//! The week's charts: a bar a day (or a week), its number on it and its name under it. cloud.js `chartHTML`, `stackHTML`.

use crate::board_rank::hsla;
use crate::common::{self as cm, ease, r, u};
use crate::flame;
use crate::leaderboard::{add_days, ai_color, parse_day, since, Leaderboard};
use chrono::Datelike;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{dates, t};
use orbiterm_ui::hand::{self, either};
use orbiterm_ui::notice::light;
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, fmt, line, sysmono, tip};

/// A day's (or a week's) two label lines and its long name for VoiceOver.
pub(crate) struct Label {
    pub(crate) a: String,
    pub(crate) b: String,
    pub(crate) long: String,
}

/// One bar of a chart; no value: a day still to come. `parts`: the AIs it is made of.
pub(crate) struct Bar {
    pub(crate) value: Option<f64>,
    pub(crate) parts: Vec<(&'static str, f64)>,
}

/// A bar a day, Monday first, its number written on it.
pub(crate) struct Chart<'a> {
    pub(crate) bars: Vec<Bar>,
    pub(crate) labels: &'a [Label],
    pub(crate) today: Option<usize>,
    /// The number as it stands on the bar, and as it is said.
    pub(crate) text: &'a dyn Fn(f64) -> String,
    pub(crate) said: &'a dyn Fn(f64) -> String,
    /// The value of a full bar, the largest one when there is none.
    pub(crate) top: Option<f64>,
    pub(crate) height: f32,
    pub(crate) you: bool,
    /// The weeks its bars open.
    pub(crate) weeks: Vec<String>,
    /// How wide the card is inside, in CSS pixels, when its labels may not all fit under their bars.
    pub(crate) room: Option<f32>,
}

/// One bar of a chart, `high` of its room when `grown` is 1: in three colours, or in the AIs' parts.
fn column(chart: &Chart, bar: &Bar, group: &SharedString, today: bool, high: f32, grown: f32) -> Div {
    let shape = div().w(relative(0.64)).h(relative(high * (0.2 + 0.8 * grown))).min_h(r(0.1875)).rounded_t(r(0.3125)).opacity(grown);
    if hand::own() {
        let bar_ = div().w(relative(0.64)).h(relative(high * (0.2 + 0.8 * grown))).min_h(r(0.1875)).opacity(grown).overflow_hidden();
        if bar.parts.is_empty() {
            return bar_.child(hand::tall_column(if chart.you { hand::on() } else { c("accent") }));
        }
        let sum: f64 = bar.parts.iter().map(|(_, n)| n).sum();
        return bar_.flex().flex_col_reverse().children(bar.parts.iter().map(|(a, n)| div().w_full().h(relative((n / sum) as f32)).child(hand::tall_column(ai_color(a)))));
    }
    if bar.parts.is_empty() {
        // Three colours, so two gradients, one over the other.
        let (over, mid, part) = if chart.you { (hsla(0xfff1c9), "amber", 0.4) } else { (hsla(0xffb057), "accent", 0.45) };
        shape
            .relative()
            .flex()
            .flex_col()
            .child(div().h(relative(part)).rounded_t(r(0.3125)).bg(orbiterm_ui::down(over, c(mid))))
            .child(div().flex_1().bg(orbiterm_ui::down(c(mid), ca(mid, 0.55))))
            // `filter: brightness(1.25)`.
            .when(!chart.weeks.is_empty(), |d| d.child(div().absolute().inset_0().rounded_t(r(0.3125)).group_hover(group.clone(), |s| s.bg(white().opacity(0.2)))))
            .when(today, |d| d.shadow(vec![light(ca("accent", 0.7), 12.0)]))
    } else {
        let sum: f64 = bar.parts.iter().map(|(_, n)| n).sum();
        shape.flex().flex_col_reverse().overflow_hidden().children(bar.parts.iter().enumerate().map(|(k, (a, n))| div().w_full().h(relative((n / sum) as f32)).bg(ai_color(a)).when(k > 0, |d| d.border_b_1().border_color(c("panel")))))
    }
}

/// The days of the week that begins on `start`.
pub(crate) fn day_labels(start: &str, today: Option<usize>) -> Vec<Label> {
    (0..7)
        .map(|i| {
            let d = parse_day(&add_days(start, i as i64)).unwrap_or_default();
            let name = dates::weekday(i);
            let noon = d.and_hms_opt(12, 0, 0).and_then(|n| n.and_local_timezone(chrono::Local).single());
            let short = fmt::weekday(noon.map_or(0.0, |n| n.timestamp_millis() as f64)).to_owned();
            Label { a: if today == Some(i) { t("leaderboard.today") } else { short }, b: d.day().to_string(), long: format!("{name} {} {}", d.day(), fmt::month(d)) }
        })
        .collect()
}

impl Leaderboard {
    pub(crate) fn chart(&self, id: &'static str, chart: Chart, cx: &mut Context<Self>) -> Div {
        let max = chart.top.unwrap_or(0.0).max(chart.bars.iter().filter_map(|b| b.value).fold(1.0, f64::max));
        let still = cx.reduce_motion();
        // A label wider than its bar leaves out the ones it would touch, counted back from the newest.
        let count = chart.bars.len();
        let step = |wide: f32| ((wide + 3.0) / (chart.room.unwrap_or(f32::MAX) / count as f32)).ceil().max(1.0) as usize;
        let every = chart.room.map_or(1, |_| {
            let widest = chart.labels.iter().filter(|l| l.long != chart.labels[count - 1].long).map(|l| l.a.chars().count().max(l.b.chars().count())).max().unwrap_or(0) as f32;
            step(widest * 6.2)
        });
        let numbers = chart.room.map_or(1, |_| step(chart.bars.iter().filter_map(|b| b.value).map(|v| (chart.text)(v).chars().count()).max().unwrap_or(0) as f32 * 6.7));
        div().flex().gap(r(0.375)).mt(r(0.875)).children(
            chart
                .bars
                .iter()
                .enumerate()
                .map(|(i, bar)| {
                    let label = &chart.labels[i];
                    let today = chart.today == Some(i);
                    let value = bar.value.unwrap_or(0.0);
                    let group: SharedString = format!("{id}-{i}").into();
                    let grown = if still { 1.0 } else { ease((since(self.grown) - 0.03 * i as f32) / 0.42) };
                    let column = (value > 0.0).then(|| column(&chart, bar, &group, today, (value / max).clamp(0.04, 1.0) as f32, grown));
                    let said = format!("{}: {}", label.long, bar.value.map_or_else(|| t("leaderboard.toCome"), |v| (chart.said)(v)));
                    let flame = (chart.you && chart.weeks.is_empty() && bar.parts.is_empty() && value >= 5.0 * 3600.0).then(|| div().id(("fire", i)).role(Role::Image).aria_label(t("leaderboard.fivePlus")).flex_none().mt(u(2.0)).mr(u(2.0)).child(svg().data(flame::GLYPH.as_bytes()).w(u(8.0)).h(u(10.0)).text_color(either(hsla(0xff9a1f), c("warn")))));
                    let day = div()
                        .id((id, i))
                        .group(group.clone())
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .rounded(r(0.5))
                        .aria_label(said)
                        .child(
                            div()
                                .h(r(1.0))
                                .flex()
                                .items_start()
                                .line_height(u(13.0))
                                .whitespace_nowrap()
                                .font_family(sysmono())
                                .text_size(u(11.0))
                                .text_color(c(if today { either("hi", "amber") } else { "txt2" }))
                                .font_weight(if today { FontWeight::EXTRA_BOLD } else { FontWeight::SEMIBOLD })
                                .children(flame)
                                .when(value > 0.0 && (count - 1 - i).is_multiple_of(numbers), |d| d.child((chart.text)(value))),
                        )
                        .child(
                            div()
                                .relative()
                                .flex()
                                .flex_col()
                                .justify_end()
                                .items_center()
                                .w_full()
                                .mt(r(0.3125))
                                .h(r(chart.height))
                                .border_b_1()
                                .border_color(either(ca("accent", 0.28), orbiterm_ui::hair()))
                                .children(column)
                                .when(bar.value.is_none(), |d| d.child(if hand::own() { div().w(relative(0.64)).h(u(2.0)).bg(checkerboard(line(), 1.0)) } else { div().size(r(0.25)).mb(r(0.25)).rounded_full().bg(ca("accent", 0.35)) })),
                        )
                        .child(
                            div()
                                .text_center()
                                .whitespace_nowrap()
                                .text_color(c("txt3"))
                                .text_size(u(11.0))
                                .line_height(relative(1.25))
                                .when(!(count - 1 - i).is_multiple_of(every), |d| d.invisible())
                                // Wider than its bar, the newest one ends with it: centered it would run over the card's edge.
                                .when(every > 1 && i + 1 == count, |d| d.self_end())
                                .child(div().text_color(c(if today { either("hi", "amber") } else { "txt2" })).font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).child(label.a.clone()))
                                .child(label.b.clone()),
                        );
                    let Some(week) = chart.weeks.get(i).cloned() else { return day };
                    day.cursor(pointer())
                        .role(Role::Button)
                        .tab_index(0)
                        .focus_visible(|s| s.shadow(vec![cm::around(c("accent-soft"))]))
                        .tooltip(tip(t("leaderboard.openWeek")))
                        .on_click(cx.listener(move |this, _, _, cx| this.go_week(Some(week.clone()), cx)))
                })
                .collect::<Vec<_>>(),
        )
    }
}
