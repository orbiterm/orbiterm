//! The leaderboard page (cloud.js "the leaderboard", leaderboard.css): two panes under one floating bar. On the left the
//! ranking (`board_rank`), on the right the week day by day (`board_week`). The bar holds the three questions: what it ranks by
//! (XP or tokens), when (a week, stepped back and forth, or all time) and who (everyone or friends).
//!
//! Loading follows today's rules: a board kept less than 30 s is shown at once, an older one is shown and then refreshed in
//! the background; this week's board refreshes every minute while the page is in front; once it is on the screen the week
//! before it is fetched quietly so stepping back is instant. Nothing runs while the page isn't in front.

use crate::common::{self as cm, r, u};
use crate::staging;
use chrono::{Datelike, NaiveDate};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_cloud::client::ApiError;
use orbiterm_cloud::cloud::Link;
use orbiterm_cloud::leaderboard::{self as lb, BoardQuery};
use orbiterm_cloud::xp;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::controls::{Picked, Select};
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, icon, icons, layer, tip};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

pub const KEY: &str = "leaderboard";
/// A board kept this long is shown and not asked for again.
const STALE: Duration = Duration::from_secs(30);
const REFRESH: Duration = Duration::from_secs(60);
/// The first week there is, until the server says it.
const FIRST_WEEK: &str = "2026-10-26";

pub fn open(window: &mut Window, cx: &mut App) {
    pages::show(KEY, window, cx, |_, cx| cx.new(Leaderboard::new));
}

/// Kept between visits: the boards by what was asked, the place you were last seen at on each, and the open page.
#[derive(Default)]
struct Kept {
    boards: HashMap<String, (Instant, Value)>,
    places: HashMap<String, i64>,
    page: Option<WeakEntity<Leaderboard>>,
}
impl Global for Kept {}

/// The test strips were shown or hidden.
pub(crate) fn redraw(cx: &mut App) {
    if let Some(page) = cx.default_global::<Kept>().page.as_ref().and_then(WeakEntity::upgrade) {
        page.update(cx, |_, cx| cx.notify());
    }
}

/// Something of yours changed that the boards show (your name on them, what friends see of your tokens): they are asked again.
pub(crate) fn forget(cx: &mut App) {
    let kept = cx.default_global::<Kept>();
    kept.boards.clear();
    if let Some(page) = kept.page.as_ref().and_then(WeakEntity::upgrade) {
        page.update(cx, |p, cx| p.load(false, false, cx));
    }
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
    pub admin: bool,
    pub working: bool,
    pub top: Option<(String, String)>,
    pub prev: Option<i64>,
    pub avatar: Option<String>,
    pub badge: Option<(String, i64)>,
    /// As it came, for the profile opened from it.
    pub raw: Value,
}

impl Row {
    fn from(v: &Value) -> Row {
        let whole = |d: &Value| d.as_i64().or_else(|| d.as_f64().map(|f| f as i64));
        Row {
            pos: cm::int(v, "pos"),
            id: cm::s(v, "id"),
            name: cm::s(v, "name"),
            tag: v.get("tag").and_then(Value::as_i64),
            level: cm::int(v, "level").max(1),
            xp: cm::int(v, "xp"),
            week: cm::int(v, "week"),
            tokens: cm::int(v, "tokens"),
            days: v.get("days").and_then(Value::as_array).map(|a| a.iter().map(whole).collect()),
            days_end: cm::opt(v, "daysEnd"),
            active: v.get("active").and_then(Value::as_i64),
            fire: cm::int(v, "fire"),
            friend: cm::b(v, "friend"),
            me: cm::b(v, "me"),
            anon: cm::b(v, "anon"),
            admin: cm::b(v, "admin"),
            working: cm::b(v, "working"),
            top: v.get("top").filter(|t| t.is_object()).map(|t| (cm::s(t, "tool"), cm::s(t, "model"))),
            prev: v.get("prev").and_then(Value::as_i64),
            avatar: cm::opt(v, "avatar"),
            badge: v.get("badge").filter(|b| b.is_object()).map(|b| (cm::s(b, "id"), cm::int(b, "tier"))),
            raw: v.clone(),
        }
    }
}

