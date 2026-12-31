//! GitHub's contribution calendar on a profile (github-calendar.js): a box in the profile's column, the theme's accent in five
//! steps. Off until the owner turns it on from the switch on their own card; then anyone who can open their profile sees it.
//!   GET v1/screens/profile/<id|me>/github -> { login, total, from: 'YYYY-MM-DD', counts: [..], levels: [0..4], fetchedAt }
//!   PUT v1/me/profile { githubCalendar: bool }

use crate::common::{self, b as jb, int, opt, s as js, sans, u};
use chrono::{Datelike, Days, NaiveDate};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, tp};
use orbiterm_ui::ease::ease_in_out;
use orbiterm_ui::fade::{Edge, faded};
use orbiterm_ui::hand::{self, Column, Looks};
use orbiterm_ui::shape::{self, pointer};
use orbiterm_ui::{c, ca, fmt, icon, mono, online, tip};
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const LOCK: &str = crate::privacy::LOCK;
const OUT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M4.5 2.5h5v5M9.5 2.5 3 9"/></svg>"##;

/// An answer is good for this long; after a failure it is asked again at the next look, not before `FAIL`.
const FRESH: Duration = Duration::from_secs(60);
const FAIL: Duration = Duration::from_secs(5);

struct Calendar {
    login: String,
    total: i64,
    from: NaiveDate,
    counts: Vec<i64>,
    levels: Vec<i64>,
    fetched_at: Option<String>,
}

impl Calendar {
    fn day(&self, i: usize) -> NaiveDate {
        self.from + Days::new(i as u64)
    }

    /// How many squares are drawn.
    fn len(&self) -> usize {
        self.counts.len().min(53 * 7 + 6)
    }

    fn count(&self, i: usize) -> i64 {
        self.counts.get(i).copied().unwrap_or(0).max(0)
    }

    /// The last day GitHub gave is "today" only while it is (a day either way: its days run in the commits' time zone).
    fn is_today(&self, i: usize) -> bool {
        i + 1 == self.len() && (self.day(i) - chrono::Local::now().date_naive()).num_days().abs() <= 1
    }
}

enum State {
    Wait,
    Ok(Rc<Calendar>),
    Down,
    Gone,
    /// Not shown to you (it was turned off meanwhile): nothing is drawn.
    None,
}

pub struct GhCal {
    key: String,
    /// The profile answer's `{ login, on }`.
    gh: Value,
    is_self: bool,
    /// The colour of its owner's rank.
    pub rc: Hsla,
    /// The switch as you set it, until the profile answer says so itself.
    choice: Option<bool>,
    state: State,
    loading: bool,
    /// When the answer was right, or when it failed.
    asked: Option<(Instant, bool)>,
    width: Rc<Cell<f32>>,
    /// The day under the pointer.
    over: Option<usize>,
    scroll: ScrollHandle,
    /// It was scrolled to today, once.
    at_today: Rc<Cell<bool>>,
    _live: Option<Subscription>,
}

fn read(v: &Value) -> Option<Calendar> {
    let from = NaiveDate::parse_from_str(v.get("from")?.as_str()?, "%Y-%m-%d").ok()?;
    let nums = |k: &str| Some(v.get(k)?.as_array()?.iter().map(|x| x.as_i64().unwrap_or(0)).collect::<Vec<_>>());
    Some(Calendar { login: js(v, "login"), total: int(v, "total"), from, counts: nums("counts")?, levels: nums("levels")?, fetched_at: opt(v, "fetchedAt") })
}

impl GhCal {
    /// `summary`: the profile answer's `github` (`{ login, on }`).
    pub fn new(owner: &str, summary: Value, is_self: bool, cx: &mut Context<Self>) -> Self {
        // Another computer of yours switched it: what the profile says now counts.
        let live = common::on_live(cx, |me: &mut Self, kind, ev, cx| {
            if me.is_self && kind == "account" && js(ev, "event") == "profile" {
                me.choice = None;
                me.asked = None;
                me.load(cx);
            }
        });
        let mut this = GhCal { key: owner.to_owned(), gh: summary, is_self, rc: ca("accent", 1.0), choice: None, state: State::Wait, loading: false, asked: None, width: Rc::default(), over: None, scroll: ScrollHandle::new(), at_today: Rc::default(), _live: live };
        this.load(cx);
        this
    }

