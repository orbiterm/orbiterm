//! The leaderboard page (cloud.js "the leaderboard", leaderboard.css): two panes under one floating bar. On the left the
//! ranking (a podium for the first three, then rows as a virtual list), on the right the week day by day (`board_week`).
//! The bar holds the three questions: what it ranks by (XP or tokens), when (a week, stepped back and forth, or all time) and
//! who (everyone or friends).
//!
//! Loading follows today's rules: a board kept less than 30 s is shown at once, an older one is shown and then refreshed in
//! the background; this week's board refreshes every minute while the page is in front; once it is on the screen the week
//! before it is fetched quietly so stepping back is instant. Nothing runs while the page isn't in front.

use crate::common::{self as cm, error_text, rank_color};
use crate::flame;
use chrono::{Datelike, NaiveDate};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::client::ApiError;
use orbiterm_cloud::leaderboard::{self as lb, BoardQuery};
use orbiterm_cloud::xp;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::{c, ca, em, hair, icon, icons, line, one_line};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub const KEY: &str = "leaderboard";
/// A board kept this long is shown and not asked for again.
const STALE: Duration = Duration::from_secs(30);

pub(crate) const GOLD: u32 = 0xf2b93b;
pub(crate) const SILVER: u32 = 0xc7d0d8;
pub(crate) const BRONZE: u32 = 0xc98a55;

pub fn open(window: &mut Window, cx: &mut App) {
    pages::show(KEY, window, cx, |window, cx| cx.new(|cx| Leaderboard::new(window, cx)));
}

/// One person on the board, read once from the API's row.
#[derive(Clone, Default)]
pub(crate) struct Row {
    pub pos: i64,
    pub id: String,
    pub name: String,
    pub tag: Option<i64>,
    pub level: i64,
    pub xp: i64,
    pub week: i64,
    pub tokens: i64,
    pub days: Option<Vec<Option<i64>>>,
    pub days_end: Option<String>,
    pub active: Option<i64>,
    pub fire: i64,
    pub friend: bool,
    pub me: bool,
    pub anon: bool,
    pub working: bool,
    pub top: Option<(String, String)>,
    pub prev: Option<i64>,
    pub avatar: Option<String>,
    pub badge: Option<(String, i64)>,
}

impl Row {
    fn from(v: &Value) -> Row {
        let days = v.get("days").and_then(Value::as_array).map(|a| a.iter().map(|d| d.as_i64().or_else(|| d.as_f64().map(|f| f as i64))).collect());
        Row {
            pos: cm::int(v, "pos"),
            id: cm::s(v, "id"),
            name: cm::s(v, "name"),
            tag: v.get("tag").and_then(Value::as_i64),
            level: cm::int(v, "level").max(1),
            xp: cm::int(v, "xp"),
            week: cm::int(v, "week"),
            tokens: cm::int(v, "tokens"),
            days,
            days_end: cm::opt(v, "daysEnd"),
            active: v.get("active").and_then(Value::as_i64),
            fire: cm::int(v, "fire"),
            friend: cm::b(v, "friend"),
            me: cm::b(v, "me"),
            anon: cm::b(v, "anon"),
            working: cm::b(v, "working"),
            top: v.get("top").filter(|t| t.is_object()).map(|t| (cm::s(t, "tool"), cm::s(t, "model"))),
            prev: v.get("prev").and_then(Value::as_i64),
            avatar: cm::opt(v, "avatar"),
            badge: v.get("badge").and_then(|b| b.as_object().map(|_| (cm::s(b, "id"), cm::int(b, "tier"))).or_else(|| b.as_str().map(|s| (s.to_owned(), 0)))),
        }
    }
}

/// What the page shows for the ranking.
pub(crate) enum Shown {
    /// Nothing asked yet (a picture of the page before it loads).
    Nothing,
    Loading,
    Ready,
    Failed(String),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Item {
    /// The AI picker (tokens), the podium and the column heads.
    Head,
    Gap(i64),
    Row(usize),
    /// "Show all", and the footnote.
    Foot,
}

pub struct Leaderboard {
    focus: FocusHandle,
    pub(crate) tokens: bool,
    pub(crate) by_all: bool,
    friends_pref: bool,
    whole: bool,
    pub(crate) week: Option<String>,
    pub(crate) week_open: bool,
    /// The tokens board's picks: tool, model, effort.
    pub(crate) pick: [String; 3],
    pub(crate) shown: Shown,
    /// The board as the API answered it.
    pub(crate) board: Value,
    pub(crate) weeks: Option<Value>,
    pub(crate) all: Vec<Row>,
    pub(crate) items: Vec<Item>,
    pub(crate) me_item: Option<usize>,
    pub(crate) list: ListState,
    dock: bool,
    pub(crate) limits: Vec<Value>,
    /// People coding now: the heartbeat's number.
    pub(crate) working: Option<i64>,
    cache: HashMap<String, (Instant, Value)>,
    weeks_cache: HashMap<String, Value>,
    prefetching: HashSet<String>,
    seq: u64,
    loaded_at: Option<Instant>,
    timer: Option<Task<()>>,
    pub(crate) width: Pixels,
    pub(crate) week_scroll: ScrollHandle,
    offline: bool,
    seeded: bool,
    _subs: Vec<Subscription>,
}

impl Page for Leaderboard {
    fn title(&self, _: &App) -> SharedString {
        t("leaderboard.title").into()
    }

    fn icon(&self) -> &'static str {
        icons::TROPHY
    }
}

impl Focusable for Leaderboard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

pub(crate) fn parse_day(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.get(..10)?, "%Y-%m-%d").ok()
}