/// What the page shows for the ranking.
pub(crate) enum Shown {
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

/// How far each person moved, in rows, and when.
type Slide = (Instant, HashMap<String, f32>);

pub struct Leaderboard {
    focus: FocusHandle,
    pub(crate) tokens: bool,
    pub(crate) by_all: bool,
    friends_pref: bool,
    pub(crate) whole: bool,
    /// The Monday of a past week, none for this one.
    pub(crate) week: Option<String>,
    pub(crate) week_open: bool,
    /// The tokens board's picks: tool, model, effort.
    pub(crate) pick: [String; 3],
    /// The menus of a model and an effort.
    pub(crate) menus: [Entity<Select>; 2],
    /// There is an effort to pick.
    pub(crate) efforts: bool,
    pub(crate) shown: Shown,
    /// The board as the API answered it.
    pub(crate) board: Value,
    pub(crate) weeks: Option<Value>,
    pub(crate) all: Vec<Row>,
    pub(crate) items: Vec<Item>,
    me_item: Option<usize>,
    pub(crate) list: ListState,
    /// Your own row is out of sight.
    away: bool,
    /// People coding now, the heartbeat's number; `silent`: a server that doesn't send it.
    pub(crate) working: Option<i64>,
    pub(crate) silent: bool,
    live_wait: Option<Task<()>>,
    /// The live dot sends out rings.
    pub(crate) pinging: Option<Task<()>>,
    pub(crate) offline: bool,
    weeks_kept: HashMap<String, Value>,
    prefetching: HashSet<String>,
    seq: u64,
    loaded_at: Option<Instant>,
    timer: Option<Task<()>>,
    width: Pixels,
    week_scroll: ScrollHandle,
    pub(crate) rows_focus: HashMap<String, FocusHandle>,
    // When each movement began: people coming in, bars growing, the hours counting up, a new live number, rows sliding, the
    // week's goal reached.
    pub(crate) entered: Option<Instant>,
    pub(crate) grown: Option<Instant>,
    pub(crate) counting: Option<Instant>,
    counted: bool,
    pub(crate) ticked: Option<Instant>,
    pub(crate) slide: Option<Slide>,
    pub(crate) goal: Option<Instant>,
    _subs: Vec<Subscription>,
}

impl Page for Leaderboard {
    fn title(&self, _: &App) -> SharedString {
        t("cloud.view.leaderboard").into()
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

fn some(s: &str) -> Option<&str> {
    Some(s).filter(|s| !s.is_empty())
}

/// Seconds since a movement began, a very long time when it never did.
pub(crate) fn since(at: Option<Instant>) -> f32 {
    at.map_or(f32::MAX, |t| t.elapsed().as_secs_f32())
}

impl Leaderboard {
    fn new(cx: &mut Context<Self>) -> Self {
        let pref = |key: &str, is: &str| prefs::string(key).as_deref() == Some(is);
        let menus = [t("leaderboard.model"), t("leaderboard.effort")].map(|label| cx.new(|_| Select::new(Vec::new(), "", label)));
        let mut subs: Vec<Subscription> = menus.iter().enumerate().map(|(i, m)| cx.subscribe(m, move |this: &mut Self, _, p: &Picked, cx| this.set_pick(i + 1, p.0.to_string(), cx))).collect();
        let online = Online::global(cx);
        let (mut working, mut offline) = (None, false);
        if let Some(o) = &online {
            let state = &o.read(cx).state;
            (working, offline) = (state.working, state.link == Link::Unreachable);
            subs.push(cx.subscribe(o, |this, o, ev: &OnlineEvent, cx| {
                if matches!(ev, OnlineEvent::State) {
                    this.heard(o, cx);
                }
            }));
        }
        let mut this = Leaderboard {
            focus: cx.focus_handle(),
            tokens: pref("lb-metric", "tokens"),
            by_all: pref("lb-by", "all"),
            friends_pref: pref("lb-who", "friends"),
            whole: false,
            week: None,
            week_open: false,
            pick: Default::default(),
            menus,
            efforts: false,
            shown: Shown::Loading,
            board: Value::Null,
            weeks: None,
            all: Vec::new(),
            items: Vec::new(),
            me_item: None,
            list: ListState::new(0, ListAlignment::Top, px(600.0)),
            away: false,
            working,
            silent: false,
            live_wait: None,
            pinging: None,
            offline,
            weeks_kept: HashMap::new(),
            prefetching: HashSet::new(),
            seq: 0,
            loaded_at: None,
            timer: None,
            width: px(0.0),
            week_scroll: ScrollHandle::new(),
            rows_focus: HashMap::new(),
            entered: None,
            grown: None,
            counting: None,
            counted: false,
            ticked: None,
            slide: None,
            goal: None,
            _subs: subs,
        };
        if working.is_some() {
            this.ping(3, cx);
        }
        if let Some(o) = online {
            this.wait_for_number(&o, cx);
        }
        cx.default_global::<Kept>().page = Some(cx.weak_entity());
        this.load(false, true, cx);
        this
    }

    // ---------- people coding now ----------

    /// A heartbeat answered, or the connection came or went.
    fn heard(&mut self, online: Entity<Online>, cx: &mut Context<Self>) {
        let state = &online.read(cx).state;
        let (working, off, there) = (state.working, state.link == Link::Unreachable, state.link == Link::Online && state.registered == Some(true));
        let back = self.offline && !off;
        if working.is_some() && working != self.working {
            // The first number of a visit is greeted three times, a change once.
            self.ping(if self.working.is_none() { 3 } else { 1 }, cx);
            self.ticked = self.working.map(|_| Instant::now());
        }
        if off != self.offline || working != self.working && (working.is_some() || there) {
            self.offline = off;
            if working.is_some() || there {
                self.working = working;
            }
            cx.notify();
        }
        if working.is_some() {
            (self.silent, self.live_wait) = (false, None);
        }
        self.wait_for_number(&online, cx);
        if back && matches!(self.shown, Shown::Failed(_)) {
            self.load(false, true, cx);
        }
    }

    /// An older server doesn't send the number: the card goes after more than a heartbeat without it.
    fn wait_for_number(&mut self, online: &Entity<Online>, cx: &mut Context<Self>) {
        let state = &online.read(cx).state;
        if self.working.is_some() || self.silent || self.live_wait.is_some() || state.link != Link::Online || state.registered != Some(true) {
            return;
        }
        self.live_wait = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(70)).await;
            let _ = this.update(cx, |this, cx| {
                (this.live_wait, this.silent) = (None, true);
                cx.notify();
            });
        }));
    }

    fn ping(&mut self, times: u64, cx: &mut Context<Self>) {
        self.pinging = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1600 * times)).await;
            let _ = this.update(cx, |this, cx| {
                this.pinging = None;
                cx.notify();
            });
        }));
    }

    // ---------- what is asked ----------

    /// A picked model or effort: the server then shows only you and your friends (picking one by one would give away a
    /// stranger's numbers), so the board is the friends one whatever the control was left on.
    pub(crate) fn picked(&self) -> bool {
        self.tokens && self.pick[1..].iter().any(|p| !p.is_empty())
    }

    pub(crate) fn friends(&self) -> bool {
        self.friends_pref || self.picked()
    }

    /// The first week there is a board for, and this one.
    pub(crate) fn bounds(&self) -> (String, String) {
        let w = self.board.get("weeks").or(self.weeks.as_ref());
        let of = |key: &str| w.and_then(|w| cm::opt(w, key));
        (of("first").unwrap_or_else(|| FIRST_WEEK.into()), of("current").unwrap_or_else(local_monday))
    }

    pub(crate) fn active_week(&self) -> String {
        self.week.clone().unwrap_or_else(|| self.bounds().1)
    }

    fn is_current_week(&self) -> bool {
        self.week.as_ref().is_none_or(|w| *w >= self.bounds().1)
    }

    pub(crate) fn is_live_week(&self) -> bool {
        !self.by_all && self.is_current_week()
    }

    fn query(&self) -> BoardQuery {
        BoardQuery { all_time: self.by_all, friends: self.friends(), week: self.week.clone().filter(|_| !self.by_all) }
    }

    fn key_of(&self, q: &BoardQuery) -> String {
        format!("{}|{}", q.path(), if self.tokens { format!("tokens|{}", self.pick.join("|")) } else { "xp".into() })
    }

    /// Asks for a board as the page stands.
    fn ask(&self, q: BoardQuery, cx: &mut Context<Self>) -> Task<Result<Value, ApiError>> {
        let (tokens, pick) = (self.tokens, self.pick.clone());
        online::ask(cx, move |client| if tokens { lb::tokens(client, &q, some(&pick[0]), some(&pick[1]), some(&pick[2])) } else { client.get::<Value>(&q.path()) })
    }

    /// A control changed: what is kept is shown at once, and asked for again when it is old. `enter`: people come in anew.
    fn changed(&mut self, enter: bool, cx: &mut Context<Self>) {
        prefs::set("lb-metric", if self.tokens { "tokens" } else { "xp" });
        prefs::set("lb-by", if self.by_all { "all" } else { "week" });
        prefs::set("lb-who", if self.friends_pref { "friends" } else { "everyone" });
        self.whole = false;
        self.load(false, enter, cx);
    }

    /// `live`: the minute's refresh. It keeps what is shown when it fails, and whoever moved slides.
    fn load(&mut self, live: bool, enter: bool, cx: &mut Context<Self>) {
        self.seq += 1;
        let seq = self.seq;
        let q = self.query();
        let key = self.key_of(&q);
        let (metric, friends) = (if self.tokens { "tokens" } else { "xp" }, self.friends());
        let weeks_key = format!("{metric}|{friends}");
        if let Some(w) = self.weeks_kept.get(&weeks_key) {
            self.weeks = Some(w.clone());
        }
        let mut quiet = live;
        if !live {
            if let Some((at, data)) = cx.default_global::<Kept>().boards.get(&key).cloned() {
                self.show(data, at, enter, cx);
                let fresh = !self.by_all && !self.is_current_week() || at.elapsed() < STALE;
                if fresh && self.weeks_kept.contains_key(&weeks_key) {
                    return;
                }
                quiet = true;
            } else {
                // The week pane keeps the bounds it knows while the new board is on its way.
                self.board = Value::Null;
                self.all.clear();
                self.shown = Shown::Loading;
                cx.notify();
            }
        }
        let board = self.ask(q, cx);
        let weeks = (!self.weeks_kept.contains_key(&weeks_key)).then(|| online::ask(cx, move |c| lb::weeks(c, metric, friends)));
        cx.spawn(async move |this, cx| {
            let r = board.await;
            let w = match weeks {
                Some(w) => w.await.ok(),
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                if seq != this.seq {
                    return;
                }
                let more = w.is_some();
                if let Some(w) = w {
                    this.weeks_kept.insert(weeks_key, w.clone());
                    this.weeks = Some(w);
                }
                match r {
                    Ok(data) => {
                        let now = Instant::now();
                        let boards = &mut cx.default_global::<Kept>().boards;
                        boards.insert(key, (now, data.clone()));
                        // A walk back through the weeks isn't all held.
                        while boards.len() > 8 {
                            let Some(old) = boards.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else { break };
                            boards.remove(&old);
                        }
                        let before = quiet.then(|| this.places());
                        if quiet {
                            this.take(data, now, cx);
                        } else {
                            this.show(data, now, enter, cx);
                        }
                        if let Some(before) = before {
                            this.slide_from(before);
                        }
                        this.announce(cx);
                        this.goal_moment(cx);
                    }
                    Err(e) if quiet && !matches!(this.shown, Shown::Failed(_)) => {
                        tracing::debug!("the board's refresh failed: {}", e.code);
                        this.loaded_at = Some(Instant::now());
                        if more {
                            cx.notify();
                        }
                    }
                    Err(e) => {
                        this.shown = Shown::Failed(e.code);
                        this.loaded_at = Some(Instant::now());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// A board comes on the screen: its bars grow, its people come in, and everyone's hours count up the first time.
    fn show(&mut self, data: Value, at: Instant, enter: bool, cx: &mut Context<Self>) {
        self.take(data, at, cx);
        let now = Some(Instant::now());
        self.grown = now;
        self.entered = now.filter(|_| enter);
        self.slide = None;
        if !self.counted && !self.tokens && self.is_live_week() {
            self.counted = true;
            self.counting = now;
        }
        self.prefetch(cx);
    }

    fn take(&mut self, data: Value, at: Instant, cx: &mut Context<Self>) {
        staging::goal_set(false);
        self.board = data;
        self.loaded_at = Some(at);
        // Everyone on the board as it came: the top 100, the ones around you further down, and you, by place.
        let mut seen: HashMap<i64, Row> = HashMap::new();
        for v in cm::list(&self.board, "rows").iter().chain(cm::list(&self.board, "around")).chain(self.board.get("me").filter(|m| m.is_object())) {
            let row = Row::from(v);
            seen.entry(row.pos).or_insert(row);
        }
        self.all = seen.into_values().collect();
        self.all.sort_by_key(|r| r.pos);
        self.shown = Shown::Ready;
        self.lay_out();
        self.fill_menus(cx);
        cx.notify();
    }

    /// Warms the week before the one shown, once, so stepping back is instant.
    fn prefetch(&mut self, cx: &mut Context<Self>) {
        let prev = add_days(&self.active_week(), -7);
        if self.by_all || prev < self.bounds().0 {
            return;
        }
        let q = BoardQuery { all_time: false, friends: self.friends(), week: Some(prev) };
        let key = self.key_of(&q);
        if cx.default_global::<Kept>().boards.contains_key(&key) || !self.prefetching.insert(key.clone()) {
            return;
        }
        let ask = self.ask(q, cx);
        cx.spawn(async move |this, cx| {
            let got = ask.await;
            let _ = this.update(cx, |this, cx| {
                this.prefetching.remove(&key);
                if let Ok(data) = got {
                    cx.default_global::<Kept>().boards.insert(key, (Instant::now(), data));
                }
            });
        })
        .detach();
    }

    pub(crate) fn me(&self) -> Option<Row> {
        self.all.iter().find(|r| r.me).cloned()
    }

    pub(crate) fn total(&self) -> i64 {
        Some(cm::int(&self.board, "total")).filter(|t| *t > 0).unwrap_or(self.all.len() as i64)
    }

    /// How many stand on the podium instead of in the rows.
    pub(crate) fn podium(&self) -> usize {
        if self.all.len() > 3 { 3 } else { 0 }
    }

    /// You are far down: the middle of the board folds away.
    pub(crate) fn far(&self) -> bool {
        self.podium() > 0 && self.all.iter().any(|r| r.me && r.pos > 10)
    }

    /// The list's items: the head, the rows, the foot.
    fn lay_out(&mut self) {
        let top = self.podium();
        let mine = self.all.iter().position(|r| r.me);
        let fold = (self.far() && !self.whole).then(|| mine.map_or(0, |i| self.all[i].pos));
        let mut items = vec![Item::Head];
        let mut last = top as i64;
        for (i, r) in self.all.iter().enumerate().skip(top) {
            if fold.is_some_and(|me| r.pos > 5 && (r.pos - me).abs() > 2) {
                continue;
            }
            if r.pos != last + 1 {
                items.push(Item::Gap(r.pos - last - 1));
            }
            items.push(Item::Row(i));
            last = r.pos;
        }
        items.push(Item::Foot);
        self.me_item = mine.and_then(|i| if i < top { Some(0) } else { items.iter().position(|it| *it == Item::Row(i)) });
        let scroll = self.list.logical_scroll_top();
        self.list.reset(items.len());
        if scroll.item_ix < items.len() {
            self.list.scroll_to(scroll);
        }
        self.items = items;
    }

    // ---------- who moved ----------

    fn places(&self) -> HashMap<String, usize> {
        self.items.iter().enumerate().filter_map(|(at, it)| if let Item::Row(i) = it { Some((self.all[*i].id.clone(), at)) } else { None }).filter(|(id, _)| !id.is_empty()).collect()
    }

    fn slide_from(&mut self, before: HashMap<String, usize>) {
        let moved: HashMap<String, f32> = self.places().into_iter().filter_map(|(id, at)| before.get(&id).map(|was| *was as f32 - at as f32).filter(|d| *d != 0.0).map(|d| (id, d))).collect();
        self.slide = (!moved.is_empty()).then(|| (Instant::now(), moved));
    }

    /// Mondays start from nothing: a place against Sunday's says nothing.
    pub(crate) fn week_just_began(&self) -> bool {
        !self.by_all && chrono::Local::now().weekday() == chrono::Weekday::Mon
    }

    /// Says it when your place changed: since the last look, or once a day since yesterday.
    fn announce(&mut self, cx: &mut Context<Self>) {
        let Some(me) = self.me().filter(|m| m.pos > 0) else { return };
        if !self.is_live_week() || self.tokens && self.pick.iter().any(|p| !p.is_empty()) {
            return;
        }
        let (who, what) = (if self.friends() { "friends" } else { "all" }, if self.tokens { "tokens" } else { "xp" });
        let board = format!("{what}-{who}");
        let where_ = t(&format!("leaderboard.where.{who}.week.{what}"));
        let pos = me.pos.to_string();
        let was = cx.default_global::<Kept>().places.insert(board.clone(), me.pos);
        if let Some(was) = was.filter(|w| *w != me.pos) {
            let key = if me.pos < was { "leaderboard.climbed" } else { "leaderboard.dropped" };
            return layer::toast(tp(key, &[("pos", &pos), ("where", &where_)]), cx);
        }
        let Some(prev) = me.prev.filter(|p| *p != me.pos && was.is_none() && !self.week_just_began()) else { return };
        let today = chrono::Local::now().format("%Y-%m-%d").to_string();
        let key = format!("lb-told-{board}");
        if prefs::string(&key).as_deref() == Some(&today) {
            return;
        }
        prefs::set(&key, today);
        let key = if prev > me.pos { "leaderboard.up" } else { "leaderboard.down" };
        layer::toast(tp(key, &[("count", &(prev - me.pos).abs().to_string()), ("pos", &pos), ("where", &where_)]), cx);
    }

    /// The staging strip's PLAY: the goal's moment now, as if the goal were reached.
    pub(crate) fn play_goal(cx: &mut App) {
        if let Some(page) = cx.default_global::<Kept>().page.as_ref().and_then(WeakEntity::upgrade) {
            page.update(cx, |p, cx| p.goal_moment(cx));
        }
    }

    /// Everyone's goal of the week reached: once a week the bar fills with flame, with a short sound.
    fn goal_moment(&mut self, cx: &mut Context<Self>) {
        let c = self.board.get("community").cloned().unwrap_or_default();
        let goal = cm::n(&c, "goal");
        let forced = staging::goal_now();
        if self.tokens || self.friends() || !self.is_live_week() || goal <= 0.0 || (cm::n(&c, "seconds") < goal && !forced) {
            return;
        }
        let week = cm::opt(&c, "week").unwrap_or_else(local_monday);
        if !forced {
            if prefs::string("lb-goal-moment").as_deref() == Some(&week) {
                return;
            }
            prefs::set("lb-goal-moment", week);
        }
        orbiterm_ui::sound::play("accept");
        self.goal = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(4600)).await;
            let _ = this.update(cx, |this, cx| {
                this.goal = None;
                cx.notify();
            });
        })
        .detach();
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
        format!("{} {}", if self.tokens { cm::tokens(n as f64) } else { xp::num(n) }, self.unit())
    }

    /// "120 XP behind #3".
    pub(crate) fn behind(&self, me: &Row) -> Option<String> {
        let above = self.all.iter().find(|x| x.pos == me.pos - 1)?;
        let (gap, pos) = (self.score(above) - self.score(me), above.pos.to_string());
        Some(if gap > 0 { tp("leaderboard.behind", &[("gap", &self.gap_text(gap)), ("pos", &pos)]) } else { tp("leaderboard.level", &[("pos", &pos)]) })
    }

    pub(crate) fn ahead(&self, me: &Row) -> Option<String> {
        let below = self.all.iter().find(|x| me.pos == 1 && x.pos == 2)?;
        Some(tp("leaderboard.ahead", &[("gap", &self.gap_text(self.score(me) - self.score(below)))]))
    }

    /// "5–11 Nov": the week as a range of days.
    pub(crate) fn range_text(&self, start: &str) -> String {
        let Some(a) = parse_day(start) else { return String::new() };
        let b = a + chrono::Duration::days(6);
        let (from, to) = (a.day().to_string(), b.day().to_string());
        let (m1, m2) = (orbiterm_ui::fmt::month(a), orbiterm_ui::fmt::month(b));
        if a.month() == b.month() {
            tp("leaderboard.rangeSame", &[("from", &from), ("to", &to), ("month", m2)])
        } else {
            tp("leaderboard.rangeDiff", &[("from", &from), ("fromMonth", m1), ("to", &to), ("toMonth", m2)])
        }
    }

    /// "This week" and its days, or only the days of an older one.
    pub(crate) fn week_name(&self, start: &str) -> (String, String) {
        let cur = self.bounds().1;
        if start == cur {
            (t("leaderboard.thisWeek"), self.range_text(start))
        } else if start == add_days(&cur, -7) {
            (t("leaderboard.lastWeek"), self.range_text(start))
        } else {
            (self.range_text(start), String::new())
        }
    }

    // ---------- the choices ----------

    fn set_metric(&mut self, tokens: bool, cx: &mut Context<Self>) {
        if tokens != self.tokens {
            self.tokens = tokens;
            self.pick = Default::default();
            self.changed(true, cx);
        }
    }

    fn set_all_time(&mut self, all: bool, cx: &mut Context<Self>) {
        if all != self.by_all {
            self.by_all = all;
            self.changed(true, cx);
        }
    }

    fn set_friends(&mut self, friends: bool, cx: &mut Context<Self>) {
        if !self.picked() && friends != self.friends_pref {
            self.friends_pref = friends;
            self.changed(true, cx);
        }
    }

    pub(crate) fn go_week(&mut self, week: Option<String>, cx: &mut Context<Self>) {
        let cur = self.bounds().1;
        self.by_all = false;
        self.week = week.filter(|w| *w < cur);
        self.changed(true, cx);
    }

    fn step(&mut self, by: i64, cx: &mut Context<Self>) {
        let next = add_days(&self.active_week(), 7 * by).max(self.bounds().0);
        self.go_week(Some(next), cx);
    }

    pub(crate) fn toggle_whole(&mut self, cx: &mut Context<Self>) {
        self.whole = !self.whole;
        self.lay_out();
        cx.notify();
    }

    pub(crate) fn set_tool(&mut self, tool: &str, cx: &mut Context<Self>) {
        if self.pick[0] != tool {
            self.pick = [tool.to_owned(), String::new(), String::new()];
            self.changed(false, cx);
        }
    }

    fn set_pick(&mut self, which: usize, value: String, cx: &mut Context<Self>) {
        self.pick[which] = value;
        if which == 1 {
            self.pick[2].clear();
        }
        self.changed(false, cx);
    }

    /// The models and efforts there are numbers for.
    fn fill_menus(&mut self, cx: &mut Context<Self>) {
        let [tool, model, effort] = self.pick.clone();
        let options = cm::list(&self.board, "options");
        let of = |key: &str, now: &str, fits: &dyn Fn(&Value) -> bool| {
            let mut found: Vec<String> = Vec::new();
            for v in options.iter().filter(|o| fits(o)).map(|o| cm::s(o, key)).filter(|v| !v.is_empty()) {
                if !found.contains(&v) {
                    found.push(v);
                }
            }
            if !now.is_empty() && !found.iter().any(|v| v == now) {
                found.insert(0, now.to_owned());
            }
            found
        };
        let by_tool = |o: &Value| tool.is_empty() || cm::s(o, "tool") == tool;
        let models = of("model", &model, &by_tool);
        let efforts = of("effort", &effort, &|o| by_tool(o) && (model.is_empty() || cm::s(o, "model") == model));
        self.efforts = !efforts.is_empty();
        let any = [tp("leaderboard.anyModel", &[("ai", ai_name(&tool))]), t("leaderboard.anyEffort")];
        for (((menu, any), list), now) in self.menus.iter().zip(any).zip([models, efforts]).zip([model, effort]) {
            let all = std::iter::once((SharedString::default(), any.into())).chain(list.into_iter().map(|v| (v.clone().into(), v.into()))).collect();
            menu.update(cx, |m, cx| m.set(all, now, cx));
        }
    }

    pub(crate) fn open_person(&self, id: &str, window: &mut Window, cx: &mut App) {
        let seed = self.all.iter().find(|r| r.id == id).map(|r| r.raw.clone());
        let opts = crate::profile::Opts { from: Some("board".into()), list: self.all.iter().map(|r| r.raw.clone()).collect(), seed, edit: false };
        crate::profile::open_with(id, opts, window, cx);
    }

    /// Your own row to the middle of the list.
    fn go_to_me(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(ix) = self.me_item else { return };
        let fits = (self.list.viewport_bounds().size.height / r(ROW).to_pixels(window.rem_size()) / 2.0) as usize;
        self.list.scroll_to(ListOffset { item_ix: ix.saturating_sub(fits), offset_in_item: px(0.0) });
        cx.notify();
    }

    /// Up and down go through the people, the podium's first place first.
    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        if ev.keystroke.modifiers.modified() || !matches!(key, "up" | "down" | "home" | "end") {
            return;
        }
        let podium = (0..self.podium()).map(|i| (0, i));
        let rows = self.items.iter().enumerate().filter_map(|(at, it)| if let Item::Row(i) = it { Some((at, *i)) } else { None });
        let people: Vec<(usize, String)> = podium.chain(rows).map(|(at, i)| (at, self.all[i].id.clone())).filter(|(_, id)| !id.is_empty()).collect();
        let Some(last) = people.len().checked_sub(1) else { return };
        let now = people.iter().position(|(_, id)| self.rows_focus.get(id).is_some_and(|f| f.is_focused(window)));
        if now.is_none() && matches!(key, "home" | "end") {
            return;
        }
        let next = match (key, now) {
            ("home", _) | (_, None) => 0,
            ("end", _) => last,
            ("down", Some(i)) => (i + 1).min(last),
            (_, Some(i)) => i.saturating_sub(1),
        };
        let (at, id) = &people[next];
        self.list.scroll_to_reveal_item(*at);
        self.focus_of(id, cx).focus(window, cx);
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn focus_of(&mut self, id: &str, cx: &mut App) -> FocusHandle {
        self.rows_focus.entry(id.to_owned()).or_insert_with(|| cx.focus_handle()).clone()
    }

    fn in_front(cx: &App) -> bool {
        pages::frame(cx).is_none_or(|f| f.front_page(cx).is_some_and(|k| k == KEY))
    }

    /// This week's board refreshes every minute while the page is in front; one that comes back after longer at once.
    fn keep_fresh(&mut self, cx: &mut Context<Self>) {
        if !self.is_live_week() || !Self::in_front(cx) {
            self.timer = None;
            return;
        }
        if self.timer.is_some() || matches!(self.shown, Shown::Loading) {
            return;
        }
        let left = REFRESH.saturating_sub(self.loaded_at.map_or(REFRESH, |at| at.elapsed()));
        self.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(left).await;
            let _ = this.update(cx, |this, cx| {
                this.timer = None;
                if this.is_live_week() && Self::in_front(cx) {
                    // The answer draws the page, which arms this again.
                    this.loaded_at = Some(Instant::now());
                    this.load(true, false, cx);
                    this.keep_fresh(cx);
                }
            });
        }));
    }

    /// Something on the page moves right now.
    fn moving(&self) -> bool {
        since(self.entered) < 0.8 || since(self.grown) < 0.8 || since(self.counting) < 0.7 || since(self.ticked) < 0.3 || since(self.slide.as_ref().map(|s| s.0)) < 0.32 || since(self.goal) < 1.4
    }
}

