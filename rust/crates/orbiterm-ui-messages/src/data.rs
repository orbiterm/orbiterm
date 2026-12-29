//! The friends snapshot and a chat's pieces as plain values: what social.js and messages.js read off the API's JSON, and how
//! they write times and names.

use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Timelike};
use orbiterm_base::{i18n, t, tp};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

/// The admin's moderation mode is on: the friends page shows who is invisible.
static MODERATING: AtomicBool = AtomicBool::new(false);

pub fn set_moderating(on: bool) {
    MODERATING.store(on, Ordering::Relaxed);
}

pub fn text<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

pub fn count(v: &Value, k: &str) -> i64 {
    v.get(k).and_then(Value::as_i64).unwrap_or(0)
}

pub fn flag(v: &Value, k: &str) -> bool {
    match v.get(k) {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// A time the API sends (an ISO string, or milliseconds) in milliseconds.
pub fn millis(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::String(s)) => DateTime::parse_from_rfc3339(s).map_or(0, |d| d.timestamp_millis()),
        Some(v) => v.as_f64().map_or(0, |n| n as i64),
        None => 0,
    }
}

pub fn tag4(n: i64) -> String {
    format!("#{n:04}")
}

/// Someone as a request or a mutual friend shows them.
#[derive(Clone, Debug, Default)]
pub struct Person {
    pub id: String,
    pub name: String,
    pub tag: i64,
    pub level: i64,
    pub avatar: Option<String>,
    pub admin: bool,
}

impl Person {
    pub fn from(v: &Value) -> Person {
        Person {
            id: text(v, "id").into(),
            name: text(v, "name").into(),
            tag: count(v, "tag"),
            level: count(v, "level").max(count(&v["xp"], "level")),
            avatar: v.get("avatar").and_then(Value::as_str).filter(|a| !a.is_empty()).map(str::to_owned),
            admin: v.get("admin") == Some(&Value::Bool(true)),
        }
    }

    pub fn handle(&self) -> String {
        format!("{}{}", self.name, tag4(self.tag))
    }
}

#[derive(Clone, Debug)]
pub struct Request {
    pub id: String,
    pub at: i64,
    pub who: Person,
    /// Friends in common, when the API says (`None`: not told).
    pub mutual: Option<(i64, Vec<Person>)>,
}

