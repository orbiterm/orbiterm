//! What the list is made of: the model's parts turned into rows (one kind each), and the words each row and sheet use.

use super::hooks;
use super::model::{DAY, KEEP, Model, at_ms_key};
use chrono::{Datelike, Local, TimeZone};
use gpui::*;
use orbiterm_base::{i18n::grouped, now_ms, prefs, t, tp};
use orbiterm_cloud::cloud::State;
use orbiterm_cloud::xp;
use orbiterm_ui::{c, fmt};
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
    pub published: f64,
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

fn local(ms: f64) -> chrono::DateTime<Local> {
    Local.timestamp_millis_opt(ms as i64).single().unwrap_or_else(Local::now)
}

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
        fmt::hour(ms)
    } else if n < 7 {
        fmt::weekday(ms).to_owned()
    } else {
        fmt::day(local(ms).date_naive())
    }
}

/// A sheet's: Today, 12:08 · Wed 11 Nov, 14:02.
pub fn full_time(ms: f64) -> String {
    let n = days_ago(ms);
    let day = match n {
        n if n <= 0 => t("common.time.today"),
        1 => t("common.time.yesterday"),
        _ => format!("{} {}", fmt::weekday(ms), fmt::date(ms)),
    };
    format!("{day}, {}", fmt::hour(ms))
}

pub fn ago_short(ms: f64) -> String {
    if now_ms() - ms < DAY { fmt::ago(ms) } else { full_time(ms) }
}

/// "last week" for two weeks, then "the week of 9 Nov".
pub fn week_word(start: &str, cap: bool) -> String {
    let Ok(d) = chrono::NaiveDate::parse_from_str(start, "%Y-%m-%d") else { return String::new() };
    let age = now_ms() - d.and_hms_opt(0, 0, 0).map_or(0.0, |x| x.and_utc().timestamp_millis() as f64);
    let w = if age < 14.0 * DAY { t("inbox.week.last") } else { tp("inbox.week.ofDate", &[("date", &fmt::day(d))]) };
    if cap {
        let mut ch = w.chars();
        ch.next().map(|f| f.to_uppercase().collect::<String>() + ch.as_str()).unwrap_or_default()
    } else {
        w
    }
}

pub fn week_range(start: &str) -> String {
    let Ok(a) = chrono::NaiveDate::parse_from_str(start, "%Y-%m-%d") else { return String::new() };
    let b = a + chrono::Days::new(6);
    if a.month() == b.month() { format!("{}–{} {}", a.day(), b.day(), fmt::month(a)) } else { format!("{} – {}", fmt::day(a), fmt::day(b)) }
}

pub fn num(n: i64) -> String {
    grouped(n)
}

// ---------- the words of a release ----------

/// "0.21.0", "0.21", "v0.21.0-staging" are one version.
pub fn norm_version(v: &str) -> String {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let v = v.split('-').next().unwrap_or(v);
    let mut v = v.to_owned();
    while v.ends_with(".0") {
        v.truncate(v.len() - 2);
    }
    v
}

pub fn short_version(v: &str) -> String {
    v.trim_start_matches(['v', 'V']).split('.').take(2).collect::<Vec<_>>().join(".")
}

/// The text of a "(Windows)" or "(Mac only)" mark inside parentheses, if the line has one for `name`: its byte range.
fn mark(line: &str, name: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(open) = line[from..].find('(') {
        let open = from + open;
        let close = open + line[open..].find(')')?;
        let inner = line[open + 1..close].trim().to_lowercase();
        let inner = inner.strip_prefix("yalnızca").or_else(|| inner.strip_prefix("sadece")).map_or(inner.as_str(), str::trim_start);
        let inner = inner.strip_suffix("only").map_or(inner, str::trim_end);
        let ok = inner == name || (name == "mac" && inner == "macos");
        if ok {
            return Some((open, close + 1));
        }
        from = close + 1;
    }
    None
}

/// A release's lines for this platform: a line for the other one goes, a line marked for this one loses the mark.
pub fn release_lines(notes: &str) -> Vec<String> {
    let (other, own) = if cfg!(windows) { ("mac", "windows") } else { ("windows", "mac") };
    notes
        .split('\n')
        .map(|l| l.trim().trim_start_matches(['-', '•', '*']).trim().to_owned())
        .filter(|l| {
            let lower = l.to_lowercase();
            let prefix = lower.strip_prefix(other).is_some_and(|r| r.trim_start().starts_with(':'));
            !l.is_empty() && !prefix && mark(l, other).is_none()
        })
        .map(|l| match mark(&l, own) {
            Some((a, b)) => format!("{}{}", l[..a].trim_end(), &l[b..]).trim().to_owned(),
            None => l,
        })
        .collect()
}

/// A line's topic (before the ":") and the rest.
pub fn parts(text: &str) -> (String, String) {
    if let Some(i) = text.find(':') {
        let topic = &text[..i];
        let rest = &text[i + 1..];
        if (1..=40).contains(&topic.chars().count()) && rest.starts_with(char::is_whitespace) && !rest.trim().is_empty() {
            return (topic.to_owned(), rest.trim_start().to_owned());
        }
    }
    (String::new(), text.to_owned())
}

