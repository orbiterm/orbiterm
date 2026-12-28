//! The profile's numbers (profile-stats.js, profile.css): the hours box (the strip of four, the weeks in bars, the records),
//! MOST USED AI, the tokens box and "How XP and ranks work". All are plain functions: the page holds the data.

use crate::common::{self, b, int, list, n, s, sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::{c, ca, fmt, mono};
use serde_json::Value;

const H: i64 = 3600;
const WEEKS: usize = 5;
const GOOD_DAY: i64 = 30 * 60;
const FIRE: i64 = 5 * H;
const FLAME_ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 12"><path fill="#000" d="M5 0c.4 2.2 3.8 3.6 3.8 7.2A3.8 3.8 0 0 1 1.2 7.2c0-1.6.8-2.6 1.6-3.2-.1 1.2.4 2 1.1 2.4C3.6 4.2 4.2 2 5 0z"/></svg>"##;

/// A small capital label of a part ("TODAY", "THIS WEEK").
pub fn label(text: impl Into<SharedString>) -> Div {
    div().text_color(c("txt3")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0)).child(text.into())
}

/// A part's heading (`.pp-h`, `.ps-ch`): the accent, bold, small, with a quiet note after it.
pub fn heading(text: impl Into<SharedString>, note: Option<String>) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(u(8.0))
        .child(div().text_color(c("accent")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0)).child(text.into()))
        .children(note.map(|n| div().min_w_0().text_color(c("txt3")).text_size(u(12.0)).font_family(sans()).child(n)))
}

/// A dark box edged in the rank's colour.
pub fn boxed(rc: Hsla) -> Div {
    div().flex().flex_col().min_w_0().border_1().border_color(rc.opacity(0.2)).rounded(u(4.0)).bg(black().opacity(0.28))
}

fn dur(sec: i64) -> String {
    xp::dur(sec)
}

fn day_ms(day: &str) -> Option<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()
}

fn add_days(day: &str, k: i64) -> String {
    day_ms(day).map(|d| (d + chrono::Duration::days(k)).format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn short(day: &str) -> String {
    day_ms(day).map(fmt::day).unwrap_or_default()
}

fn dow_long(i: usize) -> &'static str {
    const EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    const TR: [&str; 7] = ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"];
    if common::lang() == "tr" { TR[i] } else { EN[i] }
}

fn letter(i: usize) -> &'static str {
    const EN: [&str; 7] = ["M", "T", "W", "T", "F", "S", "S"];
    const TR: [&str; 7] = ["P", "S", "Ç", "P", "C", "C", "P"];
    if common::lang() == "tr" { TR[i] } else { EN[i] }
}

fn plural(key: &str, count: i64) -> String {
    tp(key, &[("count", &count.to_string())])
}

fn one_dec(v: f64) -> String {
    let t = format!("{v:.1}");
    if orbiterm_base::i18n::lang() == "tr" { t.replace('.', ",") } else { t }
}

/// On a bar: hours with one decimal, minutes under an hour.
fn bar_text(sec: i64) -> String {
    if sec < H { tp("xp.dur.m", &[("m", &(sec as f64 / 60.0).round().max(1.0).to_string())]) } else { one_dec(sec as f64 / H as f64) }
}

fn week_text(sec: i64) -> String {
    if sec < H { tp("xp.dur.m", &[("m", &(sec as f64 / 60.0).round().to_string())]) } else { tp("xp.dur.h", &[("h", &one_dec(sec as f64 / H as f64))]) }
}

/// A text whose `<b>…</b>` parts are bold and bright; the rest is as it is.
pub fn rich(text: &str, size: f32) -> Div {
    let mut row = div().flex().flex_wrap().items_baseline().text_size(u(size));
    let mut rest = text;
    while let Some(open) = rest.find("<b>") {
        if open > 0 {
            row = row.child(div().child(rest[..open].to_owned()));
        }
        let after = &rest[open + 3..];
        let Some(close) = after.find("</b>") else { break };
        row = row.child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(after[..close].to_owned()));
        rest = &after[close + 4..];
    }
    if !rest.is_empty() {
        row = row.child(div().child(rest.to_owned()));
    }
    row
}

/// Parts joined by a dot, each kept whole.
fn dots(parts: Vec<String>) -> Div {
    div().flex().flex_wrap().gap_y(u(4.0)).children(parts.into_iter().enumerate().map(|(i, p)| {
        div().flex().child(div().when(i > 0, |d| d.w(u(17.0)).text_color(c("dim")).text_center().child("·"))).child(div().whitespace_nowrap().child(p))
    }))
}