/// A row and the space above it, in the pages' rem.
pub(crate) const ROW: f32 = 3.625;

pub(crate) fn ai_name(tool: &str) -> &str {
    match tool {
        "claude" => "Claude",
        "codex" => "Codex",
        "antigravity" => "Antigravity",
        "cursor" => "Cursor",
        other => other,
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
    let started = if live { since_monday(days_end) } else { 7 };
    let from = if live { days.len().saturating_sub(started) } else { 0 };
    let mut v: Vec<Option<i64>> = days.iter().skip(from).take(7).map(|d| Some(d.unwrap_or(0))).collect();
    v.resize(7, if live { None } else { Some(0) });
    v
}

// ---------- drawing ----------

/// The glass of what floats over the page: the bar's controls and the dock.
pub(crate) fn glass(d: Div) -> Div {
    d.rounded_full().border_1().border_color(ca("accent", 0.16)).bg(ca("glass-top", 0.55)).shadow(vec![BoxShadow { color: black().opacity(0.35), offset: point(px(0.0), px(6.0)), blur_radius: px(20.0), spread_radius: px(0.0), inset: false }])
}

/// The picked one of a control.
fn lit<T: Styled>(d: T) -> T {
    d.border_color(ca("accent", 0.5)).bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.46), 0.0), linear_color_stop(ca("accent", 0.28), 1.0))).text_color(c("hi"))
}

