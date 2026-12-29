//! The friends snapshot and a chat's pieces as plain values: what social.js and messages.js read off the API's JSON, and how
//! they write times and names.

use chrono::{DateTime, Datelike, Local, NaiveDate, Timelike};
use orbiterm_base::{dates, i18n, t, tp};
pub use orbiterm_base::json::{flag, int as count, millis, text};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};

/// The admin's moderation mode is on: the friends page shows who is invisible.
static MODERATING: AtomicBool = AtomicBool::new(false);

pub fn set_moderating(on: bool) {
    MODERATING.store(on, Ordering::Relaxed);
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
    /// `xp.level` of the person's own object: the notice cards read only this.
    pub xp_level: i64,
    pub avatar: Option<String>,
    pub admin: bool,
}

impl Person {
    pub fn from(v: &Value) -> Person {
        Person {
            id: text(v, "id").into(),
            name: text(v, "name").into(),
            tag: count(v, "tag"),
            level: count(v, "level"),
            xp_level: count(&v["xp"], "level"),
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

// ----- times -----

fn local(ms: i64) -> DateTime<Local> {
    orbiterm_ui::fmt::local(ms as f64)
}

pub fn now() -> i64 {
    Local::now().timestamp_millis()
}

/// A line's own time beside it, the clock without AM/PM.
pub fn gutter(ms: i64) -> String {
    let d = local(ms);
    if i18n::lang() == "tr" {
        return tr_clock(&d);
    }
    let h = match d.hour() % 12 {
        0 => 12,
        h => h,
    };
    format!("{h}:{:02}", d.minute())
}

/// Turkish 24-hour clock as the page writes it with `hour: 'numeric'`: WebKit (Mac) drops the leading zero ("1:49"), Chromium keeps it.
fn tr_clock(d: &DateTime<Local>) -> String {
    if cfg!(target_os = "macos") { format!("{}:{:02}", d.hour(), d.minute()) } else { format!("{:02}:{:02}", d.hour(), d.minute()) }
}

/// The clock of a block's stamp and of a time's tooltip (messages.js `clock`).
pub(crate) fn clock(ms: i64) -> String {
    if i18n::lang() == "tr" { tr_clock(&local(ms)) } else { orbiterm_ui::fmt::time_of_day(ms as f64) }
}

fn weekday_long(d: &DateTime<Local>) -> &'static str {
    dates::weekday(d.weekday().num_days_from_monday() as usize)
}

/// A day's line: "Wednesday, November 12, 2025", in Turkish "12 Kasım 2025 Çarşamba".
pub fn day_line(ms: i64) -> String {
    let d = local(ms);
    let (day, name) = (dates::day_text(d.day(), d.month(), Some(d.year())), weekday_long(&d));
    if i18n::lang() == "tr" { format!("{day} {name}") } else { format!("{name}, {day}") }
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

/// "42 min", "1h 20m": a friend's seconds today.
pub fn active(seconds: i64) -> String {
    orbiterm_cloud::xp::dur(seconds)
}