fn cell(label_text: String, value: String, note: Div, rc: Hsla, first: bool, narrow: bool) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .gap(u(2.0))
        .min_w_0()
        .overflow_hidden()
        .px(u(if narrow { 16.0 } else { 20.0 }))
        .pt(u(14.0))
        .pb(u(12.0))
        .when(!first, |d| d.border_l_1().border_color(rc.opacity(0.2)))
        .child(label(label_text))
        .child(div().text_color(c("hi")).font_family(sans()).font_weight(FontWeight::SEMIBOLD).text_size(u(22.0)).whitespace_nowrap().child(value))
        .child(div().text_color(c("txt3")).font_family(sans()).text_size(u(13.0)).child(note))
}

fn note(text: String) -> Div {
    div().whitespace_nowrap().text_ellipsis().overflow_hidden().child(text)
}

/// TODAY, THIS WEEK, STREAK, TOTAL. `x`: the xp-like object (yours: from the app's state; theirs: the profile's `strip`).
fn strip(x: &Value, data: Option<&Value>, is_self: bool, rc: Hsla, narrow: bool) -> Div {
    let goal_n = if int(x, "goal") > 0 { int(x, "goal") } else { 3 };
    let weeks_text = int(x, "week") >= goal_n;
    let week = if weeks_text { plural("profile.stats.days", int(x, "week")) } else { tp("profile.stats.ofDays", &[("n", &int(x, "week").to_string()), ("goal", &goal_n.to_string())]) };
    let week_note = if weeks_text {
        div().text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).child(note(t(if narrow { "profile.stats.goalShort" } else { "profile.stats.goalReached" })))
    } else {
        note(t("profile.stats.minPerDay"))
    };
    let longest = data.and_then(|d| d.get("records")).map(|r| int(r, "streak").max(int(x, "streak"))).unwrap_or(0);
    let streak_extra = |first: String| {
        let mut parts = vec![first];
        if longest > 0 {
            parts.push(tp("profile.stats.longest", &[("weeks", &plural("profile.stats.weeks", longest))]));
        }
        dots(parts)
    };
    let (today_note, streak_note) = if is_self {
        let sh = |long: &str, short: &str| t(if narrow { short } else { long });
        let today = if s(x, "full") == "day" {
            note(sh("profile.stats.dayFull", "profile.stats.dayFullShort"))
        } else if s(x, "full") == "week" {
            note(sh("profile.stats.weekFull", "profile.stats.weekFullShort"))
        } else if int(x, "rested") > 0 {
            note(tp(if narrow { "profile.stats.restedShort" } else { "profile.stats.rested" }, &[("dur", &dur(int(x, "rested")))]))
        } else if int(x, "today") >= 8 * H {
            note(format!("{} · {}", sh("profile.stats.halfXp", "profile.stats.halfXpShort"), t("profile.stats.breakNow")))
        } else {
            note(sh("profile.stats.doubleTomorrow", "profile.stats.doubleTomorrowShort"))
        };
        let first = if int(x, "bonus") > 0 { format!("+{}% XP", int(x, "bonus")) } else { tp("profile.stats.daysAWeek", &[("n", &goal_n.to_string())]) };
        (today, streak_extra(first))
    } else {
        (note(tp("profile.stats.last24", &[("dur", &dur(int(x, "last24")))])), streak_extra(tp("profile.stats.daysAWeek", &[("n", &goal_n.to_string())])))
    };
    div()
        .flex()
        .border_b_1()
        .border_color(rc.opacity(0.2))
        .child(cell(t("profile.stats.today"), dur(int(x, "today")), today_note, rc, true, narrow))
        .child(cell(t("profile.thisWeek"), week, week_note, rc, false, narrow))
        .child(cell(t("profile.stats.streak"), plural("profile.stats.weeks", int(x, "streak")), streak_note, rc, false, narrow))
        .child(cell(t("profile.stats.total"), xp::hours(int(x, "total")), note(format!("{} XP", xp::num(int(x, "xp")))), rc, false, narrow))
}

