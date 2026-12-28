//! The leaderboard's right pane: the week day by day (everyone's and yours), the AIs' weekly limits, and the way back through
//! the past weeks (cloud.js `weekPaneHTML`, `chartHTML`, `stackHTML`, `limitsCardHTML`).

use crate::common as cm;
use crate::leaderboard::{add_days, ai_color, ai_name, parse_day, since_monday, week_days, Leaderboard, Row, BRONZE, GOLD, SILVER};
use chrono::Datelike;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::{c, ca, em, hair, icon, icons, one_line};
use serde_json::Value;

const AI_ORDER: [&str; 4] = ["claude", "codex", "antigravity", "cursor"];

/// A day's two label lines and its long name for VoiceOver.
struct Day {
    a: String,
    b: String,
    long: String,
}

fn card() -> Div {
    div().mb(em(0.75)).px(em(1.0)).pt(em(1.0)).pb(em(0.875)).rounded(em(1.0)).bg(white().opacity(0.035)).border_1().border_color(hair())
}

fn card_head(left: String, right: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_baseline()
        .justify_between()
        .gap(em(0.5))
        .child(div().whitespace_nowrap().text_color(c("txt3")).text_size(em(0.6875)).font_weight(FontWeight::BOLD).child(left.to_uppercase()))
        .child(div().whitespace_nowrap().text_color(c("txt3")).text_size(em(0.75)).child(right.into()))
}

fn big(number: String, word: String, you: bool) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(em(0.5))
        .mt(em(0.25))
        .child(div().text_color(if you { c("hi") } else { c("amber") }).font_weight(FontWeight::EXTRA_BOLD).text_size(em(if you { 1.625 } else { 2.5 })).child(number))
        .child(div().text_color(c("txt2")).text_size(em(0.9375)).child(word))
}

fn note(text: String) -> Div {
    div().mt(em(0.625)).text_color(c("txt3")).text_size(em(0.75)).line_height(relative(1.45)).child(text)
}

fn fact(text: String) -> Div {
    div().mt(em(0.375)).text_color(c("txt3")).text_size(em(0.8125)).child(text)
}

fn chip(text: String, gold: bool) -> Div {
    div()
        .flex_none()
        .px(em(0.5))
        .py(px(2.0))
        .rounded_full()
        .border_1()
        .border_color(if gold { rgb(GOLD).into() } else { hair() })
        .bg(if gold { Hsla::from(rgb(GOLD)).opacity(0.13) } else { white().opacity(0.05) })
        .text_color(if gold { c("amber") } else { c("txt2") })
        .text_size(em(0.75))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(text)
}

const FLAME_SMALL: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 14"><path fill="#000" d="M6.3.5c.6 2.3 4.2 4.1 4.2 7.8a4.5 4.5 0 1 1-9 0c0-1.9.9-3.1 1.9-3.8-.1 1.4.5 2.4 1.3 2.8-.4-2.4.4-4.7 1.6-6.8z"/></svg>"##;

