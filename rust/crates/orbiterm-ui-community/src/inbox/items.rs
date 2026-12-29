//! What the list is made of: the model's parts turned into rows (one kind each), and the words each row and sheet use.

use super::hooks;
use super::model::{DAY, KEEP, Model, at_ms_key};
use crate::common::{people, since as age};
use crate::notes;
use chrono::Datelike;
use gpui::*;
use orbiterm_base::{dates, i18n::grouped, now_ms, prefs, t, tp};
use orbiterm_cloud::cloud::State;
use orbiterm_cloud::xp;
use orbiterm_ui::fmt::{self, local};
use orbiterm_ui::c;
use serde_json::Value;
use std::collections::HashMap;

pub const BADGE_DAYS: f64 = 60.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    All,
    News,
    Badges,
    Friends,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::All, Filter::News, Filter::Badges, Filter::Friends];

    pub fn key(self) -> &'static str {
        match self {
            Filter::All => "all",
            Filter::News => "news",
            Filter::Badges => "badges",
            Filter::Friends => "friends",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Update,
    Release,
    Dev,
    Comment,
    Badge,
    Level,
    Week,
    Friend,
    Stack,
    Goal,
    NoteInvite,
    EnvInvite,
}

/// A published build's notes.
#[derive(Clone, Debug, Default)]
pub struct Rel {
    pub version: String,
    pub notes: String,
    pub build: i64,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub kind: Kind,
    pub f: Filter,
    pub at: f64,
    pub unread: bool,
    pub pinned: bool,
    /// The notification, badge, level, week, feed line or invite as the server (or the app) wrote it.
    pub v: Value,
    pub rel: Option<Rel>,
    pub current: bool,
    pub kids: Vec<Item>,
    pub all: Vec<Item>,
    pub more: i64,
    /// A friend's moment: "badge", "fire", "top", "accepted".
    pub what: String,
}

impl Item {
    fn new(id: String, kind: Kind, f: Filter, at: f64, unread: bool, v: Value) -> Item {
        Item { id, kind, f, at, unread, pinned: false, v, rel: None, current: false, kids: Vec::new(), all: Vec::new(), more: 0, what: String::new() }
    }
}

/// Every item with its kids in one list.
pub fn flat(list: &[Item]) -> Vec<&Item> {
    list.iter().flat_map(|i| if i.kids.is_empty() { vec![i] } else { i.kids.iter().collect() }).collect()
}

pub fn find<'a>(list: &'a [Item], id: &str) -> Option<&'a Item> {
    list.iter().find_map(|i| if i.id == id { Some(i) } else { i.kids.iter().find(|k| k.id == id) })
}

// ---------- time ----------

fn day_number(ms: f64) -> i64 {
    local(ms).date_naive().num_days_from_ce() as i64
}

pub fn days_ago(ms: f64) -> i64 {
    day_number(now_ms()) - day_number(ms)
}

/// The list's heading of a time: today, yesterday, this week, earlier.
pub fn section(ms: f64) -> &'static str {
    match days_ago(ms) {
        n if n <= 0 => "today",
        1 => "yesterday",
        n if n < 7 => "week",
        _ => "earlier",
    }
}

/// `{ hour: '2-digit', minute: '2-digit' }`: "11:30 PM" in English, "23:30" in Turkish.
fn hm(ms: f64) -> String {
    if orbiterm_base::i18n::lang() == "tr" { fmt::hour(ms) } else { local(ms).format("%I:%M %p").to_string() }
}

/// A row's time: 12m, 3h today; the clock yesterday; the weekday this week; the date before.
pub fn row_time(ms: f64) -> String {
    if ms <= 0.0 {
        return String::new();
    }
    let n = days_ago(ms);
    let s = ((now_ms() - ms) / 1000.0).max(0.0) as i64;
    if n <= 0 {
        if s < 60 {
            t("inbox.time.now")
        } else if s < 3600 {
            tp("inbox.time.m", &[("n", &(s / 60).to_string())])
        } else {
            tp("inbox.time.h", &[("n", &(s / 3600).to_string())])
        }
    } else if n == 1 {
        hm(ms)
    } else if n < 7 {
        fmt::weekday(ms).to_owned()
    } else {
        fmt::day(local(ms).date_naive())
    }
}