/// The hours box: the strip and your weeks day by day. `data`: the profile answer (days, records, weekdays, joined); None while
/// it loads (skeleton) or `failed` (the line that says so).
pub fn hours_box(x: Option<&Value>, data: Option<&Value>, failed: bool, is_self: bool, rc: Hsla, narrow: bool) -> Div {
    let head_title = t(if is_self { "profile.stats.yourWeeks" } else { "profile.stats.weeks.title" });
    let hours_a_day = t("profile.stats.hoursADay");
    let mut inner = div().flex().flex_col().px(u(20.0)).py(u(14.0));
    let days = data.and_then(|d| d.get("days")).filter(|d| d.get("seconds").is_some());
    match (days, data) {
        (Some(_), Some(data)) => inner = inner.child(weeks(x, data, is_self, rc, narrow)),
        _ if failed => {
            inner = inner
                .child(heading(head_title, Some(hours_a_day)))
                .child(div().flex().items_center().justify_center().min_h(u(196.0)).text_color(c("txt3")).font_family(sans()).child(t(if is_self { "profile.stats.waitYour" } else { "profile.stats.waitTheir" })))
        }
        _ => {
            let skel = |w: f32, h: f32| div().w(u(w)).h(u(h)).bg(ca("accent", 0.1)).rounded(u(3.0));
            inner = inner.child(heading(head_title, Some(hours_a_day))).child(div().flex().items_end().gap(u(16.0)).h(u(124.0)).mt(u(8.0)).children([48.0, 72.0, 60.0, 88.0, 64.0].map(|p| div().flex_1().h(relative(p / 100.0)).bg(ca("accent", 0.08)).rounded(u(3.0))))).child(skel(0.0, 0.0));
        }
    }
    let strip_el = x.map(|x| strip(x, data, is_self, rc, narrow));
    boxed(rc).font_family(sans()).text_size(u(13.0)).children(strip_el).child(inner)
}