/// A bar a day, its number written on it. `vals[i]` None: a day still to come.
#[allow(clippy::too_many_arguments)]
fn chart(
    vals: &[Option<f64>],
    fmt: &dyn Fn(f64) -> String,
    labels: &[Day],
    today: i64,
    top: Option<f64>,
    flames: bool,
    h: f32,
    you: bool,
    jump: Option<(Vec<String>, WeakEntity<Leaderboard>)>,
) -> Div {
    let max = top.unwrap_or_else(|| vals.iter().flatten().copied().fold(1.0, f64::max));
    div().flex().gap(em(0.375)).mt(em(0.875)).children(vals.iter().enumerate().map(|(i, v)| {
        let later = v.is_none();
        let val = v.unwrap_or(0.0);
        let is_today = i as i64 == today;
        let bar = (val > 0.0).then(|| {
            let fill = if you {
                linear_gradient(180.0, linear_color_stop(rgb(0xfff1c9), 0.0), linear_color_stop(c("amber").opacity(0.55), 1.0))
            } else {
                linear_gradient(180.0, linear_color_stop(rgb(0xffb057), 0.0), linear_color_stop(ca("accent", 0.55), 1.0))
            };
            div().w(relative(0.64)).h(relative(((100.0 * val / max) / 100.0).clamp(0.04, 1.0) as f32)).min_h(em(0.19)).rounded_t(em(0.3125)).bg(fill).when(is_today, |d| d.shadow(vec![BoxShadow { color: ca("accent", 0.7), offset: point(px(0.0), px(0.0)), blur_radius: px(10.0), spread_radius: px(0.0), inset: false }]))
        });
        let aria = format!("{}: {}", labels[i].long, if later { t("leaderboard.toCome") } else { fmt(val) });
        let col = div()
            .id(("day", i))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .rounded(em(0.5))
            .aria_label(aria)
            .child(
                div().h(em(1.0)).flex().items_center().whitespace_nowrap().text_size(em(0.6875)).text_color(if is_today { c("hi") } else { c("txt2") }).font_weight(if is_today { FontWeight::EXTRA_BOLD } else { FontWeight::SEMIBOLD })
                    .when(flames && val >= 5.0 * 3600.0, |d| d.child(icon(FLAME_SMALL, 0.625, rgb(0xff9a1f).into()).mr(em(0.125))))
                    .child(if later || val <= 0.0 { String::new() } else { fmt(val) }),
            )
            .child(
                div().relative().flex().flex_col().justify_end().items_center().w_full().h(em(h)).border_b_1().border_color(ca("accent", 0.28)).children(bar)
                    .when(later, |d| d.child(div().absolute().bottom(em(0.25)).size(em(0.25)).rounded_full().bg(ca("accent", 0.35)))),
            )
            .child(
                div().mt(em(0.3125)).text_color(c("txt3")).text_size(em(0.6875)).line_height(relative(1.25)).text_center().whitespace_nowrap()
                    .child(div().text_color(if is_today { c("hi") } else { c("txt2") }).font_weight(FontWeight::SEMIBOLD).child(labels[i].a.clone()))
                    .child(labels[i].b.clone()),
            );
        match &jump {
            Some((weeks, this)) => {
                let (week, this) = (weeks[i].clone(), this.clone());
                col.cursor_pointer().hover(|s| s.bg(ca("accent", 0.07))).tooltip(orbiterm_ui::tip(t("leaderboard.openWeek"))).on_click(move |_, _, cx| {
                    let week = week.clone();
                    let _ = this.update(cx, |t, cx| t.go_week(Some(week), cx));
                })
            }
            None => col,
        }
    }))
}

/// A day's tokens by AI, the largest AI at the bottom.
fn stack(days: &[Option<f64>], by_day: Option<&Value>, totals: &[(String, f64)], labels: &[Day], today: i64, h: f32) -> Div {
    let max = days.iter().flatten().copied().fold(1.0, f64::max);
    let mut order: Vec<&(String, f64)> = totals.iter().filter(|(_, n)| *n > 0.0).collect();
    order.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    div().flex().gap(em(0.375)).mt(em(0.875)).children(days.iter().enumerate().map(|(i, v)| {
        let later = v.is_none();
        let val = v.unwrap_or(0.0);
        let is_today = i as i64 == today;
        let segs: Vec<(String, f64)> = order
            .iter()
            .map(|(a, total)| {
                let amt = by_day.and_then(|b| b.get(a.as_str())).and_then(Value::as_array).map(|arr| arr.get(i).and_then(Value::as_f64).unwrap_or(0.0)).unwrap_or(*total);
                (a.clone(), amt)
            })
            .filter(|(_, n)| *n > 0.0)
            .collect();
        let sum: f64 = segs.iter().map(|(_, n)| n).sum::<f64>().max(1.0);
        let bar = (val > 0.0).then(|| {
            div().w(relative(0.64)).h(relative(((val / max) as f32).clamp(0.04, 1.0))).flex().flex_col_reverse().rounded_t(em(0.3125)).overflow_hidden().children(if segs.is_empty() {
                vec![div().w_full().h_full().bg(c("accent"))]
            } else {
                segs.iter().map(|(a, n)| div().w_full().h(relative((n / sum) as f32)).bg(ai_color(a))).collect()
            })
        });
        div()
            .id(("sday", i))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .aria_label(format!("{}: {}", labels[i].long, if later { t("leaderboard.toCome") } else { format!("{} {}", cm::tokens(val), t("leaderboard.unitTokens")) }))
            .child(div().h(em(1.0)).flex().items_center().text_size(em(0.6875)).text_color(if is_today { c("hi") } else { c("txt2") }).font_weight(FontWeight::SEMIBOLD).child(if later || val <= 0.0 { String::new() } else { cm::tokens(val) }))
            .child(div().relative().flex().flex_col().justify_end().items_center().w_full().h(em(h)).border_b_1().border_color(ca("accent", 0.28)).children(bar))
            .child(
                div().mt(em(0.3125)).text_color(c("txt3")).text_size(em(0.6875)).line_height(relative(1.25)).text_center().whitespace_nowrap()
                    .child(div().text_color(if is_today { c("hi") } else { c("txt2") }).font_weight(FontWeight::SEMIBOLD).child(labels[i].a.clone()))
                    .child(labels[i].b.clone()),
            )
    }))
}