pub(crate) fn add_days(start: &str, n: i64) -> String {
    parse_day(start).map(|d| (d + chrono::Duration::days(n)).format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn local_monday() -> String {
    lb::week_start(chrono::Local::now().date_naive()).format("%Y-%m-%d").to_string()
}

impl Leaderboard {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::blank(cx);
        this.tokens = orbiterm_base::prefs::string("lb-metric").as_deref() == Some("tokens");
        this.by_all = orbiterm_base::prefs::string("lb-by").as_deref() == Some("all");
        this.friends_pref = orbiterm_base::prefs::string("lb-who").as_deref() == Some("friends");
        if let Some(online) = Online::global(cx) {
            this.working = online.read(cx).state.working;
            this._subs.push(cx.subscribe(&online, |this, o, ev: &OnlineEvent, cx| {
                if matches!(ev, OnlineEvent::State) {
                    let st = &o.read(cx).state;
                    let (working, off) = (st.working, st.link == orbiterm_cloud::cloud::Link::Unreachable);
                    if working != this.working || off != this.offline {
                        this.working = working;
                        this.offline = off;
                        cx.notify();
                    }
                }
            }));
            this.offline = online.read(cx).state.link == orbiterm_cloud::cloud::Link::Unreachable;
            this.limits = orbiterm_ui::hub::Hub::global(cx).read(cx).state.as_ref().map(|s| s.limits_by_ai.clone()).unwrap_or_default();
            this.load(false, true, cx);
        }
        this
    }

    fn blank(cx: &mut Context<Self>) -> Self {
        let list = ListState::new(0, ListAlignment::Top, px(600.0));
        let this = cx.weak_entity();
        // Whether your own row is on the screen: the dock at the foot brings you back to it when it isn't.
        list.set_scroll_handler(move |ev, _, cx| {
            let _ = this.update(cx, |t, cx| {
                let away = t.me_item.is_some_and(|ix| !ev.visible_range.contains(&ix));
                if away != t.dock {
                    t.dock = away;
                    cx.notify();
                }
            });
        });
        Leaderboard {
            focus: cx.focus_handle(),
            tokens: false,
            by_all: false,
            friends_pref: false,
            whole: false,
            week: None,
            week_open: false,
            pick: Default::default(),
            shown: Shown::Nothing,
            board: Value::Null,
            weeks: None,
            all: Vec::new(),
            items: Vec::new(),
            me_item: None,
            list,
            dock: false,
            limits: Vec::new(),
            working: None,
            cache: HashMap::new(),
            weeks_cache: HashMap::new(),
            prefetching: HashSet::new(),
            seq: 0,
            loaded_at: None,
            timer: None,
            width: px(1240.0),
            week_scroll: ScrollHandle::new(),
            offline: false,
            seeded: false,
            _subs: Vec::new(),
        }
    }

    /// A page with made-up data, for a picture: `board` as the API answers `v1/leaderboard`, `weeks` as `v1/leaderboard/weeks`.
    pub fn seed(board: Value, weeks: Option<Value>, limits: Vec<Value>, cx: &mut Context<Self>) -> Self {
        let mut this = Self::blank(cx);
        this.seeded = true;
        this.working = board.get("working").and_then(Value::as_i64);
        this.limits = limits;
        this.weeks = weeks;
        this.set_board(board, cx);
        this
    }

    /// The states without data: loading, offline, error.
    pub fn seed_state(shown: &str, cx: &mut Context<Self>) -> Self {
        let mut this = Self::blank(cx);
        this.seeded = true;
        this.shown = match shown {
            "loading" => Shown::Loading,
            "offline" => Shown::Failed("offline".into()),
            other => Shown::Failed(other.into()),
        };
        this
    }

    /// For a picture: the metric and the span of a seeded page, without asking.
    pub fn set_metric_for_seed(&mut self, tokens: bool) {
        self.tokens = tokens;
    }

    pub fn set_all_for_seed(&mut self, all: bool) {
        self.by_all = all;
    }

    pub fn set_metric(&mut self, tokens: bool, cx: &mut Context<Self>) {
        self.tokens = tokens;
        self.changed(cx);
    }

    pub fn set_all_time(&mut self, all: bool, cx: &mut Context<Self>) {
        self.by_all = all;
        self.changed(cx);
    }

    pub fn set_friends(&mut self, friends: bool, cx: &mut Context<Self>) {
        self.friends_pref = friends;
        self.changed(cx);
    }

    // ---------- what is asked ----------

    pub(crate) fn picked(&self) -> bool {
        self.tokens && (!self.pick[1].is_empty() || !self.pick[2].is_empty())
    }

    pub(crate) fn friends(&self) -> bool {
        self.friends_pref || self.picked()
    }

    pub(crate) fn weeks_bounds(&self) -> (Option<String>, String) {
        let w = self.board.get("weeks").or(self.weeks.as_ref());
        let first = w.and_then(|w| cm::opt(w, "first"));
        let current = w.and_then(|w| cm::opt(w, "current")).unwrap_or_else(local_monday);
        (first, current)
    }

    pub(crate) fn active_week(&self) -> String {
        self.week.clone().unwrap_or_else(|| self.weeks_bounds().1)
    }

    pub(crate) fn is_current_week(&self) -> bool {
        self.week.as_ref().is_none_or(|w| *w >= self.weeks_bounds().1)
    }

    pub(crate) fn is_live_week(&self) -> bool {
        !self.by_all && self.is_current_week()
    }

    fn query(&self) -> BoardQuery {
        BoardQuery { all_time: self.by_all, friends: self.friends(), week: if self.by_all { None } else { self.week.clone() } }
    }

    fn key_of(&self, q: &BoardQuery, pick: &[String; 3]) -> String {
        format!("{}|{}|{}", q.path(), self.tokens, if self.tokens { pick.join(",") } else { String::new() })
    }

    fn weeks_key(&self) -> String {
        format!("{}|{}", if self.tokens { "tokens" } else { "xp" }, self.friends())
    }

    /// A control changed: keep the choices, show what is kept at once, ask again when it is old.
    fn changed(&mut self, cx: &mut Context<Self>) {
        use orbiterm_base::prefs;
        prefs::set("lb-metric", if self.tokens { "tokens" } else { "xp" });
        prefs::set("lb-by", if self.by_all { "all" } else { "week" });
        prefs::set("lb-who", if self.friends_pref { "friends" } else { "everyone" });
        self.whole = false;
        self.load(false, false, cx);
    }

    /// `live`: the minute's refresh. It keeps what is shown when it fails.
    pub(crate) fn load(&mut self, live: bool, enter: bool, cx: &mut Context<Self>) {
        let _ = enter;
        if self.seeded || (live && !self.is_live_week()) {
            return;
        }
        self.seq += 1;
        let seq = self.seq;
        let q = self.query();
        let pick = self.pick.clone();
        let key = self.key_of(&q, &pick);
        let wkey = self.weeks_key();
        if let Some(w) = self.weeks_cache.get(&wkey) {
            self.weeks = Some(w.clone());
        }
        let mut quiet = live;
        if !live {
            if let Some((at, data)) = self.cache.get(&key).cloned() {
                self.board = data;
                self.rebuild();
                self.shown = Shown::Ready;
                cx.notify();
                self.prefetch(cx);
                let past_final = !self.by_all && !self.is_current_week();
                if (past_final || at.elapsed() < STALE) && self.weeks_cache.contains_key(&wkey) {
                    self.loaded_at = Some(at);
                    return;
                }
                quiet = true;
            } else {
                self.shown = Shown::Loading;
                cx.notify();
            }
        }
        let need_weeks = !self.weeks_cache.contains_key(&wkey);
        let (tokens, friends, metric) = (self.tokens, self.friends(), if self.tokens { "tokens" } else { "xp" });
        let ask = online::ask(cx, move |client| {
            let r: Result<Value, ApiError> = if tokens {
                let nz = nonempty;
                lb::tokens(client, &q, nz(&pick[0]), nz(&pick[1]), nz(&pick[2]))
            } else {
                client.get::<Value>(&q.path())
            };
            let w = need_weeks.then(|| lb::weeks(client, metric, friends));
            Ok((r, w))
        });
        cx.spawn(async move |this, cx| {
            let Ok((r, w)) = ask.await else { return };
            let _ = this.update(cx, |this, cx| {
                if seq != this.seq {
                    return;
                }
                if let Some(Ok(w)) = w {
                    this.weeks_cache.insert(wkey, w.clone());
                    this.weeks = Some(w);
                }
                match r {
                    Ok(data) => {
                        this.cache.insert(key, (Instant::now(), data.clone()));
                        while this.cache.len() > 8 {
                            let Some(old) = this.cache.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else { break };
                            this.cache.remove(&old);
                        }
                        this.set_board(data, cx);
                        this.prefetch(cx);
                    }
                    Err(e) if quiet && !matches!(this.shown, Shown::Failed(_)) => {
                        tracing::debug!("the board's refresh failed: {}", e.code);
                        cx.notify();
                    }
                    Err(e) => {
                        this.shown = Shown::Failed(e.code);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn set_board(&mut self, data: Value, cx: &mut Context<Self>) {
        self.board = data;
        self.loaded_at = Some(Instant::now());
        self.rebuild();
        self.shown = Shown::Ready;
        cx.notify();
    }

    /// Warms the week before the one shown, once, so stepping back is instant.
    fn prefetch(&mut self, cx: &mut Context<Self>) {
        if self.by_all || self.seeded {
            return;
        }
        let (first, _) = self.weeks_bounds();
        let prev = add_days(&self.active_week(), -7);
        if first.as_ref().is_some_and(|f| prev < *f) {
            return;
        }
        let q = BoardQuery { all_time: false, friends: self.friends(), week: Some(prev) };
        let pick = self.pick.clone();
        let key = self.key_of(&q, &pick);
        if self.cache.contains_key(&key) || !self.prefetching.insert(key.clone()) {
            return;
        }
        let tokens = self.tokens;
        let ask = online::ask(cx, move |client| {
            let nz = nonempty;
            Ok(if tokens { lb::tokens(client, &q, nz(&pick[0]), nz(&pick[1]), nz(&pick[2])) } else { client.get::<Value>(&q.path()) })
        });
        cx.spawn(async move |this, cx| {
            let got = ask.await;
            let _ = this.update(cx, |this, _| {
                this.prefetching.remove(&key);
                if let Ok(Ok(data)) = got {
                    this.cache.insert(key, (Instant::now(), data));
                }
            });
        })
        .detach();
    }

    /// Everyone on the board as it came: the top 100, the ones around you further down, and you, by place.
    fn rebuild(&mut self) {
        let mut seen: HashMap<i64, Row> = HashMap::new();
        let rows = self.board.get("rows").and_then(Value::as_array).into_iter().flatten();
        let around = self.board.get("around").and_then(Value::as_array).into_iter().flatten();
        for v in rows.chain(around).chain(self.board.get("me").filter(|m| m.is_object())) {
            let r = Row::from(v);
            seen.entry(r.pos).or_insert(r);
        }
        let mut all: Vec<Row> = seen.into_values().collect();
        all.sort_by_key(|r| r.pos);
        self.all = all;
        self.layout_items();
    }

    pub(crate) fn me(&self) -> Option<Row> {
        self.board.get("me").filter(|m| m.is_object()).map(Row::from).or_else(|| self.all.iter().find(|r| r.me).cloned())
    }

    /// The list's items: the head, the rows (the middle folded away when you are far down), the foot.
    fn layout_items(&mut self) {
        let top = if self.all.len() > 3 { 3 } else { 0 };
        let me = self.me();
        let far = me.as_ref().is_some_and(|m| m.pos > 10) && top > 0;
        let fold = far && !self.whole;
        let mut items = vec![Item::Head];
        let mut last = top as i64;
        for (i, r) in self.all.iter().enumerate().skip(top) {
            if fold && !(r.pos <= 5 || me.as_ref().is_some_and(|m| (r.pos - m.pos).abs() <= 2)) {
                continue;
            }
            if r.pos != last + 1 {
                items.push(Item::Gap(r.pos - last - 1));
            }
            items.push(Item::Row(i));
            last = r.pos;
        }
        items.push(Item::Foot);
        self.me_item = self.all.iter().position(|r| r.me).and_then(|i| if i < top { Some(0) } else { items.iter().position(|it| *it == Item::Row(i)) });
        let scroll = self.list.logical_scroll_top();
        self.list.reset(items.len());
        if scroll.item_ix < items.len() {
            self.list.scroll_to(scroll);
        }
        self.items = items;
    }

    // ---------- the numbers ----------

    pub(crate) fn score(&self, u: &Row) -> i64 {
        if self.tokens {
            u.tokens
        } else if self.by_all {
            u.xp
        } else {
            u.week
        }
    }

    pub(crate) fn score_text(&self, u: &Row) -> String {
        if self.tokens {
            cm::tokens(u.tokens as f64)
        } else if self.by_all {
            xp::num(u.xp)
        } else {
            format!("+{}", xp::num(u.week))
        }
    }

    pub(crate) fn unit(&self) -> String {
        if self.tokens { t("leaderboard.unitTokens") } else { "XP".into() }
    }

    fn gap_text(&self, n: i64) -> String {
        if self.tokens { format!("{} {}", cm::tokens(n as f64), self.unit()) } else { format!("{} XP", xp::num(n)) }
    }

    /// "5 – 11 Nov": the week as a range of days.
    pub(crate) fn range_text(&self, start: &str) -> String {
        let (Some(a), Some(b)) = (parse_day(start), parse_day(&add_days(start, 6))) else { return String::new() };
        let (m1, m2) = (orbiterm_ui::fmt::month(a), orbiterm_ui::fmt::month(b));
        if a.month() == b.month() {
            tp("leaderboard.rangeSame", &[("from", &a.day().to_string()), ("to", &b.day().to_string()), ("month", m2)])
        } else {
            tp("leaderboard.rangeDiff", &[("from", &a.day().to_string()), ("fromMonth", m1), ("to", &b.day().to_string()), ("toMonth", m2)])
        }
    }

    pub(crate) fn week_name(&self, start: &str, cur: &str) -> String {
        if start == cur {
            t("leaderboard.thisWeek")
        } else if start == add_days(cur, -7) {
            t("leaderboard.lastWeek")
        } else {
            self.range_text(start)
        }
    }

    pub(crate) fn week_sub(&self, start: &str, cur: &str) -> String {
        if start == cur || start == add_days(cur, -7) { self.range_text(start) } else { String::new() }
    }

    /// Their active time this week, as the board counts its XP.
    fn week_active(&self, u: &Row) -> Option<i64> {
        let days = u.days.as_ref()?;
        if self.week.is_some() && !self.is_current_week() {
            return Some(days.iter().map(|d| d.unwrap_or(0)).sum());
        }
        let since = since_monday(u.days_end.as_deref());
        Some(days.iter().rev().take(since).map(|d| d.unwrap_or(0)).sum())
    }

    // ---------- the changes of the choices ----------

    pub(crate) fn go_week(&mut self, week: Option<String>, cx: &mut Context<Self>) {
        let cur = self.weeks_bounds().1;
        self.by_all = false;
        self.week = week.filter(|w| *w < cur);
        self.changed(cx);
    }

    fn step(&mut self, by: i64, cx: &mut Context<Self>) {
        let (first, cur) = self.weeks_bounds();
        let next = add_days(&self.active_week(), 7 * by);
        if by < 0 && first.as_ref().is_some_and(|f| next < *f) {
            return;
        }
        self.go_week(Some(next).filter(|n| *n < cur), cx);
    }

    fn set_tool(&mut self, tool: &str, cx: &mut Context<Self>) {
        self.pick = [tool.to_owned(), String::new(), String::new()];
        self.changed(cx);
    }

    fn set_pick(&mut self, which: usize, value: String, cx: &mut Context<Self>) {
        self.pick[which] = value;
        if which == 1 {
            self.pick[2].clear();
        }
        self.changed(cx);
    }

    fn open_person(&self, id: &str, window: &mut Window, cx: &mut App) {
        if !id.is_empty() {
            crate::profile::open(id, window, cx);
        }
    }

    fn to_me(&mut self) {
        if let Some(ix) = self.me_item {
            self.list.scroll_to_reveal_item(ix);
        }
    }

    // ---------- pieces ----------

    /// The picture or the first letter, on the rank's colour (cloud.js `bdAvatar`).
    fn avatar(&self, u: &Row, side: f32, radius: f32, cx: &mut App) -> Div {
        let rc = rank_color(u.level);
        let anon = u.id.is_empty();
        let letter = if anon { "?".to_owned() } else { u.name.trim().chars().next().map(|l| l.to_uppercase().to_string()).unwrap_or_default() };
        let pic = u.avatar.as_deref().and_then(|url| orbiterm_ui::pictures::picture(url, (side * 40.0) as u32, cx));
        div()
            .relative()
            .flex_none()
            .size(em(side))
            .rounded(em(radius))
            .overflow_hidden()
            .map(|d| {
                if anon {
                    d.bg(white().opacity(0.05)).border_1().border_color(hair())
                } else {
                    d.bg(linear_gradient(135.0, linear_color_stop(rc.opacity(0.7), 0.0), linear_color_stop(rc.opacity(0.25), 1.0)))
                }
            })
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(if anon { c("txt3") } else { c("hi") })
                    .text_size(em(side * 0.4))
                    .font_weight(FontWeight::BOLD)
                    .child(letter),
            )
            .when_some(pic, |d, p| d.child(img(p).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)))
            .when(u.working && self.is_live_week(), |d| {
                d.child(div().absolute().right(em(-0.19)).bottom(em(-0.19)).size(em(0.69)).rounded_full().bg(c("green")).border_2().border_color(c("panel")))
            })
    }

    /// The badge beside a name, from the shared badge art.
    fn badge(&self, u: &Row, side: f32, cx: &mut App) -> Option<AnyElement> {
        let (id, tier) = u.badge.clone()?;
        Some(crate::badge_art::view(&id, tier.max(1), side, cx).into_any_element())
    }

    /// The little bars of a week in a row: one bar a day, a dotted line for the days to come.
    fn spark(&self, u: &Row) -> AnyElement {
        if self.by_all {
            return div().w(em(5.25)).flex_none().into_any_element();
        }
        let Some(days) = u.days.as_ref() else {
            return div().w(em(5.25)).flex_none().text_center().text_color(c("faint")).text_size(em(0.92)).child("\u{2014}").into_any_element();
        };
        let live = self.is_live_week();
        let vals = week_days(days, u.days_end.as_deref(), live);
        let today = if live { since_monday(u.days_end.as_deref()) as i64 - 1 } else { -1 };
        let top = if self.tokens { vals.iter().flatten().copied().max().unwrap_or(1).max(1) as f32 } else { 28_800.0 };
        div()
            .flex()
            .flex_none()
            .items_end()
            .gap(em(0.125))
            .w(em(5.25))
            .h(em(1.375))
            .children(vals.iter().enumerate().map(|(i, v)| match v {
                None => div().flex_1().h(px(2.0)).border_t_2().border_dashed().border_color(ca("accent", 0.3)),
                Some(v) if *v > 0 => div()
                    .flex_1()
                    .h(relative(((100.0 * *v as f32 / top).clamp(14.0, 100.0)) / 100.0))
                    .rounded(px(1.0))
                    .bg(if i as i64 == today { c("amber") } else { ca("accent", 0.85) }),
                Some(_) => div().flex_1().h(relative(0.09)).min_h(px(2.0)).rounded(px(1.0)).bg(ca("accent", 0.22)),
            }))
            .into_any_element()
    }

    fn row_el(&self, ix: usize, tight: bool, cx: &mut Context<Self>) -> AnyElement {
        let u = self.all[ix].clone();
        let rc = rank_color(u.level);
        let rank = xp::rank(u.level);
        if u.id.is_empty() {
            return div()
                .flex()
                .items_center()
                .gap(em(0.75))
                .w_full()
                .min_h(em(3.5))
                .px(em(0.75))
                .py(em(0.4375))
                .mt(em(0.125))
                .child(div().w(em(if tight { 2.25 } else { 2.75 })).flex_none().text_right().text_color(c("txt3")).font_weight(FontWeight::BOLD).child(u.pos.to_string()))
                .child(self.avatar(&u, 2.5, 0.5, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().italic().text_color(c("txt3")).child(t("leaderboard.anon")))
                        .child(one_line(format!("{} · {} · {}", tp("cloud.id.lv", &[("level", &u.level.to_string())]), rank.name(), t("leaderboard.anonNote"))).text_color(c("txt3")).text_size(em(0.87))),
                )
                .child(self.score_el(&u))
                .child(div().w(em(1.0)).flex_none())
                .into_any_element();
        }
        let live = self.is_live_week();
        let fire = if live && !self.tokens { u.fire } else { 0 };
        let active = if self.tokens { None } else { self.week_active(&u) };
        let what = if self.tokens {
            u.top.as_ref().map(|(tool, model)| tp("leaderboard.mostly", &[("tool", &ai_name(tool)), ("model", model)]))
        } else if self.by_all {
            u.active.map(|a| tp("leaderboard.hoursInAll", &[("n", &xp::num((a as f64 / 3600.0).round() as i64))]))
        } else {
            active.map(|a| tp(if live { "leaderboard.durThisWeek" } else { "leaderboard.durThatWeek" }, &[("dur", &xp::dur(a))]))
        };
        let gap = if u.me { self.gap_line(&u) } else { None };
        let mut move_el = None;
        if u.me && live && u.pos > 3 && let Some(prev) = u.prev {
            let weekly_reset = chrono::Local::now().weekday() == chrono::Weekday::Mon;
            let d = prev - u.pos;
            if d != 0 && !weekly_reset {
                let text = format!("{} {}", if d > 0 { "\u{25b2}" } else { "\u{25bc}" }, d.abs());
                move_el = Some(div().mt(px(1.0)).text_color(if d > 0 { c("green") } else { c("txt3") }).text_size(em(0.625)).font_weight(FontWeight::BOLD).child(text));
            }
        }
        let id = u.id.clone();
        let badge = self.badge(&u, 1.375, cx);
        let l2 = {
            let mut s = String::new();
            if let Some(g) = &gap {
                s.push_str(g);
                s.push_str(" · ");
            }
            s.push_str(&format!("{} · {}", tp("cloud.id.lv", &[("level", &u.level.to_string())]), rank.name()));
            if let Some(w) = what {
                s.push_str(&format!(" · {w}"));
            }
            s
        };
        div()
            .id(("row", ix))
            .relative()
            .flex()
            .items_center()
            .gap(em(0.75))
            .w_full()
            .min_h(em(3.5))
            .px(em(0.75))
            .py(em(0.4375))
            .mt(em(0.125))
            .rounded(em(0.875))
            .overflow_hidden()
            .cursor_pointer()
            .map(|d| if u.me { d.bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.22), 0.0), linear_color_stop(ca("accent", 0.11), 1.0))).border_1().border_color(ca("accent", 0.4)) } else { d.hover(|s| s.bg(ca("accent", 0.07))) })
            .role(Role::Button)
            .aria_label(format!(
                "{}{}",
                tp(
                    "leaderboard.rowAria",
                    &[
                        ("pos", &u.pos.to_string()),
                        ("name", &u.name),
                        ("who", &if u.me { t("leaderboard.youAria") } else if u.friend { t("leaderboard.friendAria") } else { String::new() }),
                        ("level", &u.level.to_string()),
                        ("rank", &rank.name()),
                        ("score", &format!("{} {}", self.score_text(&u), self.unit())),
                    ]
                ),
                if fire > 0 { format!(". {}", t(if fire == 2 { "leaderboard.fire.hottestShort" } else { "leaderboard.fire.todayLong" })) } else { String::new() }
            ))
            .on_click(cx.listener(move |this, _, window, cx| this.open_person(&id, window, cx)))
            .when(fire > 0, |d| d.child(div().absolute().inset_0().child(flame::tongues(fire, 1.625, ix as u32, 0.9))))
            .child(
                div()
                    .relative()
                    .w(em(if tight { 2.25 } else { 2.75 }))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(div().text_color(if u.me { c("hi") } else if u.pos <= 10 { c("txt2") } else { c("txt3") }).font_weight(FontWeight::BOLD).text_size(em(0.94)).child(u.pos.to_string()))
                    .children(move_el),
            )
            .child(self.avatar(&u, 2.5, 0.5, cx))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(0.375))
                            .min_w_0()
                            .child(one_line(u.name.clone()).text_color(if u.me { c("hi") } else { c("txt") }).font_weight(FontWeight::SEMIBOLD).text_size(em(0.94)))
                            .child(div().flex_none().text_color(c("txt3")).text_size(em(0.75)).child(xp::tag_text(u.tag)))
                            .when(u.me, |d| d.child(you_pill()))
                            .when(u.friend, |d| d.child(icon(icons::PEOPLE, 0.875, c("accent-soft"))))
                            .children(badge)
                            .when(fire > 0, |d| d.child(flame::flame(fire, 0.875)))
                            .when(u.me && u.anon, |d| d.child(div().flex_none().text_color(c("txt3")).text_size(em(0.8)).child(t("leaderboard.hidden")))),
                    )
                    .child(one_line(l2).mt(px(1.0)).text_color(c("txt3")).text_size(em(0.87))),
            )
            .when(!tight, |d| d.child(div().relative().child(self.spark(&u))))
            .child(div().relative().child(self.score_el(&u)))
            .child(div().relative().w(em(1.0)).flex_none().child(icon(icons::CHEVRON_RIGHT, 0.6, c("txt3"))))
            .into_any_element()
    }

    fn score_el(&self, u: &Row) -> Div {
        div()
            .flex()
            .flex_none()
            .justify_end()
            .items_baseline()
            .w(em(7.0))
            .whitespace_nowrap()
            .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.0)).child(self.score_text(u)))
            .child(div().ml(em(0.25)).text_color(c("txt3")).text_size(em(0.69)).child(self.unit().to_uppercase()))
    }

    /// "5 behind #3" and the like, on your own row.
    fn gap_line(&self, u: &Row) -> Option<String> {
        let above = self.all.iter().find(|x| x.pos == u.pos - 1);
        let below = self.all.iter().find(|x| x.pos == u.pos + 1);
        if let Some(a) = above {
            let g = self.score(a) - self.score(u);
            return Some(if g > 0 { tp("leaderboard.behind", &[("gap", &self.gap_text(g)), ("pos", &a.pos.to_string())]) } else { tp("leaderboard.level", &[("pos", &a.pos.to_string())]) });
        }
        if u.pos == 1 && let Some(b) = below {
            return Some(tp("leaderboard.ahead", &[("gap", &self.gap_text(self.score(u) - self.score(b)))]));
        }
        None
    }

    /// One of the first three on the podium.
    fn champ(&self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(u) = self.all.get(place - 1).cloned() else { return div().flex_1().into_any_element() };
        let anon = u.id.is_empty();
        let rank = xp::rank(u.level);
        let rc = rank_color(u.level);
        let metal: Hsla = rgb(match place {
            1 => GOLD,
            2 => SILVER,
            _ => BRONZE,
        })
        .into();
        let fire = if self.is_live_week() && !self.tokens && !anon { u.fire } else { 0 };
        let (av, radius) = if place == 1 { (5.0, 1.1875) } else { (3.75, 0.9375) };
        let step_h = match place {
            1 => 3.5,
            2 => 2.5,
            _ => 1.75,
        };
        let id = u.id.clone();
        let badge = self.badge(&u, if place == 1 { 2.375 } else { 1.875 }, cx);
        let name = if anon { t("leaderboard.anon") } else { u.name.clone() };
        let score = div()
            .mt(em(0.31))
            .flex()
            .items_baseline()
            .justify_center()
            .whitespace_nowrap()
            .child(div().text_color(if place == 1 { c("amber") } else { c("hi") }).font_weight(FontWeight::EXTRA_BOLD).text_size(em(if place == 1 { 1.625 } else { 1.125 })).child(self.score_text(&u)))
            .child(div().ml(em(0.25)).text_color(c("txt3")).text_size(em(0.69)).child(self.unit().to_uppercase()));
        let label = format!(
            "{}. {}",
            tp(
                "leaderboard.champAria",
                &[
                    ("place", &t(match place {
                        1 => "leaderboard.first",
                        2 => "leaderboard.second",
                        _ => "leaderboard.third",
                    })),
                    ("name", &name),
                    ("you", &if u.me { t("leaderboard.youAria") } else { String::new() }),
                    ("level", &u.level.to_string()),
                    ("rank", &rank.name()),
                    ("score", &format!("{} {}", self.score_text(&u), self.unit())),
                ]
            ),
            if anon { String::new() } else { t("leaderboard.opens") }
        );
        div()
            .id(("champ", place))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .map(|d| if place == 1 { d.flex_grow(1.0) } else { d })
            .when(!anon, |d| d.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| this.open_person(&id, window, cx))))
            .role(Role::Button)
            .aria_label(label)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .w_full()
                    .min_w_0()
                    .px(em(0.5))
                    .pt(em(0.5))
                    .pb(em(0.625))
                    .when(place == 1, |d| d.child(icon(CROWN, 1.5, rgb(GOLD).into()).mb(em(0.25))))
                    .child(
                        div()
                            .relative()
                            .size(em(av))
                            .p(em(0.125))
                            .rounded(em(radius))
                            .bg(linear_gradient(155.0, linear_color_stop(metal, 0.0), linear_color_stop(metal.opacity(0.3), 1.0)))
                            .child(self.avatar(&u, av - 0.25, radius - 0.125, cx))
                            .children(badge.map(|b| div().absolute().right(em(-0.56)).bottom(em(-0.5)).child(b))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .justify_center()
                            .gap(em(0.31))
                            .max_w_full()
                            .mt(em(0.625))
                            .child(one_line(name).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(em(if place == 1 { 1.06 } else { 0.94 })))
                            .when(!anon, |d| d.child(div().flex_none().text_color(c("txt3")).text_size(em(0.75)).child(xp::tag_text(u.tag))))
                            .when(u.friend, |d| d.child(icon(icons::PEOPLE, 0.875, c("accent-soft"))))
                            .when(fire > 0, |d| d.child(flame::flame(fire, 0.875))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(0.375))
                            .text_color(rc)
                            .text_size(em(0.75))
                            .font_weight(FontWeight::SEMIBOLD)
                            .whitespace_nowrap()
                            .child(format!("{} · {}", tp("cloud.id.lv", &[("level", &u.level.to_string())]), rank.name()))
                            .when(u.me, |d| d.child(you_pill())),
                    )
                    .child(score),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(em(step_h))
                    .rounded_t(em(0.75))
                    .overflow_hidden()
                    .bg(linear_gradient(180.0, linear_color_stop(metal.opacity(0.3), 0.0), linear_color_stop(metal.opacity(0.05), 1.0)))
                    .border_1()
                    .border_color(metal.opacity(0.3))
                    .when(fire > 0, |d| d.child(flame::tongues(fire, step_h * 0.9, place as u32, 0.85)))
                    .child(
                        div()
                            .relative()
                            .text_color(if fire > 0 { white() } else { metal })
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_size(em(match place {
                                1 => 1.625,
                                2 => 1.25,
                                _ => 1.06,
                            }))
                            .child(place.to_string()),
                    ),
            )
            .into_any_element()
    }
}

