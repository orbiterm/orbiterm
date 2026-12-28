//! The weekly goal's moment (community.js): the text under the bar once it is reached, and whether this week's moment has
//! played. The leaderboard draws the bar; the flame that burns over it is the leaderboard's to play when `moment_due` says so.

use crate::common::s;
use orbiterm_base::{prefs, tp};
use orbiterm_cloud::xp;
use serde_json::Value;

const KEY: &str = "leaderboardGoalMoment";

/// "1 h" or "12 min": your own time this week.
fn share_text(seconds: i64) -> String {
    if seconds >= 3600 {
        tp("community.share.h", &[("n", &xp::num((seconds as f64 / 3600.0).round() as i64))])
    } else {
        tp("community.share.min", &[("n", &((seconds as f64 / 60.0).round() as i64).max(1).to_string())])
    }
}

/// "Reached together · 1,240 h · your share 12 h": the goal everyone filled and your own time this week.
pub fn reached_text(goal_seconds: i64, mine_seconds: i64) -> String {
    let hours = xp::num((goal_seconds as f64 / 3600.0).round() as i64);
    if mine_seconds > 0 {
        tp("community.reached.mine", &[("hours", &hours), ("share", &share_text(mine_seconds))])
    } else {
        tp("community.reached", &[("hours", &hours)])
    }
}

/// This week's Monday, for an API that doesn't say which week it counts.
pub fn monday() -> String {
    use chrono::Datelike;
    let today = chrono::Local::now().date_naive();
    (today - chrono::Duration::days(today.weekday().num_days_from_monday() as i64)).format("%Y-%m-%d").to_string()
}

/// Whether the goal's moment plays now: the goal is reached (`reached`) and this week's has not played yet. It counts as
/// played from here on, so a restart doesn't play it again. `board`: the leaderboard's goal object (`week`).
pub fn moment_due(board: &Value, reached: bool) -> bool {
    if !reached {
        return false;
    }
    let week = Some(s(board, "week")).filter(|w| !w.is_empty()).unwrap_or_else(monday);
    if prefs::string(KEY).as_deref() == Some(week.as_str()) {
        return false;
    }
    prefs::set(KEY, week);
    true
}