fn weeks(x: Option<&Value>, data: &Value, is_self: bool, rc: Hsla, narrow: bool) -> Div {
    let d = &data["days"];
    let start = s(d, "start");
    let end = s(d, "end");
    let mut secs: Vec<Option<i64>> = list(d, "seconds").iter().map(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).collect();
    let ti = match (day_ms(&start), day_ms(&end)) {
        (Some(a), Some(b)) => (b - a).num_days(),
        _ => 0,
    };
    // Your own today follows your XP between two loads.
    let local_today = chrono::Local::now().format("%Y-%m-%d").to_string();
    if is_self && end == local_today && ti >= 0 && (ti as usize) < secs.len() {
        let today = x.map(|x| int(x, "today")).unwrap_or(0);
        secs[ti as usize] = Some(secs[ti as usize].unwrap_or(0).max(today));
    }
    let joined = s(data, "joined");
    // The first week drawn.
    let mut w0 = 0usize;
    while w0 < WEEKS - 1 {
        let monday = add_days(&start, w0 as i64 * 7);
        let week: Vec<Option<i64>> = secs.iter().skip(w0 * 7).take(7).cloned().collect();
        let worked = week.iter().any(|v| v.unwrap_or(0) > 0);
        let before = week.iter().enumerate().any(|(i, v)| v.is_none() && (w0 * 7 + i) as i64 <= ti) || (!joined.is_empty() && joined >= monday && joined <= add_days(&monday, 6));
        if worked || !before {
            break;
        }
        w0 += 1;
    }
    let n_weeks = WEEKS - w0;
    let goal = x.map(|x| int(x, "goal")).filter(|g| *g > 0).unwrap_or(3);
    let shown: Vec<Option<i64>> = secs.iter().skip(w0 * 7).cloned().collect();
    let max = shown.iter().flatten().copied().max().unwrap_or(0).max(4 * H);
    let zone = 96.0_f32;
    let px = |sec: i64| (sec as f32 / max as f32 * zone).round();
    let lines: Vec<i64> = [4 * H, 8 * H].into_iter().filter(|s| *s <= max).collect();
    let title = if n_weeks == 1 { t("profile.thisWeek") } else { tp("profile.stats.lastWeeks", &[("n", &n_weeks.to_string())]) };
    let axis = div().relative().w(u(24.0)).flex_none().h(u(124.0)).children(lines.iter().map(|s| {
        div().absolute().right_0().bottom(u(px(*s) - 7.0)).text_color(c("txt3")).text_size(u(11.0)).child(tp("xp.dur.h", &[("h", &(s / H).to_string())]))
    }));
    let mut plot = div().flex().flex_1().min_w_0().gap(u(if narrow { 8.0 } else { 16.0 }));
    for w in w0..WEEKS {
        let monday = add_days(&start, w as i64 * 7);
        let week: Vec<Option<i64>> = (0..7).map(|i| secs.get(w * 7 + i).cloned().flatten()).collect();
        let real: Vec<i64> = week.iter().flatten().copied().collect();
        let top = real.iter().copied().max().unwrap_or(0);
        let pre = week.iter().enumerate().position(|(i, v)| v.is_some() || (w * 7 + i) as i64 >= ti).unwrap_or(7);
        let hide_sub = match n_weeks {
            5 => narrow,
            4 | 3 => narrow,
            _ => false,
        };
        let mut zone_el = div().relative().flex().gap(u(4.0)).h(u(124.0));
        for (i, v) in week.iter().enumerate() {
            let idx = (w * 7 + i) as i64;
            let day = add_days(&monday, i as i64);
            let mut slot = div().relative().flex().flex_col().items_center().justify_end().flex_1().min_w_0();
            if idx > ti {
                slot = slot.child(div().size(u(3.0)).rounded_full().bg(c("txt3")).mb(u(-1.0)));
            } else if let Some(sec) = v.filter(|s| *s > 0) {
                let today = idx == ti;
                let sub = !today && sec != top;
                let _ = day;
                slot = slot
                    .when(sec >= FIRE, |d| d.child(div().h(u(12.0)).child(orbiterm_ui::icon(FLAME_ICON, 0.75, c("accent-soft")))))
                    .child(div().mb(u(2.0)).text_size(u(11.0)).whitespace_nowrap().text_color(if today { c("hi") } else { c("txt2") }).when(today, |d| d.font_weight(FontWeight::BOLD)).when(sub && hide_sub, |d| d.opacity(0.0)).child(bar_text(sec)))
                    .child(div().w_full().max_w(u(22.0)).h(u(px(sec).max(3.0))).rounded_tl(u(3.0)).rounded_tr(u(3.0)).bg(rc.opacity(if today { 0.85 } else { 0.62 })).when(today, |d| d.shadow(vec![BoxShadow { color: rc.opacity(0.5), offset: point(px_(0.0), px_(0.0)), blur_radius: px_(8.0), spread_radius: px_(0.0), inset: false }])));
            }
            zone_el = zone_el.child(slot);
        }
        // The baseline and the 4h / 8h lines start at the first day you had.
        if pre < 7 {
            let left = relative(pre as f32 / 7.0);
            zone_el = zone_el.child(div().absolute().right_0().left(left).bottom_0().h(px_(1.0)).bg(rc.opacity(0.35)));
            for s in &lines {
                zone_el = zone_el.child(div().absolute().right_0().left(left).bottom(u(px(*s))).h(px_(1.0)).bg(ca("accent", 0.2)));
            }
        }
        let letters = div().flex().gap(u(4.0)).mt(u(4.0)).children((0..7).map(|i| div().flex_1().text_center().text_size(u(11.0)).when(w * 7 + i == ti as usize, |d| d.text_color(c("hi")).font_weight(FontWeight::BOLD)).when(w * 7 + i != ti as usize, |d| d.text_color(c("txt3"))).child(letter(i))));
        let today_row = div().flex().gap(u(4.0)).h(u(14.0)).children((0..7).map(|i| div().flex_1().flex().justify_center().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(10.0)).whitespace_nowrap().child(if w == WEEKS - 1 && w * 7 + i == ti as usize { t("xp.today") } else { String::new() })));
        let joined_here = !joined.is_empty() && joined > monday && joined <= add_days(&monday, 6);
        let label_text = if w == WEEKS - 1 { t("profile.stats.thisWeekLower") } else if joined_here { tp("profile.stats.joinedOn", &[("date", &short(&joined))]) } else { short(&monday) };
        let total: i64 = real.iter().sum();
        let good = real.iter().filter(|s| **s >= GOOD_DAY).count() as i64;
        let mark = if good >= goal { Some(t("profile.stats.goalMark")) } else if joined_here { None } else { Some(tp("profile.stats.ofDays", &[("n", &good.to_string()), ("goal", &goal.to_string())])) };
        let sum = if real.is_empty() { String::new() } else { [Some(week_text(total)), mark].into_iter().flatten().collect::<Vec<_>>().join(" · ") };
        plot = plot.child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(zone_el)
                .child(letters)
                .child(today_row)
                .child(div().flex().flex_col().mt(u(2.0)).pl(u(4.0)).child(div().text_color(c("txt2")).font_weight(FontWeight::SEMIBOLD).text_size(u(12.0)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(label_text)).child(div().text_color(c("txt3")).text_size(u(12.0)).whitespace_nowrap().overflow_hidden().text_ellipsis().child(if sum.is_empty() { " ".to_owned() } else { sum }))),
        );
    }
    div()
        .flex()
        .flex_col()
        .child(div().mb(u(8.0)).child(heading(title, Some(t("profile.stats.hoursADay")))))
        .child(div().flex().gap(u(8.0)).child(axis).child(plot))
        .child(records(&shown, data, is_self))
}