pub(crate) const PREV: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3.5 5.5 8 10 12.5"/></svg>"##;
pub(crate) const NEXT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M6 3.5 10.5 8 6 12.5"/></svg>"##;
fn nonempty(s: &String) -> Option<&str> {
    if s.is_empty() { None } else { Some(s.as_str()) }
}

const CROWN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 18"><path fill="#000" d="M2 16h20l1.2-11-5.6 4.6L12 1 6.4 9.6.8 5z"/></svg>"##;

fn you_pill() -> Div {
    div().flex_none().px(em(0.44)).py(px(1.0)).rounded_full().bg(c("accent")).text_color(c("ink")).text_size(em(0.625)).font_weight(FontWeight::EXTRA_BOLD).child(t("leaderboard.you").to_uppercase())
}

pub(crate) fn ai_name(tool: &str) -> String {
    match tool {
        "claude" => "Claude".into(),
        "codex" => "Codex".into(),
        "antigravity" => "Antigravity".into(),
        "cursor" => "Cursor".into(),
        other => other.to_owned(),
    }
}

pub(crate) fn ai_color(tool: &str) -> Hsla {
    match tool {
        "codex" => c("amber"),
        "antigravity" => c("orange"),
        "cursor" => c("cyan"),
        _ => c("accent"),
    }
}