/// A sheet's: "Today, 12:08 PM", "Wednesday, November 11, 02:02 PM", "11 Kasım Çarşamba, 14:02".
pub fn full_time(ms: f64) -> String {
    let n = days_ago(ms);
    let day = match n {
        n if n <= 0 => t("common.time.today"),
        1 => t("common.time.yesterday"),
        _ => {
            let d = local(ms).date_naive();
            let (weekday, day) = (dates::weekday(d.weekday().num_days_from_monday() as usize), dates::day_text(d.day(), d.month(), None));
            if crate::common::lang() == "tr" { format!("{day} {weekday}") } else { format!("{weekday}, {day}") }
        }
    };
    format!("{day}, {}", hm(ms))
}

pub fn ago_short(ms: f64) -> String {
    if now_ms() - ms < DAY { age(ms) } else { full_time(ms) }
}

/// "last week" for two weeks, then "the week of 9 Nov".
pub fn week_word(start: &str, cap: bool) -> String {
    let Ok(d) = chrono::NaiveDate::parse_from_str(start, "%Y-%m-%d") else { return String::new() };
    let age = now_ms() - d.and_hms_opt(0, 0, 0).map_or(0.0, |x| x.and_utc().timestamp_millis() as f64);
    let w = if age < 14.0 * DAY { t("inbox.week.last") } else { tp("inbox.week.ofDate", &[("date", &fmt::day(d))]) };
    if cap { crate::common::cap(&w) } else { w }
}

pub fn week_range(start: &str) -> String {
    let Ok(a) = chrono::NaiveDate::parse_from_str(start, "%Y-%m-%d") else { return String::new() };
    let b = a + chrono::Days::new(6);
    fmt::range(a, b)
}

pub fn num(n: i64) -> String {
    grouped(n)
}

// ---------- the words of a release ----------

pub fn short_version(v: &str) -> String {
    v.trim_start_matches(['v', 'V']).split('.').take(2).collect::<Vec<_>>().join(".")
}

// ---------- people ----------

pub struct Who {
    pub id: String,
    pub friend: bool,
    pub name: String,
    pub tag: Option<i64>,
    pub avatar: Option<String>,
    pub presence: String,
    pub level: Option<i64>,
    pub rank: String,
    pub rc: Hsla,
    pub admin: bool,
    pub xp: Value,
}

pub fn warm() -> Hsla {
    rgb(0xffb057).into()
}

pub use orbiterm_ui::person::rank_color;

/// Who a moment is about: what is known of them (their picture, level, presence), else the line's name.
pub fn who(m: &Model, w: &Value) -> Who {
    let id = w["id"].as_str().unwrap_or_default().to_owned();
    let f = (!id.is_empty()).then(|| m.friends.iter().find(|f| f["id"] == id.as_str())).flatten();
    let level = f.and_then(|f| f["xp"]["level"].as_i64());
    let s = |v: Option<&Value>, k: &str| v.and_then(|v| v[k].as_str()).filter(|s| !s.is_empty()).map(str::to_owned);
    Who {
        friend: f.is_some(),
        name: s(f, "nick").or_else(|| s(f, "name")).or_else(|| s(Some(w), "name")).unwrap_or_else(|| "?".into()),
        tag: f.and_then(|f| f["tag"].as_i64()).or_else(|| w["tag"].as_i64()),
        avatar: s(f, "avatar"),
        presence: s(f, "presence").unwrap_or_default(),
        rank: level.map(|l| xp::rank(l).name()).unwrap_or_default(),
        rc: level.map_or_else(warm, rank_color),
        admin: f.and_then(|f| f["admin"].as_bool()).unwrap_or(false) || w["admin"].as_bool() == Some(true),
        xp: f.map(|f| f["xp"].clone()).unwrap_or(Value::Null),
        level,
        id,
    }
}

