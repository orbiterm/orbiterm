//! The leaderboard: the board by metric, friends or everyone, this week or all time; the token board; the feed of what
//! happened. Ports the data side of social.js's board and cloud.js's leaderboard.

use crate::client::{ApiResult, Client, enc};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A board kept this long is shown at once and then refreshed in the background.
pub const STALE_AFTER: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Board {
    pub rows: Vec<Value>,
    pub me: Option<Value>,
    pub total: Option<i64>,
    pub week: Option<String>,
}

/// What a board is asked for: `by` ("xp", "time", "tokens"…), friends only, a week (Monday, `YYYY-MM-DD`) or all time.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct BoardQuery {
    pub by: String,
    pub friends: bool,
    pub week: Option<String>,
}

impl BoardQuery {
    pub fn path(&self) -> String {
        let mut p = format!("v1/leaderboard?by={}", enc(&self.by));
        if self.friends {
            p.push_str("&friends=1");
        }
        if let Some(w) = &self.week {
            p.push_str(&format!("&week={}", enc(w)));
        }
        p
    }

    pub fn cache_key(&self) -> String {
        format!("{}|{}|{}", self.by, self.friends, self.week.as_deref().unwrap_or(""))
    }
}

/// The week a day is in: its Monday, as `YYYY-MM-DD`.
pub fn week_start(day: chrono::NaiveDate) -> chrono::NaiveDate {
    use chrono::Datelike;
    day - chrono::Duration::days(i64::from(day.weekday().num_days_from_monday()))
}

pub fn board(c: &Client, q: &BoardQuery) -> ApiResult<Board> {
    c.get(&q.path())
}

/// Boards kept between opens.
#[derive(Default)]
pub struct BoardCache(Mutex<HashMap<String, (Instant, Value)>>);

impl BoardCache {
    /// The kept board and whether it is stale (shown, then loaded again).
    pub fn get(&self, q: &BoardQuery) -> Option<(Value, bool)> {
        self.0.lock().get(&q.cache_key()).map(|(t, v)| (v.clone(), t.elapsed() > STALE_AFTER))
    }

    pub fn put(&self, q: &BoardQuery, v: Value) {
        self.0.lock().insert(q.cache_key(), (Instant::now(), v));
    }

    pub fn clear(&self) {
        self.0.lock().clear();
    }
}

/// `GET v1/leaderboard/tokens`: the token board, and one person's tokens by day.
pub fn tokens(c: &Client) -> ApiResult<Value> {
    c.get("v1/leaderboard/tokens")
}

pub fn tokens_of(c: &Client, id: &str) -> ApiResult<Value> {
    c.get(&format!("v1/leaderboard/tokens/{}", enc(id)))
}

/// The weeks that have a board, for a metric.
pub fn weeks(c: &Client, metric: &str) -> ApiResult<Value> {
    c.get(&format!("v1/leaderboard/weeks?metric={}", enc(metric)))
}

/// `GET v1/me/leaderboard`: whether this account is listed, and the setting to change it.
pub fn me(c: &Client) -> ApiResult<Value> {
    c.get("v1/me/leaderboard")
}

pub fn set_listed(c: &Client, listed: bool) -> ApiResult<Value> {
    c.patch("v1/me/leaderboard", &serde_json::json!({ "board": listed }))
}

/// `GET v1/me/status`: the line under your name (what you are working on) and how it is shown.
pub fn status(c: &Client) -> ApiResult<Value> {
    c.get("v1/me/status")
}

pub fn set_status(c: &Client, body: &Value) -> ApiResult<Value> {
    c.patch("v1/me/status", body)
}

/// `GET v1/me/activity`: the active days, for the activity chart.
pub fn activity(c: &Client) -> ApiResult<Value> {
    c.get("v1/me/activity")
}

/// `GET v1/leaderboard/feed`: what happened lately among the people you follow.
pub fn feed(c: &Client) -> ApiResult<Value> {
    c.get("v1/leaderboard/feed")
}