/// Adapts `px` to the name `px_` used in this file for hairlines.
fn px_(v: f32) -> Pixels {
    px(v)
}

fn records(seconds: &[Option<i64>], data: &Value, is_self: bool) -> Div {
    let active: Vec<i64> = seconds.iter().flatten().copied().filter(|s| *s >= GOOD_DAY).collect();
    let mut parts: Vec<Div> = Vec::new();
    if !active.is_empty() {
        parts.push(rich(&plural("profile.stats.activeDays", active.len() as i64), 13.0));
        parts.push(rich(&tp("profile.stats.avgDay", &[("dur", &dur(active.iter().sum::<i64>() / active.len() as i64))]), 13.0));
    }
    if let Some(best) = data.get("records").and_then(|r| r.get("bestWeek")).filter(|b| b.get("seconds").is_some()) {
        let from = s(best, "start");
        let range = format!("{} – {}", short(&from), short(&add_days(&from, 6)));
        parts.push(rich(&tp("profile.stats.bestWeek", &[("dur", &dur(int(best, "seconds"))), ("range", &range)]), 13.0));
    }
    let wd: Vec<i64> = list(data, "weekdays").iter().map(|v| v.as_i64().unwrap_or(0)).collect();
    if let Some((top, best)) = wd.iter().enumerate().max_by_key(|(_, v)| **v).filter(|(_, v)| **v > 0) {
        let _ = best;
        parts.push(rich(&tp("profile.stats.busiest", &[("day", dow_long(top))]), 13.0));
    }
    let body = if parts.is_empty() {
        div().child(t(if is_self { "profile.stats.recordsSelf" } else { "profile.stats.recordsNone" }))
    } else {
        div().flex().flex_wrap().gap_y(u(4.0)).children(parts.into_iter().enumerate().map(|(i, p)| div().flex().when(i > 0, |d| d.child(div().w(u(21.0)).text_center().text_color(c("dim")).child("·"))).child(p)))
    };
    div().mt(u(10.0)).pt(u(10.0)).border_t_1().border_color(orbiterm_ui::hair()).text_color(c("txt2")).text_size(u(13.0)).child(body)
}

// ---------- MOST USED AI ----------

const AIS: [(&str, &str, &str); 4] = [("claude", "Claude", "accent"), ("codex", "Codex", "amber"), ("antigravity", "Antigravity", "orange"), ("cursor", "Cursor", "cyan")];

/// Whole percents that add up to 100 (the largest remainders get the leftover points).
fn percents(list: &[(f64, usize)]) -> Vec<i64> {
    let all: f64 = list.iter().map(|(s, _)| s).sum();
    let raw: Vec<f64> = list.iter().map(|(s, _)| 100.0 * s / all).collect();
    let mut out: Vec<i64> = raw.iter().map(|v| v.floor() as i64).collect();
    let mut left = 100 - out.iter().sum::<i64>();
    let mut order: Vec<(f64, usize)> = raw.iter().enumerate().map(|(i, v)| (v - v.floor(), i)).collect();
    order.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    for (_, i) in order {
        if left > 0 {
            out[i] += 1;
            left -= 1;
        }
    }
    out
}