/// A button inside one of the bar's controls.
pub(crate) fn part(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(r(1.875))
        .rounded_full()
        .border_1()
        .border_color(transparent_black())
        .whitespace_nowrap()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("txt2"))
        .cursor(pointer())
        .role(Role::Button)
        .tab_index(0)
        .hover(|s| s.text_color(c("hi")))
        .focus_visible(|s| s.border_color(c("accent-soft")))
        .when(on, lit)
}

const PREV: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3 5 8l5 5"/></svg>"##;
const NEXT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m6 3 5 5-5 5"/></svg>"##;

impl Leaderboard {
    /// A pill of two choices with the picked one lit; the arrow keys change it too.
    fn choice(&self, id: &'static str, label: String, options: [(String, String); 2], second: bool, pick: fn(&mut Self, bool, &mut Context<Self>), cx: &mut Context<Self>) -> Stateful<Div> {
        glass(div().flex().flex_none().p(r(0.1875)))
            .id(id)
            .role(Role::RadioGroup)
            .aria_label(label)
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                if matches!(ev.keystroke.key.as_str(), "left" | "right") {
                    cx.stop_propagation();
                    pick(this, !second, cx);
                }
            }))
            .children(options.into_iter().enumerate().map(|(i, (text, hint))| {
                let on = (i == 1) == second;
                part((id, i), on)
                    .min_w(r(4.75))
                    .px(r(0.875))
                    .role(Role::RadioButton)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .aria_label(text.clone())
                    .tooltip(tip(hint))
                    .on_click(cx.listener(move |this, _, _, cx| pick(this, i == 1, cx)))
                    .child(text)
            }))
    }

    /// The floating bar: what, when, who. In one column the middle has a line of its own.
    fn bar(&self, one: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (first, cur) = self.bounds();
        let wk = self.active_week();
        let is_week = !self.by_all;
        let (at_first, at_last) = (is_week && wk <= first, self.week.is_none() || wk >= cur);
        let (name, sub) = self.week_name(&wk);
        let what = self.choice("lb-what", t("leaderboard.rankBy"), [("XP".into(), t("leaderboard.tipXp")), (t("leaderboard.tokens"), t("leaderboard.tipTokens"))], self.tokens, Self::set_metric, cx);
        let everyone = t(if self.picked() { "leaderboard.everyonePicked" } else { "leaderboard.everyoneTip" });
        let who = self.choice("lb-who", t("leaderboard.who"), [(t("leaderboard.everyone"), everyone), (t("leaderboard.friends"), t("leaderboard.friendsTip"))], self.friends(), Self::set_friends, cx);
        let step = |id: &'static str, by: i64, glyph: &'static str, off: bool, hint: &str, cx: &mut Context<Self>| {
            let hint = t(hint);
            let b = div().id(id).group(id).flex().items_center().justify_center().size(r(1.875)).rounded_full().border_1().border_color(transparent_black()).role(Role::Button).aria_label(hint.clone()).tooltip(tip(hint));
            let icon = icon(glyph, 14.0 / 12.5, c("txt2"));
            if off {
                b.opacity(0.35).child(icon)
            } else {
                b.cursor(pointer()).tab_index(0).focus_visible(|s| s.border_color(c("accent-soft"))).on_click(cx.listener(move |this, _, _, cx| this.step(by, cx))).child(icon.group_hover(id, |s| s.text_color(c("hi"))))
            }
        };
        let ends = is_week && at_last;
        let week = div()
            .flex()
            .items_center()
            .rounded_full()
            .border_1()
            .border_color(transparent_black())
            .my(px(-1.0))
            .when(is_week, lit)
            .child(step("lb-prev", -1, PREV, at_first, if at_first { "leaderboard.firstWeek" } else { "leaderboard.prevWeek" }, cx))
            .child(
                part("lb-week", false)
                    .min_w(r(10.5))
                    .px(r(0.375))
                    .gap(r(0.375))
                    .aria_label(format!("{name} {sub}"))
                    .aria_toggled(if is_week { Toggled::True } else { Toggled::False })
                    .when(is_week, |d| d.text_color(c("hi")))
                    .on_click(cx.listener(|this, _, _, cx| this.set_all_time(false, cx)))
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| match ev.keystroke.key.as_str() {
                        "left" if !at_first => this.step(-1, cx),
                        "right" if !ends => this.step(1, cx),
                        _ => {}
                    }))
                    .child(name)
                    .when(!sub.is_empty(), |d| d.child(div().text_size(u(12.0)).font_weight(FontWeight::MEDIUM).text_color(c(if is_week { "accent-pale" } else { "txt2" })).child(sub))),
            )
            .child(step("lb-next", 1, NEXT, ends, if ends { "leaderboard.newestWeek" } else { "leaderboard.nextWeek" }, cx));
        let when = glass(div().flex().flex_none().items_center().gap(r(0.125)).p(r(0.1875))).id("lb-when").role(Role::Group).aria_label(t("leaderboard.when")).child(week).child(
            part("lb-all", self.by_all)
                .px(r(0.875))
                .aria_toggled(if self.by_all { Toggled::True } else { Toggled::False })
                .aria_label(t("leaderboard.allTime"))
                .tooltip(tip(t("leaderboard.sinceTip")))
                .on_click(cx.listener(|this, _, _, cx| this.set_all_time(true, cx)))
                .child(t("leaderboard.allTime")),
        );
        let now = (is_week && !at_last).then(|| cm::round_button("lb-now", None, t("leaderboard.backNow"), false).h(r(1.875)).px(r(0.75)).text_size(u(12.0)).on_click(cx.listener(|this, _, _, cx| this.go_week(None, cx))));
        let mid = div().flex().flex_1().items_center().justify_center().gap(r(0.5)).min_w_0().child(when.backdrop(20.0, 1.6, px(999.0))).children(now);
        let bar = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .gap_x(r(0.75))
            .gap_y(r(0.5))
            .px(r(1.0))
            .pt(r(0.75))
            .pb(r(1.5))
            .bg(linear_gradient(180.0, linear_color_stop(ca("panel", 0.94), 0.6), linear_color_stop(ca("panel", 0.0), 1.0)));
        if one {
            bar.flex_col().child(div().flex().items_center().justify_between().child(what.backdrop(20.0, 1.6, px(999.0))).child(who.backdrop(20.0, 1.6, px(999.0)))).child(div().flex().child(mid))
        } else {
            bar.items_center().justify_between().child(what.backdrop(20.0, 1.6, px(999.0))).child(mid).child(who.backdrop(20.0, 1.6, px(999.0)))
        }
    }

    /// "#14 You": your row is out of sight, a pill at the foot brings you back to it.
    fn dock(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let me = self.me().filter(|_| self.away)?;
        let gap = self.behind(&me).map_or_else(String::new, |g| format!(" · {g}"));
        let face = self.avatar(&me, 32.0, 16.0, cx);
        let pill = glass(div().flex().items_center().gap(r(0.625)).max_w_full().h(r(2.75)).pl(r(0.375)).pr(r(0.875)))
            .id("lb-dock")
            .bg(c("panel").blend(ca("accent", 0.23)))
            .border_color(ca("accent", 0.5))
            .cursor(pointer())
            .text_color(c("hi"))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .role(Role::Button)
            .tab_index(0)
            .aria_label(format!("#{} {}", me.pos, t("leaderboard.youDock")))
            .focus_visible(|s| s.border_color(c("hi")))
            .on_click(cx.listener(|this, _, window, cx| this.go_to_me(window, cx)))
            .child(face)
            .child(div().font_family(orbiterm_ui::mono()).font_weight(FontWeight::EXTRA_BOLD).text_size(u(15.0)).child(format!("#{}", me.pos)))
            .child(t("leaderboard.youDock"))
            .child(orbiterm_ui::one_line(format!("{} {}{gap}", self.score_text(&me), self.unit())).text_color(c("accent-pale")).font_weight(FontWeight::MEDIUM))
            .child(icon(icons::CHEVRON_UP, 0.9, c("hi")));
        let rise = Animation::new(Duration::from_millis(300)).with_easing(cm::ease);
        Some(div().absolute().left_0().right_0().bottom(r(0.875)).px(r(1.0)).flex().justify_center().child(pill.backdrop(20.0, 1.6, px(999.0))).with_animation("lb-dock-in", rise, |d, k| d.opacity(k).bottom(r(0.125 + 0.75 * k))))
    }

    /// Both panes: the ranking and the week.
    fn main(&mut self, one: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rem = r(1.0).to_pixels(window.rem_size());
        let week_w = (self.width * 0.34).clamp(rem * 21.0, rem * 28.0);
        let tight = if one { self.width } else { self.width - week_w } < rem * 44.0;
        // Whether your own row is on the screen is known once the list has laid itself out.
        let look = {
            let this = cx.weak_entity();
            canvas(|_, _, _| (), move |_, _, _, cx| {
                let this = this.clone();
                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| {
                        let view = this.list.viewport_bounds();
                        let away = this.me_item.is_some_and(|ix| this.list.bounds_for_item(ix).is_none_or(|b| b.bottom() <= view.top() + px(60.0) || b.top() >= view.bottom() - px(8.0)));
                        if away != this.away {
                            this.away = away;
                            cx.notify();
                        }
                    });
                });
            })
            .absolute()
            .size_0()
        };
        let ranking = list(self.list.clone(), cx.processor(move |this, ix: usize, window, cx| this.item(ix, one, tight, window, cx))).size_full();
        // The list by what it holds: who, and for when.
        let when = if self.by_all { t("leaderboard.allTimeLower") } else { self.week_name(&self.active_week()).0 };
        let ranking = div().id("lb-list").role(Role::List).aria_label(format!("{}, {when}", t(if self.friends() { "leaderboard.youAndFriends" } else { "leaderboard.everyoneLabel" }))).size_full().child(ranking);
        let rank = div().relative().flex_1().min_w_0().min_h_0().child(ranking).child(look).children(self.dock(cx));
        let week = self.week_pane(one, if one { self.width } else { week_w }, window, cx);
        let pane = div().id("lb-week-pane").flex_none().overflow_y_scroll().track_scroll(&self.week_scroll).child(week);
        if one {
            div().size_full().flex().flex_col().child(pane.w_full().max_h(relative(0.62)).border_b_1().border_color(orbiterm_ui::hair())).child(rank).into_any_element()
        } else {
            let ground = linear_gradient(180.0, linear_color_stop(ca("accent", 0.08), 0.0), linear_color_stop(ca("accent", 0.0), 0.42));
            div().size_full().flex().child(rank).child(pane.w(week_w).h_full().border_l_1().border_color(orbiterm_ui::hair()).bg(ground)).into_any_element()
        }
    }
}

