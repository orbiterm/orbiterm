//! The leaderboard page (cloud.js "the leaderboard", leaderboard.css): two panes under one floating bar. On the left the
//! ranking (`board_rank`), on the right the week day by day (`board_week`). The bar holds the three questions: what it ranks by
//! (XP or tokens), when (a week, stepped back and forth, or all time) and who (everyone or friends).
//!
//! Loading follows today's rules: a board kept less than 30 s is shown at once, an older one is shown and then refreshed in
//! the background; this week's board refreshes every minute while the page is in front; once it is on the screen the week
//! before it is fetched quietly so stepping back is instant. Nothing runs while the page isn't in front.

mod controls;
mod frame;
mod load;
mod places;

pub(crate) use frame::{glass, part};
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
use orbiterm_ui::fade::{Edge, faded};
use orbiterm_ui::hand::{self, Looks, either};
use orbiterm_ui::notice::light;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, icon, icons, layer, tip};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

const PREV: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M10 3 5 8l5 5"/></svg>"##;
const NEXT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="m6 3 5 5-5 5"/></svg>"##;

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
    /// How tall the head (the podium) was when it was last on the screen.
    head_tall: Pixels,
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
    /// The place on the podium the pointer is over.
    pub(crate) over: Option<usize>,
    pub(crate) grown: Option<Instant>,
    pub(crate) counting: Option<Instant>,
    counted: bool,
    pub(crate) ticked: Option<Instant>,
    pub(crate) slide: Option<Slide>,
    pub(crate) goal: Option<Instant>,
    /// The control of the bar whose choice was changed, and when.
    slid: Option<(&'static str, Instant)>,
    _subs: Vec<Subscription>,
}

impl Page for Leaderboard {
    fn title(&self, _: &App) -> SharedString {
        t("cloud.view.leaderboard").into()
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
            head_tall: px(0.0),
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
            over: None,
            grown: None,
            counting: None,
            counted: false,
            ticked: None,
            slide: None,
            goal: None,
            slid: None,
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

    // ---------- what is asked ----------

    // ---------- who moved ----------

    // ---------- the numbers ----------

    // ---------- the choices ----------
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
        "antigravity" => c(either("orange", "violet")),
        "cursor" => c(either("cyan", "sky")),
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
        orbiterm_ui::panel_numbered(t("cloud.view.leaderboard"), meta, Some(1)).size_full().track_focus(&self.focus).on_key_down(cx.listener(Self::key)).children(strips).child(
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