/// MOST USED AI for the identity card.
pub fn ai_block(data: Option<&Value>, failed: bool, is_self: bool) -> Div {
    let span = data.map(|d| {
        if let Some(since) = d.get("toolsSince").and_then(Value::as_str) {
            if !s(d, "joined").is_empty() && since <= s(d, "joined").as_str() { t(if is_self { "profile.stats.sinceYouJoined" } else { "profile.stats.sinceTheyJoined" }) } else { tp("profile.stats.since", &[("date", &short(since))]) }
        } else if s(d, "toolsSpan") == "30d" {
            t("profile.stats.last30")
        } else {
            String::new()
        }
    });
    let head = heading(t("profile.stats.mostUsedAi"), span.filter(|s| !s.is_empty()).map(|s| format!("· {s}")));
    let wrap = |inner: Div| div().flex().flex_col().gap(u(12.0)).child(head).child(inner);
    let empty = |text: String| div().text_color(c("txt3")).text_size(u(13.0)).font_family(sans()).child(text);
    let Some(data) = data else {
        return wrap(if failed { empty(t("profile.stats.offline")) } else { div().flex().flex_col().gap(u(6.0)).child(div().h(u(10.0)).bg(ca("accent", 0.1)).rounded(u(3.0))).child(div().w(relative(0.72)).h(u(12.0)).bg(ca("accent", 0.08)).rounded(u(3.0))) });
    };
    let items: Vec<(usize, f64)> = list(data, "tools").iter().filter_map(|tv| {
        let id = tv.get("tool").and_then(Value::as_str)?;
        let at = AIS.iter().position(|(k, _, _)| *k == id)?;
        let secs = n(tv, "seconds");
        (secs > 0.0).then_some((at, secs))
    }).collect();
    if items.is_empty() {
        return wrap(empty(t(if is_self { "profile.stats.aiEmptySelf" } else { "profile.stats.aiEmptyOther" })));
    }
    let pct = percents(&items.iter().map(|(a, s)| (*s, *a)).collect::<Vec<_>>());
    let pct_text = |p: i64| if p > 0 { fmt::percent(p as f64 / 100.0, 0) } else { "<1%".to_owned() };
    let sum: f64 = items.iter().map(|(_, s)| s).sum();
    let stack = div().flex().gap(px(2.0)).h(u(10.0)).children(items.iter().map(|(a, s)| div().h_full().min_w(px(3.0)).rounded(u(3.0)).bg(c(AIS[*a].2)).w(relative((*s / sum) as f32)))).mb(u(2.0));
    let rows = div().flex().flex_col().gap(u(6.0)).children(items.iter().enumerate().map(|(i, (a, s))| {
        div()
            .flex()
            .items_center()
            .gap(u(10.0))
            .text_size(u(13.0))
            .child(div().size(u(10.0)).rounded(u(2.0)).bg(c(AIS[*a].2)).flex_none())
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(AIS[*a].1))
            .child(div().w(u(44.0)).text_right().text_color(c("hi")).child(pct_text(pct[i])))
            .child(div().w(u(56.0)).text_right().text_color(c("txt3")).child(xp::hours(*s as i64)))
    }));
    let model = opt_model(data);
    wrap(div().flex().flex_col().font_family(sans()).child(stack).child(rows).children(model.map(|m| div().mt(u(10.0)).child(rich(&tp("profile.stats.mostUsedModel", &[("model", &m)]), 12.0).text_color(c("txt3"))))))
}

fn opt_model(data: &Value) -> Option<String> {
    common::opt(data, "model")
}

// ---------- tokens ----------

fn tool_label(id: &str) -> String {
    match id {
        "claude" => "Claude".into(),
        "codex" => "Codex".into(),
        "antigravity" => "Antigravity".into(),
        "cursor" => "Cursor".into(),
        _ => id.chars().next().map(|f| f.to_uppercase().collect::<String>() + &id[f.len_utf8()..]).unwrap_or_default(),
    }
}

fn tk_bar(share: f64, rc: Hsla) -> Div {
    div().flex_1().h(px(6.0)).rounded(u(3.0)).bg(white().opacity(0.07)).child(div().h_full().w(relative(share.clamp(0.01, 1.0) as f32)).rounded(u(3.0)).bg(rc.opacity(0.8)))
}