/// Who hands a shared env over: whoever invited you, else its owner, with their picture as the invite carries it.
pub fn env_from(m: &Model, env: &Value) -> Who {
    let from = if env["invitedBy"].is_object() { &env["invitedBy"] } else { &env["owner"] };
    let mut w = who(m, from);
    if w.avatar.is_none() {
        w.avatar = from["avatar"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    }
    w
}

// ---------- badges ----------

pub fn badge_name(b: &Value, cx: &mut App) -> String {
    let id = b["id"].as_str().unwrap_or_default();
    let own = b["name"].as_str().unwrap_or_default();
    if let Some(f) = hooks::get(cx).badge_name.clone() {
        let n = f(id, own, cx);
        if !n.is_empty() {
            return n;
        }
    }
    if own.is_empty() { t("inbox.badge.fallback") } else { own.to_owned() }
}

pub fn tier_name(b: &Value, cx: &mut App) -> String {
    let (id, tier) = (b["id"].as_str().unwrap_or_default(), b["tier"].as_i64().unwrap_or(1));
    let tiered = b["tiered"].as_bool().or_else(|| b["tiers"].as_i64().map(|t| t > 1));
    hooks::get(cx).tier_name.clone().map(|f| f(id, tier, tiered, cx)).unwrap_or_default()
}

pub fn metal(id: &str, tier: i64, cx: &App) -> Hsla {
    hooks::get(cx).metal.clone().map_or_else(warm, |f| f(id, tier))
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

/// A badge's rarity as the API wrote it ("4", "0.4"), whatever it sent.
pub fn pct(v: &Value) -> String {
    let n = number(v).unwrap_or(0.0).to_string();
    if crate::common::lang() == "tr" { n.replace('.', ",") } else { n }
}

pub fn rare(v: &Value) -> bool {
    number(v).is_some_and(|r| r <= 5.0)
}

// ---------- the items ----------

/// Who wrote a comment: a friend as the app knows them, anyone else by the name and picture the notification carries.
pub fn comment_who(m: &Model, n: &Value) -> Who {
    let p = &n["params"];
    let by = if p["by"].is_object() { p["by"].clone() } else { serde_json::json!({ "name": p["name"] }) };
    let mut w = who(m, &by);
    if w.avatar.is_none() {
        w.avatar = by["avatar"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
    }
    w
}

/// The words of a profile comment as the notification carries them, the bad words masked while your filter is on.
pub fn comment_text(n: &Value) -> String {
    let s = n["params"]["text"].as_str().or_else(|| n["body"].as_str()).unwrap_or_default();
    if prefs::bool("content.filterProfanity", true) { orbiterm_cloud::profanity::mask(s) } else { s.to_owned() }
}

pub fn comment_plain(n: &Value) -> String {
    spoilers(&comment_text(n), &t("messages.comment.spoiler"))
}

/// Runs of three or more blocks stand for a spoiler the API covered.
pub fn spoilers(s: &str, word: &str) -> String {
    let mut out = String::new();
    let mut run = 0;
    for ch in s.chars() {
        if ch == '\u{2588}' {
            run += 1;
            continue;
        }
        if run > 0 {
            if run >= 3 { out.push_str(word) } else { out.extend(std::iter::repeat_n('\u{2588}', run)) }
            run = 0;
        }
        out.push(ch);
    }
    if run >= 3 { out.push_str(word) } else { out.extend(std::iter::repeat_n('\u{2588}', run)) }
    out
}

pub fn comment_more(it: &Item) -> String {
    if it.more > 0 { tp("messages.comment.more", &[("count", &it.more.to_string()), ("n", &it.more.to_string())]) } else { String::new() }
}

pub fn collect(m: &Model, st: &State, build: i64, version: &str) -> Vec<Item> {
    let since = if m.is_open { m.snap } else { m.seen_at };
    let mut out: Vec<Item> = Vec::new();
    let mut cms: Vec<Item> = Vec::new();
    if let Some(n) = &m.notes {
        for x in &n.notifications {
            let at = crate::common::iso_ms(&x.at).unwrap_or(0.0);
            let v = serde_json::json!({ "id": x.id, "title": x.title, "body": x.body, "kind": x.kind, "params": x.params });
            let it = Item::new(format!("n:{}", x.id), Kind::Dev, Filter::News, at, m.fresh.contains(&x.id.to_string()) || !x.read, v);
            if x.kind.as_deref() == Some("profile_comment") { cms.push(it) } else { out.push(it) }
        }
    }
    if !cms.is_empty() {
        cms.sort_by(|a, b| b.at.total_cmp(&a.at));
        let fresh = cms.iter().filter(|k| k.unread).count() as i64;
        let mut it = Item::new("cm".into(), Kind::Comment, Filter::Friends, cms[0].at, fresh > 0, cms[0].v.clone());
        it.more = (fresh - 1).max(0);
        it.all = cms;
        out.push(it);
    }
    let cur = crate::notes::find(&m.releases, version, build);
    for (i, r) in m.releases.iter().enumerate() {
        if build > 0 && r.build > build {
            continue;
        }
        let current = Some(i) == cur;
        let mut it = Item::new(format!("r:{}", r.version), Kind::Release, Filter::News, crate::common::iso_ms(&r.published_at).unwrap_or(0.0), current && (m.wn_unread || m.rel_fresh), Value::Null);
        it.rel = Some(Rel { version: r.version.clone(), notes: r.notes.clone(), build: r.build });
        it.current = current;
        out.push(it);
    }
    if let Some(b) = m.badges.as_ref().and_then(|b| b["badges"].as_array()) {
        for b in b {
            let at = at_ms_key(b, "earnedAt");
            let tier = b["tier"].as_i64().unwrap_or(0);
            if tier == 0 || at == 0.0 || now_ms() - at > BADGE_DAYS * DAY {
                continue;
            }
            out.push(Item::new(format!("b:{}:{tier}", b["id"].as_str().unwrap_or_default()), Kind::Badge, Filter::Badges, at, at > since, b.clone()));
        }
    }
    for l in &m.levels {
        let at = l["at"].as_f64().unwrap_or(0.0);
        out.push(Item::new(format!("l:{}:{}", l["level"], at), Kind::Level, Filter::Badges, at, at > since, l.clone()));
    }
    for w in &m.weeks {
        let at = w["at"].as_f64().unwrap_or(0.0);
        out.push(Item::new(format!("w:{}", w["week"].as_str().unwrap_or_default()), Kind::Week, Filter::Badges, at, at > since, w.clone()));
    }
    if m.feed_on {
        let mut groups: Vec<(String, Vec<Item>)> = Vec::new();
        for l in &m.feed {
            let at = crate::common::iso_ms(l["at"].as_str().unwrap_or_default()).unwrap_or(0.0);
            if now_ms() - at > KEEP {
                continue;
            }
            let what = l["kind"].as_str().unwrap_or_default().to_owned();
            let kind = if what == "goal" { Kind::Goal } else { Kind::Friend };
            let mut it = Item::new(format!("f:{}", l["id"].as_str().unwrap_or_default()), kind, Filter::Friends, at, at > since, l.clone());
            it.what = what.clone();
            if (what == "badge" || what == "fire") && l["mine"].as_bool() != Some(true) {
                let key = format!("s:{what}:{}", day_number(at));
                let at_g = match groups.iter().position(|(k, _)| *k == key) {
                    Some(i) => i,
                    None => {
                        groups.push((key, Vec::new()));
                        groups.len() - 1
                    }
                };
                let g = &mut groups[at_g].1;
                // One flame line per person per day: a flame that went up a tier twice keeps its highest line.
                let dup = if what == "fire" { g.iter().position(|k| k.v["who"]["id"] == l["who"]["id"]) } else { None };
                match dup {
                    None => g.push(it),
                    Some(d) if l["tier"].as_i64().unwrap_or(0) > g[d].v["tier"].as_i64().unwrap_or(0) => g[d] = it,
                    _ => {}
                }
            } else {
                out.push(it);
            }
        }
        for (key, mut kids) in groups {
            if kids.len() < 2 {
                out.extend(kids);
                continue;
            }
            kids.sort_by(|a, b| b.at.total_cmp(&a.at));
            let mut s = Item::new(key, Kind::Stack, Filter::Friends, kids[0].at, kids.iter().any(|k| k.unread), Value::Null);
            s.what = kids[0].what.clone();
            s.kids = kids;
            out.push(s);
        }
        for a in &m.accepted {
            let at = a["at"].as_f64().unwrap_or(0.0);
            let mut it = Item::new(format!("a:{}:{at}", a["id"].as_str().unwrap_or_default()), Kind::Friend, Filter::Friends, at, at > since, serde_json::json!({ "who": a }));
            it.what = "accepted".into();
            out.push(it);
        }
    }
    for n in &m.note_invites {
        let at = at_ms_key(n, "updatedAt");
        out.push(Item::new(format!("ni:{}", n["id"].as_str().unwrap_or_default()), Kind::NoteInvite, Filter::Friends, if at > 0.0 { at } else { now_ms() }, true, n.clone()));
    }
    for n in &m.env_invites {
        let at = at_ms_key(n, "updatedAt");
        out.push(Item::new(format!("ei:{}", n["id"].as_str().unwrap_or_default()), Kind::EnvInvite, Filter::Friends, if at > 0.0 { at } else { now_ms() }, true, n.clone()));
    }
    out.sort_by(|a, b| b.at.total_cmp(&a.at));
    // An update waiting to go in: pinned above them all, never filtered out.
    if let Some(u) = &st.update {
        let mut it = Item::new("u".into(), Kind::Update, Filter::News, 0.0, false, Value::Null);
        it.rel = Some(Rel { version: u.version.clone(), notes: u.notes.clone(), build: u.build });
        it.pinned = true;
        out.insert(0, it);
    }
    out
}

// ---------- what each kind says ----------

pub fn accent_of(it: &Item, m: &Model, cx: &App) -> Hsla {
    match it.kind {
        Kind::Release | Kind::Update | Kind::Week => c("amber"),
        Kind::Badge => metal(it.v["id"].as_str().unwrap_or_default(), it.v["tier"].as_i64().unwrap_or(1), cx),
        Kind::Level => rank_color(it.v["level"].as_i64().unwrap_or(1)),
        Kind::Friend => who(m, &it.v["who"]).rc,
        Kind::Stack | Kind::Goal => warm(),
        _ => c("accent"),
    }
}

pub fn rank_changed(l: &Value) -> bool {
    let level = l["level"].as_i64().unwrap_or(1);
    xp::rank(level).id != xp::rank(l["from"].as_i64().unwrap_or(level - 1)).id
}

pub fn friend_title(m: &Model, it: &Item, cx: &mut App) -> String {
    let l = &it.v;
    let n = who(m, &l["who"]).name;
    match it.what.as_str() {
        "badge" => {
            let b = &l["badge"];
            let tn = tier_name(b, cx);
            let badge = format!("{}{}", badge_name(b, cx), if tn.is_empty() { String::new() } else { format!(" · {tn}") });
            tp("inbox.friend.badge", &[("name", &n), ("badge", &badge)])
        }
        "fire" => tp(if l["tier"] == 2 { "inbox.friend.fire.hottest" } else { "inbox.friend.fire.on" }, &[("name", &n)]),
        "top" => {
            if l["mine"].as_bool() == Some(true) { t("inbox.friend.top.mine") } else { tp("inbox.friend.top", &[("name", &n)]) }
        }
        "accepted" => tp("inbox.friend.accepted", &[("name", &n)]),
        _ => String::new(),
    }
}

/// What a badge's own line says about how it's earned (empty when the API gave none).
pub fn badge_how(m: &Model, b: &Value) -> String {
    m.badges.as_ref().and_then(|x| x["badges"].as_array()).and_then(|a| a.iter().find(|x| x["id"] == b["id"])).and_then(|x| x["how"].as_str()).unwrap_or_default().to_owned()
}

pub fn friend_prev(m: &Model, it: &Item) -> String {
    let l = &it.v;
    match it.what.as_str() {
        "badge" => {
            let b = &l["badge"];
            let how = badge_how(m, b);
            if !how.is_empty() {
                how
            } else if !b["rare"].is_null() {
                tp("inbox.friend.badge.pct", &[("pct", &pct(&b["rare"]))])
            } else {
                String::new()
            }
        }
        "fire" => {
            if l["tier"] == 2 {
                return t("inbox.friend.fire.week");
            }
            let x = who(m, &l["who"]).xp;
            let today = x["today"].as_i64().unwrap_or(0);
            let s = if today > 0 { today } else { x["last24"].as_i64().unwrap_or(0) };
            if s > 0 { tp(if today > 0 { "inbox.friend.fire.today" } else { "inbox.friend.fire.last24" }, &[("dur", &xp::dur(s))]) } else { t("inbox.friend.fire.among") }
        }
        "top" => t("inbox.friend.top.prev"),
        "accepted" => t("inbox.friend.accepted.prev"),
        _ => String::new(),
    }
}

/// One entry per person in a stack.
pub fn stack_people(m: &Model, it: &Item) -> Vec<Who> {
    let mut seen: Vec<String> = Vec::new();
    let mut out = Vec::new();
    for k in &it.kids {
        let w = who(m, &k.v["who"]);
        let key = if w.id.is_empty() { w.name.clone() } else { w.id.clone() };
        if !seen.contains(&key) {
            seen.push(key);
            out.push(w);
        }
    }
    out
}

pub fn stack_names(m: &Model, it: &Item) -> String {
    let ppl = stack_people(m, it);
    let v: Vec<String> = ppl.iter().map(|p| if ppl.iter().filter(|q| q.name == p.name).count() > 1 && p.tag.is_some() { format!("{}#{}", p.name, p.tag.unwrap_or(0)) } else { p.name.clone() }).collect();
    people(&v)
}

fn stack_title(m: &Model, it: &Item) -> String {
    let ppl = stack_people(m, it);
    if it.what == "badge" {
        if ppl.len() > 1 {
            tp("inbox.stack.badges.many", &[("count", &ppl.len().to_string())])
        } else {
            tp("inbox.stack.badges.one", &[("name", &ppl[0].name), ("count", &it.kids.len().to_string())])
        }
    } else {
        tp(if days_ago(it.at) <= 0 { "inbox.stack.fire.today" } else { "inbox.stack.fire.past" }, &[("count", &ppl.len().to_string())])
    }
}

/// A shared note's name, its passwords and keys as dots, as the notes show them. None when it has none.
pub fn note_title(n: &Value) -> Option<String> {
    n["title"].as_str().filter(|s| !s.is_empty()).map(orbiterm_notes::secrets::veil)
}

pub fn guest(cx: &App) -> bool {
    hooks::get(cx).guest.clone().is_some_and(|g| g(cx))
}

pub fn title_of(m: &Model, it: &Item, cx: &mut App) -> String {
    match it.kind {
        Kind::Release => tp("inbox.release.here", &[("version", &it.rel.as_ref().map(|r| r.version.clone()).unwrap_or_default())]),
        Kind::Update => tp("inbox.release.ready", &[("version", &it.rel.as_ref().map(|r| r.version.clone()).unwrap_or_default())]),
        Kind::Dev => {
            let s = it.v["title"].as_str().unwrap_or_default();
            if s.is_empty() { t("inbox.dev.from") } else { s.to_owned() }
        }
        Kind::Comment => tp("messages.comment.line", &[("name", &comment_who(m, &it.v).name)]),
        Kind::Badge => {
            let tn = tier_name(&it.v, cx);
            tp("inbox.badge.earned", &[("badge", &format!("{}{}", badge_name(&it.v, cx), if tn.is_empty() { String::new() } else { format!(" · {tn}") }))])
        }
        Kind::Level => {
            let level = it.v["level"].as_i64().unwrap_or(1);
            if rank_changed(&it.v) {
                tp("inbox.level.rankUp", &[("level", &level.to_string()), ("rank", &xp::rank(level).name())])
            } else {
                tp("inbox.level.title", &[("n", &level.to_string())])
            }
        }
        Kind::Week => t("inbox.week.final"),
        Kind::Friend => friend_title(m, it, cx),
        Kind::Stack => stack_title(m, it),
        Kind::Goal => t("inbox.goal.title"),
        Kind::NoteInvite => {
            let from = if it.v["invitedBy"].is_object() { &it.v["invitedBy"] } else { &it.v["owner"] };
            let title = note_title(&it.v).unwrap_or_else(|| t("inbox.noteInvite.fallback"));
            tp("inbox.noteInvite.title", &[("name", &who(m, from).name), ("title", &title)])
        }
        Kind::EnvInvite => {
            let from = if it.v["invitedBy"].is_object() { &it.v["invitedBy"] } else { &it.v["owner"] };
            tp("inbox.envInvite.title", &[("name", &who(m, from).name), ("title", it.v["title"].as_str().unwrap_or_default())])
        }
    }
}

pub fn prev_of(m: &Model, it: &Item, cx: &mut App) -> String {
    match it.kind {
        Kind::Release => {
            let r = it.rel.clone().unwrap_or_default();
            let (top, _) = notes::arrange(&r.notes, &m.votes_for(&r.version));
            let word = |l: &notes::Line| match notes::parts(&l.text) {
                ("", _) => notes::short(&l.text),
                (topic, _) => topic.to_owned(),
            };
            top.iter().take(3).map(word).collect::<Vec<_>>().join(" · ")
        }
        Kind::Update => t("inbox.release.restart"),
        Kind::Dev => it.v["body"].as_str().unwrap_or_default().lines().take_while(|l| !l.trim().is_empty()).collect::<Vec<_>>().join(" "),
        Kind::Comment => {
            let said = comment_plain(&it.v);
            if said.is_empty() { String::new() } else { format!("\u{201c}{said}\u{201d}") }
        }
        Kind::Badge => {
            let b = &it.v;
            if !b["rare"].is_null() {
                tp(if rare(&b["rare"]) { "inbox.badge.prev.rare" } else { "inbox.badge.prev" }, &[("pct", &pct(&b["rare"]))])
            } else {
                b["how"].as_str().unwrap_or_default().to_owned()
            }
        }
        Kind::Level => {
            let level = it.v["level"].as_i64().unwrap_or(1);
            match xp::RANKS.iter().find(|r| r.from > level) {
                Some(nx) => tp("inbox.level.next", &[("rank", &nx.name()), ("level", &nx.from.to_string())]),
                None => tp("inbox.level.top", &[("rank", &xp::rank(level).name())]),
            }
        }
        Kind::Week => {
            let w = &it.v;
            tp("inbox.week.prev", &[("place", &num(w["place"].as_i64().unwrap_or(0))), ("total", &num(w["total"].as_i64().unwrap_or(0))), ("when", &week_word(w["week"].as_str().unwrap_or_default(), false))])
        }
        Kind::Friend => friend_prev(m, it),
        Kind::Stack => stack_names(m, it),
        Kind::Goal => tp("inbox.goal.prev", &[("hours", &num(it.v["hours"].as_i64().unwrap_or(0)))]),
        Kind::NoteInvite => t(if guest(cx) { "inbox.noteInvite.signIn.prev" } else { "inbox.noteInvite.prev" }),
        Kind::EnvInvite => t(if guest(cx) { "inbox.noteInvite.signIn.prev" } else { "inbox.envInvite.prev" }),
    }
}

/// The unread dot's count per filter, for the little dots in the tabs.
pub fn unread_by(all: &[Item]) -> HashMap<&'static str, bool> {
    let mut out = HashMap::new();
    for it in flat(all) {
        if it.unread && !it.pinned {
            out.insert(it.f.key(), true);
        }
    }
    out
}
