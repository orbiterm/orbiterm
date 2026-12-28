//! GitHub's contribution calendar on a profile (github-calendar.js): a box in the profile's column, the theme's accent in five
//! steps. Off until the owner turns it on from the switch on their own card; then anyone who can open their profile sees it.
//!   GET v1/screens/profile/<id|me>/github -> { login, total, from: 'YYYY-MM-DD', counts: [..], levels: [0..4], fetchedAt }
//!   PUT v1/me/profile { githubCalendar: bool }

use crate::common::{self, b as jb, int, list, opt, s as js};
use chrono::{Datelike, Duration as Days, NaiveDate};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, tp};
use orbiterm_ui::{c, ca, em, icon, online, tip};
use serde_json::Value;

const LOCK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg>"##;
const OUT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 2.5h5v5M9.5 2.5 3 9"/></svg>"##;

fn p(px: f32) -> Rems {
    em(px / 12.5)
}

#[derive(Clone)]
struct Calendar {
    login: String,
    total: i64,
    from: NaiveDate,
    counts: Vec<i64>,
    levels: Vec<i64>,
    fetched_at: Option<String>,
}

enum State {
    Wait,
    Ok(Calendar),
    Down,
    Gone,
    /// Not shown to you (it was turned off meanwhile): nothing is drawn.
    None,
}

pub struct GhCal {
    key: String,
    /// The profile answer's `{ login, on }`.
    gh: Option<Value>,
    is_self: bool,
    /// The switch as you set it, until the profile answer says so itself.
    choice: Option<bool>,
    state: State,
    /// How wide the box is drawn, to fit the weeks in it.
    width: f32,
    scroll: ScrollHandle,
    scrolled: bool,
    seeded: bool,
}

fn read(v: &Value) -> Option<Calendar> {
    let from = NaiveDate::parse_from_str(v.get("from")?.as_str()?, "%Y-%m-%d").ok()?;
    let nums = |k: &str| Some(v.get(k)?.as_array()?.iter().map(|x| x.as_i64().unwrap_or(0)).collect::<Vec<_>>());
    Some(Calendar { login: js(v, "login"), total: int(v, "total"), from, counts: nums("counts")?, levels: nums("levels")?, fetched_at: opt(v, "fetchedAt") })
}

impl GhCal {
    /// `summary`: the profile answer's `github` (`{ login, on }`), None when this viewer sees nothing.
    pub fn new(owner: &str, summary: Option<Value>, is_self: bool, cx: &mut Context<Self>) -> Self {
        let mut this = GhCal { key: owner.to_owned(), gh: summary, is_self: is_self || owner == "me", choice: None, state: State::Wait, width: 900.0, scroll: ScrollHandle::new(), scrolled: false, seeded: false };
        if this.gh.is_some() {
            this.load(cx);
        }
        this
    }

    /// With the calendar's answer in hand (a picture, a try): nothing is asked.
    pub fn with_data(owner: &str, summary: Option<Value>, is_self: bool, calendar: &Value, cx: &mut Context<Self>) -> Self {
        let mut this = GhCal { key: owner.to_owned(), gh: summary, is_self: is_self || owner == "me", choice: None, state: State::Wait, width: 900.0, scroll: ScrollHandle::new(), scrolled: false, seeded: true };
        this.state = read(calendar).map_or(State::Down, State::Ok);
        let _ = cx;
        this
    }

    /// The profile answer came again.
    /// The profile answer's `github` (`{ login, on }`), as it came.
    pub fn ingest(&mut self, summary: Value, cx: &mut Context<Self>) {
        self.set_summary(Some(summary), cx);
    }