/// One short line: no credits, up to its first full stop or semicolon.
pub fn short_line(l: &str) -> String {
    let lower = l.to_lowercase();
    let cut = ["thanks to", "teşekkürler"].iter().filter_map(|k| lower.find(k)).min();
    let s = cut.map_or(l, |i| &l[..l.char_indices().map(|(b, _)| b).find(|b| *b >= i).unwrap_or(l.len())]);
    let s = s.trim_end().trim_end_matches('.').trim_end();
    let mut end = s.len();
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    for w in chars.windows(2) {
        if matches!(w[0].1, '.' | ';') && w[1].1.is_whitespace() {
            end = w[0].0;
            break;
        }
    }
    s[..end].trim().to_owned()
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 3).map(|w| w.strip_suffix('s').unwrap_or(w).to_owned()).collect()
}

#[derive(Clone)]
pub struct Line {
    pub text: String,
    pub voted: bool,
}

/// A release as it shows: what you voted for first, each marked, then the others as written. (highlights, the rest)
pub fn arrange(notes: &str, voted: &[String]) -> (Vec<Line>, Vec<Line>) {
    let mut rest: Vec<Line> = release_lines(notes).into_iter().map(|text| Line { text, voted: false }).collect();
    let mut first = Vec::new();
    for title in voted {
        let w = words(title);
        let at = rest.iter().position(|l| words(&parts(&l.text).0).iter().any(|x| w.contains(x)));
        first.push(match at {
            Some(i) => Line { voted: true, ..rest.remove(i) },
            None => Line { text: title.clone(), voted: true },
        });
    }
    let n = first.len().max(3);
    let mut all = first;
    all.extend(rest);
    let more = all.split_off(n.min(all.len()));
    (all, more)
}

/// The release of the version you are on: by its build, else its number, else the newest one before it.
pub fn current_release(rels: &[Rel], version: &str, build: i64) -> Option<usize> {
    let v = norm_version(version);
    rels.iter()
        .position(|r| build > 0 && r.build == build)
        .or_else(|| rels.iter().position(|r| norm_version(&r.version) == v))
        .or_else(|| if build > 0 { rels.iter().position(|r| r.build < build) } else { None })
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

pub fn rank_color(level: i64) -> Hsla {
    let (r, g, b) = xp::rank(level.max(1)).color;
    rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32).into()
}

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

/// A badge's rarity as a number whatever the API sent.
pub fn pct(v: &Value) -> i64 {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0).round() as i64
}

pub fn rare(v: &Value) -> bool {
    !v.is_null() && v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).is_some_and(|r| r <= 5.0)
}

/// A list of names ("Ada, Lin, Sam"): the pages' conjunction has no key in the catalogs.
fn names(list: &[String]) -> String {
    list.join(", ")
}

// ---------- the items ----------

fn comment_who(m: &Model, n: &Value) -> Who {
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
    let rels: Vec<Rel> = if cfg!(windows) { Vec::new() } else { m.releases.iter().map(|r| Rel { version: r.version.clone(), notes: r.notes.clone(), build: r.build, published: crate::common::iso_ms(&r.published_at).unwrap_or(0.0) }).collect() };
    let cur = current_release(&rels, version, build);
    for (i, r) in rels.iter().enumerate() {
        if build > 0 && r.build > build {
            continue;
        }
        let is_cur = Some(i) == cur;
        let mut it = Item::new(format!("r:{}", r.version), Kind::Release, Filter::News, r.published, is_cur && (m.wn_unread || m.rel_fresh), Value::Null);
        it.rel = Some(r.clone());
        it.current = is_cur;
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
            let mut it = Item::new(format!("f:{}", l["id"].as_str().unwrap_or_default()), kind, if kind == Kind::Goal { Filter::Friends } else { Filter::Friends }, at, at > since, l.clone());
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
    if let (Some(u), false) = (&st.update, cfg!(windows)) {
        let mut it = Item::new("u".into(), Kind::Update, Filter::News, 0.0, false, Value::Null);
        it.rel = Some(Rel { version: u.version.clone(), notes: u.notes.clone(), build: u.build, published: 0.0 });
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
fn badge_how(m: &Model, b: &Value) -> String {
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
                tp("inbox.friend.badge.pct", &[("pct", &pct(&b["rare"]).to_string())])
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
    names(&v)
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
            let title = it.v["title"].as_str().filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| t("inbox.noteInvite.fallback"));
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
            let (top, _) = arrange(it.rel.as_ref().map_or("", |r| r.notes.as_str()), &m.votes_for(it.rel.as_ref().map_or("", |r| r.version.as_str())));
            top.iter().take(3).map(|l| {
                let p = parts(&l.text).0;
                if p.is_empty() { short_line(&l.text) } else { p }
            }).collect::<Vec<_>>().join(" · ")
        }
        Kind::Update => t("inbox.release.restart"),
        Kind::Dev => it.v["body"].as_str().unwrap_or_default().split("\n\n").next().unwrap_or_default().to_owned(),
        Kind::Comment => {
            let said = comment_plain(&it.v);
            if said.is_empty() { String::new() } else { format!("\u{201c}{said}\u{201d}") }
        }
        Kind::Badge => {
            let b = &it.v;
            if !b["rare"].is_null() {
                tp(if rare(&b["rare"]) { "inbox.badge.prev.rare" } else { "inbox.badge.prev" }, &[("pct", &pct(&b["rare"]).to_string())])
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