/// TOKENS: this week and ever, then by AI and model. None when there is nothing to show; `loading` draws the skeleton.
pub fn tokens_box(tok: Option<&Value>, loading: bool, rc: Hsla) -> Option<Div> {
    let head = div().flex().items_baseline().gap(u(8.0)).child(div().text_color(c("accent")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0)).child(t("profile.tokens.title"))).child(div().text_color(c("txt3")).text_size(u(13.0)).font_family(sans()).child(t("profile.tokens.sub")));
    let Some(tok) = tok.filter(|t| !b(t, "hidden") && t.get("error").is_none() && t.get("week").is_some()) else {
        if !loading {
            return None;
        }
        let skel = |w: f32, h: f32| div().w(u(w)).h(u(h)).bg(ca("accent", 0.1)).rounded(u(3.0));
        return Some(boxed(rc).px(u(20.0)).py(u(14.0)).gap(u(14.0)).child(head).child(div().flex().gap(u(24.0)).children((0..4).map(|_| div().flex().flex_col().gap(u(6.0)).child(skel(72.0, 10.0)).child(skel(88.0, 20.0))))));
    };
    let week = &tok["week"];
    let all_t = tok.get("all").map(|a| n(a, "tokens")).unwrap_or(0.0);
    let tools: Vec<&Value> = list(tok, "tools").iter().filter(|x| n(x, "tokens") > 0.0).collect();
    if n(week, "tokens") == 0.0 && all_t == 0.0 && tools.is_empty() {
        return None;
    }
    let total = n(week, "tokens").max(1.0);
    let stat = |lb: String, v: String| div().flex().flex_col().gap(u(2.0)).child(label(lb)).child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(u(15.0)).child(v));
    let stats = div().grid().grid_cols(2).gap(u(12.0)).child(stat(t("profile.thisWeek"), common::tokens(n(week, "tokens")))).child(stat(t("profile.allTime"), common::tokens(all_t))).child(stat(t("profile.tokens.cacheReads"), common::tokens(n(week, "cache_read")))).child(stat(t("profile.tokens.reasoning"), common::tokens(n(week, "reasoning"))));
    let mut rows = div().flex().flex_col().gap(u(6.0));
    for tool in tools {
        let tw = n(tool, "tokens") / total;
        rows = rows.child(div().flex().items_center().gap(u(8.0)).child(div().w(u(80.0)).flex_none().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(tool_label(&s(tool, "tool")))).child(tk_bar(tw, rc)).child(div().w(u(48.0)).text_right().text_color(c("txt2")).child(common::tokens(n(tool, "tokens")))));
        for m in list(tool, "models").iter().filter(|m| n(m, "tokens") > 0.0) {
            let mw = n(m, "tokens") / total;
            rows = rows.child(div().flex().items_center().gap(u(8.0)).pl(u(16.0)).text_size(u(12.0)).child(div().w(u(100.0)).flex_none().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(c("txt2")).font_family(mono()).child(s(m, "model"))).child(tk_bar(mw, rc.opacity(0.7))).child(div().w(u(48.0)).text_right().text_color(c("txt3")).child(common::tokens(n(m, "tokens")))));
            let efforts: Vec<&Value> = list(m, "efforts").iter().filter(|e| n(e, "tokens") > 0.0 && !s(e, "effort").is_empty() && s(e, "effort") != "none").collect();
            if efforts.len() > 1 {
                rows = rows.child(div().flex().flex_wrap().gap(u(4.0)).ml(u(28.0)).text_size(u(11.0)).text_color(c("txt3")).children(efforts.iter().map(|e| div().child(format!("{} {}", s(e, "effort"), common::tokens(n(e, "tokens")))))));
            }
        }
    }
    Some(boxed(rc).px(u(20.0)).py(u(14.0)).gap(u(14.0)).font_family(sans()).text_size(u(13.0)).child(head).child(div().flex().gap(u(24.0)).child(div().flex_1().child(stats)).child(div().flex_1().child(rows))))
}

// ---------- How XP and ranks work ----------

/// Folded; `open` is its state.
pub fn how_xp(level: i64, goal: i64, open: bool, toggle: impl Fn(&mut Window, &mut App) + 'static) -> Div {
    let head = div()
        .id("how-xp")
        .flex()
        .items_center()
        .gap(u(8.0))
        .min_h(u(28.0))
        .cursor_pointer()
        .text_color(c("txt2"))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.text_color(c("hi")))
        .aria_label(t("profile.how.title"))
        .on_click(move |_, window, cx| toggle(window, cx))
        .child(div().text_color(c("accent")).child(if open { "▾" } else { "▸" }))
        .child(t("profile.how.title"));
    let mut col = div().flex().flex_col().pt(u(4.0)).font_family(sans()).text_size(u(13.0)).child(head);
    if open {
        let ranks = div().flex().flex_col().gap(u(2.0)).children(xp::RANKS.iter().map(|k| {
            let state = if level > k.to { 0 } else if level >= k.from { 1 } else { 2 };
            let color: Hsla = rgb(((k.color.0 as u32) << 16) | ((k.color.1 as u32) << 8) | k.color.2 as u32).into();
            div()
                .flex()
                .items_center()
                .gap(u(10.0))
                .h(u(28.0))
                .px(u(8.0))
                .rounded(u(3.0))
                .when(state == 1, |d| d.bg(color.opacity(0.14)))
                .child(div().size(u(8.0)).rounded_full().bg(if state == 2 { color.opacity(0.35) } else { color }))
                .child(div().w(u(120.0)).text_color(if state == 2 { c("txt3") } else { color }).font_weight(FontWeight::SEMIBOLD).child(k.name()))
                .child(div().flex_1().text_color(c("txt3")).child(tp("profile.how.levels", &[("from", &k.from.to_string()), ("to", &k.to.to_string())])))
                .child(div().text_color(c("hi")).child(match state { 0 => "✓".to_owned(), 1 => t("profile.how.you"), _ => String::new() }))
        }));
        let rule = |text: String| div().flex().gap(u(8.0)).child(div().text_color(c("accent")).child("•")).child(div().flex_1().text_color(c("txt2")).child(text));
        let rules = div()
            .flex()
            .flex_col()
            .gap(u(6.0))
            .child(rule(t("profile.how.r1")))
            .child(rule(t("profile.how.r2")))
            .child(rule(t("profile.how.r3")))
            .child(rule(tp("profile.how.r4", &[("goal", &goal.to_string())])))
            .child(rule(t("profile.how.r5")));
        col = col.child(div().flex().gap(u(32.0)).mt(u(16.0)).child(div().flex_1().flex().flex_col().gap(u(12.0)).child(heading(t("profile.how.ranks"), None)).child(ranks)).child(div().flex_1().flex().flex_col().gap(u(12.0)).child(heading("XP", None)).child(rules)));
    }
    col
}

