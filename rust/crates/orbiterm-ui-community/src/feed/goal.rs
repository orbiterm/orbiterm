//! The weekly goal's moment (community.js): whether this week's has played. The leaderboard draws the bar; the flame that burns over it is the leaderboard's to play when `moment_due` says so.

use crate::common::s;
use orbiterm_base::prefs;
use serde_json::Value;

const KEY: &str = "leaderboardGoalMoment";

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