/// How many days of the week have started (Monday 1 ... Sunday 7), by the last day the person's days end on.
pub(crate) fn since_monday(days_end: Option<&str>) -> usize {
    let d = days_end.and_then(parse_day).unwrap_or_else(|| chrono::Local::now().date_naive());
    d.weekday().number_from_monday() as usize
}

/// A person's seven days as the week shows them: this week's so far, the days to come as None.
pub(crate) fn week_days(days: &[Option<i64>], days_end: Option<&str>, live: bool) -> Vec<Option<i64>> {
    if !live {
        let mut v: Vec<Option<i64>> = days.iter().take(7).copied().collect();
        v.resize(7, Some(0));
        return v;
    }
    let since = since_monday(days_end);
    let mut v: Vec<Option<i64>> = days.iter().rev().take(since).rev().map(|d| Some(d.unwrap_or(0))).collect();
    v.resize(7, None);
    v
}

// ---------- drawing ----------

impl Render for Leaderboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let in_front = pages::frame(cx).is_none_or(|f| f.front_page(cx).is_none_or(|k| k == KEY));
        // This week's board refreshes every minute while the page is in front; a page that comes back to the front after a while
        // refreshes at once.
        if in_front && self.is_live_week() && !self.seeded {
            if self.timer.is_none() {
                let stale = self.loaded_at.is_some_and(|at| at.elapsed() > STALE);
                self.timer = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(if stale { 1 } else { 60 })).await;
                    let _ = this.update(cx, |this, cx| {
                        this.timer = None;
                        let front = pages::frame(cx).is_none_or(|f| f.front_page(cx).is_none_or(|k| k == KEY));
                        if front {
                            this.load(true, false, cx);
                            // Re-arms itself on the next draw.
                            cx.notify();
                        }
                    });
                }));
            }
        } else {
            self.timer = None;
        }
        let rem = window.rem_size();
        let one = self.width < rem * 56.0;
        let body: AnyElement = match &self.shown {
            Shown::Nothing => div().into_any_element(),
            Shown::Loading => self.skeleton(one, cx),
            Shown::Failed(code) if code == "offline" || self.offline => self.empty_state("offline", cx),
            Shown::Failed(code) => {
                let code = code.clone();
                self.error_state(&code, cx)
            }
            Shown::Ready => {
                let all = &self.all;
                let none = all.is_empty() || (all.len() == 1 && all[0].me);
                if none && (self.friends() && self.is_live_week() || all.is_empty()) {
                    self.empty_state("empty", cx)
                } else {
                    self.main(one, window, cx)
                }
            }
        };
        let measure = canvas(
            move |bounds, _, cx| {
                let _ = this.update(cx, |s, cx| {
                    if (s.width - bounds.size.width).abs() > px(1.0) {
                        s.width = bounds.size.width;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        div()
            .id("board")
            .track_focus(&self.focus)
            .key_context("Leaderboard")
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(c("panel"))
            .text_color(c("txt"))
            .child(measure)
            .child(body)
            .child(self.bar(one, cx))
            .children(self.dock_el(cx))
    }
}

impl Leaderboard {
    /// The floating bar: what · when · who.
    fn bar(&self, one: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (first, cur) = self.weeks_bounds();
        let wk = self.active_week();
        let is_week = !self.by_all;
        let at_first = first.as_ref().is_none_or(|f| wk <= *f);
        let at_last = self.week.is_none() || wk >= cur;
        let sub = self.week_sub(&wk, &cur);
        let label = format!("{}{}", self.week_name(&wk, &cur), if sub.is_empty() { String::new() } else { format!("  {sub}") });
        let this = cx.weak_entity();
        let who = {
            let this = this.clone();
            seg(
                "who",
                vec![
                    ("everyone", t("leaderboard.everyone"), if self.picked() { t("leaderboard.everyonePicked") } else { t("leaderboard.everyoneTip") }),
                    ("friends", t("leaderboard.friends"), t("leaderboard.friendsTip")),
                ],
                if self.friends() { "friends" } else { "everyone" },
                move |v, _, cx| {
                    let friends = v == "friends";
                    let _ = this.update(cx, |t, cx| t.set_friends(friends, cx));
                },
            )
        };
        let what = {
            let this = this.clone();
            seg(
                "tab",
                vec![("xp", "XP".into(), t("leaderboard.tipXp")), ("tokens", t("leaderboard.tokens"), t("leaderboard.tipTokens"))],
                if self.tokens { "tokens" } else { "xp" },
                move |v, _, cx| {
                    let tokens = v == "tokens";
                    let _ = this.update(cx, |t, cx| t.set_metric(tokens, cx));
                },
            )
        };
        let step = |id: &'static str, by: i64, glyph: &'static str, off: bool, tip: String, cx: &mut Context<Self>| {
            let b = div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .size(em(1.875))
                .rounded_full()
                .aria_label(tip.clone())
                .tooltip(orbiterm_ui::tip(tip))
                .child(icon(glyph, 0.8, if off { ca("txt3", 0.35) } else { c("txt2") }));
            if off { b } else { b.cursor_pointer().hover(|s| s.bg(ca("accent", 0.14))).on_click(cx.listener(move |t, _, _, cx| t.step(by, cx))) }
        };
        let on_bg = || linear_gradient(180.0, linear_color_stop(ca("accent", 0.46), 0.0), linear_color_stop(ca("accent", 0.28), 1.0));
        let when = div()
            .flex()
            .items_center()
            .gap(em(0.125))
            .p(em(0.1875))
            .rounded_full()
            .bg(ca("panel", 0.8))
            .border_1()
            .border_color(ca("accent", 0.16))
            .child(
                div()
                    .flex()
                    .items_center()
                    .rounded_full()
                    .when(is_week, |d| d.bg(on_bg()).border_1().border_color(ca("accent", 0.5)))
                    .child(step("prev-week", -1, PREV, is_week && at_first, if is_week && at_first { t("leaderboard.firstWeek") } else { t("leaderboard.prevWeek") }, cx))
                    .child(
                        div()
                            .id("this-week")
                            .min_w(em(10.5))
                            .px(em(0.375))
                            .h(em(1.875))
                            .flex()
                            .items_center()
                            .justify_center()
                            .gap(em(0.375))
                            .cursor_pointer()
                            .whitespace_nowrap()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(if is_week { c("hi") } else { c("txt2") })
                            .on_click(cx.listener(|t, _, _, cx| {
                                t.by_all = false;
                                t.changed(cx);
                            }))
                            .child(self.week_name(&wk, &cur))
                            .children((!sub.is_empty()).then(|| div().text_size(em(0.92)).font_weight(FontWeight::NORMAL).text_color(if is_week { c("accent-pale") } else { c("txt2") }).child(sub.clone()))),
                    )
                    .child(step("next-week", 1, NEXT, is_week && at_last, if is_week && at_last { t("leaderboard.newestWeek") } else { t("leaderboard.nextWeek") }, cx)),
            )
            .child(
                div()
                    .id("all-time")
                    .flex()
                    .items_center()
                    .h(em(1.875))
                    .px(em(0.875))
                    .rounded_full()
                    .cursor_pointer()
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .tooltip(orbiterm_ui::tip(t("leaderboard.sinceTip")))
                    .text_color(if !is_week { c("hi") } else { c("txt2") })
                    .when(!is_week, |d| d.bg(on_bg()).border_1().border_color(ca("accent", 0.5)))
                    .on_click(cx.listener(|t, _, _, cx| {
                        t.by_all = true;
                        t.changed(cx);
                    }))
                    .child(t("leaderboard.allTime")),
            );
        let _ = label;
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(em(0.75))
            .gap_y(em(0.5))
            .px(em(1.0))
            .pt(em(0.75))
            .pb(em(1.5))
            .bg(linear_gradient(180.0, linear_color_stop(ca("panel", 0.92), 0.55), linear_color_stop(ca("panel", 0.0), 1.0)))
            .child(what)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(em(0.5))
                    .min_w_0()
                    .when(one, |d| d.flex_basis(relative(1.0)))
                    .child(when)
                    .when(is_week && !at_last, |d| {
                        d.child(
                            div()
                                .id("back-now")
                                .flex()
                                .items_center()
                                .h(em(1.875))
                                .px(em(0.75))
                                .rounded_full()
                                .cursor_pointer()
                                .bg(ca("panel", 0.8))
                                .border_1()
                                .border_color(ca("accent", 0.16))
                                .text_size(em(0.92))
                                .font_weight(FontWeight::SEMIBOLD)
                                .hover(|s| s.border_color(ca("accent", 0.4)).text_color(c("hi")))
                                .on_click(cx.listener(|t, _, _, cx| t.go_week(None, cx)))
                                .child(t("leaderboard.backNow")),
                        )
                    }),
            )
            .child(who)
    }

    /// "You are #14": your row out of sight, a pill at the foot brings you back to it.
    fn dock_el(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let me = self.me()?;
        if !self.dock || !matches!(self.shown, Shown::Ready) {
            return None;
        }
        let above = (me.pos > 1).then(|| self.all.iter().find(|x| x.pos == me.pos - 1)).flatten();
        let gap = above.map(|a| {
            let g = self.score(a) - self.score(&me);
            format!(" · {}", if g > 0 { tp("leaderboard.behind", &[("gap", &self.gap_text(g)), ("pos", &a.pos.to_string())]) } else { tp("leaderboard.level", &[("pos", &a.pos.to_string())]) })
        });
        let av = self.avatar(&me, 2.0, 1.0, cx);
        Some(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(em(0.875))
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("dock")
                        .flex()
                        .items_center()
                        .gap(em(0.625))
                        .max_w_full()
                        .h(em(2.75))
                        .pl(em(0.375))
                        .pr(em(0.875))
                        .rounded_full()
                        .cursor_pointer()
                        .bg(c("panel"))
                        .border_1()
                        .border_color(ca("accent", 0.5))
                        .shadow_lg()
                        .text_color(c("hi"))
                        .aria_label(t("leaderboard.youDock"))
                        .on_click(cx.listener(|t, _, _, cx| {
                            t.to_me();
                            cx.notify();
                        }))
                        .child(av)
                        .child(div().font_weight(FontWeight::EXTRA_BOLD).child(format!("#{}", me.pos)))
                        .child(div().child(t("leaderboard.youDock")))
                        .child(one_line(format!("{} {}{}", self.score_text(&me), self.unit(), gap.unwrap_or_default())).text_color(c("accent-pale")))
                        .child(icon(icons::CHEVRON_UP, 0.8, c("hi"))),
                )
                .into_any_element(),
        )
    }

    /// Both panes: the ranking and the week.
    fn main(&mut self, one: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rem = window.rem_size();
        let total_w = self.width;
        let week_w = if one { total_w } else { (total_w * 0.34).clamp(rem * 21.0, rem * 28.0) };
        let rank_w = if one { total_w } else { total_w - week_w };
        let tight = rank_w < rem * 44.0;
        let rank = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(list(self.list.clone(), cx.processor(move |this, ix: usize, _, cx| this.item(ix, tight, cx))).size_full())
            .into_any_element();
        let week = self.week_pane(one, week_w, cx);
        if one {
            div().size_full().flex().flex_col().child(week).child(rank).into_any_element()
        } else {
            div().size_full().flex().flex_row().child(rank).child(week).into_any_element()
        }
    }

    fn item(&mut self, ix: usize, tight: bool, cx: &mut Context<Self>) -> AnyElement {
        let col = |child: AnyElement| div().w_full().flex().justify_center().child(div().w_full().max_w(em(52.0)).px(em(1.0)).child(child)).into_any_element();
        match self.items.get(ix).copied() {
            Some(Item::Head) => col(self.head(tight, cx)),
            Some(Item::Gap(n)) => col(
                div()
                    .flex()
                    .items_center()
                    .gap(em(0.75))
                    .mx(em(0.75))
                    .my(em(0.375))
                    .text_color(c("txt3"))
                    .text_size(em(0.92))
                    .child(div().flex_1().h(px(1.0)).bg(hair()))
                    .child(tp("leaderboard.more", &[("n", &n.to_string())]))
                    .child(div().flex_1().h(px(1.0)).bg(hair()))
                    .into_any_element(),
            ),
            Some(Item::Row(i)) => col(self.row_el(i, tight, cx)),
            Some(Item::Foot) => col(self.foot(cx)),
            None => div().into_any_element(),
        }
    }

    /// The tokens picker, the podium and the column heads.
    fn head(&mut self, tight: bool, cx: &mut Context<Self>) -> AnyElement {
        let top = self.all.len() > 3;
        let span = if self.tokens {
            t(if self.by_all { "leaderboard.tokensEver" } else { "leaderboard.tokens" })
        } else if self.by_all {
            t("leaderboard.xpEver")
        } else {
            "XP".into()
        };
        let cols = div()
            .flex()
            .items_center()
            .gap(em(0.75))
            .px(em(0.75))
            .pb(em(0.375))
            .mb(em(0.25))
            .border_b_1()
            .border_color(hair())
            .text_color(c("txt3"))
            .text_size(em(0.6875))
            .font_weight(FontWeight::BOLD)
            .whitespace_nowrap()
            .child(div().w(em(if tight { 2.25 } else { 2.75 })).flex_none().text_right().child("#"))
            .child(div().w(em(2.5)).flex_none())
            .child(div().flex_1().child(t("leaderboard.hacker").to_uppercase()))
            .when(!tight, |d| d.child(div().w(em(5.25)).flex_none().text_center().child(if self.by_all { String::new() } else { t("leaderboard.monSun").to_uppercase() })))
            .child(div().w(em(7.0)).flex_none().text_right().child(span.to_uppercase()))
            .child(div().w(em(1.0)).flex_none());
        div()
            .pt(em(4.25))
            .when(self.tokens, |d| d.child(self.tokens_picker(cx)))
            .when(top, |d| {
                d.child(
                    div()
                        .flex()
                        .items_end()
                        .gap(em(0.375))
                        .max_w(em(44.0))
                        .mx_auto()
                        .mb(em(1.25))
                        .px(em(0.75))
                        .border_b_1()
                        .border_color(ca("accent-soft", 0.5))
                        .child(self.champ(2, cx))
                        .child(self.champ(1, cx))
                        .child(self.champ(3, cx)),
                )
            })
            .child(cols)
            .into_any_element()
    }

    fn foot(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let me = self.me();
        let total = self.board.get("total").and_then(Value::as_i64).filter(|t| *t > 0).unwrap_or(self.all.len() as i64);
        let far = me.as_ref().is_some_and(|m| m.pos > 10) && self.all.len() > 3;
        let live = self.is_live_week();
        let more = if far {
            let label = if self.whole { t("leaderboard.showTop5") } else if total > 100 { t("leaderboard.showTop100") } else { tp("leaderboard.showAll", &[("n", &xp::num(total))]) };
            Some(
                div().flex().justify_center().mt(em(1.0)).child(
                    div()
                        .id("show-all")
                        .flex()
                        .items_center()
                        .h(em(2.25))
                        .px(em(0.875))
                        .rounded_full()
                        .cursor_pointer()
                        .bg(ca("panel", 0.8))
                        .border_1()
                        .border_color(ca("accent", 0.16))
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|s| s.text_color(c("hi")).border_color(ca("accent", 0.4)))
                        .on_click(cx.listener(|t, _, _, cx| {
                            t.whole = !t.whole;
                            t.layout_items();
                            cx.notify();
                        }))
                        .child(label),
                ),
            )
        } else {
            None
        };
        let absent = if me.is_none() {
            Some(if self.tokens {
                t(if self.pick.iter().any(|p| !p.is_empty()) { "leaderboard.absentTokensPick" } else { "leaderboard.absentTokens" })
            } else {
                t("leaderboard.absentXp")
            })
        } else {
            None
        };
        let note = t(if self.tokens { "leaderboard.noteTokens" } else { "leaderboard.noteXp" });
        let tail = if live { format!(" · {}", t("leaderboard.weekResets")) } else if !self.by_all { format!(" · {}", t("leaderboard.final")) } else { String::new() };
        let foot = if self.friends() && self.all.len() < 2 {
            t("leaderboard.addFriends")
        } else {
            format!("{}: {note}{tail}", if self.tokens { t("leaderboard.tokens") } else { "XP".into() })
        };
        let p = |s: String| div().mt(em(1.0)).text_center().text_color(c("txt3")).child(s);
        div().pb(em(5.0)).children(more).children(absent.filter(|_| !(self.friends() && self.all.len() < 2)).map(p)).child(p(foot)).into_any_element()
    }

    /// Which AI the tokens board ranks: all, one, and a model or effort once one is picked.
    fn tokens_picker(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let comm = self.board.get("community");
        let tools: Vec<(String, i64)> = ["claude", "codex", "antigravity", "cursor"].iter().map(|k| (k.to_string(), comm.and_then(|c| c.get("tools")).map_or(0, |t| cm::int(t, k)))).collect();
        let all: i64 = tools.iter().map(|(_, n)| n).sum();
        let opts: &[Value] = self.board.get("options").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]);
        let uniq = |key: &str, pred: &dyn Fn(&Value) -> bool| -> Vec<String> {
            let mut v: Vec<String> = Vec::new();
            for o in opts.iter().filter(|o| pred(o)) {
                let s = cm::s(o, key);
                if !s.is_empty() && !v.contains(&s) {
                    v.push(s);
                }
            }
            v
        };
        let tool = self.pick[0].clone();
        let mut models = uniq("model", &|o| tool.is_empty() || cm::s(o, "tool") == tool);
        let model = self.pick[1].clone();
        if !model.is_empty() && !models.contains(&model) {
            models.insert(0, model.clone());
        }
        let mut efforts = uniq("effort", &|o| (tool.is_empty() || cm::s(o, "tool") == tool) && (model.is_empty() || cm::s(o, "model") == model));
        if !self.pick[2].is_empty() && !efforts.contains(&self.pick[2]) {
            efforts.insert(0, self.pick[2].clone());
        }
        let chip = |id: &str, label: String, used: Option<i64>, cx: &mut Context<Self>| {
            let on = self.pick[0] == id;
            let key = id.to_owned();
            div()
                .id(SharedString::from(format!("ai-{id}")))
                .flex()
                .items_center()
                .gap(em(0.375))
                .h(em(1.75))
                .px(em(0.75))
                .rounded_full()
                .cursor_pointer()
                .whitespace_nowrap()
                .text_size(em(0.92))
                .font_weight(FontWeight::SEMIBOLD)
                .map(|d| if on { d.bg(ca("accent", 0.16)).border_1().border_color(ca("accent", 0.55)).text_color(c("hi")) } else { d.bg(white().opacity(0.035)).border_1().border_color(hair()).text_color(c("txt2")).hover(|s| s.text_color(c("hi"))) })
                .role(Role::RadioButton)
                .aria_label(label.clone())
                .on_click(cx.listener(move |t, _, _, cx| t.set_tool(&key, cx)))
                .when(!id.is_empty(), |d| d.child(div().size(em(0.5)).rounded_full().bg(ai_color(id))))
                .child(label)
                .children(used.filter(|u| *u > 0 && all > 0).map(|u| {
                    let pct = ((100 * u) as f64 / all as f64).round() as i64;
                    div().text_color(if on { c("accent-pale") } else { c("txt3") }).font_weight(FontWeight::NORMAL).child(format!("{}%", pct))
                }))
        };
        let mut row = div().flex().flex_wrap().items_center().gap(em(0.375)).mb(em(0.75)).child(chip("", t("leaderboard.allAis"), None, cx));
        for (id, used) in tools {
            let name = ai_name(&id);
            row = row.child(chip(&id, name, Some(used), cx));
        }
        let this = cx.weak_entity();
        let pick = |which: usize, any: String, list: Vec<String>, cx: &mut Context<Self>| {
            let cur = self.pick[which].clone();
            let this = this.clone();
            let mut options: Vec<(SharedString, SharedString)> = vec![("".into(), any.into())];
            options.extend(list.into_iter().map(|v| (v.clone().into(), v.into())));
            let key = if which == 1 { "pick-model" } else { "pick-effort" };
            let sel = cx.new(|_| orbiterm_ui::controls::Select::new(options, cur, if which == 1 { t("leaderboard.model") } else { t("leaderboard.effort") }));
            cx.subscribe(&sel, move |_, _, p: &orbiterm_ui::controls::Picked, cx| {
                let v = p.0.to_string();
                let _ = this.update(cx, |t, cx| t.set_pick(which, v, cx));
            })
            .detach();
            div().id(key).child(sel)
        };
        if !tool.is_empty() {
            row = row.child(pick(1, tp("leaderboard.anyModel", &[("ai", &ai_name(&tool))]), models, cx));
            if !model.is_empty() || !self.pick[2].is_empty() {
                if !efforts.is_empty() {
                    row = row.child(pick(2, t("leaderboard.anyEffort"), efforts, cx));
                }
            }
        }
        if self.picked() {
            row = row.child(div().ml(em(0.5)).text_color(c("txt3")).text_size(em(0.92)).child(t("leaderboard.pickNote")));
        }
        row.into_any_element()
    }
}

