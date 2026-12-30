//! Your ORB (the economy, CONTRACT v3) and the year-end Orbited (Wrapped). All money is in units of 1/10000 ORB. Ports the
//! `orb` parts of social.js and cloud.js, and the API calls of wrapped.js.

use crate::client::{ApiResult, Client, decode};
use orbiterm_base::i18n::grouped;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// Your ORB as the heartbeat and `GET v1/orb/me` answer it (api/src/orb.ts orbState).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Orb {
    pub balance: Option<i64>,
    pub rate_per_hour: Option<i64>,
    pub daily_cap_min: Option<i64>,
    pub earned_today_seconds: Option<i64>,
    pub earned_today: Option<i64>,
    pub attack_price: Option<i64>,
    pub nudge_price: Option<i64>,
    pub shield_min: Option<i64>,
    pub cooldown_min: Option<i64>,
    pub cancel_cooldown_min: Option<i64>,
    pub hits_per_day_max: Option<i64>,
}

impl Orb {
    /// What is set in `other` replaces what is here (`{ ...O, ...o }`).
    pub fn merge(&mut self, other: &Orb) {
        macro_rules! take {
            ($($f:ident),*) => { $(if other.$f.is_some() { self.$f = other.$f; })* };
        }
        take!(balance, rate_per_hour, daily_cap_min, earned_today_seconds, earned_today, attack_price, nudge_price, shield_min, cooldown_min, cancel_cooldown_min, hits_per_day_max);
    }
}

/// `GET v1/orb/me`: your ORB and its last moves.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct OrbMe {
    pub orb: Option<Orb>,
    /// The API's clock.
    pub now: i64,
    /// The last 50 moves, the newest first.
    pub ledger: Vec<Move>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Move {
    /// Milliseconds.
    pub at: f64,
    pub kind: String,
    pub delta: i64,
    pub balance_after: i64,
    /// The attack it paid for or gave back.
    pub r#ref: Option<String>,
    pub day: Option<String>,
    pub target: Option<Target>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Target {
    pub id: String,
    pub name: Option<String>,
}

pub fn orb_me(c: &Client) -> ApiResult<OrbMe> {
    c.get("v1/orb/me")
}

/// An amount as the pages show it: floored to 2 decimals, never rounded up; `signed` adds + or the minus sign.
pub fn orb_text(units: i64, signed: bool) -> String {
    let abs = units.unsigned_abs();
    let whole = (abs / 10_000) as i64;
    let cents = (abs % 10_000) / 100;
    let n = format!("{}{}{cents:02}", grouped(whole), decimal_point());
    if signed { format!("{}{n}", if units < 0 { '\u{2212}' } else { '+' }) } else { n }
}

fn decimal_point() -> char {
    if orbiterm_base::i18n::lang() == "tr" { ',' } else { '.' }
}

/// 12.40 up to 99,999.99, then 123.45K and 1.23M so the top bar still fits (cloud.js orbNum).
pub fn orb_num(units: i64) -> String {
    let v = (units.max(0) / 100) as f64 / 100.0;
    if v < 1e5 {
        return orb_text(units.max(0), false);
    }
    let (d, u) = if v < 1e6 { (1e3, 'K') } else { (1e6, 'M') };
    format!("{:.2}{u}", ((v / d) * 100.0).floor() / 100.0)
}

/// Your ORB kept from `GET v1/orb/me`, the friends snapshot (`me.orb`), every `orb` push and the answers of a fire or a
/// cancel. A heartbeat's copy is taken only when no live copy came in the last few seconds: it is a little older than a
/// push, and matters when the socket is down.
#[derive(Debug, Default)]
pub struct OrbState {
    orb: Option<Orb>,
    live_at: Option<Instant>,
}

impl OrbState {
    pub fn get(&self) -> Option<&Orb> {
        self.orb.as_ref()
    }

    /// `beat`: this copy came with a heartbeat.
    pub fn set(&mut self, o: &Orb, beat: bool) {
        if beat && self.live_at.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return;
        }
        if !beat {
            self.live_at = Some(Instant::now());
        }
        self.orb.get_or_insert_with(Orb::default).merge(o);
    }

    /// A live event: `orb` carries your ORB, `orb_settings` the shared numbers (price, limits, rate). Returns true when
    /// `GET v1/orb/me` and the friends list are to be loaded again (the price or the rules changed).
    pub fn event(&mut self, ev: &Value) -> bool {
        match ev.get("type").and_then(Value::as_str) {
            Some("orb") => {
                if let Some(o) = ev.get("orb").and_then(|o| decode::<Orb>(o.clone()).ok()) {
                    self.set(&o, false);
                }
                false
            }
            Some("orb_settings") => {
                if let Some(o) = ev.get("settings").and_then(|o| decode::<Orb>(o.clone()).ok()) {
                    self.orb.get_or_insert_with(Orb::default).merge(&o);
                }
                true
            }
            _ => false,
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Orbited, the year-end Wrapped

/// `GET v1/wrapped`: whether Orbited is live and has your numbers. Any error (a 404 from an older API included) means "not
/// live", silently.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Wrapped {
    pub live: bool,
    pub season: String,
    /// The numbers for the in-app story.
    pub data: Option<Value>,
    pub watched: bool,
    pub watched_version: Option<i64>,
    pub sent_at: Option<String>,
    pub video: Option<WrappedVideo>,
    /// The story to play live, a page of the API's; an API without one leaves the video.
    pub story: Option<Story>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Story {
    pub url: String,
}

/// The pre-rendered video the API offers (araştırma/orbited/VIDEO-CONTRACT.md); `OrbitedVideo` downloads it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WrappedVideo {
    pub version: i64,
    pub url: String,
    pub sha256: String,
    pub bytes: i64,
    pub duration_ms: i64,
    /// Where each part begins, in milliseconds.
    pub chapters: Vec<i64>,
    pub poster_url: Option<String>,
}

pub fn wrapped(c: &Client) -> ApiResult<Wrapped> {
    c.get("v1/wrapped")
}

/// The story was started (the start button): from now on it is watched on the account too. `version`: the video's.
pub fn mark_watched(c: &Client, season: &str, version: Option<i64>) -> ApiResult<Value> {
    let body = match version {
        Some(v) if v != 0 => json!({ "season": season, "version": v }),
        _ => json!({ "season": season }),
    };
    c.post("v1/wrapped/watched", &body)
}

/// Whether a wrapped is "watched" from what the API said (`watched`, `watchedVersion`) and what this computer kept (`local`:
/// the keys in its own storage). With a video it belongs to the version of the file that is ready.
pub fn is_watched(w: &Wrapped, src_version: i64, local: impl Fn(&str) -> bool) -> bool {
    let sent = w.sent_at.as_deref().and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).map_or(0, |d| d.timestamp_millis());
    let suffix = if sent != 0 { format!(".s{sent}") } else { String::new() };
    if w.video.is_some() {
        return w.watched_version.unwrap_or(0) >= src_version || local(&format!("orbited.opened.{}.v{src_version}{suffix}", w.season));
    }
    w.watched || local(&format!("orbited.opened.{}{suffix}", w.season)) || (sent == 0 && local(&format!("wrapped.opened.{}", w.season)))
}
