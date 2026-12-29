//! The profile's numbers (profile-stats.js, profile.css): the hours box (the strip of four, the weeks in bars, the records),
//! MOST USED AI, the tokens box and "How XP and ranks work". All are plain functions: the page holds the data.

mod ranks;
mod weeks;

pub use ranks::how_xp;

use crate::common::{self, b, int, list, n, s, sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{dates, t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::motion::ms;
use orbiterm_ui::{c, ca, fmt, mono, sysmono, tip};
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;

const H: i64 = 3600;
const WEEKS: usize = 5;
const GOOD_DAY: i64 = 30 * 60;
const FIRE: i64 = 5 * H;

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
        .children(note.map(|n| div().min_w_0().text_color(c("txt3")).text_size(u(12.0)).line_height(u(14.0)).font_family(sans()).child(n)))
        .h(u(15.0))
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
    dots_apart(parts, wide, 0.0, c("dim"))
}

/// The same with `rows` between its lines and dots in this colour.
pub(crate) fn dots_apart<E: IntoElement>(parts: Vec<E>, wide: f32, rows: f32, dot: Hsla) -> Div {
    div().overflow_hidden().child(div().flex().flex_wrap().gap_y(u(rows)).ml(u(-wide)).children(parts.into_iter().map(|p| div().flex().child(div().w(u(wide)).flex().justify_center().text_color(dot).child("·")).child(div().whitespace_nowrap().child(p)))))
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

/// Four boxes side by side, two by two in a narrow box.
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
                .child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(u(22.0)).line_height(u(26.0)).font_features(common::tabular()).whitespace_nowrap().child(value))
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
            Some(data) => weeks::drawn(&self, data),
            None => {
                let body = if self.failed {
                    div().flex().items_center().justify_center().min_h(u(196.0)).text_center().text_color(c("txt3")).child(t(if self.is_self { "profile.stats.waitYour" } else { "profile.stats.waitTheir" }))
                } else {
                    div().flex().items_end().gap(u(16.0)).h(u(196.0)).pb(u(72.0)).children([48.0, 72.0, 60.0, 88.0, 64.0].map(|p| div().flex_1().h(relative(p / 100.0)).bg(ca("accent", 0.08)).rounded(u(3.0))))
                };
                (t(if self.is_self { "profile.stats.yourWeeks" } else { "profile.stats.weeks.title" }), body)
            }
        };
        let dim = |id: &'static str, d: Div| d.id(id).opacity(if self.dim { 0.42 } else { 1.0 }).transition(ms(200).calm());
        boxed(self.rc)
            .relative()
            .font_family(sans())
            .text_size(u(13.0))
            .line_height(u(18.0))
            .child(common::measure(self.width))
            .children(strip.map(|s| dim("strip", s)))
            .child(div().px(u(20.0)).py(u(14.0)).child(div().flex().items_center().gap(u(8.0)).mb(u(8.0)).child(heading(title, Some(t("profile.stats.hoursADay"))).flex_1()).children(who)).child(dim("body", body)))
    }
}

/// A line whose `<b>` parts stand out, their digits all as wide as each other.
fn figures(html: &str) -> Div {
    div().flex().whitespace_nowrap().children(html.split("<b>").enumerate().flat_map(|(i, part)| {
        let (strong, rest) = part.split_once("</b>").filter(|_| i > 0).unwrap_or(("", part));
        let bold = (!strong.is_empty()).then(|| div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).font_features(common::tabular()).child(strong.to_owned()));
        [bold, (!rest.is_empty()).then(|| div().child(rest.to_owned()))].into_iter().flatten()
    }))
}