/// A pill of choices with the picked one lit.
pub(crate) fn seg(id: &'static str, opts: Vec<(&'static str, String, String)>, on: &str, pick: impl Fn(&str, &mut Window, &mut App) + 'static) -> Div {
    let pick = std::rc::Rc::new(pick);
    div().flex().flex_none().p(em(0.1875)).rounded_full().bg(ca("panel", 0.8)).border_1().border_color(ca("accent", 0.16)).children(opts.into_iter().enumerate().map(|(i, (value, label, tip))| {
        let pick = pick.clone();
        let is_on = value == on;
        div()
            .id((id, i))
            .flex()
            .items_center()
            .justify_center()
            .h(em(1.875))
            .min_w(em(4.75))
            .px(em(0.875))
            .rounded_full()
            .cursor_pointer()
            .whitespace_nowrap()
            .font_weight(FontWeight::SEMIBOLD)
            .role(Role::RadioButton)
            .aria_label(label.clone())
            .tooltip(orbiterm_ui::tip(tip))
            .map(|d| {
                if is_on {
                    d.bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.46), 0.0), linear_color_stop(ca("accent", 0.28), 1.0))).border_1().border_color(ca("accent", 0.5)).text_color(c("hi"))
                } else {
                    d.text_color(c("txt2")).hover(|s| s.text_color(c("hi")))
                }
            })
            .on_click(move |_, window, cx| pick(value, window, cx))
            .child(label)
    }))
}

