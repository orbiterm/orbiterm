//! The leaderboard's right pane: how many code right now, the week day by day (everyone's and yours), the AIs' weekly limits,
//! and the way back through the past weeks. cloud.js `weekPaneHTML`, `chartHTML`, `stackHTML`, `limitsCardHTML`, `liveHTML`.

use crate::board_rank::{hsla, raise, raised, skeleton, AI_ORDER, BRONZE, GOLD, SILVER};
use crate::common::{self as cm, ease, r, rich_in, u, upper};
use crate::flame;
use crate::leaderboard::{add_days, ai_color, ai_name, parse_day, since, since_monday, week_days, Leaderboard, Row};
use chrono::Datelike;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{dates, t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::hub::Hub;
use orbiterm_ui::notice::light;
use orbiterm_ui::shape::{pointer, spaced, spaced_line};
use orbiterm_ui::{c, ca, fmt, icon, icons, one_line, sysmono, tip};
use serde_json::Value;
use std::time::Duration;

/// A day's (or a week's) two label lines and its long name for VoiceOver.
struct Label {
    a: String,
    b: String,
    long: String,
}

/// One bar of a chart; no value: a day still to come. `parts`: the AIs it is made of.
struct Bar {
    value: Option<f64>,
    parts: Vec<(&'static str, f64)>,
}

/// A bar a day, Monday first, its number written on it.
struct Chart<'a> {
    bars: Vec<Bar>,
    labels: &'a [Label],
    today: Option<usize>,
    /// The number as it stands on the bar, and as it is said.
    text: &'a dyn Fn(f64) -> String,
    said: &'a dyn Fn(f64) -> String,
    /// The value of a full bar, the largest one when there is none.
    top: Option<f64>,
    height: f32,
    you: bool,
    /// The weeks its bars open.
    weeks: Vec<String>,
    /// How wide the card is inside, in CSS pixels, when its labels may not all fit under their bars.
    room: Option<f32>,
}

pub(crate) fn card() -> Div {
    div().mb(r(0.75)).px(r(1.0)).pt(r(1.0)).pb(r(0.875)).rounded(r(1.0)).bg(raise()).shadow(raised())
}

fn card_head(left: String, right: String) -> Div {
    div()
        .flex()
        .items_baseline()
        .justify_between()
        .gap(r(0.5))
        .text_color(c("txt3"))
        .whitespace_nowrap()
        .child(spaced_line(&upper(&left), 0.1).text_size(u(11.0)).line_height(u(16.0)).font_weight(FontWeight::BOLD))
        .child(div().flex_none().text_size(u(12.0)).line_height(u(16.0)).font_weight(FontWeight::MEDIUM).child(right))
}

fn eyebrow(left: String, right: String) -> Div {
    div()
        .flex()
        .items_baseline()
        .justify_between()
        .gap(r(0.75))
        .mx(r(0.25))
        .mb(r(0.75))
        .child(div().flex_none().whitespace_nowrap().text_color(c("accent-soft")).font_family(sysmono()).text_size(u(11.0)).line_height(u(15.0)).font_weight(FontWeight::BOLD).child(spaced(&upper(&left), 0.14)))
        .child(one_line(right).text_color(c("txt3")).text_size(u(12.0)).line_height(u(15.0)).font_weight(FontWeight::MEDIUM))
}

/// Everyone's number in molten gold with its words.
fn big(number: String, word: String) -> Div {
    div().flex().flex_wrap().items_baseline().gap_x(r(0.5)).mt(r(0.25)).font_weight(FontWeight::EXTRA_BOLD).font_features(cm::tabular()).child(cm::molten(number, 40.0, (1.05, -0.045), (4.0, 20.0, 0.32))).child(div().text_color(c("txt2")).text_size(u(15.0)).font_weight(FontWeight::MEDIUM).child(word))
}

/// Yours, with your place at the right.
fn yours(number: String, word: String, place: Option<Div>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(r(0.5))
        .gap_y(r(0.125))
        .mt(r(0.25))
        // One line for the letters of all three: the last hangs a little below the number.
        .pb(u(3.5))
        .child(div().text_color(c("hi")).font_weight(FontWeight::EXTRA_BOLD).font_features(cm::tabular()).text_size(u(26.0)).line_height(relative(1.05)).child(spaced(&number, -0.03)))
        .child(div().relative().top(u(1.5)).text_color(c("txt2")).text_size(u(15.0)).font_weight(FontWeight::MEDIUM).child(word))
        .children(place.map(|p| p.relative().top(u(3.5)).ml_auto()))
}

fn fact(html: &str) -> Div {
    div().mt(r(0.375)).text_color(c("txt3")).child(rich_in(html, FontWeight::SEMIBOLD, c("txt2")))
}

fn note(text: String) -> Div {
    div().mt(r(0.625)).text_color(c("txt3")).text_size(u(12.0)).line_height(relative(1.45)).child(text)
}

/// A thin bar filled to `share`; `glow`: the light at the filling's end.
fn meter(share: f32, fill: impl Into<Fill>, glow: Option<Hsla>) -> Div {
    let filled = div().h_full().w(relative(share.clamp(0.0, 1.0))).rounded_full().bg(fill).when_some(glow, |d, glow| d.shadow(vec![light(glow, 8.0)]));
    div().flex_1().h(r(0.375)).rounded_full().overflow_hidden().bg(rgba(0xfff4e614)).child(filled)
}

/// "3.4h", "12h", "40m".
fn short_h(s: f64) -> String {
    if s >= 3600.0 {
        let n = if s >= 36_000.0 { format!("{:.0}", s / 3600.0) } else { format!("{:.1}", s / 3600.0).trim_end_matches(".0").to_owned() };
        tp("cloud.age.h", &[("n", &n)])
    } else {
        tp("cloud.age.m", &[("n", &((s / 60.0).round().max(1.0) as i64).to_string())])
    }
}

fn whole_hours(s: f64) -> i64 {
    (s / 3600.0).round() as i64
}

fn round_h(s: f64) -> String {
    tp("cloud.age.h", &[("n", &whole_hours(s).to_string())])
}

/// When a window fills again: a clock time within the day, a weekday and a time after that.
fn reset_at(ms: f64) -> String {
    let hour = fmt::hour(ms);
    if ms - orbiterm_base::now_ms() < 20.0 * 3_600_000.0 { hour } else { format!("{} {hour}", fmt::weekday(ms).to_lowercase()) }
}

/// The AIs that have a number, the largest first.
fn ordered(totals: &Value) -> Vec<(&'static str, f64)> {
    let mut found: Vec<(&'static str, f64)> = AI_ORDER.iter().map(|a| (*a, cm::n(totals, a))).filter(|(_, n)| *n > 0.0).collect();
    found.sort_by(|a, b| b.1.total_cmp(&a.1));
    found
}

fn legend(totals: &Value) -> Option<Div> {
    let order = ordered(totals);
    let sum: f64 = order.iter().map(|(_, n)| n).sum();
    (sum > 0.0).then(|| {
        div().flex().flex_wrap().gap_x(r(0.875)).gap_y(r(0.25)).mt(r(0.75)).text_color(c("txt2")).text_size(u(12.0)).children(order.into_iter().map(|(a, n)| {
            div()
                .flex()
                .items_center()
                .gap(r(0.375))
                .whitespace_nowrap()
                .child(div().size(r(0.5)).rounded(r(0.125)).bg(ai_color(a)))
                .child(div().text_color(c("txt")).font_weight(FontWeight::SEMIBOLD).child(ai_name(a)))
                .child(fmt::percent((n * 100.0 / sum).round() / 100.0, 0))
        }))
    })
}

/// A day's tokens split by AI. `by_day`: each AI's seven days; without them the week's totals split every day alike.
fn stacked(days: Vec<Option<f64>>, by_day: Option<&Value>, totals: &Value) -> Vec<Bar> {
    let order = ordered(totals);
    let part = |a: &str, i: usize, total: f64| by_day.and_then(|b| b.get(a)).and_then(Value::as_array).map_or(total, |d| d.get(i).and_then(Value::as_f64).unwrap_or(0.0));
    days.into_iter().enumerate().map(|(i, value)| Bar { value, parts: order.iter().map(|(a, total)| (*a, part(a, i, *total))).filter(|(_, n)| *n > 0.0).collect() }).collect()
}

fn plain(days: Vec<Option<f64>>) -> Vec<Bar> {
    days.into_iter().map(|value| Bar { value, parts: Vec::new() }).collect()
}

/// One bar of a chart, `high` of its room when `grown` is 1: in three colours, or in the AIs' parts.
fn column(chart: &Chart, bar: &Bar, group: &SharedString, today: bool, high: f32, grown: f32) -> Div {
    let shape = div().w(relative(0.64)).h(relative(high * (0.2 + 0.8 * grown))).min_h(r(0.1875)).rounded_t(r(0.3125)).opacity(grown);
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
fn day_labels(start: &str, today: Option<usize>) -> Vec<Label> {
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

/// Opens the week's card to share.
fn share_button(week: String) -> Stateful<Div> {
    div()
        .id("lb-share")
        .flex()
        .items_center()
        .gap(r(0.375))
        .h(r(1.75))
        .mt(r(-0.375))
        .mr(r(-0.375))
        .mb(r(-0.375))
        .pl(r(0.625))
        .pr(r(0.75))
        .rounded_full()
        .shadow(vec![cm::inner(1.0, 0.0, ca("accent", 0.28)), cm::inner(0.0, 1.0, hsla(0xffecd6).opacity(0.13))])
        .bg(ca("glass-top", 0.55))
        .text_color(c("accent-pale"))
        .text_size(u(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor(pointer())
        .role(Role::Button)
        .tab_index(0)
        .aria_label(t("leaderboard.share"))
        .tooltip(tip(t("leaderboard.shareTip")))
        .transition(orbiterm_ui::motion::ms(120).calm())
        .hover(|s| s.text_color(c("hi")).shadow(vec![cm::inner(1.0, 0.0, ca("accent", 0.55)), cm::inner(0.0, 1.0, hsla(0xffecd6).opacity(0.2))]))
        .focus_visible(|s| s.shadow(vec![cm::around(c("accent-soft"))]))
        .on_click(move |_, window, cx| crate::sharecard::open_week(&week, window, cx))
        .child(icon(crate::sharecard::SHARE, 14.0 / 12.5, c("accent-pale")))
        .child(t("leaderboard.share"))
}

impl Leaderboard {
    fn chart(&self, id: &'static str, chart: Chart, cx: &mut Context<Self>) -> Div {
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
                    let flame = (chart.you && chart.weeks.is_empty() && bar.parts.is_empty() && value >= 5.0 * 3600.0).then(|| div().id(("fire", i)).role(Role::Image).aria_label(t("leaderboard.fivePlus")).flex_none().mt(u(2.0)).mr(u(2.0)).child(svg().data(flame::GLYPH.as_bytes()).w(u(8.0)).h(u(10.0)).text_color(hsla(0xff9a1f))));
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
                                .text_color(c(if today { "hi" } else { "txt2" }))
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
                                .border_color(ca("accent", 0.28))
                                .children(column)
                                .when(bar.value.is_none(), |d| d.child(div().size(r(0.25)).mb(r(0.25)).rounded_full().bg(ca("accent", 0.35)))),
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
                                .child(div().text_color(c(if today { "hi" } else { "txt2" })).font_weight(FontWeight::SEMIBOLD).child(label.a.clone()))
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

    /// "12 people coding right now", from the heartbeat; the first card in every view.
    pub(crate) fn live_card(&self, one: bool, cx: &App) -> Option<Stateful<Div>> {
        if self.silent && !self.offline {
            return None;
        }
        let working = self.working.filter(|_| !self.offline);
        let loading = !self.offline && working.is_none();
        let lit = working.is_some_and(|n| n > 0);
        let ring = (lit && self.pinging.is_some() && !cx.reduce_motion()).then(|| {
            const RING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 34 34"><circle cx="17" cy="17" r="15" fill="none" stroke="#000" stroke-width="3"/></svg>"##;
            let out = TimedTransformation::new(Duration::from_millis(1600)).from(Transformation::scale(size(0.36, 0.36)).with_alpha(0.85)).to(Transformation::default().with_alpha(0.0)).with_easing(Easing::EaseOutQuint).with_max_fps(30.0);
            svg().absolute().top(u(-11.0)).left(u(-11.0)).data(RING.as_bytes()).size(u(34.0)).text_color(ca("green", 0.75)).with_timed_transformation(out)
        });
        let dot = div().relative().flex_none().ml(r(0.125)).size(r(0.75)).rounded_full().map(|d| match (lit, loading) {
            (true, _) => d.bg(c("green")).shadow(vec![light(ca("green", 0.85), 10.0)]).children(ring),
            (_, true) => d.bg(ca("accent", 0.16)),
            // Nobody, or nobody to ask: a hollow grey dot, the sentence says it.
            _ => d.border_2().border_color(c("txt3")),
        });
        let words = |a: &str, b: &str| {
            div()
                .min_w_0()
                .child(div().text_color(c("txt")).text_size(u(if one { 14.0 } else { 15.0 })).font_weight(FontWeight::SEMIBOLD).child(t(a)))
                .child(div().mt(r(0.25)).text_color(c("txt3")).child(t(b)))
        };
        let text = match working {
            _ if self.offline => words("leaderboard.liveOff1", "leaderboard.liveOff2"),
            None => div().child(skeleton(cx).w(r(12.5)).h(r(1.25))),
            Some(0) => words("leaderboard.liveZero1", "leaderboard.liveZero2"),
            Some(n) => {
                let side = if one { 22.0 } else { 28.0 };
                let tick = if cx.reduce_motion() { 1.0 } else { ease(since(self.ticked) / 0.3) };
                div()
                    .flex()
                    .items_baseline()
                    .gap(r(0.5))
                    .h(u(side + 1.0))
                    .min_w_0()
                    .child(div().relative().top(u(0.35 * side * (1.0 - tick))).opacity(tick).flex_none().text_color(c("hi")).font_weight(FontWeight::EXTRA_BOLD).font_features(cm::tabular()).text_size(u(side)).line_height(u(side)).child(spaced(&xp::num(n), -0.035)))
                    .child(one_line(tp("leaderboard.coding", &[("count", &n.to_string())])).relative().top(u(1.0)).text_color(c("txt2")).text_size(u(if one { 14.0 } else { 15.0 })).font_weight(FontWeight::MEDIUM))
            }
        };
        let card = div()
            .id("lb-live")
            .flex()
            .items_center()
            .gap(r(0.875))
            .relative()
            .rounded(r(1.0))
            .bg(raise())
            .shadow(raised())
            // `radial-gradient(80% 160% at 0% 50%, …)`.
            .when(!self.offline, |d| d.child(orbiterm_ui::gradient::radial((0.0, 0.5), orbiterm_ui::gradient::Far::Parts(0.8, 1.6), vec![(0.0, ca("accent", 0.16)), (0.72, ca("accent", 0.0))], 16.0)))
            .map(|d| if one { d.min_h(r(2.875)).mb(r(0.625)).px(r(0.875)).py(r(0.625)) } else { d.min_h(r(3.5)).mb(r(1.0)).px(r(1.0)).py(r(0.875)) });
        Some(card.when(!loading, |d| d.tooltip(tip(t("leaderboard.liveTip")))).child(dot).child(text))
    }

    /// Each AI's weekly limit as the tool itself reports it now; a past week has none.
    fn limits_card(&self, cx: &App) -> Option<Div> {
        if !self.is_live_week() {
            return Some(card().child(card_head(t("leaderboard.limitsTitle"), String::new())).child(note(t("leaderboard.limitsPast"))));
        }
        let state = Hub::global(cx).read(cx).state.clone();
        let list: Vec<Value> = state.map(|s| s.limits_by_ai.clone()).unwrap_or_default().into_iter().filter(|a| a.get("windows").and_then(Value::as_array).is_none_or(|w| w.iter().any(|x| x == "week"))).collect();
        if list.is_empty() {
            return None;
        }
        let now = orbiterm_base::now_ms();
        let rows = list.iter().map(|a| {
            let week = a.get("week").cloned().unwrap_or_default();
            let resets = week.get("resetsAt").and_then(Value::as_f64).filter(|r| *r > 0.0);
            let name = cm::opt(a, "tool").or_else(|| cm::opt(a, "id").map(|id| ai_name(&id).to_owned())).unwrap_or_else(|| cm::s(a, "name"));
            let name = cm::opt(a, "group").map_or(name.clone(), |g| format!("{name} · {g}"));
            let row = div().flex().items_center().gap(r(0.625)).mt(r(0.625)).child(one_line(name).w(r(7.75)).flex_none().text_color(c("txt")).font_weight(FontWeight::SEMIBOLD));
            let Some(pct) = week.get("pct").and_then(Value::as_f64).filter(|_| resets.is_none_or(|at| at > now)) else {
                return div().child(row.child(div().text_color(c("txt2")).child(t("leaderboard.noNumber"))));
            };
            let used = pct.clamp(0.0, 100.0).round();
            let text = tp("leaderboard.used", &[("pct", &format!("{used:.0}"))]);
            let color = c(if used >= 80.0 { "red" } else if used >= 50.0 { "amber" } else { "accent-soft" });
            div()
                .child(row.child(meter(used as f32 / 100.0, color, None)).child(div().whitespace_nowrap().text_color(c("txt2")).child(text)))
                .children(resets.map(|at| div().mt(r(0.125)).ml(r(8.375)).text_color(c("txt3")).text_size(u(12.0)).child(tp("leaderboard.fillsAgain", &[("when", &reset_at(at))]))))
        });
        Some(card().child(card_head(t("leaderboard.limitsTitle"), t("leaderboard.limitsSub"))).children(rows))
    }

    /// Your recent weeks, the newest first; each opens its board.
    fn past_weeks(&self, weeks: &[Value], cx: &mut Context<Self>) -> Div {
        let open = self.active_week();
        let rows: Vec<Stateful<Div>> = weeks
            .iter()
            .rev()
            .take(8)
            .map(|wk| {
                let week = cm::s(wk, "week");
                let picked = !self.by_all && open == week;
                let (name, sub) = self.week_name(&week);
                let score = cm::int(wk, "score");
                let place = Some(cm::int(wk, "place")).filter(|p| *p > 0);
                let value = if self.tokens { cm::tokens(score as f64) } else { format!("+{} XP", xp::num(score)) };
                let label = format!(
                    "{name}{}: {}, {} {}. {}",
                    if sub.is_empty() { String::new() } else { format!(", {sub}") },
                    place.map_or_else(|| t("leaderboard.notOnBoard"), |p| tp("leaderboard.numberN", &[("n", &p.to_string())])),
                    if self.tokens { cm::tokens(score as f64) } else { xp::num(score) },
                    self.unit(),
                    t("leaderboard.opensWeek")
                );
                let metal = match place {
                    Some(1) => Some(hsla(GOLD)),
                    Some(2) => Some(hsla(SILVER)),
                    Some(3) => Some(hsla(BRONZE)),
                    _ => None,
                };
                let medal = div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .min_w(r(2.25))
                    .h(r(1.5))
                    .px(r(0.375))
                    .rounded(r(0.5))
                    .font_family(sysmono())
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_size(u(12.0))
                    .map(|d| match metal {
                        Some(m) => d.shadow(vec![cm::inner(1.0, 0.0, m.opacity(0.5)), cm::inner(0.0, 1.0, white().opacity(0.24))]).bg(linear_gradient(180.0, linear_color_stop(m.opacity(0.32), 0.0), linear_color_stop(m.opacity(0.08), 1.0))).text_color(m),
                        None => d.shadow(vec![cm::inner(1.0, 0.0, ca("accent", 0.14))]).bg(rgba(0xfff4e60d)).text_color(c("txt2")),
                    })
                    .child(place.map_or("\u{2014}".to_owned(), |p| format!("#{p}")));
                let mut text = name.clone();
                let mut marks = Vec::new();
                if !sub.is_empty() {
                    text += "  ";
                    marks.push((text.len()..text.len() + sub.len(), HighlightStyle { color: Some(c("txt3")), font_weight: Some(FontWeight::MEDIUM), ..Default::default() }));
                    text += &sub;
                }
                div()
                    .id(SharedString::from(format!("past-{week}")))
                    .flex()
                    .items_center()
                    .gap(r(0.75))
                    .w_full()
                    .mt(r(0.25))
                    .px(r(0.5))
                    .py(r(0.375))
                    .rounded(r(0.625))
                    .border_1()
                    .cursor(pointer())
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(label)
                    .map(|d| if picked { d.border_color(ca("accent", 0.35)).bg(ca("accent", 0.12)).text_color(c("hi")) } else { d.border_color(transparent_black()).text_color(c("txt2")).hover(|s| s.bg(ca("accent", 0.07)).text_color(c("hi"))) })
                    .focus_visible(|s| s.border_color(c("accent-soft")))
                    .on_click(cx.listener(move |this, _, _, cx| this.go_week(Some(week.clone()), cx)))
                    .child(medal)
                    .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(FontWeight::SEMIBOLD).child(StyledText::new(text).with_highlights(marks)))
                    .child(div().flex_none().whitespace_nowrap().text_color(c("txt2")).child(value))
                    .child(div().flex_none().whitespace_nowrap().text_color(c("txt3")).text_size(u(12.0)).child(t(if cm::b(wk, "final") { "leaderboard.final" } else { "leaderboard.soFar" })))
            })
            .collect();
        card().child(card_head(t("leaderboard.yourWeeks"), if self.friends() { t("leaderboard.amongFriends") } else { String::new() })).child(div().mt(r(0.25)).children(rows))
    }

    /// Everyone's goal of the week, filled as far as they are; it burns for a moment when it has just been reached.
    fn goal_bar(&self, seconds: f64, goal: f64, cx: &App) -> Stateful<Div> {
        let done = seconds >= goal;
        let pct = (100.0 * seconds / goal).round();
        let hours = xp::num(whole_hours(goal));
        let bar = meter((seconds / goal).min(1.0) as f32, linear_gradient(90.0, linear_color_stop(c("accent"), 0.0), linear_color_stop(c("amber"), 1.0)), Some(ca("accent", 0.6)));
        // The moment it is reached is flames over the bar and a sound: cloud.css's look of `.lb-goal.moment` is for a bar that
        // isn't there any more.
        let fire = (done && self.goal.is_some() && !cx.reduce_motion()).then(|| div().absolute().left_0().right_0().bottom_0().h(u(40.0)).child(flame::flame("goal-fire", false, 30.0, 7.0).life(4200.0)));
        div()
            .id("lb-goal")
            .flex()
            .items_center()
            .gap(r(0.625))
            .mt(r(0.625))
            .aria_label(format!("{}: {pct:.0}%", t("leaderboard.goalAria")))
            .child(div().relative().flex_1().flex().child(bar).children(fire))
            .map(|d| {
                if done {
                    d.text_color(c("amber")).font_weight(FontWeight::SEMIBOLD).child(tp("leaderboard.goalDone", &[("n", &hours)]))
                } else {
                    let share = format!("<b>{}</b>", fmt::percent(pct / 100.0, 0));
                    d.text_color(c("txt2")).child(rich_in(&tp("leaderboard.goalOf", &[("pct", &share), ("n", &hours)]), FontWeight::BOLD, c("hi")))
                }
            })
    }

    /// The hours of the friends who show theirs, for a server that doesn't sum them up itself.
    fn sum_of_shown(&self, live: bool) -> Value {
        let mut sums = [0i64; 7];
        let mut people = 0;
        for u_ in &self.all {
            let Some(days) = &u_.days else { continue };
            people += 1;
            for (sum, day) in sums.iter_mut().zip(week_days(days, u_.days_end.as_deref(), live)) {
                *sum += day.unwrap_or(0);
            }
        }
        serde_json::json!({ "seconds": sums.iter().sum::<i64>(), "days": sums, "people": people })
    }

    /// All time: a bar a week, everyone's and yours. Returns its cards and what the folded strip says.
    #[allow(clippy::too_many_arguments)]
    fn all_time(&self, who: String, total: i64, place: Option<Div>, me: Option<&Row>, weeks: &[Value], room: f32, cx: &mut Context<Self>) -> (Div, String, String) {
        let cur = self.bounds().1;
        let shown = &weeks[weeks.len().saturating_sub(12)..];
        let day = |start: &str, n: i64| parse_day(&add_days(start, n)).map(|d| format!("{} {}", d.day(), fmt::month(d))).unwrap_or_default();
        let ids: Vec<String> = shown.iter().map(|w| cm::s(w, "week")).collect();
        let labels: Vec<Label> = ids
            .iter()
            .map(|wk| {
                let (name, sub) = self.week_name(wk);
                let long = if sub.is_empty() { name } else { format!("{name}, {sub}") };
                let to = tp("leaderboard.toDate", &[("date", &day(wk, 6))]);
                // The whole range only under a bar that is wide enough for it.
                let wide = room / shown.len() as f32 > 84.0;
                if *wk == cur { Label { a: t("leaderboard.thisWeek"), b: if wide { self.range_text(wk) } else { to }, long } } else { Label { a: day(wk, 0), b: to, long } }
            })
            .collect();
        let today = ids.iter().position(|w| *w == cur);
        let tokens = self.tokens;
        let unit = self.unit();
        let all: Vec<f64> = shown.iter().map(|w| cm::n(w, "everyone")).collect();
        let mine: Vec<f64> = shown.iter().map(|w| cm::n(w, if tokens { "score" } else { "seconds" })).collect();
        let (all_sum, my_sum) = (all.iter().sum::<f64>(), mine.iter().sum::<f64>());
        let bars = |v: Vec<f64>| plain(v.into_iter().map(Some).collect());
        let text_all = |v: f64| if tokens { cm::tokens(v) } else { round_h(v) };
        let said_all = |v: f64| if tokens { format!("{} {unit}", cm::tokens(v)) } else { round_h(v) };
        let text_me = |v: f64| if tokens { cm::tokens(v) } else { short_h(v) };
        let said_me = |v: f64| if tokens { format!("{} {unit}", cm::tokens(v)) } else { xp::dur(v as i64) };
        let my_number = if tokens { cm::tokens(my_sum) } else { xp::hours(my_sum as i64) };
        let my_word = if tokens { unit.clone() } else { format!("{} XP", xp::num(me.map_or(0, |m| m.xp))) };
        let people = if self.friends() { String::new() } else { tp("leaderboard.nHackers", &[("n", &xp::num(total))]) };
        let together = card()
            .child(card_head(who, people))
            .child(big(if tokens { cm::tokens(all_sum) } else { xp::num(whole_hours(all_sum)) }, t(if tokens { "leaderboard.burnedTogether" } else { "leaderboard.codedTogether" })))
            .when(!shown.is_empty(), |d| d.child(self.chart("all-weeks", Chart { bars: bars(all), labels: &labels, today, text: &text_all, said: &said_all, top: None, height: 4.75, you: false, weeks: ids.clone(), room: Some(room) }, cx)))
            .child(note(t("leaderboard.barNote")));
        let you = card()
            .child(card_head(t("leaderboard.you2"), String::new()))
            .child(yours(my_number.clone(), my_word, place))
            .when(!shown.is_empty(), |d| d.child(self.chart("my-weeks", Chart { bars: bars(mine), labels: &labels, today, text: &text_me, said: &said_me, top: None, height: 3.75, you: true, weeks: ids, room: Some(room) }, cx)));
        let head = eyebrow(t("leaderboard.allTime"), tp("leaderboard.sinceWeeks", &[("count", &weeks.len().to_string())]));
        let strip = if tokens { cm::tokens(all_sum) } else { format!("{} {}", xp::num(whole_hours(all_sum)), t("leaderboard.hShort")) };
        let strip_mine = tp(if tokens { "leaderboard.stripAllTokens" } else { "leaderboard.stripAllHours" }, &[("mine", &my_number)]);
        (div().child(head).child(together).child(you), strip, strip_mine)
    }

    /// The cards of a week in tokens, everybody's sum and the line about yours.
    #[allow(clippy::too_many_arguments)]
    fn week_tokens(&self, who: String, place: Option<Div>, me: Option<&Row>, from: &Value, days: Vec<Option<f64>>, my_days: Vec<Option<f64>>, labels: &[Label], today: Option<usize>, cx: &mut Context<Self>) -> (Vec<Div>, String, String) {
        let unit = self.unit();
        let total = from.get("tokens").and_then(Value::as_f64).unwrap_or_else(|| days.iter().flatten().sum());
        let tools = from.get("tools").cloned().unwrap_or_default();
        let mine = self.board.pointer("/mine/tools").cloned();
        let my_tools: Value = AI_ORDER.iter().map(|a| ((*a).to_owned(), Value::from(mine.as_ref().map_or(0.0, |m| cm::list(m, a).iter().filter_map(Value::as_f64).sum::<f64>())))).collect::<serde_json::Map<_, _>>().into();
        let my_total = me.map_or(0, |m| m.tokens) as f64;
        let said = |v: f64| format!("{} {unit}", cm::tokens(v));
        let people = if self.friends() { String::new() } else { tp("leaderboard.nBurned", &[("n", &xp::num(cm::int(from, "people")))]) };
        let bars = Chart { bars: stacked(days, from.get("byTool"), &tools), labels, today, text: &cm::tokens, said: &said, top: None, height: 4.75, you: false, weeks: Vec::new(), room: None };
        let mine_bars = Chart { bars: stacked(my_days, mine.as_ref(), &my_tools), labels, today, text: &cm::tokens, said: &said, top: None, height: 3.75, you: false, weeks: Vec::new(), room: None };
        let together = card().child(card_head(who, people)).child(big(cm::tokens(total), t("leaderboard.burnedTogether"))).child(self.chart("tokens", bars, cx)).children(legend(&tools));
        let you = card().child(card_head(t("leaderboard.you2"), String::new())).child(yours(cm::tokens(my_total), unit.clone(), place)).child(self.chart("my-tokens", mine_bars, cx)).children(legend(&my_tools));
        let cards = [together, you].into_iter().chain(self.limits_card(cx)).collect();
        (cards, cm::tokens(total), tp("leaderboard.stripWeekTokens", &[("mine", &cm::tokens(my_total))]))
    }

    /// One week: a bar a day. Returns its cards and what the folded strip says.
    fn one_week(&self, who: String, place: Option<Div>, me: Option<&Row>, cx: &mut Context<Self>) -> (Div, String, String) {
        let (first, _) = self.bounds();
        let start = self.active_week();
        let live = self.is_live_week();
        let mut community = self.board.get("community").filter(|c| c.is_object()).cloned().unwrap_or_default();
        if crate::staging::goal_now() && cm::n(&community, "goal") > 0.0 {
            community["seconds"] = cm::n(&community, "seconds").max(cm::n(&community, "goal")).into();
        }
        let circle = self.board.get("circle").filter(|c| c.is_object() && self.friends()).cloned();
        let days_end = me.and_then(|m| m.days_end.as_deref());
        // How many days of the week have begun.
        let begun = if live { Some(cm::list(&community, "days").iter().filter(|d| !d.is_null()).count()).filter(|n| *n > 0).unwrap_or_else(|| since_monday(days_end)).min(7) } else { 7 };
        let today = live.then(|| begun - 1);
        let labels = day_labels(&start, today);
        let left = match begun {
            _ if !live => t(if start == first { "leaderboard.finalFirst" } else { "leaderboard.final" }),
            7 => t("leaderboard.startsTonight"),
            n => tp("leaderboard.daysLeft", &[("count", &(7 - n).to_string())]),
        };
        let (name, sub) = self.week_name(&start);
        let head = eyebrow(if sub.is_empty() { name } else { format!("{name} · {sub}") }, left);
        let days_of = |v: &Value| -> Vec<Option<f64>> {
            let days = cm::list(v, "days");
            (0..7).map(|i| (i < begun).then(|| days.get(i).and_then(Value::as_f64).unwrap_or(0.0))).collect()
        };
        let sum_of = |days: &[Option<f64>]| days.iter().flatten().sum::<f64>();
        let my_days: Vec<Option<f64>> = week_days(me.and_then(|m| m.days.as_deref()).unwrap_or(&[Some(0); 7]), days_end, live).into_iter().map(|d| d.map(|s| s as f64)).collect();

        if self.tokens {
            let from = circle.as_ref().unwrap_or(&community);
            let (cards, sum, mine) = self.week_tokens(who, place, me, from, days_of(from), my_days, &labels, today, cx);
            return (div().child(head).children(cards), sum, mine);
        }

        // An older server doesn't sum up your circle: the friends who show their hours are, and the card says so.
        let (from, people) = match circle {
            Some(circle) => (circle, String::new()),
            None if self.friends() => {
                let sums = self.sum_of_shown(live);
                let people = tp("leaderboard.showedHours", &[("n", &cm::int(&sums, "people").to_string())]);
                (sums, people)
            }
            None => (community.clone(), tp("leaderboard.nWorked", &[("n", &xp::num(cm::int(&community, "people")))])),
        };
        let days = days_of(&from);
        let total = from.get("seconds").and_then(Value::as_f64).unwrap_or_else(|| sum_of(&days));
        let goal = Some(cm::n(&community, "goal")).filter(|g| *g > 0.0 && !self.friends());
        let before = cm::n(&community, "lastWeekSoFar");
        let trend = (!self.friends() && live && before >= 3600.0).then(|| (100.0 * (total - before) / before).round()).map(|by| {
            let share = format!("<b>{}</b>", fmt::percent(by.abs() / 100.0, 0));
            fact(&tp(if by >= 0.0 { "leaderboard.trendMore" } else { "leaderboard.trendLess" }, &[("b", &share)]))
        });
        let counted = if cx.reduce_motion() { 1.0 } else { 1.0 - (1.0 - (since(self.counting) / 0.7).min(1.0) as f64).powi(3) };
        let said_h = |v: f64| tp("leaderboard.hours", &[("count", &whole_hours(v).to_string())]);
        let together = card()
            .child(card_head(who, people))
            .child(big(xp::num((whole_hours(total) as f64 * counted).round() as i64), t("leaderboard.codedTogether")))
            .children(goal.map(|goal| self.goal_bar(total, goal, cx)))
            .children(trend)
            .child(self.chart("days", Chart { bars: plain(days), labels: &labels, today, text: &round_h, said: &said_h, top: None, height: 4.75, you: false, weeks: Vec::new(), room: None }, cx));

        let my_sum = sum_of(&my_days);
        let active = my_days.iter().flatten().filter(|s| **s >= 1800.0).count().to_string();
        let mut facts = tp("leaderboard.activeDays", &[("n", &format!("<b>{active}</b>")), ("count", &active)]);
        let best = my_days.iter().enumerate().filter_map(|(i, d)| d.map(|s| (i, s))).fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        if my_sum > 0.0 {
            facts += &format!(" · {}", tp("leaderboard.bestDay", &[("day", &format!("<b>{}</b>", dates::weekday(best.0))), ("dur", &xp::dur(best.1 as i64))]));
        }
        let said_d = |v: f64| xp::dur(v as i64);
        let you = card()
            // The button's letters and the word's are on one line.
            .child(div().flex().items_start().justify_between().h(u(18.0)).child(card_head(t("leaderboard.you2"), String::new()).mt(u(3.5))).children(me.map(|_| share_button(start.clone()))))
            .child(yours(xp::dur(my_sum as i64), format!("+{} XP", xp::num(me.map_or(0, |m| m.week))), place))
            .child(self.chart("my-days", Chart { bars: plain(my_days), labels: &labels, today, text: &short_h, said: &said_d, top: Some(8.0 * 3600.0), height: 3.75, you: true, weeks: Vec::new(), room: None }, cx))
            // A paragraph's own space below it.
            .child(fact(&facts).mb(u(13.0)));
        let strip = format!("{} {}", xp::num(whole_hours(total)), t("leaderboard.hShort"));
        (div().child(head).child(together).child(you), strip, tp("leaderboard.stripWeekHours", &[("mine", &xp::dur(my_sum as i64))]))
    }

    /// The whole pane; in one column its cards fold into a strip over the ranking that opens on a click.
    pub(crate) fn week_pane(&mut self, one: bool, width: Pixels, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let me = self.me();
        let total = self.total();
        let place = me.as_ref().map(|m| {
            let gold = m.pos <= 3;
            div()
                .flex_none()
                .px(r(0.5))
                .py(r(0.125))
                .rounded_full()
                .shadow(vec![cm::inner(1.0, 0.0, if gold { hsla(GOLD).opacity(0.45) } else { ca("accent", 0.14) })])
                .bg(if gold { hsla(GOLD).opacity(0.13) } else { rgba(0xfff4e60d).into() })
                .text_color(c(if gold { "amber" } else { "txt2" }))
                .text_size(u(15.0))
                .font_weight(FontWeight::MEDIUM)
                .whitespace_nowrap()
                .child(tp("leaderboard.place", &[("pos", &m.pos.to_string()), ("total", &xp::num(total))]))
        });
        let room = width / u(1.0).to_pixels(window.rem_size()) - if one { 66.0 } else { 74.0 };
        let who = if self.friends() {
            let people = self.board.pointer("/circle/people").and_then(Value::as_i64).unwrap_or(total);
            tp("leaderboard.youAndN", &[("count", &(people - 1).max(0).to_string())])
        } else {
            t("leaderboard.everyone")
        };
        let mut weeks = self.weeks.as_ref().map(|w| cm::list(w, "weeks").to_vec()).unwrap_or_default();
        weeks.sort_by_key(|w| cm::s(w, "week"));
        let (cards, sum, mine) = if self.by_all { self.all_time(who, total, place, me.as_ref(), &weeks, room, cx) } else { self.one_week(who, place, me.as_ref(), cx) };
        let cards = cards.when(!weeks.is_empty(), |d| d.child(self.past_weeks(&weeks, cx)));
        let open = self.week_open;
        let strip = one.then(|| {
            div()
                .id("lb-strip")
                .flex()
                .items_center()
                .gap(r(0.75))
                .w_full()
                .px(r(0.875))
                .py(r(0.5))
                .rounded(r(0.875))
                .bg(raise())
                .shadow(raised())
                .text_color(c("txt2"))
                .cursor(pointer())
                .role(Role::Button)
                .tab_index(0)
                .aria_label(format!("{sum} {mine}"))
                .aria_expanded(open)
                .focus_visible(|s| s.shadow(vec![cm::around(c("accent-soft"))]))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.week_open = !this.week_open;
                    cx.notify();
                }))
                .child(div().flex_none().text_color(c("hi")).font_weight(FontWeight::EXTRA_BOLD).text_size(u(18.0)).child(sum))
                .child(one_line(mine).flex_1())
                .child(
                    orbiterm_ui::motion::toward("strip-turn", if open { 0.5 } else { 0.0 }, Duration::from_millis(200), |k| {
                        icon(icons::CHEVRON_DOWN, 0.9, c("txt2")).with_transformation(Transformation::rotate(percentage(k))).into_any_element()
                    })
                    .curve(orbiterm_ui::ease::rest)
                    .calm(),
                )
        });
        div()
            .id("lb-week-cards")
            .aria_label(t("leaderboard.weekAria"))
            .map(|d| if one { d.px(r(1.0)).pt(r(6.75)).pb(r(0.75)) } else { d.px(r(1.25)).pt(r(4.25)).pb(r(1.5)) })
            .children(self.live_card(one, cx))
            .children(strip)
            .when(!one || open, |d| d.child(cards.when(one, |d| d.mt(r(0.875)))))
    }
}
