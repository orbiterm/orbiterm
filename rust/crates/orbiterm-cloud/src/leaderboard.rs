//! The leaderboard: the board by metric, friends or everyone, this week or all time; the token board; the feed of what
//! happened. Ports the data side of social.js's board and cloud.js's leaderboard.

use crate::client::{ApiResult, Client, enc};
use parking_lot::Mutex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A board kept this long is shown at once and then refreshed in the background.
pub const STALE_AFTER: Duration = Duration::from_secs(30);

/// A board as the API answers it: the top 100 (`rows`), the ones around you further down (`around`) and your own row.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Board {
    pub by: String,
    pub friends: bool,
    /// How many are on it.
    pub total: i64,
    pub rows: Vec<Value>,
    pub around: Vec<Value>,
    pub me: Option<Value>,
    /// How many are coding right now.
    pub working: Option<i64>,
    /// Everyone's hours this week and your share of them; with friends, theirs and yours day by day (`circle`).
    pub community: Option<Value>,
    pub circle: Option<Value>,
    /// Whether a past week is written down; nothing for a running one.
    #[serde(rename = "final")]
    pub is_final: Option<bool>,
    /// The week it shows (its Monday), and the first and the current one there is a board for.
    pub week: Option<String>,
    pub weeks: Option<Weeks>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Weeks {
    pub first: Option<String>,
    pub current: Option<String>,
}

/// What a board is asked for: ever or one week, everyone or you and your friends, a past week (its Monday, `YYYY-MM-DD`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct BoardQuery {
    pub all_time: bool,
    pub friends: bool,
    pub week: Option<String>,
}

impl BoardQuery {
    fn query(&self) -> String {
        let mut q = format!("by={}", if self.all_time { "all" } else { "week" });
        if self.friends {
            q.push_str("&friends=1");
        }
        // Ever has no week.
        if let Some(w) = self.week.as_ref().filter(|_| !self.all_time) {
            q.push_str(&format!("&week={}", enc(w)));
        }
        q
    }

    pub fn path(&self) -> String {
        format!("v1/leaderboard?{}", self.query())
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
pub struct BoardCache(Mutex<HashMap<BoardQuery, (Instant, Board)>>);

impl BoardCache {
    /// The kept board and whether it is stale (shown, then loaded again).
    pub fn get(&self, q: &BoardQuery) -> Option<(Board, bool)> {
        self.0.lock().get(q).map(|(t, v)| (v.clone(), t.elapsed() > STALE_AFTER))
    }

    /// Kept, with the eight newest at most: a walk back through the weeks isn't all held.
    pub fn put(&self, q: &BoardQuery, v: Board) {
        let mut m = self.0.lock();
        m.insert(q.clone(), (Instant::now(), v));
        while m.len() > 8 {
            let Some(old) = m.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else { break };
            m.remove(&old);
        }
    }

    pub fn clear(&self) {
        self.0.lock().clear();
    }
}

/// `GET v1/leaderboard/tokens`: the token board, of one tool, model or effort when given.
pub fn tokens(c: &Client, q: &BoardQuery, tool: Option<&str>, model: Option<&str>, effort: Option<&str>) -> ApiResult<Value> {
    let mut p = format!("v1/leaderboard/tokens?{}", q.query());
    for (k, v) in [("tool", tool), ("model", model), ("effort", effort)] {
        if let Some(v) = v.filter(|v| !v.is_empty()) {
            p.push_str(&format!("&{k}={}", enc(v)));
        }
    }
    c.get(&p)
}

/// One person's tokens on that board, by tool and model.
pub fn tokens_of(c: &Client, id: &str, q: &BoardQuery) -> ApiResult<Value> {
    let q = BoardQuery { friends: false, ..q.clone() };
    c.get(&format!("v1/leaderboard/tokens/{}?{}", enc(id), q.query()))
}

/// The weeks that have a board and who won them. `metric`: "xp" or "tokens".
pub fn weeks(c: &Client, metric: &str, friends: bool) -> ApiResult<Value> {
    c.get(&format!("v1/leaderboard/weeks?metric={}{}", enc(metric), if friends { "&friends=1" } else { "" }))
}

/// Whether you are listed on the leaderboard under your name (`Xp::board`).
pub fn set_listed(c: &Client, show: bool) -> ApiResult<Value> {
    c.patch("v1/me/leaderboard", &json!({ "show": show }))
}

/// Whether friends see your active time (`Xp::show`).
pub fn set_activity_shown(c: &Client, show: bool) -> ApiResult<Value> {
    c.patch("v1/me/activity", &json!({ "show": show }))
}

/// What you show as: online, idle (away), do not disturb or invisible.
pub const STATUSES: [&str; 4] = ["online", "idle", "dnd", "invisible"];

pub fn set_status(c: &Client, status: &str) -> ApiResult<Value> {
    c.patch("v1/me/status", &json!({ "status": status }))
}

/// `GET v1/leaderboard/feed`: what happened lately among the people you follow.
pub fn feed(c: &Client) -> ApiResult<Value> {
    c.get("v1/leaderboard/feed")
}