// ---------- the states without a ranking ----------

impl Leaderboard {
    fn ghost(&self, off: bool) -> Div {
        let pod = |n: &'static str, h: f32, metal: u32| {
            let m: Hsla = rgb(metal).into();
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(em(5.5))
                .h(em(h))
                .rounded_t(em(0.75))
                .border_1()
                .border_color(m.opacity(0.22))
                .bg(linear_gradient(180.0, linear_color_stop(m.opacity(0.2), 0.0), linear_color_stop(m.opacity(0.03), 1.0)))
                .text_color(m.opacity(0.7))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_size(em(1.25))
                .child(n)
        };
        div()
            .relative()
            .flex()
            .items_end()
            .gap(em(0.375))
            .h(em(9.5))
            .pb_0()
            .border_b_1()
            .border_color(ca("accent-soft", 0.5))
            .when(off, |d| d.opacity(0.6))
            .child(pod("2", 3.25, SILVER))
            .child(pod("1", 4.75, GOLD))
            .child(pod("3", 2.25, BRONZE))
    }

    fn big_message(&self, ghost: Option<Div>, title: String, text: String, button: Option<AnyElement>, live: Option<AnyElement>) -> AnyElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(em(0.375))
            .px(em(1.5))
            .pt(em(5.0))
            .pb(em(2.0))
            .text_center()
            .children(live)
            .children(ghost)
            .child(div().mt(em(1.0)).text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.375)).child(title))
            .child(div().max_w(em(30.0)).mb(em(0.875)).text_color(c("txt2")).text_size(em(1.0)).child(text))
            .children(button)
            .into_any_element()
    }

    fn primary(&self, id: &'static str, label: String, cx: &mut Context<Self>, act: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) -> AnyElement {
        div()
            .id(id)
            .flex()
            .items_center()
            .justify_center()
            .h(em(2.25))
            .px(em(1.125))
            .rounded_full()
            .cursor_pointer()
            .bg(linear_gradient(180.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0)))
            .text_color(c("ink"))
            .font_weight(FontWeight::BOLD)
            .hover(|s| s.opacity(0.9))
            .on_click(cx.listener(move |t, _, window, cx| act(t, window, cx)))
            .child(label)
            .into_any_element()
    }

    fn empty_state(&self, mode: &str, cx: &mut Context<Self>) -> AnyElement {
        if mode == "offline" {
            return self.big_message(Some(self.ghost(true)), t("leaderboard.offline1"), t("leaderboard.offline2"), None, None);
        }
        let live = self.live_card(false);
        if self.friends() {
            let btn = self.primary("add-friends", t("leaderboard.addFriendsBtn"), cx, |_, _, _| {
                // The friends screen is the messages/community area's: the app crate opens it.
            });
            self.big_message(Some(self.ghost(false)), t("leaderboard.raceTitle"), t("leaderboard.raceBody"), Some(btn), live)
        } else {
            let btn = self.primary("new-terminal", t("leaderboard.newTerminal"), cx, |_, window, cx| {
                if let Some(f) = pages::frame(cx) {
                    let dir = f.front_dir(cx);
                    f.open_terminal(&dir, None, window, cx);
                }
            });
            self.big_message(Some(self.ghost(false)), t("leaderboard.openTitle"), t("leaderboard.openBody"), Some(btn), live)
        }
    }

    fn error_state(&self, code: &str, _cx: &mut Context<Self>) -> AnyElement {
        self.big_message(None, t("leaderboard.loadFailed"), error_text(code), None, self.live_card(false))
    }

    /// "N people coding right now" (the heartbeat's number; no request of its own).
    pub(crate) fn live_card(&self, in_week: bool) -> Option<AnyElement> {
        let _ = in_week;
        let off = self.offline || matches!(&self.shown, Shown::Failed(c) if c == "offline");
        let n = self.working;
        let (green, big, word, l2): (bool, Option<String>, String, Option<String>) = if off {
            (false, None, t("leaderboard.liveOff1"), Some(t("leaderboard.liveOff2")))
        } else {
            match n {
                None => return Some(live_skeleton()),
                Some(0) => (false, None, t("leaderboard.liveZero1"), Some(t("leaderboard.liveZero2"))),
                Some(n) => (true, Some(orbiterm_base::i18n::grouped(n)), tp("leaderboard.coding", &[("count", &n.to_string())]), None),
            }
        };
        Some(
            div()
                .id("live")
                .flex()
                .items_center()
                .gap(em(0.875))
                .w_full()
                .min_h(em(3.5))
                .mb(em(1.0))
                .px(em(1.0))
                .py(em(0.875))
                .rounded(em(1.0))
                .bg(white().opacity(0.035))
                .border_1()
                .border_color(hair())
                .tooltip(orbiterm_ui::tip(t("leaderboard.liveTip")))
                .child(if green { div().flex_none().size(em(0.75)).ml(em(0.125)).rounded_full().bg(c("green")) } else { div().flex_none().size(em(0.75)).ml(em(0.125)).rounded_full().border_2().border_color(c("txt3")) })
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(em(0.5))
                                .whitespace_nowrap()
                                .children(big.map(|b| div().text_color(c("hi")).font_weight(FontWeight::EXTRA_BOLD).text_size(em(1.75)).child(b)))
                                .child(div().text_color(if green { c("txt2") } else { c("txt") }).font_weight(if green { FontWeight::MEDIUM } else { FontWeight::SEMIBOLD }).child(word)),
                        )
                        .children(l2.map(|l| div().mt(em(0.25)).text_color(c("txt3")).text_size(em(0.92)).child(l))),
                )
                .into_any_element(),
        )
    }

    fn skeleton(&self, one: bool, cx: &mut Context<Self>) -> AnyElement {
        let _ = (one, cx);
        let sk = |w: f32, h: f32| div().w(em(w)).h(em(h)).rounded(em(0.5)).bg(ca("accent", 0.1));
        let pod = |av: f32, step: f32| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .child(div().pt(em(0.5)).pb(em(0.625)).flex().flex_col().items_center().gap(em(0.4)).child(sk(av, av)).child(sk(6.0, 0.8)).child(sk(4.25, 0.7)).child(sk(4.75, 1.0)))
                .child(div().w_full().h(em(step)).rounded_t(em(0.75)).bg(ca("accent", 0.06)))
        };
        let row = || {
            div()
                .flex()
                .items_center()
                .gap(em(0.75))
                .min_h(em(3.5))
                .px(em(0.75))
                .child(div().w(em(2.75)).flex().justify_end().child(sk(1.5, 0.75)))
                .child(sk(2.5, 2.5))
                .child(div().flex_1().flex().flex_col().gap(em(0.375)).child(sk(12.0, 0.875)).child(sk(8.0, 0.69)))
                .child(div().w(em(7.0)).flex().justify_end().child(sk(4.5, 0.75)))
        };
        let card = |bars: &[f32]| {
            div()
                .mb(em(0.75))
                .p(em(1.0))
                .rounded(em(1.0))
                .bg(white().opacity(0.035))
                .border_1()
                .border_color(hair())
                .child(sk(5.5, 0.69))
                .child(div().mt(em(0.5)).child(sk(9.0, 2.25)))
                .child(div().mt(em(1.0)).flex().items_end().gap(em(0.375)).h(em(4.75)).children(bars.iter().map(|h| div().flex_1().h(relative(*h / 100.0)).mx(em(0.4)).rounded_t(em(0.3)).bg(ca("accent", 0.1)))))
        };
        div()
            .size_full()
            .flex()
            .flex_row()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pt(em(4.25))
                    .px(em(1.0))
                    .child(div().max_w(em(44.0)).mx_auto().flex().items_end().gap(em(0.375)).mb(em(1.25)).child(pod(3.75, 2.5)).child(pod(5.0, 3.5)).child(pod(3.75, 1.75)))
                    .children((0..7).map(|_| row())),
            )
            .when(!one, |d| {
                d.child(
                    div()
                        .w(em(26.0))
                        .flex_none()
                        .pt(em(4.25))
                        .px(em(1.25))
                        .border_l_1()
                        .border_color(hair())
                        .children(self.live_card(false))
                        .child(card(&[45.0, 72.0, 58.0, 92.0, 66.0, 38.0, 80.0]))
                        .child(card(&[35.0, 62.0, 48.0, 84.0, 52.0, 24.0, 68.0])),
                )
            })
            .into_any_element()
    }
}

fn live_skeleton() -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(em(0.875))
        .w_full()
        .min_h(em(3.5))
        .mb(em(1.0))
        .px(em(1.0))
        .py(em(0.875))
        .rounded(em(1.0))
        .bg(white().opacity(0.035))
        .border_1()
        .border_color(hair())
        .child(div().flex_none().size(em(0.75)).rounded_full().bg(ca("accent", 0.16)))
        .child(div().w(em(12.5)).h(em(1.25)).rounded(em(0.5)).bg(ca("accent", 0.1)))
        .into_any_element()
}

#[allow(dead_code)]
fn unused(_: f32) -> Hsla {
    line()
}