    /// The profile's answer came again.
    pub fn ingest(&mut self, summary: Value, cx: &mut Context<Self>) {
        self.gh = summary;
        self.load(cx);
        cx.notify();
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.asked.is_some_and(|(at, good)| at.elapsed() < if good { FRESH } else { FAIL }) {
            return;
        }
        self.loading = true;
        let path = format!("v1/screens/profile/{}/github", orbiterm_cloud::client::enc(&self.key));
        let task = online::ask(cx, move |cl| cl.get::<Value>(&path));
        cx.spawn(async move |this, cx| {
            let answer = task.await;
            let _ = this.update(cx, |me, cx| {
                me.loading = false;
                me.asked = Some((Instant::now(), answer.is_ok()));
                me.state = match answer {
                    Ok(v) => read(&v).map_or(State::Down, |cal| State::Ok(Rc::new(cal))),
                    Err(e) if e.code == "not_found" => State::None,
                    // An old answer stays, quietly.
                    Err(_) if matches!(me.state, State::Ok(_)) => return,
                    Err(e) if e.code == "gone" => State::Gone,
                    Err(_) => State::Down,
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn on(&self) -> bool {
        self.choice.filter(|_| self.is_self).unwrap_or_else(|| jb(&self.gh, "on"))
    }

    fn toggle(&mut self, on: bool, cx: &mut Context<Self>) {
        let was = self.on();
        self.choice = Some(on);
        cx.notify();
        let task = online::ask(cx, move |cl| orbiterm_cloud::profile::show_github_calendar(cl, on));
        cx.spawn(async move |this, cx| {
            if let Err(e) = task.await {
                let _ = this.update(cx, |me, cx| {
                    me.choice = Some(was);
                    orbiterm_ui::layer::toast_error(crate::profile::error_text(&e.code), cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Whether this viewer sees it at all.
    pub fn shown(&self) -> bool {
        !matches!(self.state, State::None) && (self.is_self || self.on() && !matches!(self.state, State::Down | State::Gone))
    }
}

fn contrib(n: i64) -> String {
    if n == 0 { t("profile.gh.contrib.none") } else { tp("profile.gh.contrib", &[("count", &n.to_string()), ("n", &i18n::grouped(n))]) }
}

fn weekday(d: NaiveDate) -> &'static str {
    fmt::weekday(d.and_hms_opt(12, 0, 0).map_or(0.0, |x| x.and_utc().timestamp_millis() as f64))
}

/// "Mon, Oct 5", "5 Eki Pzt".
fn short_day(d: NaiveDate) -> String {
    if common::lang() == "tr" { format!("{} {}", fmt::day(d), weekday(d)) } else { format!("{}, {}", weekday(d), fmt::day(d)) }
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
        .flex_none()
        .items_center()
        .gap(u(3.0))
        .text_size(u(12.0))
        .child(div().mr(u(4.0)).child(t("profile.gh.less")))
        .children((0..5).map(|l| {
            if hand::own() {
                return div().size(u(10.0)).child(canvas(|_, _, _| (), move |b, _, window, _| hand::paint_level(b, l, c("accent"), window)).size_full());
            }
            let square = div().size(u(10.0)).rounded(px(2.0)).bg(level_color(l));
            match l {
                0 => square.shadow(vec![common::inner(1.0, 0.0, ca("accent", 0.07))]),
                4 => square.shadow(vec![orbiterm_ui::notice::light(ca("accent", 0.45), 6.0)]),
                _ => square,
            }
        }))
        .child(div().ml(u(4.0)).child(t("profile.gh.more")))
}

/// The link to GitHub under the calendar and beside its heading.
fn link(id: &'static str, login: &str, text: String) -> Stateful<Div> {
    let url = format!("https://github.com/{login}");
    div().id(id).cursor(pointer()).role(Role::Link).aria_label(text.clone()).tab_index(0).hover(|s| s.text_color(c("hi")).underline()).focus_visible(|s| s.text_color(c("hi")).underline()).on_click(move |_, _, cx| cx.open_url(&url)).child(text)
}

impl Render for GhCal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.shown() {
            return div().into_any_element();
        }
        let on = self.on();
        // Between 500 and nothing the switch goes under the heading, over the whole line.
        let narrow = self.width.get() > 0.0 && self.width.get() < 500.0;
        let login = match &self.state {
            State::Ok(cal) if !cal.login.is_empty() => cal.login.clone(),
            _ => js(&self.gh, "login"),
        };
        let who = (!login.is_empty()).then(|| {
            link("gh-login", &login, format!("@{login}")).flex().items_center().gap(u(4.0)).min_w_0().text_color(c(hand::either("txt3", "sky"))).font_family(sans()).font_weight(FontWeight::NORMAL).text_size(u(hand::either(13.0, 12.0))).tooltip(tip(tp("profile.gh.open", &[("login", &login)]))).child(icon(OUT, hand::either(0.88, 8.0 / 12.5), c(hand::either("txt3", "sky"))).opacity(hand::either(0.8, 1.0)))
        });
        let vis = self.is_self.then(|| {
            let this = cx.weak_entity();
            let set = move |v: bool, cx: &mut App| {
                let _ = this.update(cx, |me, cx| me.toggle(v, cx));
            };
            let by_text = set.clone();
            div()
                .flex()
                .items_center()
                .justify_end()
                .gap(u(12.0))
                .when(narrow, |d| d.w_full())
                .text_color(c("txt2"))
                .font_weight(FontWeight::MEDIUM)
                .when(!on, |d| d.child(div().flex().items_center().gap(u(6.0)).when(narrow, |d| d.mr_auto()).text_color(c("txt3")).child(icon(LOCK, 1.04, c("txt3"))).child(t("profile.gh.onlyYou"))))
                .child(div().flex().items_center().gap(u(8.0)).child(div().id("gh-show").cursor(pointer()).on_click(move |_, _, cx| by_text(!on, cx)).child(t("profile.gh.show"))).child(orbiterm_ui_settings::kit::switch("gh-sw", on, true, t("profile.gh.showTip"), move |v, _, cx| set(v, cx))))
        });
        let column = Column::of_page(c("sky"));
        let own_head = |who: Option<Stateful<Div>>, vis: Option<Div>| {
            let vis = vis.map(|v| v.font_weight(FontWeight::NORMAL).text_size(u(13.0)));
            let (beside, below) = if narrow { (None, vis) } else { (vis, None) };
            let row = column.head_with("GITHUB", who.map(IntoElement::into_any_element), beside.map(IntoElement::into_any_element)).mb(u(10.0));
            div().flex().flex_col().child(row).children(below.map(|v| v.mb(u(10.0))))
        };
        let usual_head = |who: Option<Stateful<Div>>, vis: Option<Div>| {
            let title = shape::spaced("GITHUB", 0.16).text_color(c("accent")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(u(14.0));
            div().flex().flex_wrap().items_center().justify_between().gap_x(u(16.0)).gap_y(u(8.0)).min_h(u(28.0)).mb(u(12.0)).child(div().flex().items_baseline().gap(u(8.0)).min_w_0().child(title).children(who)).children(vis)
        };
        let head = if hand::own() { own_head(who, vis) } else { usual_head(who, vis) };

        let nothing = |key: &str| div().flex().items_center().justify_center().min_h(u(120.0)).text_center().text_color(c("txt3")).child(t(key)).into_any_element();
        let foot = || div().flex().flex_wrap().items_center().justify_between().gap_x(u(16.0)).gap_y(u(6.0)).mt(u(10.0)).text_color(c("txt3"));
        let body = match &self.state {
            State::Down => nothing("profile.gh.down"),
            State::Gone => nothing("profile.gh.gone"),
            State::Wait => div().flex().flex_col().child(self.grid(None, window, cx)).child(foot().child(div().w(u(240.0)).max_w(relative(0.6)).h(u(14.0)).rounded(u(4.0)).bg(hand::bone(0.1))).child(key_row())).into_any_element(),
            State::None => div().into_any_element(),
            State::Ok(cal) => {
                let cal = cal.clone();
                let updated = cal.fetched_at.as_deref().and_then(|a| chrono::DateTime::parse_from_rfc3339(a).ok()).map(|d| orbiterm_ui_community::common::since(d.timestamp_millis() as f64));
                let at = updated.map_or_else(|| t("profile.gh.from"), |ago| tp("profile.gh.fromUpdated", &[("ago", &ago)]));
                let total = if cal.total > 0 { common::rich(&tp("profile.gh.total", &[("count", &cal.total.to_string()), ("n", &i18n::grouped(cal.total))]), FontWeight::SEMIBOLD).into_any_element() } else { t("profile.gh.totalNone").into_any_element() };
                let note = (self.is_self && !cal.login.is_empty()).then(|| div().flex().flex_wrap().gap(u(4.0)).mt(u(8.0)).text_color(c("txt3")).text_size(u(12.0)).line_height(u(16.0)).child(t("profile.gh.note")).child(link("gh-note", &cal.login, format!("{}.", t("profile.gh.onGithub"))).text_color(c(hand::either("accent-soft", "sky")))));
                div().flex().flex_col().child(self.grid(Some(cal), window, cx)).child(foot().child(div().id("gh-total").font_features(common::tabular()).tooltip(tip(at)).child(total)).child(key_row())).children(note).into_any_element()
            }
        };
        let whole = if hand::own() { column.boxed() } else { crate::stats::boxed(self.rc).relative().pt(u(14.0)) };
        whole
            .id("gh-box")
            .role(Role::Region)
            .aria_label(t("profile.gh.aria.title"))
            .px(u(20.0))
            .pb(u(16.0))
            .font_family(sans())
            .text_size(u(13.0))
            .line_height(u(18.0))
            .child(common::measure(&self.width))
            .child(head)
            .child(body)
            .into_any_element()
    }
}

impl GhCal {
    /// The weeks with the months' names over them and the weekdays' beside them. `None`: the empty squares, one light sweeping
    /// over them. All squares are one drawing: a year of boxes would be laid out with every frame of the page.
    fn grid(&self, cal: Option<Rc<Calendar>>, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let sheet = Sheet::of(cal.as_deref(), self.width.get());
        let Sheet { n, off, cell, step, .. } = sheet;
        let still = cx.reduce_motion();
        let small = || div().text_color(c("txt3")).text_size(u(10.0)).line_height(u(14.0));
        let days = small().flex_none().w(u(28.0 + GAP)).pt(u(2.0)).child(div().h(u(14.0 + GAP))).children((0..7).map(|r| {
            let name = matches!(r, 1 | 3 | 5).then(|| weekday(NaiveDate::from_ymd_opt(2024, 1, 7 + r).unwrap_or_default()));
            div().flex().items_center().h(u(if r < 6 { step } else { cell })).pb(u(if r < 6 { GAP } else { 0.0 })).whitespace_nowrap().children(name)
        }));
        let (over, squares) = (self.over, cal.clone());
        let drawing = canvas(|_, _, _| (), move |bounds, _, window, _| sheet.paint(squares.as_deref(), over, still, bounds, window)).size_full();
        let place = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let (seen_at, origin) = (place.clone(), self.at_today.clone());
        let (handle, loaded) = (self.scroll.clone(), cal.is_some());
        // The first one opens at today, on the right.
        let opens = canvas(
            move |bounds, _, _| {
                seen_at.set(bounds);
                if loaded && !origin.get() && handle.max_offset().x > px(0.0) {
                    origin.set(true);
                    handle.set_offset(point(-handle.max_offset().x, px(0.0)));
                }
            },
            |_, _, _, _| (),
        );
        let grid = div()
            .id("gh-weeks")
            .relative()
            .w(u(sheet.long()))
            .h(u(7.0 * step - GAP))
            .child(drawing)
            .child(opens.absolute().inset_0())
            .when(cal.is_none() && !still, |d| d.child(common::tick(60)))
            .when(cal.is_some(), |d| {
                d.on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, window, cx| {
                    let one = u(1.0).to_pixels(window.rem_size());
                    let at = (ev.position - place.get().origin).map(|v| v / one);
                    let (col, row) = (((at.x - 2.0) / step).floor(), (at.y / step).floor());
                    let on = at.x >= 2.0 && at.y >= 0.0 && (at.x - 2.0) - col * step <= cell && at.y - row * step <= cell && row < 7.0;
                    let now = on.then(|| (col as usize * 7 + row as usize).checked_sub(off)).flatten().filter(|i| *i < n);
                    if this.over != now {
                        this.over = now;
                        cx.notify();
                    }
                }))
                .on_hover(cx.listener(|this, on: &bool, _, cx| {
                    if !on && this.over.take().is_some() {
                        cx.notify();
                    }
                }))
            })
            .children(cal.as_deref().zip(self.over).map(|(cal, i)| sheet.said(cal, i)));
        // Something of it is out of sight at the left: it grows faint there, or a line of dashes says so.
        let hidden = self.scroll.offset().x < px(-2.0);
        let cut = if hidden && !hand::own() { u(24.0).to_pixels(window.rem_size()) } else { px(0.0) };
        let months = small().relative().h(u(14.0 + GAP)).children(cal.as_deref().map(|c| sheet.months(c)).unwrap_or_default());
        let inside = div().flex().flex_col().flex_none().w(u(sheet.long())).pt(u(2.0)).pb(u(2.0)).child(months).child(grid);
        div().id("gh-cal").aria_label(Sheet::label(cal.as_deref())).flex().child(days).when(hidden && hand::own(), |d| d.child(div().flex_none().child(hand::upright()))).child(faded(div().id("gh-scroll").flex_1().min_w_0().overflow_x_scroll().contain_scroll().scroll_bar(orbiterm_ui::scroll::thin_in(ca("accent", 0.3))).track_scroll(&self.scroll).child(inside)).edge(Edge::Left, move |_| cut))
    }
}

/// Between two squares, in css pixels.
const GAP: f32 = 3.0;

/// How the squares of the year lie: `n` days in `weeks` columns, the first one `off` places down.
#[derive(Clone, Copy)]
struct Sheet {
    n: usize,
    off: usize,
    weeks: usize,
    cell: f32,
    step: f32,
}

impl Sheet {
    /// `None`: the year isn't there yet. `wide`: the box it stands in, 0 before it has been measured.
    fn of(cal: Option<&Calendar>, wide: f32) -> Sheet {
        let n = cal.map_or(53 * 7, |c| c.len());
        // GitHub's weeks start on Sunday; the first one can start later.
        let off = cal.map_or(0, |c| c.from.weekday().num_days_from_sunday() as usize);
        let weeks = (off + n).div_ceil(7).max(1);
        // The box's width less its padding, the weekdays and the room the outlines need.
        let room = if wide > 0.0 { wide } else { 900.0 } - 40.0 - 28.0 - 4.0;
        let cell = ((room - weeks as f32 * GAP) / weeks as f32).clamp(8.0, 14.0);
        Sheet { n, off, weeks, cell, step: cell + GAP }
    }

    fn long(&self) -> f32 {
        4.0 + self.weeks as f32 * self.step - GAP
    }

    /// A month's name over the first week that starts in it, never closer than 3 weeks to the one before.
    fn months(&self, cal: &Calendar) -> Vec<Div> {
        let mut months = Vec::new();
        let (mut last, mut last_col) = (None, -9_i32);
        for w in 0..self.weeks {
            let day = cal.from + chrono::Duration::days(w as i64 * 7 - self.off as i64);
            if Some(day.month()) != last && w as i32 - last_col >= 3 {
                months.push(div().absolute().left(u(2.0 + w as f32 * self.step)).whitespace_nowrap().child(fmt::month(day)));
                last_col = w as i32;
            }
            last = Some(day.month());
        }
        months
    }

    /// The squares, `over` the one under the mouse; with no year yet a light runs over them.
    fn paint(&self, cal: Option<&Calendar>, over: Option<usize>, still: bool, bounds: Bounds<Pixels>, window: &mut Window) {
        let Sheet { n, off, weeks, cell, step } = *self;
        let today = cal.is_some_and(|c| n > 0 && c.is_today(n - 1)).then(|| n - 1);
        let one = u(1.0).to_pixels(window.rem_size());
        let seen = window.content_mask().bounds;
        // The mask is three times as wide as the squares; it goes from its right end to its left one.
        let sweep = ease_in_out((common::clock() / 1.4).fract()) * 2.0;
        for i in 0..n {
            let (col, row) = ((off + i) / 7, (off + i) % 7);
            let at = Bounds { origin: bounds.origin + point(one * (2.0 + col as f32 * step), one * (row as f32 * step)), size: size(one * cell, one * cell) };
            if at.right() < seen.left() || at.left() > seen.right() {
                continue;
            }
            if hand::own() {
                hand::paint_level(at, cal.map_or(0, |c| c.levels.get(i).copied().unwrap_or(0).clamp(0, 4)), c("accent"), window);
                let ring = if over == Some(i) { Some(c("hi")) } else { (today == Some(i)).then(|| c("amber")) };
                if let Some(ring) = ring {
                    window.paint_quad(outline(at.dilate(one), ring, BorderStyle::Solid));
                }
                continue;
            }
            let level = cal.map_or(0, |c| c.levels.get(i).copied().unwrap_or(0).clamp(0, 4));
            let color = if cal.is_some() {
                level_color(level)
            } else {
                // Full in the mask's middle, 0.55 from a fifth of it away.
                let at = ((col as f32 + 0.5) / weeks as f32 + if still { 0.0 } else { 2.0 - sweep }) / 3.0;
                ca("accent", 0.06 * (0.55 + 0.45 * (1.0 - (at - 0.5).abs() / 0.2).max(0.0)))
            };
            if level == 4 {
                window.paint_drop_shadows(at, Corners::all(px(2.0)), &[orbiterm_ui::notice::light(ca("accent", 0.45), one.as_f32() * 6.0)]);
            }
            // A day without one has a line round it.
            let line = if level == 0 && cal.is_some() { ca("accent", 0.07) } else { transparent_black() };
            window.paint_quad(quad(at, Corners::all(px(2.0)), color, Edges::all(px(1.0)), line, BorderStyle::Solid));
            let ring = if over == Some(i) { Some(c("hi")) } else { (today == Some(i)).then(|| rgba(0xfff8f0b3).into()) };
            if let Some(ring) = ring {
                window.paint_quad(outline(at.dilate(one * 2.0), ring, BorderStyle::Solid).corner_radii(px(3.0)));
            }
        }
    }

    /// What a screen reader hears of the whole.
    fn label(cal: Option<&Calendar>) -> String {
        match cal {
            None => t("profile.gh.aria.loading"),
            Some(c) => {
                let mut label = tp("profile.gh.aria.year", &[("total", &i18n::grouped(c.total))]);
                if let Some(best) = (0..c.len()).max_by_key(|i| (c.count(*i), std::cmp::Reverse(*i))).filter(|i| c.count(*i) > 0) {
                    let said = contrib(c.count(best)).to_lowercase();
                    label = format!("{label} {}", tp("profile.gh.aria.busiest", &[("day", &short_day(c.day(best))), ("contrib", &said)]));
                }
                label
            }
        }
    }

    /// What day `i` has, over its square.
    fn said(&self, cal: &Calendar, i: usize) -> impl IntoElement + use<> {
        let Sheet { off, weeks, cell, step, .. } = *self;
        let (col, row) = ((off + i) / 7, (off + i) % 7);
        let day = if cal.is_today(i) { t("common.time.today") } else { short_day(cal.day(i)) };
        // Centred over the square, whatever it says, but not past the calendar's ends.
        let middle = (2.0 + col as f32 * step + cell / 2.0).clamp(80.0, (weeks as f32 * step - 80.0).max(80.0));
        let said = common::rich(&format!("<b>{}</b> · {day}", contrib(cal.count(i))), FontWeight::SEMIBOLD);
        let box_ = div().px(u(8.0)).py(u(5.0)).rounded(u(6.0)).border_1().border_color(orbiterm_ui::line()).bg(c("panel")).shadow_lg().as_float().text_color(c("txt2")).text_size(u(12.0)).line_height(u(16.0)).whitespace_nowrap().child(said);
        deferred(div().absolute().left(u(middle - 150.0)).top(u(row as f32 * step - 36.0)).w(u(300.0)).flex().justify_center().child(box_))
    }
}