impl Render for Leaderboard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.keep_fresh(cx);
        if self.moving() && !cx.reduce_motion() {
            window.request_animation_frame();
        }
        let one = self.width > px(0.0) && self.width < r(56.0).to_pixels(window.rem_size());
        let alone = self.all.is_empty() || self.friends() && self.is_live_week() && self.all.len() == 1 && self.all[0].me;
        let off = self.offline || matches!(&self.shown, Shown::Failed(c) if c == "offline");
        let (body, meta) = match &self.shown {
            Shown::Loading => (self.skeleton(one, cx), t("common.loading")),
            Shown::Failed(_) if off => (self.message("offline", one, cx), t("leaderboard.metaOffline")),
            Shown::Failed(_) => (self.message("error", one, cx), t("leaderboard.metaError")),
            Shown::Ready if alone => (self.message(if self.friends() { "friends" } else { "empty" }, one, cx), t("leaderboard.metaNone")),
            Shown::Ready => (self.main(one, window, cx), tp(if self.friends() { "leaderboard.metaFriends" } else { "leaderboard.metaAll" }, &[("n", &xp::num(self.total()))])),
        };
        let this = cx.weak_entity();
        let measure = canvas(
            move |bounds, _, cx| {
                let this = this.clone();
                cx.defer(move |cx| {
                    let _ = this.update(cx, |s, cx| {
                        if (s.width - bounds.size.width).abs() > px(1.0) {
                            s.width = bounds.size.width;
                            cx.notify();
                        }
                    });
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let strips = staging::strips(cx);
        orbiterm_ui::panel(t("cloud.view.leaderboard"), meta).size_full().track_focus(&self.focus).on_key_down(cx.listener(Self::key)).children(strips).child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .font_family(cm::sans())
                .text_size(u(13.0))
                .line_height(relative(1.4))
                .text_color(c("txt"))
                .child(measure)
                .child(body)
                .child(self.bar(one, cx)),
        )
    }
}