impl Request {
    pub fn from(v: &Value, key: &str) -> Request {
        let who = Person::from(&v[key]);
        let mutual = v[key].get("mutual").filter(|m| m.is_object()).map(|m| (count(m, "count"), m["people"].as_array().into_iter().flatten().map(Person::from).collect()));
        Request { id: text(v, "id").into(), at: millis(v.get("at")), who, mutual }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Last {
    pub body: String,
    pub at: i64,
    pub mine: bool,
    pub sealed: bool,
}

/// What a friend's nudge button knows (social.js `nudge`).
#[derive(Clone, Debug, Default)]
pub struct Nudge {
    pub unread: i64,
    /// Mine, and when, of the newest.
    pub last: Option<(bool, i64)>,
    pub ready_at: i64,
    pub why: String,
    pub off: bool,
    pub outdated: bool,
    pub away: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Friend {
    pub id: String,
    pub name: String,
    pub tag: i64,
    pub nick: Option<String>,
    pub presence: String,
    pub afk: bool,
    pub avatar: Option<String>,
    pub level: i64,
    pub last24: Option<i64>,
    /// Their active seconds ever and this week's days with time: None when they keep them to themselves.
    pub total: Option<i64>,
    pub week: Option<i64>,
    pub days: Vec<i64>,
    /// The flame on their card today: 0 none, 1 orange, 2 the hottest.
    pub fire: i64,
    /// The badge they display: its id and tier.
    pub badge: Option<(String, i64)>,
    pub admin: bool,
    pub unread: i64,
    pub last: Option<Last>,
    pub atk_unseen: i64,
    pub atk_last: Option<(bool, i64)>,
    pub nudge: Nudge,
}

impl Friend {
    pub fn from(v: &Value) -> Friend {
        let x = &v["xp"];
        let last = v.get("last").filter(|l| l.is_object()).map(|l| Last { body: text(l, "body").into(), at: millis(l.get("at")), mine: flag(l, "mine"), sealed: flag(l, "sealed") || matches!(text(l, "enc"), "locked" | "bad") });
        let n = &v["nudge"];
        let pair = |o: &Value| o.get("last").filter(|l| l.is_object()).map(|l| (flag(l, "mine"), millis(l.get("at"))));
        Friend {
            id: text(v, "id").into(),
            name: text(v, "name").into(),
            tag: count(v, "tag"),
            nick: v.get("nick").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_owned),
            presence: v.get("presence").and_then(Value::as_str).filter(|p| !p.is_empty()).unwrap_or("offline").to_owned(),
            afk: flag(v, "afk"),
            avatar: v.get("avatar").and_then(Value::as_str).filter(|a| !a.is_empty()).map(str::to_owned),
            level: count(x, "level"),
            last24: x.get("last24").and_then(Value::as_i64),
            total: x.get("total").and_then(Value::as_i64),
            week: x.get("week").and_then(Value::as_i64),
            days: x["days"].as_array().into_iter().flatten().map(|d| d.as_i64().unwrap_or(0)).collect(),
            fire: count(x, "fire"),
            badge: v.get("badge").map(|b| (text(b, "id").to_owned(), count(b, "tier"))).filter(|b| !b.0.is_empty()),
            admin: v.get("admin") == Some(&Value::Bool(true)),
            unread: count(v, "unread"),
            last,
            atk_unseen: count(&v["attack"], "unseen"),
            atk_last: pair(&v["attack"]),
            nudge: Nudge {
                unread: count(n, "unread"),
                last: pair(n),
                ready_at: millis(n.get("readyAt")),
                why: text(n, "why").into(),
                off: flag(n, "off"),
                outdated: flag(n, "outdated"),
                away: flag(n, "away"),
            },
        }
    }

    pub fn handle(&self) -> String {
        format!("{}{}", self.name, tag4(self.tag))
    }

    /// What you call them: the nickname you gave, else their name#tag.
    pub fn label(&self) -> String {
        self.nick.clone().unwrap_or_else(|| self.handle())
    }

    /// The short name a chat shows: the nickname, else their name.
    pub fn short(&self) -> String {
        self.nick.clone().unwrap_or_else(|| self.name.clone())
    }

    /// Unread messages, unseen attacks and unread nudges together.
    pub fn unread_all(&self) -> i64 {
        self.unread + self.atk_unseen + self.nudge.unread
    }

    /// Someone's "invisible" reads as offline, unless the admin's moderation mode is on (moderation.js `seen`).
    pub fn seen(&self) -> &str {
        if self.presence == "invisible" && !MODERATING.load(Ordering::Relaxed) { "offline" } else { &self.presence }
    }

    pub fn on(&self) -> bool {
        self.seen() != "offline"
    }
}

/// Who a block, a tab or a card is about: a friend, you, or someone who isn't a friend any more.
#[derive(Clone, Debug, Default)]
pub struct Who {
    pub id: String,
    pub me: bool,
    pub gone: bool,
    /// What you call them: the nickname, else the name without its tag.
    pub short: String,
    /// Their name#tag; empty for someone gone.
    pub handle: String,
    pub tag: i64,
    pub nick: bool,
    pub presence: String,
    pub afk: bool,
    pub avatar: Option<String>,
    pub admin: bool,
    pub badge: Option<(String, i64)>,
    pub xp: Option<WhoXp>,
}

#[derive(Clone, Debug, Default)]
pub struct WhoXp {
    pub level: i64,
    /// Yours: today's active seconds.
    pub today: i64,
    pub last24: Option<i64>,
    pub week: i64,
    /// None: they keep their activity to themselves.
    pub total: Option<i64>,
}

impl From<&Friend> for Who {
    fn from(f: &Friend) -> Who {
        Who {
            id: f.id.clone(),
            short: f.short(),
            handle: f.handle(),
            tag: f.tag,
            nick: f.nick.is_some(),
            presence: f.presence.clone(),
            afk: f.afk,
            avatar: f.avatar.clone(),
            admin: f.admin,
            badge: f.badge.clone(),
            xp: (f.level > 0).then(|| WhoXp { level: f.level, today: 0, last24: f.last24, week: f.week.unwrap_or(0), total: f.total }),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Me {
    pub id: String,
    pub name: String,
    pub tag: i64,
    pub status: String,
    pub nudges: bool,
    pub admin: bool,
    pub nudge_price: Option<i64>,
    pub balance: Option<i64>,
}

impl Me {
    pub fn from(v: &Value) -> Me {
        let orb = &v["orb"];
        Me {
            id: text(v, "id").into(),
            name: text(v, "name").into(),
            tag: count(v, "tag"),
            status: v.get("status").and_then(Value::as_str).unwrap_or("online").to_owned(),
            nudges: v.get("nudges") != Some(&Value::Bool(false)),
            admin: v.get("admin") == Some(&Value::Bool(true)),
            nudge_price: orb.get("nudgePrice").and_then(Value::as_i64).filter(|p| *p > 0),
            balance: orb.get("balance").and_then(Value::as_i64),
        }
    }
}

// ----- how a friend's state reads -----

pub fn presence_label(presence: &str, afk: bool) -> String {
    if afk && presence == "idle" {
        return t("social.presence.afk");
    }
    match presence {
        "online" | "idle" | "dnd" | "invisible" | "offline" => t(&format!("social.presence.{presence}")),
        other => other.to_owned(),
    }
}

/// The colour token of a presence (`--st` in messages.css).
pub fn presence_token(presence: &str) -> &'static str {
    match presence {
        "online" => "green",
        "idle" => "amber",
        "dnd" => "red",
        _ => "dim",
    }
}

// ----- times -----

fn local(ms: i64) -> DateTime<Local> {
    Local.timestamp_millis_opt(ms).single().unwrap_or_else(Local::now)
}

pub fn now() -> i64 {
    Local::now().timestamp_millis()
}

/// "3:45 PM", in Turkish "15:45".
pub fn clock(ms: i64) -> String {
    let d = local(ms);
    if i18n::lang() == "tr" {
        return format!("{:02}:{:02}", d.hour(), d.minute());
    }
    let h = match d.hour() % 12 {
        0 => 12,
        h => h,
    };
    format!("{h}:{:02} {}", d.minute(), if d.hour() < 12 { "AM" } else { "PM" })
}

/// A line's own time beside it, the clock without AM/PM.
pub fn gutter(ms: i64) -> String {
    let d = local(ms);
    if i18n::lang() == "tr" {
        return format!("{:02}:{:02}", d.hour(), d.minute());
    }
    let h = match d.hour() % 12 {
        0 => 12,
        h => h,
    };
    format!("{h}:{:02}", d.minute())
}

const WEEKDAYS_EN: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const WEEKDAYS_TR: [&str; 7] = ["Pazartesi", "Salı", "Çarşamba", "Perşembe", "Cuma", "Cumartesi", "Pazar"];
const MONTHS_EN: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_TR: [&str; 12] = ["Ocak", "Şubat", "Mart", "Nisan", "Mayıs", "Haziran", "Temmuz", "Ağustos", "Eylül", "Ekim", "Kasım", "Aralık"];

fn weekday_long(d: &DateTime<Local>) -> &'static str {
    (if i18n::lang() == "tr" { WEEKDAYS_TR } else { WEEKDAYS_EN })[d.weekday().num_days_from_monday() as usize]
}

/// A day's line: "Wednesday, November 12, 2025", in Turkish "12 Kasım 2025 Çarşamba".
pub fn day_line(ms: i64) -> String {
    let d = local(ms);
    if i18n::lang() == "tr" {
        return format!("{} {} {} {}", d.day(), MONTHS_TR[d.month0() as usize], d.year(), weekday_long(&d));
    }
    format!("{}, {} {}, {}", weekday_long(&d), MONTHS_EN[d.month0() as usize], d.day(), d.year())
}

fn days_ago(ms: i64) -> i64 {
    let (a, b) = (local(ms).date_naive(), Local::now().date_naive());
    b.signed_duration_since(a).num_days()
}

/// "Nov 12, 2025", in Turkish "12 Kas 2025".
fn medium_date(ms: i64) -> String {
    let d = local(ms);
    let day = NaiveDate::from_ymd_opt(d.year(), d.month(), d.day()).unwrap_or_default();
    if i18n::lang() == "tr" { format!("{} {} {}", d.day(), orbiterm_ui::fmt::month(day), d.year()) } else { format!("{} {}, {}", orbiterm_ui::fmt::month(day), d.day(), d.year()) }
}

/// A block's stamp: "3:45 PM" today, "Yesterday 3:45 PM", the weekday within five days, else the date.
pub fn stamp(ms: i64) -> String {
    let n = days_ago(ms);
    let time = clock(ms);
    if n <= 0 {
        time
    } else if n == 1 {
        tp("messages.stamp.yesterday", &[("time", &time)])
    } else if n < 5 {
        tp("messages.stamp.at", &[("day", weekday_long(&local(ms))), ("time", &time)])
    } else {
        tp("messages.stamp.at", &[("day", &medium_date(ms)), ("time", &time)])
    }
}

/// A time's tooltip: the date and the clock.
pub fn full(ms: i64) -> String {
    format!("{}, {}", medium_date(ms), clock(ms))
}

/// The day a time falls on, to tell where a new day starts.
pub fn day_of(ms: i64) -> NaiveDate {
    local(ms).date_naive()
}

/// Short ages: 2m, 3h, 2d.
pub fn age_short(ms: i64) -> String {
    let m = ((now() - ms) / 60_000).max(1);
    if m < 60 {
        tp("cloud.age.m", &[("n", &m.to_string())])
    } else if m < 1440 {
        tp("cloud.age.h", &[("n", &(m / 60).to_string())])
    } else {
        tp("cloud.age.d", &[("n", &(m / 1440).to_string())])
    }
}

/// "5 Nov"
pub fn day_month(ms: i64) -> String {
    orbiterm_ui::fmt::day(local(ms).date_naive())
}

/// When a request came: "2h" within a day, "Yesterday", then its date.
pub fn request_when(ms: i64) -> String {
    if now() - ms < 86_400_000 {
        return age_short(ms);
    }
    if days_ago(ms) == 1 { t("common.time.yesterday") } else { day_month(ms) }
}

/// "just now", "3 min ago", "2 h ago" (the notices' "last said … · {ago}").
pub fn ago(ms: i64) -> String {
    let m = ((now() - ms) / 60_000).max(0);
    if m < 1 {
        t("common.time.now")
    } else if m < 60 {
        tp("common.time.min", &[("count", &m.to_string())])
    } else if m < 1440 {
        tp("common.time.hour", &[("count", &(m / 60).to_string())])
    } else {
        tp("common.time.day", &[("count", &(m / 1440).to_string())])
    }
}

/// "42 min", "1h 20m": a friend's seconds today.
pub fn active(seconds: i64) -> String {
    orbiterm_cloud::xp::dur(seconds)
}

// ----- text that holds <b>, <em>, <q> from the catalogs -----

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Plain,
    Bold,
    Quote,
}

/// A catalog text's few tags (`<b>`, `<em>`, `<q>`) read into pieces, and only then its `{values}` put in: a name or a message
/// that holds a tag stays text.
pub fn rich(src: &str, values: &[(&str, &str)]) -> Vec<(String, Tone)> {
    let mut out: Vec<(String, Tone)> = Vec::new();
    let mut tone = Tone::Plain;
    let mut rest = src;
    let mut push = |text: &str, tone: Tone| {
        if text.is_empty() {
            return;
        }
        let mut text = text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
        // One pass from the left: a value that holds "{ago}" isn't filled in again.
        let mut from = 0;
        while let Some((at, (key, value))) = values.iter().filter_map(|v| text[from..].find(&format!("{{{}}}", v.0)).map(|i| (i + from, v))).min_by_key(|(i, _)| *i) {
            text.replace_range(at..at + key.len() + 2, value);
            from = at + value.len();
        }
        out.push((text, tone));
    };
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>') else { break };
        let next = match &rest[open + 1..open + close] {
            "b" | "em" => Tone::Bold,
            "q" => Tone::Quote,
            _ => Tone::Plain,
        };
        push(&rest[..open], tone);
        if next == Tone::Quote {
            push("\u{201C}", tone);
        } else if tone == Tone::Quote {
            push("\u{201D}", next);
        }
        tone = next;
        rest = &rest[open + close + 1..];
    }
    push(rest, tone);
    out
}

/// The same without its tags.
pub fn plain(src: &str, values: &[(&str, &str)]) -> String {
    rich(src, values).into_iter().map(|s| s.0).collect()
}

/// What a message says in one line, for previews: code says so, an older encrypted one says that.
pub fn preview(body: &str, sealed: bool) -> String {
    if sealed {
        return t("social.preview.sealed");
    }
    let text = crate::text::strip_code(body);
    if text.is_empty() && body.contains("```") { t("social.preview.code") } else { text }
}
