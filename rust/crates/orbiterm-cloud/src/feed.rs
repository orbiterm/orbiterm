//! Notifications and the inbox: what happened, what is unread, what is kept. Ports inbox.js's data side.

use crate::client::{ApiResult, Client, enc};
use serde_json::{Value, json};

/// A notification newer than this many days is counted on the badge; older ones are listed only.
pub const BADGE_DAYS: i64 = 60;
/// Read ones are kept this many days.
pub const KEEP_DAYS: i64 = 14;

pub fn list(c: &Client) -> ApiResult<Value> {
    c.get("v1/notifications")
}

/// Marks notifications read: the given ids, or all of them.
pub fn mark_read(c: &Client, ids: Option<&[String]>) -> ApiResult<Value> {
    match ids {
        Some(ids) => c.post("v1/notifications/read", &json!({ "ids": ids })),
        None => c.post("v1/notifications/read", &json!({ "all": true })),
    }
}

/// The unread count the badge shows: notifications not read and newer than `BADGE_DAYS`.
pub fn badge_count(list: &Value, now_ms: i64) -> i64 {
    let cutoff = now_ms - BADGE_DAYS * 86_400_000;
    list.get("items").and_then(Value::as_array).map_or(0, |items| {
        items
            .iter()
            .filter(|n| n.get("readAt").is_none_or(Value::is_null))
            .filter(|n| n.get("createdAt").and_then(Value::as_str).and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok()).is_none_or(|d| d.timestamp_millis() >= cutoff))
            .count() as i64
    })
}

/// A release's notes between two builds, for the "what's new" list.
pub fn releases(c: &Client, limit: u32) -> ApiResult<Value> {
    c.get(&format!("v1/releases?limit={limit}"))
}

pub fn release_of_build(c: &Client, build: i64) -> ApiResult<Value> {
    c.get(&format!("v1/releases?build={}", enc(&build.to_string())))
}