fn legend(totals: &[(String, f64)]) -> Option<Div> {
    let sum: f64 = totals.iter().map(|(_, n)| n).sum();
    if sum <= 0.0 {
        return None;
    }
    let mut order: Vec<&(String, f64)> = totals.iter().filter(|(_, n)| *n > 0.0).collect();
    order.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    Some(div().flex().flex_wrap().gap_x(em(0.875)).gap_y(em(0.25)).mt(em(0.75)).text_color(c("txt2")).text_size(em(0.75)).children(order.into_iter().map(|(a, n)| {
        div()
            .flex()
            .items_center()
            .gap(em(0.375))
            .whitespace_nowrap()
            .child(div().size(em(0.5)).rounded(em(0.125)).bg(ai_color(a)))
            .child(div().text_color(c("txt")).font_weight(FontWeight::SEMIBOLD).child(ai_name(a)))
            .child(orbiterm_ui::fmt::percent(((n * 100.0 / sum).round()) / 100.0, 0))
    })))
}

fn tools_of(v: Option<&Value>) -> Vec<(String, f64)> {
    AI_ORDER.iter().map(|k| (k.to_string(), v.map_or(0.0, |v| cm::n(v, k)))).collect()
}

/// A person's per-tool day arrays summed to totals.
fn totals_of_days(v: Option<&Value>) -> Vec<(String, f64)> {
    AI_ORDER
        .iter()
        .map(|k| (k.to_string(), v.and_then(|v| v.get(k)).and_then(Value::as_array).map_or(0.0, |a| a.iter().filter_map(Value::as_f64).sum())))
        .collect()
}

fn short_h(s: f64) -> String {
    if s >= 3600.0 {
        let h = s / 3600.0;
        let n = if s >= 36000.0 { format!("{h:.0}") } else { format!("{h:.1}").trim_end_matches(".0").to_owned() };
        tp("cloud.age.h", &[("n", &n)])
    } else if s > 0.0 {
        tp("cloud.age.m", &[("n", &((s / 60.0).round().max(1.0) as i64).to_string())])
    } else {
        String::new()
    }
}

/// When a window fills again: a clock time within the day, a weekday and time after that.
fn reset_at(ms: f64) -> String {
    let now = orbiterm_base::now_ms();
    if ms - now < 20.0 * 3_600_000.0 { orbiterm_ui::fmt::hour(ms) } else { format!("{} {}", orbiterm_ui::fmt::weekday(ms).to_lowercase(), orbiterm_ui::fmt::hour(ms)) }
}