/// One line under the chart: the active days, the daily average, the best week, the busiest day.
fn records(seconds: &[Option<i64>], data: &Value, is_self: bool) -> Div {
    let active: Vec<i64> = seconds.iter().flatten().copied().filter(|s| *s >= GOOD_DAY).collect();
    let mut parts: Vec<Stateful<Div>> = Vec::new();
    let mut part = |html: String| {
        let id = parts.len();
        parts.push(div().id(("ps-rec", id)).child(figures(&html)));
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
        part(tp("profile.stats.busiest", &[("day", dates::weekday(top))]));
        let joined = s(data, "joined");
        let span = if !joined.is_empty() && joined > add_days(&s(&data["days"], "end"), -56) { if is_self { "profile.stats.sinceYouJoined" } else { "profile.stats.sinceTheyJoined" } } else { "profile.stats.last8Weeks" };
        let said = tp("profile.stats.busiestTip", &[("dur", &dur(most)), ("day", dates::weekday(top)), ("span", &t(span))]);
        if let Some(last) = parts.pop() {
            parts.push(last.tooltip(tip(said)));
        }
    }
    let body = if parts.is_empty() { div().child(t(if is_self { "profile.stats.recordsSelf" } else { "profile.stats.recordsNone" })) } else { dots_apart(parts, 21.0, 4.0, c("dim")) };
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
    let wrap = |inner: Div| div().flex().flex_col().gap(u(12.0)).font_family(sans()).child(div().flex().flex_wrap().items_center().justify_between().gap_x(u(8.0)).gap_y(u(4.0)).child(head).children(who.map(|w| div().ml_auto().child(w)))).child(inner.opacity(if dim { 0.42 } else { 1.0 }).transition(ms(200).calm()));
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
    let stack = div().flex().gap(px(2.0)).h(u(10.0)).mb(u(12.0)).children(items.iter().map(|(a, s)| {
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
            .font_features(common::tabular())
            .child(div().w(u(44.0)).text_right().text_color(c("hi")).child(pct_text(pct[i])))
            .child(div().flex_none().w(u(56.0)).text_right().text_color(c("txt3")).child(xp::hours(*s as i64)))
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
    let frame = |body: Div| boxed(rc).px(u(20.0)).py(u(14.0)).gap(u(14.0)).font_family(sans()).text_size(u(13.0)).line_height(u(18.0)).child(head).child(body.opacity(if dim { 0.42 } else { 1.0 }).transition(ms(200).calm()));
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
    let head = label(t("profile.stats.upNext")).text_color(c("txt2"));
    // Beside the three when there is room, over them when not.
    let (beside, stacked) = (wide > 820.0, wide <= 520.0);
    let root = div().flex().mb(u(18.0)).map(|d| if beside { d.items_center().gap(u(28.0)) } else { d.flex_col().gap(u(12.0)) });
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
                                // The name and its tier stay whole: without room beside them the amount goes under them.
                                .flex()
                                .flex_wrap()
                                .items_baseline()
                                .gap_x(u(8.0))
                                .text_size(u(13.0))
                                .line_height(u(18.0))
                                .child(div().min_w_0().whitespace_nowrap().text_color(c("txt2")).child(StyledText::new(text).with_highlights([(bold, HighlightStyle { color: Some(c("hi")), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() })])))
                                .child(div().ml_auto().flex_none().whitespace_nowrap().text_color(c("txt2")).text_size(u(12.0)).font_features(common::tabular()).child(crate::badges::amount(&bd["progress"]))),
                        )
                        .child(div().h(u(6.0)).w_full().rounded(u(3.0)).bg(q.opacity(0.16)).child(div().h_full().w(relative(pct as f32)).rounded(u(3.0)).bg(q))),
                )
        })
        .collect();
    Some(root.child(head).child(div().flex_1().min_w_0().grid().grid_cols(if stacked { 1 } else { 3 }).gap_x(u(if beside { 28.0 } else { 20.0 })).gap_y(u(12.0)).children(rows)))
}

/// "most used model: <b>name</b>": the name in the monospace, a step lighter than the words.
fn model_line(text: &str) -> Div {
    let (head, rest) = text.split_once("<b>").unwrap_or((text, ""));
    let (name, tail) = rest.split_once("</b>").unwrap_or((rest, ""));
    div().flex().flex_wrap().child(head.to_owned()).child(div().text_color(c("txt2")).font_family(sysmono()).font_weight(FontWeight::MEDIUM).child(name.to_owned())).child(tail.to_owned())
}