/// UP NEXT (profile-stats.js `next`): the badges nearest their first tier, as three small rows with a bar. `mine` is your
/// badges answer; nothing while it is unknown or you are signed out. On Fire, Week of Work, Veteran and Founder are left out.
pub fn up_next(mine: Option<&Value>, rc: Hsla, narrow: bool, cx: &mut App) -> Option<Div> {
    let m = mine?;
    if m.get("signedIn").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    const NOT_NEXT: [&str; 4] = ["fire", "week", "tenure", "founder"];
    let mut list: Vec<(&Value, f64)> = list(m, "badges")
        .iter()
        .filter(|bd| {
            let id = s(bd, "id");
            let tiers = int(bd, "tiers");
            let tiered = bd.get("tiered").and_then(Value::as_bool).unwrap_or(tiers > 1);
            let top = bd.get("top").and_then(Value::as_bool).unwrap_or(int(bd, "tier") >= tiers);
            bd.get("progress").is_some_and(|p| p.is_object()) && int(bd, "tier") == 0 && !top && !NOT_NEXT.contains(&id.as_str()) && (tiered || n(&bd["progress"], "next") != 1.0)
        })
        .map(|bd| {
            let pr = &bd["progress"];
            (bd, (n(pr, "value") / n(pr, "next").max(1e-9)).clamp(0.0, 1.0))
        })
        .collect();
    list.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then((n(&a.0["progress"], "next") - n(&a.0["progress"], "value")).partial_cmp(&(n(&b.0["progress"], "next") - n(&b.0["progress"], "value"))).unwrap_or(std::cmp::Ordering::Equal)));
    list.truncate(3);
    let head = label(t("profile.stats.upNext"));
    if list.is_empty() {
        return Some(div().flex().flex_col().gap(u(6.0)).mb(u(18.0)).child(head).child(div().text_color(c("txt3")).text_size(u(13.0)).child(t("profile.stats.noNext"))));
    }
    let rows = list.into_iter().map(|(bd, pct)| {
        let id = s(bd, "id");
        let tier = int(bd, "tier");
        let tiered = bd.get("tiered").and_then(Value::as_bool).unwrap_or(int(bd, "tiers") > 1);
        let q = crate::badge_art::glow(&id, tier + 1);
        let name = crate::badge_art::name(&id, &s(bd, "name"), cx);
        let tname = crate::badge_art::tier_name(&id, tier + 1, Some(tiered), cx);
        let how = crate::badge_art::how(&id, &s(bd, "how"));
        let amount = crate::badges::amount(&bd["progress"]);
        div()
            .id(SharedString::from(format!("ps-nx-{id}")))
            .flex()
            .items_center()
            .gap(u(12.0))
            .flex_1()
            .min_w_0()
            .tooltip(orbiterm_ui::tip(how))
            .child(crate::badge_art::art_view(&id, tier + 1, 32.0 / 12.5, true, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(u(6.0))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(u(8.0))
                            .text_size(u(13.0))
                            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(c("txt2")).child(div().flex().gap(u(4.0)).child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(name)).when(!tname.is_empty(), |d| d.child(format!("· {tname}")))))
                            .child(div().flex_none().text_color(c("txt2")).text_size(u(12.0)).child(amount)),
                    )
                    .child(div().h(u(6.0)).w_full().rounded(u(3.0)).bg(q.opacity(0.16)).child(div().h_full().w(relative(pct as f32)).rounded(u(3.0)).bg(q))),
            )
    });
    let _ = rc;
    Some(div().flex().flex_col().gap(u(12.0)).mb(u(18.0)).child(head).child(div().flex().when(narrow, |d| d.flex_col()).gap(u(12.0)).gap_x(u(28.0)).children(rows)))
}