impl Leaderboard {
    fn limits_card(&self, live: bool) -> Option<Div> {
        if !live {
            return Some(card().child(card_head(t("leaderboard.limitsTitle"), "")).child(note(t("leaderboard.limitsPast"))));
        }
        let list: Vec<&Value> = self.limits.iter().filter(|a| a.get("windows").and_then(Value::as_array).is_none_or(|w| w.iter().any(|x| x.as_str() == Some("week")))).collect();
        if list.is_empty() {
            return None;
        }
        let now = orbiterm_base::now_ms();
        let rows = list.into_iter().map(|a| {
            let w = a.get("week").filter(|w| w.is_object());
            let pct = w.and_then(|w| w.get("pct")).and_then(Value::as_f64);
            let resets = w.and_then(|w| w.get("resetsAt")).and_then(Value::as_f64);
            let name = format!("{}{}", a.get("tool").and_then(Value::as_str).or_else(|| a.get("name").and_then(Value::as_str)).unwrap_or(""), cm::opt(a, "group").map(|g| format!(" · {g}")).unwrap_or_default());
            let head = div().w(em(7.75)).flex_none().text_color(c("txt")).font_weight(FontWeight::SEMIBOLD).child(one_line(name));
            match pct.filter(|_| resets.is_none_or(|r| r > now)) {
                None => div().flex().items_center().gap(em(0.625)).mt(em(0.625)).child(head).child(div().text_color(c("txt2")).child(t("leaderboard.noNumber"))),
                Some(p) => {
                    let used = p.clamp(0.0, 100.0).round() as i64;
                    let color = if used >= 80 { c("red") } else if used >= 50 { c("amber") } else { c("accent-soft") };
                    div()
                        .mt(em(0.625))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(em(0.625))
                                .child(head)
                                .child(div().flex_1().h(em(0.375)).rounded_full().overflow_hidden().bg(white().opacity(0.08)).child(div().h_full().w(relative(used as f32 / 100.0)).rounded_full().bg(color)))
                                .child(div().whitespace_nowrap().text_color(c("txt2")).child(tp("leaderboard.used", &[("pct", &used.to_string())]))),
                        )
                        .children(resets.map(|r| div().ml(em(8.375)).text_color(c("txt3")).text_size(em(0.75)).child(tp("leaderboard.fillsAgain", &[("when", &reset_at(r))]))))
                }
            }
        });
        Some(card().child(card_head(t("leaderboard.limitsTitle"), t("leaderboard.limitsSub"))).children(rows))
    }

    /// The week pane, or the strip that folds it in a narrow window.
    pub(crate) fn week_pane(&mut self, one: bool, width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let me = self.me();
        let (_, cur) = self.weeks_bounds();
        let w_start = self.active_week();
        let live = self.is_live_week();
        let comm = self.board.get("community").filter(|c| c.is_object()).cloned();
        let circle = self.board.get("circle").filter(|c| c.is_object()).cloned();
        let total_people = self.board.get("total").and_then(Value::as_i64).filter(|t| *t > 0).unwrap_or(self.all.len() as i64);
        let place = me.as_ref().map(|m| chip(tp("leaderboard.place", &[("pos", &m.pos.to_string()), ("total", &xp::num(total_people))]), m.pos <= 3));
        let friends_count = (circle.as_ref().map_or(total_people, |c| cm::int(c, "people")) - 1).max(0);
        let who_label = if self.friends() { tp("leaderboard.youAndN", &[("count", &friends_count.to_string())]) } else { t("leaderboard.everyone") };
        let mut wk_list: Vec<Value> = self.weeks.as_ref().map(|w| cm::list(w, "weeks").to_vec()).unwrap_or_default();
        wk_list.sort_by_key(|a| cm::s(a, "week"));
        let this = cx.weak_entity();
        let tokens = self.tokens;
        let unit = self.unit();

        let mut head: Option<Div> = None;
        let mut cards: Vec<AnyElement> = Vec::new();
        let strip: String;
        let strip_b: String;

        if self.by_all {
            let chart_weeks: Vec<Value> = wk_list.iter().rev().take(12).rev().cloned().collect();
            let labels: Vec<Day> = chart_weeks
                .iter()
                .map(|w| {
                    let wk = cm::s(w, "week");
                    let dm = |d: chrono::NaiveDate| format!("{} {}", d.day(), orbiterm_ui::fmt::month(d));
                    let (d0, d6) = (parse_day(&wk).unwrap_or_default(), parse_day(&add_days(&wk, 6)).unwrap_or_default());
                    let sub = self.week_sub(&wk, &cur);
                    Day {
                        a: if wk == cur { t("leaderboard.thisWeek") } else { dm(d0) },
                        b: if wk == cur { self.range_text(&wk) } else { tp("leaderboard.toDate", &[("date", &dm(d6))]) },
                        long: format!("{}{}", self.week_name(&wk, &cur), if sub.is_empty() { String::new() } else { format!(", {sub}") }),
                    }
                })
                .collect();
            let jump: Vec<String> = chart_weeks.iter().map(|w| cm::s(w, "week")).collect();
            let today = chart_weeks.iter().position(|w| cm::s(w, "week") == cur).map_or(-1, |i| i as i64);
            let com: Vec<Option<f64>> = chart_weeks.iter().map(|w| Some(cm::n(w, "everyone"))).collect();
            let mine: Vec<Option<f64>> = chart_weeks.iter().map(|w| Some(if tokens { cm::n(w, "score") } else { cm::n(w, "seconds") })).collect();
            let com_total: f64 = com.iter().flatten().sum();
            let mine_total: f64 = mine.iter().flatten().sum();
            head = Some(
                div().flex().items_baseline().justify_between().gap(em(0.75)).mx(em(0.25)).mb(em(0.75)).child(div().text_color(c("accent-soft")).text_size(em(0.6875)).font_weight(FontWeight::BOLD).child(t("leaderboard.allTime").to_uppercase()))
                    .child(one_line(tp("leaderboard.sinceWeeks", &[("count", &wk_list.len().to_string())])).text_color(c("txt3")).text_size(em(0.75))),
            );
            let fmt_com = |v: f64| if tokens { cm::tokens(v) } else { tp("cloud.age.h", &[("n", &((v / 3600.0).round() as i64).to_string())]) };
            let fmt_me = |v: f64| if tokens { cm::tokens(v) } else { short_h(v) };
            cards.push(
                card()
                    .child(card_head(who_label.clone(), if self.friends() { String::new() } else { tp("leaderboard.nHackers", &[("n", &xp::num(total_people))]) }))
                    .child(big(if tokens { cm::tokens(com_total) } else { xp::num((com_total / 3600.0).round() as i64) }, t(if tokens { "leaderboard.burnedTogether" } else { "leaderboard.codedTogether" }), false))
                    .children((!chart_weeks.is_empty()).then(|| chart(&com, &fmt_com, &labels, today, None, false, 4.75, false, Some((jump.clone(), this.clone())))))
                    .child(note(t("leaderboard.barNote")))
                    .into_any_element(),
            );
            let you_word = if tokens { unit.clone() } else { format!("{} XP", xp::num(me.as_ref().map_or(0, |m| m.xp))) };
            cards.push(
                card()
                    .child(card_head(t("leaderboard.you2"), ""))
                    .child(big(if tokens { cm::tokens(mine_total) } else { xp::hours(mine_total as i64) }, you_word, true).child(div().flex().ml_auto().children(place)))
                    .children((!chart_weeks.is_empty()).then(|| chart(&mine, &fmt_me, &labels, today, None, false, 3.75, true, Some((jump.clone(), this.clone())))))
                    .into_any_element(),
            );
            strip = if tokens { cm::tokens(com_total) } else { format!("{} {}", xp::num((com_total / 3600.0).round() as i64), t("leaderboard.hShort")) };
            strip_b = tp(if tokens { "leaderboard.stripAllTokens" } else { "leaderboard.stripAllHours" }, &[("mine", &if tokens { cm::tokens(mine_total) } else { xp::hours(mine_total as i64) })]);
        } else {
            let ref_days: Vec<Option<i64>> = comm.as_ref().and_then(|c| c.get("days")).or_else(|| me.as_ref().and(None)).and_then(Value::as_array).map(|a| a.iter().map(Value::as_i64).collect()).unwrap_or_else(|| me.as_ref().and_then(|m| m.days.clone()).unwrap_or_default());
            let since = if live { since_monday(me.as_ref().and_then(|m| m.days_end.as_deref())) } else { 7 };
            let today = if live { since as i64 - 1 } else { -1 };
            let labels: Vec<Day> = (0..7)
                .map(|i| {
                    let d = parse_day(&add_days(&w_start, i)).unwrap_or_default();
                    let noon = chrono::TimeZone::from_local_datetime(&chrono::Local, &d.and_hms_opt(12, 0, 0).unwrap_or_default()).single().map_or(0.0, |t| t.timestamp_millis() as f64);
                    let dow = orbiterm_ui::fmt::weekday(noon).to_owned();
                    Day { a: if live && i as i64 == today { t("leaderboard.today") } else { dow.clone() }, b: d.day().to_string(), long: format!("{dow} {} {}", d.day(), orbiterm_ui::fmt::month(d)) }
                })
                .collect();
            let left = if live {
                if since == 7 { t("leaderboard.startsTonight") } else { tp("leaderboard.daysLeft", &[("count", &(7 - since).to_string())]) }
            } else if self.weeks_bounds().0.as_deref() == Some(w_start.as_str()) {
                t("leaderboard.finalFirst")
            } else {
                t("leaderboard.final")
            };
            let sub = self.week_sub(&w_start, &cur);
            head = Some(
                div().flex().items_baseline().justify_between().gap(em(0.75)).mx(em(0.25)).mb(em(0.75)).child(
                    div().whitespace_nowrap().text_color(c("accent-soft")).text_size(em(0.6875)).font_weight(FontWeight::BOLD).child(format!("{}{}", self.week_name(&w_start, &cur), if sub.is_empty() { String::new() } else { format!(" · {sub}") }).to_uppercase()),
                )
                .child(one_line(left).text_color(c("txt3")).text_size(em(0.75))),
            );
            let mask = |v: Option<&Value>, key: &str| -> Vec<Option<f64>> {
                let arr: Vec<f64> = v.and_then(|c| c.get(key)).and_then(Value::as_array).map(|a| a.iter().take(7).map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_else(|| vec![0.0; 7]);
                (0..7).map(|i| if live && i >= since { None } else { Some(arr.get(i).copied().unwrap_or(0.0)) }).collect()
            };
            let my_days: Vec<Option<f64>> = week_days(&me.as_ref().and_then(|m| m.days.clone()).unwrap_or_else(|| vec![Some(0); 7]), me.as_ref().and_then(|m| m.days_end.as_deref()), live).into_iter().map(|d| d.map(|x| x as f64)).collect();
            if tokens {
                let src = if self.friends() { circle.as_ref().or(comm.as_ref()) } else { comm.as_ref() };
                let com_days = mask(src, "days");
                let com_total = src.map(|s| cm::n(s, "tokens")).unwrap_or_else(|| com_days.iter().flatten().sum());
                let com_tools = tools_of(src.and_then(|s| s.get("tools")));
                let mine = self.board.get("mine").and_then(|m| m.get("tools"));
                let my_totals = totals_of_days(mine);
                let my_total = me.as_ref().map_or(0, |m| m.tokens);
                cards.push(
                    card()
                        .child(card_head(who_label.clone(), if self.friends() { String::new() } else { tp("leaderboard.nBurned", &[("n", &xp::num(src.map_or(0, |s| cm::int(s, "people"))))]) }))
                        .child(big(cm::tokens(com_total), t("leaderboard.burnedTogether"), false))
                        .child(stack(&com_days, src.and_then(|s| s.get("byTool")), &com_tools, &labels, today, 4.75))
                        .children(legend(&com_tools))
                        .into_any_element(),
                );
                cards.push(
                    card()
                        .child(card_head(t("leaderboard.you2"), ""))
                        .child(big(cm::tokens(my_total as f64), unit.clone(), true).child(div().flex().ml_auto().children(place)))
                        .child(stack(&my_days, mine, &my_totals, &labels, today, 3.75))
                        .children(legend(&my_totals))
                        .into_any_element(),
                );
                cards.extend(self.limits_card(live).map(IntoElement::into_any_element));
                strip = cm::tokens(com_total);
                strip_b = tp("leaderboard.stripWeekTokens", &[("mine", &cm::tokens(my_total as f64))]);
            } else {
                let mut src = comm.clone();
                let mut fallback: Option<String> = None;
                if self.friends() {
                    if let Some(ci) = circle.clone() {
                        src = Some(ci);
                    } else {
                        let mut sums = [0.0f64; 7];
                        let mut shown = 0;
                        for u in &self.all {
                            let Some(d) = u.days.as_ref() else { continue };
                            shown += 1;
                            for (i, v) in week_days(d, u.days_end.as_deref(), live).into_iter().enumerate() {
                                sums[i] += v.unwrap_or(0) as f64;
                            }
                        }
                        src = Some(serde_json::json!({ "seconds": sums.iter().sum::<f64>(), "days": sums, "people": shown }));
                        fallback = Some(tp("leaderboard.showedHours", &[("n", &shown.to_string())]));
                    }
                }
                let com_days = mask(src.as_ref(), "days");
                let com_total = src.as_ref().and_then(|s| s.get("seconds")).and_then(Value::as_f64).unwrap_or_else(|| com_days.iter().flatten().sum());
                let goal = if self.friends() { 0.0 } else { comm.as_ref().map_or(0.0, |c| cm::n(c, "goal")) };
                let done = goal > 0.0 && com_total >= goal;
                let last_so_far = comm.as_ref().map_or(0.0, |c| cm::n(c, "lastWeekSoFar"));
                let trend = (!self.friends() && live && last_so_far >= 3600.0).then(|| (100.0 * (com_total - last_so_far) / last_so_far).round() as i64);
                let mine_sum: f64 = my_days.iter().flatten().sum();
                let (mut best, mut best_v) = (0usize, -1.0);
                for (i, v) in my_days.iter().enumerate() {
                    if v.unwrap_or(0.0) > best_v {
                        best = i;
                        best_v = v.unwrap_or(0.0);
                    }
                }
                let active = my_days.iter().flatten().filter(|v| **v >= 1800.0).count();
                let xp_week = me.as_ref().map_or(0, |m| m.week);
                let head_right = if self.friends() { fallback.unwrap_or_default() } else { tp("leaderboard.nWorked", &[("n", &xp::num(comm.as_ref().map_or(0, |c| cm::int(c, "people"))))]) };
                let fmt_h = |v: f64| tp("cloud.age.h", &[("n", &((v / 3600.0).round() as i64).to_string())]);
                let fmt_me = |v: f64| short_h(v);
                let mut com = card()
                    .child(card_head(who_label.clone(), head_right))
                    .child(big(xp::num((com_total / 3600.0).round() as i64), t("leaderboard.codedTogether"), false));
                if goal > 0.0 {
                    let share = (com_total / goal).min(1.0) as f32;
                    com = com.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(0.625))
                            .mt(em(0.625))
                            .text_color(if done { c("amber") } else { c("txt2") })
                            .text_size(em(0.8125))
                            .child(div().flex_1().h(em(0.375)).rounded_full().overflow_hidden().bg(white().opacity(0.08)).child(div().h_full().w(relative(share)).rounded_full().bg(linear_gradient(90.0, linear_color_stop(c("accent"), 0.0), linear_color_stop(c("amber"), 1.0)))))
                            .child(if done {
                                tp("leaderboard.goalDone", &[("n", &xp::num((goal / 3600.0).round() as i64))])
                            } else {
                                tp("leaderboard.goalOf", &[("pct", &orbiterm_ui::fmt::percent(((100.0 * com_total / goal).round()) / 100.0, 0)), ("n", &xp::num((goal / 3600.0).round() as i64))])
                            }),
                    );
                }
                if let Some(tr) = trend {
                    com = com.child(fact(tp(if tr >= 0 { "leaderboard.trendMore" } else { "leaderboard.trendLess" }, &[("b", &orbiterm_ui::fmt::percent(tr.abs() as f64 / 100.0, 0))])));
                }
                cards.push(com.child(chart(&com_days, &fmt_h, &labels, today, None, false, 4.75, false, None)).into_any_element());
                let top = Some(my_days.iter().flatten().copied().fold(8.0 * 3600.0, f64::max));
                cards.push(
                    card()
                        .child(card_head(t("leaderboard.you2"), ""))
                        .child(big(xp::dur(mine_sum as i64), format!("+{} XP", xp::num(xp_week)), true).child(div().flex().ml_auto().children(place)))
                        .child(chart(&my_days, &fmt_me, &labels, today, top, true, 3.75, true, None))
                        .child(fact(format!(
                            "{}{}",
                            tp("leaderboard.activeDays", &[("n", &active.to_string()), ("count", &active.to_string())]),
                            if mine_sum > 0.0 { format!(" · {}", tp("leaderboard.bestDay", &[("day", &labels[best].long.split(' ').next().unwrap_or("").to_owned()), ("dur", &xp::dur(best_v as i64))])) } else { String::new() }
                        )))
                        .into_any_element(),
                );
                strip = format!("{} {}", xp::num((com_total / 3600.0).round() as i64), t("leaderboard.hShort"));
                strip_b = tp("leaderboard.stripWeekHours", &[("mine", &xp::dur(mine_sum as i64))]);
            }
        }

        if !wk_list.is_empty() {
            let recent: Vec<&Value> = wk_list.iter().rev().take(8).collect();
            let rows = recent.into_iter().map(|wk| {
                let week = cm::s(wk, "week");
                let sel = !self.by_all && w_start == week;
                let wn = self.week_name(&week, &cur);
                let ws = self.week_sub(&week, &cur);
                let score = cm::int(wk, "score");
                let place = wk.get("place").and_then(Value::as_i64).filter(|p| *p > 0);
                let val = if tokens { cm::tokens(score as f64) } else { format!("+{} XP", xp::num(score)) };
                let metal: Option<u32> = match place {
                    Some(1) => Some(GOLD),
                    Some(2) => Some(SILVER),
                    Some(3) => Some(BRONZE),
                    _ => None,
                };
                let this = this.clone();
                let target = week.clone();
                div()
                    .id(SharedString::from(format!("past-{week}")))
                    .flex()
                    .items_center()
                    .gap(em(0.75))
                    .w_full()
                    .mt(em(0.25))
                    .px(em(0.5))
                    .py(em(0.4375))
                    .rounded(em(0.625))
                    .cursor_pointer()
                    .text_size(em(0.8125))
                    .map(|d| if sel { d.bg(ca("accent", 0.12)).border_1().border_color(ca("accent", 0.35)).text_color(c("hi")) } else { d.text_color(c("txt2")).hover(|s| s.bg(ca("accent", 0.07)).text_color(c("hi"))) })
                    .aria_label(format!("{wn}{}: {}, {val}. {}", if ws.is_empty() { String::new() } else { format!(", {ws}") }, place.map_or_else(|| t("leaderboard.notOnBoard"), |p| tp("leaderboard.numberN", &[("n", &p.to_string())])), t("leaderboard.opensWeek")))
                    .on_click(move |_, _, cx| {
                        let w = target.clone();
                        let _ = this.update(cx, |t, cx| t.go_week(Some(w), cx));
                    })
                    .child(
                        div()
                            .flex_none()
                            .min_w(em(2.25))
                            .h(em(1.5))
                            .px(em(0.375))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(em(0.5))
                            .border_1()
                            .map(|d| match metal {
                                Some(m) => d.border_color(Hsla::from(rgb(m)).opacity(0.5)).bg(Hsla::from(rgb(m)).opacity(0.18)).text_color(rgb(m)),
                                None => d.border_color(hair()).bg(white().opacity(0.05)).text_color(c("txt2")),
                            })
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_size(em(0.75))
                            .child(place.map_or("\u{2014}".to_owned(), |p| format!("#{p}"))),
                    )
                    .child(div().flex_1().min_w_0().flex().items_baseline().gap(em(0.375)).font_weight(FontWeight::SEMIBOLD).child(div().flex_none().whitespace_nowrap().child(wn)).children((!ws.is_empty()).then(|| div().flex_none().text_color(c("txt3")).text_size(em(0.92)).font_weight(FontWeight::NORMAL).child(ws))))
                    .child(div().whitespace_nowrap().child(val))
                    .child(div().whitespace_nowrap().text_color(c("txt3")).text_size(em(0.92)).child(t(if cm::b(wk, "final") { "leaderboard.final" } else { "leaderboard.soFar" })))
            });
            cards.push(card().child(card_head(t("leaderboard.yourWeeks"), if self.friends() { t("leaderboard.amongFriends") } else { String::new() })).children(rows).into_any_element());
        }

        let open = self.week_open;
        let full = div().children(head).children(cards);
        let strip_el = one.then(|| {
            div()
                .id("week-strip")
                .flex()
                .items_center()
                .gap(em(0.75))
                .w_full()
                .px(em(0.875))
                .py(em(0.625))
                .rounded(em(0.875))
                .cursor_pointer()
                .bg(white().opacity(0.035))
                .border_1()
                .border_color(hair())
                .text_color(c("txt2"))
                .aria_label(format!("{strip} {strip_b}"))
                .on_click(cx.listener(|t, _, _, cx| {
                    t.week_open = !t.week_open;
                    cx.notify();
                }))
                .child(div().text_color(c("hi")).font_weight(FontWeight::EXTRA_BOLD).text_size(em(1.125)).child(strip.clone()))
                .child(one_line(strip_b.clone()))
                .child(div().ml_auto().child(icon(if open { icons::CHEVRON_UP } else { icons::CHEVRON_DOWN }, 0.875, c("txt2"))))
        });
        let live_el = self.live_card(true);
        let inner = div()
            .px(em(if one { 1.0 } else { 1.25 }))
            .pt(em(if one { 6.75 } else { 4.25 }))
            .pb(em(1.5))
            .children(live_el)
            .children(strip_el)
            .when(!one || open, |d| d.child(div().when(one, |d| d.mt(em(0.875))).child(full)));
        div()
            .id("week-pane")
            .flex_none()
            .when(!one, |d| d.w(width).h_full().border_l_1().border_color(hair()))
            .when(one, |d| d.w_full().border_b_1().border_color(hair()).max_h(relative(0.62)))
            .overflow_y_scroll()
            .track_scroll(&self.week_scroll)
            .bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.06), 0.0), linear_color_stop(ca("accent", 0.0), 0.4)))
            .child(inner)
            .into_any_element()
    }
}

#[allow(dead_code)]
fn unused(_: &Row) {}
