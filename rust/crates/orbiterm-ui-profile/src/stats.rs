//! The profile's numbers (profile-stats.js, profile.css): the hours box (the strip of four, the weeks in bars, the records),
//! MOST USED AI, the tokens box and "How XP and ranks work". All are plain functions: the page holds the data.

use crate::common::{self, b, int, list, n, s, sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::{c, ca, fmt, mono, tip};
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;

const H: i64 = 3600;
const WEEKS: usize = 5;
const GOOD_DAY: i64 = 30 * 60;
const FIRE: i64 = 5 * H;
const FLAME_ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 12"><path fill="#000" d="M5 0c.4 2.2 3.8 3.6 3.8 7.2A3.8 3.8 0 0 1 1.2 7.2c0-1.6.8-2.6 1.6-3.2-.1 1.2.4 2 1.1 2.4C3.6 4.2 4.2 2 5 0z"/></svg>"##;

/// A small capital label of a part ("TODAY", "THIS WEEK").
pub fn label(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    orbiterm_ui::shape::spaced(&text, 0.16, u(11.0)).text_color(c("txt3")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(u(14.0))
}

/// A part's heading (`.pp-h`, `.ps-ch`): the accent, bold, small, with a quiet note after it.
pub fn heading(text: impl Into<SharedString>, note: Option<String>) -> Div {
    div()
        .flex()
        .items_baseline()
        .gap(u(8.0))
        .child({
            let text: SharedString = text.into();
            orbiterm_ui::shape::spaced(&text, 0.16, u(11.0)).text_color(c("accent")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(u(14.0))
        })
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

fn dow(i: usize) -> &'static str {
    const EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    const TR: [&str; 7] = ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"];
    if common::lang() == "tr" { TR[i] } else { EN[i] }
}

/// "Fri 5 Nov"
fn dated(day: &str) -> String {
    let Some(d) = day_ms(day) else { return String::new() };
    let noon = d.and_hms_opt(12, 0, 0).and_then(|d| d.and_local_timezone(chrono::Local).single());
    format!("{} {}", noon.map(|n| fmt::weekday(n.timestamp_millis() as f64)).unwrap_or_default(), fmt::day(d))
}

fn range(from: &str, to: &str) -> String {
    day_ms(from).zip(day_ms(to)).map(|(a, b)| fmt::range(a, b)).unwrap_or_default()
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

/// Parts joined by a dot, each kept whole. Every line's first dot hangs out on the left, where it is cut off.
pub(crate) fn dots<E: IntoElement>(parts: Vec<E>, wide: f32) -> Div {
    dots_apart(parts, wide, 0.0)
}

pub(crate) fn dots_apart<E: IntoElement>(parts: Vec<E>, wide: f32, rows: f32) -> Div {
    div().overflow_hidden().child(div().flex().flex_wrap().gap_y(u(rows)).ml(u(-wide)).children(parts.into_iter().map(|p| div().flex().child(div().w(u(wide)).flex().justify_center().text_color(c("dim")).child("·")).child(div().whitespace_nowrap().child(p)))))
}

/// Where the hours box stands: its width decides which numbers and lines have room.
pub struct Hours<'a> {
    /// The xp-like object (yours: from the app's state; theirs: the profile's `strip`).
    pub x: Option<&'a Value>,
    /// The profile answer (days, records, weekdays, joined); none while it loads or when it `failed`.
    pub data: Option<&'a Value>,
    pub failed: bool,
    pub is_self: bool,
    pub rc: Hsla,
    pub width: &'a Rc<Cell<f32>>,
    /// Who sees these hours, at the end of the heading's line.
    pub who: Option<AnyElement>,
    /// Only you see them: the content is dimmed.
    pub dim: bool,
}

fn skeleton(w: f32, h: f32) -> Div {
    div().w(u(w)).h(u(h)).bg(ca("accent", 0.1)).rounded(u(3.0))
}

/// Four boxes side by side, two by two in a narrow box.
/// A 1 px dashed line (CSS's `border-top: 1px dashed`: dashes 2.5 px long with gaps as long), as wide as its box.
fn dashes(color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let step = px(2.5);
            let mut x = px(0.0);
            while x < b.size.width {
                let wide = step.min(b.size.width - x);
                window.paint_quad(fill(Bounds::new(point(b.left() + x, b.top()), size(wide, b.size.height)), color));
                x += step * 2.0;
            }
        },
    )
    .size_full()
}

fn four(cells: [Div; 4], rc: Hsla, wide: f32) -> Div {
    let narrow = wide <= 520.0;
    let edge = rc.opacity(0.2);
    div().grid().grid_cols(if narrow { 2 } else { 4 }).border_b_1().border_color(edge).children(cells.into_iter().enumerate().map(|(i, cell)| {
        cell.flex()
            .flex_col()
            .gap(u(2.0))
            .min_w_0()
            .overflow_hidden()
            .border_color(edge)
            .when(i > 0 && !(narrow && i == 2), |d| d.border_l_1())
            .when(narrow && i > 1, |d| d.border_t_1())
            .map(|d| if wide <= 760.0 { d.px(u(16.0)).py(u(12.0)) } else { d.px(u(20.0)).pt(u(14.0)).pb(u(12.0)) })
    }))
}

impl Hours<'_> {
    fn wide(&self) -> f32 {
        self.width.get()
    }

    /// TODAY, THIS WEEK, STREAK, TOTAL, a line under each.
    fn strip(&self, x: &Value) -> Div {
        let short = self.wide() <= 760.0;
        let line = |long: &str, alt: &str| t(if short { alt } else { long });
        let goal = if int(x, "goal") > 0 { int(x, "goal") } else { 3 };
        let days = int(x, "week");
        let (week, week_note) = if days >= goal {
            (plural("profile.stats.days", days), div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(line("profile.stats.goalReached", "profile.stats.goalShort")))
        } else {
            (tp("profile.stats.ofDays", &[("n", &days.to_string()), ("goal", &goal.to_string())]), div().child(t("profile.stats.minPerDay")))
        };
        let today = if !self.is_self {
            div().child(tp("profile.stats.last24", &[("dur", &dur(int(x, "last24")))]))
        } else if s(x, "full") == "day" {
            div().child(line("profile.stats.dayFull", "profile.stats.dayFullShort"))
        } else if s(x, "full") == "week" {
            div().child(line("profile.stats.weekFull", "profile.stats.weekFullShort"))
        } else if int(x, "rested") > 0 {
            div().child(tp(if short { "profile.stats.restedShort" } else { "profile.stats.rested" }, &[("dur", &dur(int(x, "rested")))]))
        } else if int(x, "today") >= 8 * H {
            dots(vec![line("profile.stats.halfXp", "profile.stats.halfXpShort"), t("profile.stats.breakNow")], 17.0)
        } else {
            div().child(line("profile.stats.doubleTomorrow", "profile.stats.doubleTomorrowShort"))
        };
        let longest = self.data.and_then(|d| d.get("records")).map_or(0, |r| int(r, "streak").max(int(x, "streak")));
        let mut streak = vec![if self.is_self && int(x, "bonus") > 0 { format!("+{}% XP", int(x, "bonus")) } else { tp("profile.stats.daysAWeek", &[("n", &goal.to_string())]) }];
        if longest > 0 {
            streak.push(tp("profile.stats.longest", &[("weeks", &plural("profile.stats.weeks", longest))]));
        }
        let cell = |name: String, value: String, note: Div| {
            div()
                .child(orbiterm_ui::shape::spaced(&name, 0.16, u(11.0)).text_color(c("txt3")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(u(14.0)))
                .child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(u(22.0)).line_height(u(26.0)).whitespace_nowrap().child(value))
                .child(note.text_size(u(13.0)).line_height(u(18.0)))
        };
        let quiet = |d: Div| div().text_color(c("txt3")).child(d);
        four(
            [
                cell(t("profile.stats.today"), dur(int(x, "today")), quiet(today)),
                cell(t("profile.thisWeek"), week, quiet(week_note)),
                cell(t("profile.stats.streak"), plural("profile.stats.weeks", int(x, "streak")), quiet(dots(streak, 17.0))),
                cell(t("profile.stats.total"), xp::hours(int(x, "total")), quiet(div().child(format!("{} XP", xp::num(int(x, "xp")))))),
            ],
            self.rc,
            self.wide(),
        )
        .font_family(sans())
    }

    /// The hours box: the strip and the weeks day by day.
    pub fn draw(mut self) -> Div {
        let who = self.who.take();
        let data = self.data.filter(|d| d.get("days").is_some_and(|d| d.get("seconds").is_some()));
        let strip = match self.x {
            Some(x) => Some(self.strip(x)),
            None if self.failed || data.is_some() => None,
            None => Some(four(std::array::from_fn(|_| div().child(skeleton(56.0, 10.0).my(u(2.0))).child(skeleton(80.0, 22.0).my(u(2.0))).child(skeleton(104.0, 10.0).my(u(4.0)))), self.rc, self.wide())),
        };
        let (title, body) = match data {
            Some(data) => self.weeks(data),
            None => {
                let body = if self.failed {
                    div().flex().items_center().justify_center().min_h(u(196.0)).text_center().text_color(c("txt3")).child(t(if self.is_self { "profile.stats.waitYour" } else { "profile.stats.waitTheir" }))
                } else {
                    div().flex().items_end().gap(u(16.0)).h(u(196.0)).pb(u(72.0)).children([48.0, 72.0, 60.0, 88.0, 64.0].map(|p| div().flex_1().h(relative(p / 100.0)).bg(ca("accent", 0.08)).rounded(u(3.0))))
                };
                (t(if self.is_self { "profile.stats.yourWeeks" } else { "profile.stats.weeks.title" }), body)
            }
        };
        let dim = |d: Div| d.when(self.dim, |d| d.opacity(0.42));
        boxed(self.rc)
            .relative()
            .font_family(sans())
            .text_size(u(13.0))
            .line_height(u(18.0))
            .child(common::measure(self.width))
            .children(strip.map(dim))
            .child(div().px(u(20.0)).py(u(14.0)).child(div().flex().items_center().gap(u(8.0)).mb(u(8.0)).child(heading(title, Some(t("profile.stats.hoursADay"))).flex_1()).children(who)).child(dim(body)))
    }

    /// The heading and the chart: each week's days as bars, with the records under them.
    fn weeks(&self, data: &Value) -> (String, Div) {
        let (rc, wide) = (self.rc, self.wide());
        let d = &data["days"];
        let (start, end) = (s(d, "start"), s(d, "end"));
        let mut secs: Vec<Option<i64>> = list(d, "seconds").iter().map(|v| v.as_f64().map(|f| f as i64)).collect();
        let today_at = match (day_ms(&start), day_ms(&end)) {
            (Some(a), Some(b)) => (b - a).num_days(),
            _ => 0,
        };
        // Your own today follows your XP between two loads.
        if self.is_self && end == chrono::Local::now().format("%Y-%m-%d").to_string() && let Some(day) = usize::try_from(today_at).ok().and_then(|i| secs.get_mut(i)) {
            *day = Some(day.unwrap_or(0).max(self.x.map_or(0, |x| int(x, "today"))));
        }
        let joined = s(data, "joined");
        let joined_in = |monday: &str| !joined.is_empty() && joined.as_str() >= monday && joined <= add_days(monday, 6);
        // The first week drawn: one without work that is before they joined, or the one they joined in, isn't.
        let mut first = 0;
        while first < WEEKS - 1 {
            let week = secs.iter().skip(first * 7).take(7);
            let worked = week.clone().any(|v| v.unwrap_or(0) > 0);
            let before = week.enumerate().any(|(i, v)| v.is_none() && (first * 7 + i) as i64 <= today_at) || joined_in(&add_days(&start, first as i64 * 7));
            if worked || !before {
                break;
            }
            first += 1;
        }
        let shown_weeks = WEEKS - first;
        let goal = self.x.map(|x| int(x, "goal")).filter(|g| *g > 0).unwrap_or(3);
        let shown = secs.get(first * 7..).unwrap_or_default();
        let max = shown.iter().flatten().copied().max().unwrap_or(0).max(4 * H);
        let high = |sec: i64| (sec as f32 / max as f32 * 96.0).round();
        let lines: Vec<i64> = [4 * H, 8 * H].into_iter().filter(|s| *s <= max).collect();
        // The numbers over today and each week's top day only, once the days are too narrow for one on every bar.
        let room = wide > match shown_weeks {
            5 => 1050.0,
            4 => 850.0,
            3 => 650.0,
            2 => 455.0,
            _ => 0.0,
        };
        let flames = wide > 455.0 || shown_weeks < 4;
        let axis = div().relative().w(u(24.0)).flex_none().h(u(124.0)).children(lines.iter().map(|s| div().absolute().right_0().bottom(u(high(*s) - 7.0)).text_color(c("txt3")).text_size(u(11.0)).line_height(u(14.0)).child(tp("xp.dur.h", &[("h", &(s / H).to_string())]))));
        let mut plot = div().flex().flex_1().min_w_0().gap(u(if wide <= 650.0 { 8.0 } else { 16.0 }));
        for w in first..WEEKS {
            let monday = add_days(&start, w as i64 * 7);
            let at = |i: usize| (w * 7 + i) as i64;
            let week: Vec<Option<i64>> = (0..7).map(|i| secs.get(w * 7 + i).copied().flatten()).collect();
            let top = week.iter().flatten().copied().max().unwrap_or(0);
            // Days before they joined have nothing, not even the baseline.
            let pre = (0..7).find(|i| week[*i].is_some() || at(*i) >= today_at).unwrap_or(7);
            let slots = week.iter().enumerate().map(|(i, v)| {
                let (today, name) = (at(i) == today_at, dated(&add_days(&monday, i as i64)));
                let slot = div().id(at(i) as usize).relative().flex().flex_col().items_center().justify_end().flex_1().min_w_0().h_full();
                if at(i) > today_at {
                    return slot.child(div().size(u(3.0)).rounded_full().bg(c("txt3")).mb(u(-1.0))).tooltip(tip(format!("{name} · {}", t("profile.stats.future"))));
                }
                let Some(sec) = *v else {
                    return slot.tooltip(tip(if i < pre { format!("{name} · {}", t("profile.stats.beforeJoining")) } else { name }));
                };
                let said = format!("{} · {}", if today { t("profile.stats.todayCap") } else { name }, if sec > 0 { dur(sec) } else { t("profile.stats.noTime") });
                let slot = slot.tooltip(tip(said));
                if sec <= 0 {
                    return slot;
                }
                let numbered = room || today || sec == top;
                slot.when(sec >= FIRE && (flames || numbered), |d| d.child(div().id("five").flex_none().h(u(12.0)).aria_label(t("profile.stats.fiveHours")).child(orbiterm_ui::icon(FLAME_ICON, 0.8, c("accent-soft")))))
                    .child(div().flex_none().mb(u(2.0)).text_size(u(11.0)).line_height(u(14.0)).whitespace_nowrap().font_weight(if today { FontWeight::BOLD } else { FontWeight::MEDIUM }).text_color(c(if today { "hi" } else { "txt2" })).when(!numbered, |d| d.opacity(0.0)).child(bar_text(sec)))
                    .child({
                        let (a, b) = if today { (1.0, 0.55) } else { (0.85, 0.35) };
                        div()
                            .flex_none()
                            .w_full()
                            .max_w(u(22.0))
                            .h(u(high(sec).max(3.0)))
                            .rounded_t(u(3.0))
                            .bg(linear_gradient(180.0, linear_color_stop(rc.opacity(a), 0.0), linear_color_stop(rc.opacity(b), 1.0)))
                            .when(today, |d| d.shadow(vec![BoxShadow { color: rc.opacity(0.5), offset: point(px(0.0), px(0.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }]))
                    })
            });
            let rules = (pre < 7).then(|| {
                let left = relative(pre as f32 / 7.0);
                let rule = move |bottom: f32| div().absolute().right_0().left(left).bottom(u(bottom));
                div()
                    .absolute()
                    .inset_0()
                    .children(lines.iter().map(|s| rule(high(*s)).h(px(1.0)).child(dashes(ca("accent", 0.24)))))
                    .child(rule(0.0).h(px(1.0)).bg(rc.opacity(0.35)))
            });
            let letters = div().flex().gap(u(4.0)).mt(u(4.0)).text_size(u(11.0)).line_height(u(14.0)).children((0..7).map(|i| {
                let today = at(i) == today_at;
                div().flex_1().min_w_0().flex().justify_center().text_color(c(if today { "hi" } else { "txt3" })).when(today, |d| d.font_weight(FontWeight::BOLD)).child(letter(i))
            }));
            let now = div().flex().gap(u(4.0)).h(u(14.0)).text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(10.0)).line_height(u(14.0)).children((0..7).map(|i| div().flex_1().min_w_0().flex().justify_center().whitespace_nowrap().when(at(i) == today_at, |d| d.child(t("xp.today")))));
            let joined_here = joined_in(&monday) && joined != monday;
            let name = if w == WEEKS - 1 { t("profile.stats.thisWeekLower") } else if joined_here { tp("profile.stats.joinedOn", &[("date", &short(&joined))]) } else { short(&monday) };
            let total: i64 = week.iter().flatten().sum();
            let good = week.iter().flatten().filter(|s| **s >= GOOD_DAY).count() as i64;
            let sum = if week.iter().all(Option::is_none) {
                String::new()
            } else if good >= goal {
                format!("{} · <b>{}</b>", week_text(total), t("profile.stats.goalMark"))
            } else if joined_here {
                week_text(total)
            } else {
                format!("{} · {}", week_text(total), tp("profile.stats.ofDays", &[("n", &good.to_string()), ("goal", &goal.to_string())]))
            };
            plot = plot.child(
                div().id(("ps-wk", w)).flex().flex_col().flex_1().min_w_0().child(div().relative().flex().gap(u(4.0)).h(u(124.0)).children(rules).children(slots)).child(letters).child(now).child(
                    div()
                        .flex()
                        .flex_col()
                        .mt(u(2.0))
                        .pl(u(4.0))
                        .text_size(u(12.0))
                        .line_height(u(16.0))
                        .child(orbiterm_ui::one_line(name).text_color(c("txt2")).font_weight(FontWeight::SEMIBOLD))
                        .child(div().h(u(16.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(c("txt3")).child(common::rich(&sum, FontWeight::SEMIBOLD))),
                ),
            );
        }
        let title = if shown_weeks == 1 { t("profile.thisWeek") } else { tp("profile.stats.lastWeeks", &[("n", &shown_weeks.to_string())]) };
        (title, div().child(div().flex().gap(u(8.0)).child(axis).child(plot)).child(records(shown, data, self.is_self)))
    }
}

/// One line under the chart: the active days, the daily average, the best week, the busiest day.
fn records(seconds: &[Option<i64>], data: &Value, is_self: bool) -> Div {
    let active: Vec<i64> = seconds.iter().flatten().copied().filter(|s| *s >= GOOD_DAY).collect();
    let mut parts: Vec<Stateful<Div>> = Vec::new();
    let mut part = |html: String| {
        let id = parts.len();
        parts.push(div().id(("ps-rec", id)).child(common::rich(&html, FontWeight::SEMIBOLD)));
    };
    if !active.is_empty() {
        part(plural("profile.stats.activeDays", active.len() as i64));
        part(tp("profile.stats.avgDay", &[("dur", &dur(active.iter().sum::<i64>() / active.len() as i64))]));
    }
    if let Some(best) = data.get("records").and_then(|r| r.get("bestWeek")).filter(|b| b.get("seconds").is_some()) {
        let from = s(best, "start");
        part(tp("profile.stats.bestWeek", &[("dur", &dur(int(best, "seconds"))), ("range", &range(&from, &add_days(&from, 6)))]));
    }
    let weekdays: Vec<i64> = list(data, "weekdays").iter().take(7).map(|v| v.as_f64().unwrap_or(0.0) as i64).collect();
    let most = weekdays.iter().copied().max().unwrap_or(0);
    if let Some(top) = weekdays.iter().position(|v| *v == most).filter(|_| most > 0) {
        part(tp("profile.stats.busiest", &[("day", dow(top))]));
        let joined = s(data, "joined");
        let span = if !joined.is_empty() && joined > add_days(&s(&data["days"], "end"), -56) { if is_self { "profile.stats.sinceYouJoined" } else { "profile.stats.sinceTheyJoined" } } else { "profile.stats.last8Weeks" };
        let said = tp("profile.stats.busiestTip", &[("dur", &dur(most)), ("day", dow(top)), ("span", &t(span))]);
        if let Some(last) = parts.pop() {
            parts.push(last.tooltip(tip(said)));
        }
    }
    let body = if parts.is_empty() { div().child(t(if is_self { "profile.stats.recordsSelf" } else { "profile.stats.recordsNone" })) } else { dots_apart(parts, 21.0, 4.0) };
    div().mt(u(10.0)).pt(u(10.0)).border_t_1().border_color(orbiterm_ui::hair()).text_color(c("txt2")).child(body)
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

/// MOST USED AI for the identity card. `who`: who sees it, at the end of the heading's line; `dim`: only you do.
pub fn ai_block(data: Option<&Value>, failed: bool, is_self: bool, who: Option<AnyElement>, dim: bool) -> Div {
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
    let wrap = |inner: Div| div().flex().flex_col().gap(u(12.0)).font_family(sans()).child(div().flex().flex_wrap().items_center().justify_between().gap_x(u(8.0)).gap_y(u(4.0)).child(head).children(who.map(|w| div().ml_auto().child(w)))).child(inner.when(dim, |d| d.opacity(0.42)));
    let empty = |text: String| div().text_color(c("txt3")).text_size(u(13.0)).line_height(u(18.0)).child(text);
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
    let stack = div().flex().gap(px(2.0)).h(u(10.0)).mb(u(10.0)).children(items.iter().map(|(a, s)| {
        div().id(AIS[*a].0).h_full().min_w(px(3.0)).rounded(u(3.0)).bg(c(AIS[*a].2)).w(relative((*s / sum) as f32)).tooltip(tip(format!("{} · {}", AIS[*a].1, xp::hours(*s as i64))))
    }));
    let rows = div().flex().flex_col().gap(u(6.0)).children(items.iter().enumerate().map(|(i, (a, s))| {
        div()
            .flex()
            .items_center()
            .gap(u(10.0))
            .text_size(u(13.0))
            .line_height(u(18.0))
            .child(div().size(u(10.0)).rounded(u(2.0)).bg(c(AIS[*a].2)).flex_none())
            .child(orbiterm_ui::one_line(AIS[*a].1).flex_1().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD))
            .child(div().w(u(44.0)).text_right().text_color(c("hi")).child(pct_text(pct[i])))
            .child(div().min_w(u(56.0)).whitespace_nowrap().text_right().text_color(c("txt3")).child(xp::hours(*s as i64)))
    }));
    let model = common::opt(data, "model").map(|m| div().mt(u(10.0)).text_size(u(12.0)).line_height(u(16.0)).text_color(c("txt3")).child(model_line(&tp("profile.stats.mostUsedModel", &[("model", &m)]))));
    wrap(div().flex().flex_col().child(stack).child(rows).children(model))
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
/// `narrow`: the numbers stand over the list.
pub fn tokens_box(tok: Option<&Value>, loading: bool, rc: Hsla, narrow: bool, who: Option<AnyElement>, dim: bool) -> Option<Div> {
    let head = div().flex().items_center().gap(u(8.0)).child(heading(t("profile.tokens.title"), Some(t("profile.tokens.sub"))).flex_1().min_w_0()).children(who);
    let frame = |body: Div| boxed(rc).px(u(20.0)).py(u(14.0)).gap(u(14.0)).font_family(sans()).text_size(u(13.0)).line_height(u(18.0)).child(head).child(body.when(dim, |d| d.opacity(0.42)));
    let two = |a: Div, b: Div| div().flex().map(|d| if narrow { d.flex_col().gap(u(16.0)) } else { d.gap(u(28.0)) }).child(if narrow { a } else { a.flex_1().min_w_0() }).child(if narrow { b } else { b.flex_1().min_w_0() });
    let Some(tok) = tok.filter(|t| !b(t, "hidden") && t.get("error").is_none() && t.get("week").is_some()) else {
        if !loading {
            return None;
        }
        let stats = div().grid().grid_cols(2).gap(u(12.0)).children((0..4).map(|_| div().flex().flex_col().gap(u(6.0)).child(skeleton(72.0, 10.0)).child(skeleton(88.0, 18.0))));
        let rows = div().flex().flex_col().gap(u(10.0)).children([0.9, 0.7, 0.8, 0.5].map(|w| div().h(u(12.0)).w(relative(w)).bg(ca("accent", 0.08)).rounded(u(3.0))));
        return Some(frame(two(stats, rows)));
    };
    let week = &tok["week"];
    let all_t = tok.get("all").map(|a| n(a, "tokens")).unwrap_or(0.0);
    let tools: Vec<&Value> = list(tok, "tools").iter().filter(|x| n(x, "tokens") > 0.0).collect();
    if n(week, "tokens") == 0.0 && all_t == 0.0 && tools.is_empty() {
        return None;
    }
    let total = n(week, "tokens").max(1.0);
    let stat = |lb: String, v: f64| {
        let exact = orbiterm_base::i18n::grouped(v as i64);
        div().id(SharedString::from(lb.clone())).flex().flex_col().gap(u(2.0)).child(label(lb)).child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(u(15.0)).line_height(u(20.0)).child(common::tokens(v))).tooltip(tip(exact))
    };
    let stats = div().grid().grid_cols(2).gap(u(12.0)).child(stat(t("profile.thisWeek"), n(week, "tokens"))).child(stat(t("profile.allTime"), all_t)).child(stat(t("profile.tokens.cacheReads"), n(week, "cache_read"))).child(stat(t("profile.tokens.reasoning"), n(week, "reasoning")));
    let number = |v: f64| div().w(u(56.0)).flex_none().text_right().child(common::tokens(v));
    let mut rows = div().flex().flex_col().gap(u(6.0));
    for tool in tools {
        rows = rows.child(div().flex().items_center().gap(u(8.0)).child(div().w(u(88.0)).flex_none().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(tool_label(&s(tool, "tool")))).child(tk_bar(n(tool, "tokens") / total, rc)).child(number(n(tool, "tokens")).text_color(c("txt2"))));
        for m in list(tool, "models").iter().filter(|m| n(m, "tokens") > 0.0) {
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .pl(u(16.0))
                    .text_size(u(12.0))
                    .child(orbiterm_ui::one_line(s(m, "model")).w(u(150.0)).flex_none().text_color(c("txt2")))
                    .child(tk_bar(n(m, "tokens") / total, rc.opacity(0.7)))
                    .child(number(n(m, "tokens")).text_color(c("txt3"))),
            );
            let efforts: Vec<&Value> = list(m, "efforts").iter().filter(|e| n(e, "tokens") > 0.0 && !s(e, "effort").is_empty() && s(e, "effort") != "none").collect();
            if efforts.len() > 1 {
                rows = rows.child(div().flex().flex_wrap().gap_x(u(10.0)).pl(u(16.0)).text_size(u(11.0)).text_color(c("txt3")).children(efforts.iter().map(|e| div().child(format!("{} {}", s(e, "effort"), common::tokens(n(e, "tokens")))))));
            }
        }
    }
    Some(frame(two(stats, rows)))
}

// ---------- How XP and ranks work ----------

/// Folded; `open` is its state.
pub fn how_xp(level: i64, goal: i64, open: bool, narrow: bool, toggle: impl Fn(&mut Window, &mut App) + 'static) -> Div {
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
        .role(Role::Button)
        .tab_index(0)
        .focus_visible(|s| s.text_color(c("hi")))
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
        let rule = |text: String| div().flex().gap(u(8.0)).line_height(u(20.0)).child(div().text_color(c("accent")).child("•")).child(div().flex_1().text_color(c("txt2")).child(text));
        let rules = div()
            .flex()
            .flex_col()
            .gap(u(6.0))
            .child(rule(t("profile.how.r1")))
            .child(rule(t("profile.how.r2")))
            .child(rule(t("profile.how.r3")))
            .child(rule(tp("profile.how.r4", &[("goal", &goal.to_string())])))
            .child(rule(t("profile.how.r5")));
        let part = |head: Div, body: Div| div().flex().flex_col().min_w_0().when(!narrow, |d| d.flex_1()).gap(u(12.0)).child(head).child(body);
        col = col.child(div().flex().mt(u(16.0)).map(|d| if narrow { d.flex_col().gap(u(24.0)) } else { d.gap(u(32.0)) }).child(part(heading(t("profile.how.ranks"), None), ranks)).child(part(heading("XP", None), rules)));
    }
    col
}

/// UP NEXT (profile-stats.js `next`): the badges nearest their first tier, as three small rows with a bar. `mine` is your
/// badges answer; nothing while it is unknown or you are signed out. On Fire, Week of Work, Veteran and Founder are left out.
/// `wide`: the width of the box it stands in.
pub fn up_next(mine: Option<&Value>, wide: f32, cx: &mut App) -> Option<Div> {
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
    // Beside the three when there is room, over them when not.
    let (beside, stacked) = (wide > 820.0, wide <= 520.0);
    let root = div().flex().mb(u(18.0)).map(|d| if beside { d.items_center().gap(u(20.0)) } else { d.flex_col().gap(u(10.0)) });
    let head = head.flex_none().when(beside, |d| d.w(u(88.0)));
    if list.is_empty() {
        return Some(root.child(head).child(div().text_color(c("txt3")).text_size(u(13.0)).child(t("profile.stats.noNext"))));
    }
    let rows: Vec<_> = list
        .into_iter()
        .map(|(bd, pct)| {
            let id = s(bd, "id");
            let tier = int(bd, "tier") + 1;
            let tiered = bd.get("tiered").and_then(Value::as_bool).unwrap_or(int(bd, "tiers") > 1);
            let q = crate::badge_art::glow(&id, tier);
            let name = crate::badge_art::name(&id, &s(bd, "name"), cx);
            let step = crate::badge_art::tier_name(&id, tier, Some(tiered), cx);
            let how = crate::badge_art::how(&id, &s(bd, "how"));
            let bold = 0..name.len();
            let text = if step.is_empty() { name } else { format!("{name} · {step}") };
            div()
                .id(SharedString::from(format!("ps-nx-{id}")))
                .flex()
                .items_center()
                .gap(u(12.0))
                .min_w_0()
                .tooltip(orbiterm_ui::tip(how))
                .child(crate::badge_art::art_view(&id, tier, 32.0 / 12.5, true, cx))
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
                                .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(c("txt2")).child(StyledText::new(text).with_highlights([(bold, HighlightStyle { color: Some(c("hi")), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() })])))
                                .child(div().flex_none().text_color(c("txt2")).text_size(u(12.0)).child(crate::badges::amount(&bd["progress"]))),
                        )
                        .child(div().h(u(6.0)).w_full().rounded(u(3.0)).bg(q.opacity(0.16)).child(div().h_full().w(relative(pct as f32)).rounded(u(3.0)).bg(q))),
                )
        })
        .collect();
    Some(root.child(head).child(div().flex_1().min_w_0().grid().grid_cols(if stacked { 1 } else { 3 }).gap_x(u(28.0)).gap_y(u(12.0)).children(rows)))
}

/// "most used model: <b>name</b>": the name in the monospace, a step lighter than the words.
fn model_line(text: &str) -> Div {
    let (head, rest) = text.split_once("<b>").unwrap_or((text, ""));
    let (name, tail) = rest.split_once("</b>").unwrap_or((rest, ""));
    div().flex().flex_wrap().child(head.to_owned()).child(div().text_color(c("txt2")).font_family(mono()).font_weight(FontWeight::MEDIUM).child(name.to_owned())).child(tail.to_owned())
}