    pub fn set_summary(&mut self, summary: Option<Value>, cx: &mut Context<Self>) {
        let had = self.gh.is_some();
        self.gh = summary;
        if !had && self.gh.is_some() {
            self.load(cx);
        }
        cx.notify();
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        if self.seeded {
            return;
        }
        let key = self.key.clone();
        let task = online::ask(cx, move |cl| cl.get::<Value>(&format!("v1/screens/profile/{key}/github")));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                match r {
                    Ok(v) => match read(&v) {
                        Some(cal) => me.state = State::Ok(cal),
                        None => me.state = State::Down,
                    },
                    // An old answer stays, quietly, unless it is not shown to you any more.
                    Err(e) => match e.message().as_str() {
                        "not_found" => me.state = State::None,
                        _ if matches!(me.state, State::Ok(_)) => {}
                        "gone" => me.state = State::Gone,
                        _ => me.state = State::Down,
                    },
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn on(&self) -> bool {
        match self.choice {
            Some(c) if self.is_self => c,
            _ => self.gh.as_ref().is_some_and(|g| jb(g, "on")),
        }
    }

    fn toggle(&mut self, on: bool, cx: &mut Context<Self>) {
        let was = self.on();
        self.choice = Some(on);
        cx.notify();
        if self.seeded {
            return;
        }
        let task = online::ask(cx, move |cl| orbiterm_cloud::profile::show_github_calendar(cl, on));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                if let Err(e) = r {
                    me.choice = Some(was);
                    orbiterm_ui::layer::toast_error(common::error_text(&e.message()), cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn contrib(n: i64) -> String {
    if n == 0 { t("profile.gh.contrib.none") } else { tp("profile.gh.contrib", &[("count", &n.to_string()), ("n", &i18n::grouped(n))]) }
}

fn short_day(d: NaiveDate) -> String {
    let ms = d.and_hms_opt(12, 0, 0).map_or(0.0, |x| x.and_utc().timestamp_millis() as f64);
    format!("{}, {}", orbiterm_ui::fmt::weekday(ms), orbiterm_ui::fmt::day(d))
}

/// "text <b>bold</b> text" as a line of text with the bold part lit.
fn rich(html: &str) -> Div {
    let mut row = div().flex().flex_wrap().items_baseline();
    let mut rest = html;
    while !rest.is_empty() {
        match rest.find("<b>") {
            Some(a) => {
                if a > 0 {
                    row = row.child(rest[..a].to_owned());
                }
                let after = &rest[a + 3..];
                let end = after.find("</b>").unwrap_or(after.len());
                row = row.child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(after[..end].to_owned()));
                rest = after.get(end + 4..).unwrap_or("");
            }
            None => {
                row = row.child(rest.to_owned());
                rest = "";
            }
        }
    }
    row
}

fn level_color(l: i64) -> Hsla {
    match l {
        1 => ca("accent", 0.3),
        2 => ca("accent", 0.55),
        3 => ca("accent", 0.82),
        4 => c("accent-soft"),
        _ => ca("accent", 0.07),
    }
}

fn key_row() -> Div {
    div()
        .flex()
        .items_center()
        .gap(p(3.0))
        .text_size(p(12.0))
        .child(div().mr(p(4.0)).child(t("profile.gh.less")))
        .children((0..5).map(|l| div().size(p(10.0)).rounded(px(2.0)).bg(level_color(l))))
        .child(div().ml(p(4.0)).child(t("profile.gh.more")))
}

impl Render for GhCal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(gh) = self.gh.clone() else { return div().into_any_element() };
        let on = self.on();
        if !self.is_self && !on {
            return div().into_any_element();
        }
        if !self.is_self && matches!(self.state, State::Down | State::Gone | State::None) {
            return div().into_any_element();
        }
        if matches!(self.state, State::None) {
            return div().into_any_element();
        }
        let this = cx.weak_entity();
        let login = match &self.state {
            State::Ok(cal) if !cal.login.is_empty() => cal.login.clone(),
            _ => js(&gh, "login"),
        };
        let who = (!login.is_empty()).then(|| {
            let url = format!("https://github.com/{login}");
            div()
                .id("gh-login")
                .flex()
                .items_center()
                .gap(p(4.0))
                .min_w_0()
                .cursor_pointer()
                .text_color(c("txt3"))
                .text_size(p(13.0))
                .font_weight(FontWeight::NORMAL)
                .hover(|s| s.text_color(c("hi")).underline())
                .aria_label(tp("profile.gh.open", &[("login", &login)]))
                .tooltip(tip(tp("profile.gh.open", &[("login", &login)])))
                .child(format!("@{login}"))
                .child(icon(OUT, 0.9, c("txt3")))
                .on_click(move |_, _, cx| cx.open_url(&url))
        });
        let vis = self.is_self.then(|| {
            let t3 = this.clone();
            div()
                .flex()
                .items_center()
                .gap(p(12.0))
                .ml_auto()
                .text_color(c("txt2"))
                .text_size(p(13.0))
                .when(!on, |d| d.child(div().flex().items_center().gap(p(6.0)).text_color(c("txt3")).child(icon(LOCK, 1.0, c("txt3"))).child(t("profile.gh.onlyYou"))))
                .child(div().flex().items_center().gap(p(8.0)).child(t("profile.gh.show")).child(orbiterm_ui::controls::switch("gh-sw", on, t("profile.gh.showTip"), move |v, _, cx| {
                    let _ = t3.update(cx, |me, cx| me.toggle(v, cx));
                })))
        });
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(p(16.0))
            .gap_y(p(8.0))
            .min_h(p(28.0))
            .mb(p(12.0))
            .child(div().flex().items_baseline().gap(p(8.0)).min_w_0().child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(p(11.0)).child("GITHUB")).children(who))
            .children(vis);

        let body = match &self.state {
            State::Down => div().flex().items_center().justify_center().min_h(p(120.0)).text_color(c("txt3")).text_size(p(13.0)).child(t("profile.gh.down")).into_any_element(),
            State::Gone => div().flex().items_center().justify_center().min_h(p(120.0)).text_color(c("txt3")).text_size(p(13.0)).child(t("profile.gh.gone")).into_any_element(),
            State::Wait => div()
                .flex()
                .flex_col()
                .gap(p(10.0))
                .child(self.grid(None, cx))
                .child(div().flex().items_center().justify_between().child(div().h(p(14.0)).w(p(240.0)).rounded(px(3.0)).bg(white().opacity(0.06))).child(key_row().text_color(c("txt3"))))
                .into_any_element(),
            State::Ok(cal) => {
                let cal = cal.clone();
                let at = cal.fetched_at.as_deref().map_or_else(|| t("profile.gh.from"), |a| tp("profile.gh.fromUpdated", &[("ago", &common::date_of(a))]));
                let total = if cal.total > 0 { rich(&tp("profile.gh.total", &[("count", &cal.total.to_string()), ("n", &i18n::grouped(cal.total))])) } else { div().child(t("profile.gh.totalNone")) };
                div()
                    .flex()
                    .flex_col()
                    .child(self.grid(Some(&cal), cx))
                    .child(
                        div()
                            .id("gh-foot")
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_between()
                            .gap_x(p(16.0))
                            .gap_y(p(6.0))
                            .mt(p(10.0))
                            .text_color(c("txt3"))
                            .text_size(p(13.0))
                            .child(div().id("gh-total").tooltip(tip(at)).child(total))
                            .child(key_row()),
                    )
                    .when(self.is_self && !cal.login.is_empty(), |d| {
                        let url = format!("https://github.com/{}", cal.login);
                        d.child(
                            div()
                                .flex()
                                .gap(p(4.0))
                                .mt(p(8.0))
                                .text_color(c("txt3"))
                                .text_size(p(12.0))
                                .child(t("profile.gh.note"))
                                .child(div().id("gh-note").cursor_pointer().text_color(c("accent-soft")).hover(|s| s.text_color(c("hi")).underline()).child(format!("{}.", t("profile.gh.onGithub"))).on_click(move |_, _, cx| cx.open_url(&url))),
                        )
                    })
                    .into_any_element()
            }
            State::None => div().into_any_element(),
        };
        let measure = cx.weak_entity();
        // The first one opens at today, on the right.
        if !self.scrolled && matches!(self.state, State::Ok(_)) {
            let me = cx.weak_entity();
            window.on_next_frame(move |_, cx| {
                let _ = me.update(cx, |s, cx| {
                    let max = s.scroll.max_offset();
                    if max.x > px(0.0) {
                        s.scroll.set_offset(point(-max.x, px(0.0)));
                        s.scrolled = true;
                        cx.notify();
                    }
                });
            });
        }
        div()
            .id("gh-box")
            .relative()
            .flex()
            .flex_col()
            .min_w_0()
            .px(p(20.0))
            .pt(p(14.0))
            .pb(p(16.0))
            .rounded(p(4.0))
            .border_1()
            .border_color(ca("accent", 0.2))
            .bg(black().opacity(0.28))
            .aria_label(t("profile.gh.aria.title"))
            .child(head)
            .child(body)
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = measure.update(cx, |s, _| s.width = f32::from(bounds.size.width));
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .top_0()
                .left_0()
                .w_full()
                .h(px(1.0)),
            )
            .into_any_element()
    }
}

impl GhCal {
    /// The weeks' grid with its month names and weekday labels. `None`: the skeleton.
    fn grid(&mut self, cal: Option<&Calendar>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let wait = cal.is_none();
        let n = cal.map_or(53 * 7, |c| c.counts.len().min(53 * 7 + 6));
        let first = cal.map_or_else(|| NaiveDate::from_ymd_opt(2000, 1, 2).unwrap_or_default(), |c| c.from);
        // GitHub's weeks start on Sunday; the first one can start later.
        let off = first.weekday().num_days_from_sunday() as usize;
        let weeks = (off + n).div_ceil(7);
        let gap = 3.0_f32;
        // The box's width less its padding (20 each side) and the weekday labels (28).
        let avail = (self.width - 40.0 - 28.0 - 4.0).max(100.0);
        let cell = ((avail - weeks as f32 * gap) / weeks as f32).clamp(8.0, 14.0);
        let today = chrono::Local::now().date_naive();
        let last_is_today = cal.is_some_and(|_| (first + Days::days(n as i64 - 1) - today).num_days().abs() <= 1);
        let this = cx.weak_entity();
        let _ = this;

        // A month's name over the first week that starts in it, never closer than 3 weeks to the one before.
        let mut month_labels: Vec<AnyElement> = Vec::new();
        let (mut last_m, mut last_col) = (-1_i32, -9_i32);
        if !wait {
            for w in 0..weeks {
                let day = first + Days::days(w as i64 * 7 - off as i64);
                let m = day.month0() as i32;
                if m != last_m && w as i32 - last_col >= 3 {
                    month_labels.push(div().absolute().left(px(w as f32 * (cell + gap))).text_size(p(10.0)).text_color(c("txt3")).whitespace_nowrap().child(orbiterm_ui::fmt::month(day)).into_any_element());
                    last_col = w as i32;
                }
                last_m = m;
            }
        }
        let columns: Vec<AnyElement> = (0..weeks)
            .map(|w| {
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .gap(px(gap))
                    .children((0..7).map(|r| {
                        let i = (w * 7 + r).checked_sub(off).filter(|i| *i < n);
                        let Some(i) = i else { return div().size(px(cell)).into_any_element() };
                        let (lv, count) = cal.map_or((0, 0), |c| (c.levels.get(i).copied().unwrap_or(0).clamp(0, 4), c.counts.get(i).copied().unwrap_or(0).max(0)));
                        let day = first + Days::days(i as i64);
                        let cell_el = div().size(px(cell)).rounded(px(2.0)).bg(if wait { ca("accent", 0.06) } else { level_color(lv) });
                        if wait {
                            return cell_el.into_any_element();
                        }
                        let label = format!("{} · {}", contrib(count), if i == n - 1 && last_is_today { t("common.time.today") } else { short_day(day) });
                        cell_el
                            .id(("gh-d", i))
                            .when(lv == 0, |d| d.border_1().border_color(ca("accent", 0.07)))
                            .when(lv == 4, |d| d.shadow(vec![BoxShadow { color: ca("accent", 0.45), offset: point(px(0.0), px(0.0)), blur_radius: px(6.0), spread_radius: px(0.0), inset: false }]))
                            .when(i == n - 1 && last_is_today, |d| d.border_1().border_color(rgba(0xfff8f0b3)))
                            .hover(|s| s.border_1().border_color(c("hi")))
                            .tooltip(tip(label))
                            .into_any_element()
                    }))
                    .into_any_element()
            })
            .collect();
        let weekday = |r: usize| {
            let d = NaiveDate::from_ymd_opt(2024, 1, 7 + r as u32).unwrap_or_default();
            let ms = d.and_hms_opt(12, 0, 0).map_or(0.0, |x| x.and_utc().timestamp_millis() as f64);
            orbiterm_ui::fmt::weekday(ms)
        };
        let labels = div().flex().flex_col().flex_none().w(p(28.0)).gap(px(gap)).pt(p(16.0)).children((0..7).map(|r| {
            let mut d = div().h(px(cell)).flex().items_center().text_size(p(10.0)).text_color(c("txt3")).whitespace_nowrap();
            if matches!(r, 1 | 3 | 5) {
                d = d.child(weekday(r));
            }
            d
        }));
        let scroll = self.scroll.clone();
        div()
            .flex()
            .gap(px(gap))
            .child(labels)
            .child(
                div()
                    .id("gh-scroll")
                    .flex_1()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(&scroll)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(weeks as f32 * (cell + gap)))
                            .gap(px(2.0))
                            .child(div().relative().h(p(14.0)).children(month_labels))
                            .child(div().flex().gap(px(gap)).children(columns)),
                    )
            )
    }
}

/// The list of weeks of a year's calendar for a try: `days` of counts from `from`, levels by quartiles.
pub fn made_up(from: NaiveDate, days: usize, seed: u64) -> Value {
    let mut x = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let mut counts = Vec::new();
    for _ in 0..days {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let r = (x >> 33) % 10;
        counts.push(if r < 4 { 0 } else { (r as i64 - 3) * ((x >> 20) % 4) as i64 });
    }
    let levels: Vec<i64> = counts.iter().map(|c| match *c { 0 => 0, 1..=2 => 1, 3..=6 => 2, 7..=12 => 3, _ => 4 }).collect();
    let total: i64 = counts.iter().sum();
    let _ = list(&Value::Null, "");
    serde_json::json!({ "login": "octocat", "total": total, "from": from.to_string(), "counts": counts, "levels": levels, "fetchedAt": "2026-12-28T10:00:00Z" })
}
