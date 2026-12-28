//! The friends snapshot and a chat's pieces as plain values: what social.js and messages.js read off the API's JSON, and how
//! they write times and names.

use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone, Timelike};
use orbiterm_base::{i18n, t, tp};
use serde_json::Value;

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
    pub last24: i64,
    /// Their active seconds ever, this week's days with time, and the flame: None when they keep them to themselves.
    pub total: Option<i64>,
    pub week: Option<i64>,
    pub days: Vec<i64>,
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
            last24: count(x, "last24"),
            total: x.get("total").and_then(Value::as_i64),
            week: x.get("week").and_then(Value::as_i64),
            days: x["days"].as_array().into_iter().flatten().map(|d| d.as_i64().unwrap_or(0)).collect(),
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

    pub fn on(&self) -> bool {
        self.presence != "offline" && !self.presence.is_empty()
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

/// An ORB amount as the pages write it: floored to two decimals, never rounded up.
pub fn orb_text(units: i64) -> String {
    let v = units.abs() / 100;
    let (whole, cents) = (v / 100, v % 100);
    if i18n::lang() == "tr" { format!("{whole},{cents:02}") } else { format!("{whole}.{cents:02}") }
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

#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub text: String,
    pub bold: bool,
    pub quote: bool,
}

/// A catalog text with its few tags (`<b>`, `<em>`, `<q>`, `<small>`) as spans.
pub fn rich(src: &str) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    let (mut bold, mut quote) = (false, false);
    let mut rest = src;
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>') else { break };
        let tag = &rest[open + 1..open + close];
        let known = matches!(tag, "b" | "/b" | "em" | "/em" | "q" | "/q" | "small" | "/small");
        if !known {
            out.push(Span { text: rest[..open + 1].to_owned(), bold, quote });
            rest = &rest[open + 1..];
            continue;
        }
        if open > 0 {
            out.push(Span { text: rest[..open].to_owned(), bold, quote });
        }
        match tag {
            "b" | "em" => bold = true,
            "/b" | "/em" => bold = false,
            "q" => {
                quote = true;
                out.push(Span { text: "\u{201C}".into(), bold, quote: false });
            }
            "/q" => {
                quote = false;
                out.push(Span { text: "\u{201D}".into(), bold, quote: false });
            }
            _ => {}
        }
        rest = &rest[open + close + 1..];
    }
    if !rest.is_empty() {
        out.push(Span { text: rest.to_owned(), bold, quote });
    }
    out
}

/// The same without its tags.
pub fn plain(src: &str) -> String {
    rich(src).into_iter().map(|s| s.text).collect::<String>().replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// What a message says in one line, for previews: code says so, an older encrypted one says that.
pub fn preview(body: &str, sealed: bool) -> String {
    if sealed {
        return t("social.preview.sealed");
    }
    let text = crate::text::strip_code(body);
    if text.is_empty() && body.contains("```") { t("social.preview.code") } else { text }
}
