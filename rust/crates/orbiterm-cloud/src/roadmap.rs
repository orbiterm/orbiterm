//! The roadmap and the Build board: voting, updates, claiming a task. Ports roadmap.js and the Build calls.

use crate::client::{ApiError, ApiResult, Client, enc};
use serde_json::{Value, json};
use std::time::Duration;

pub const REFRESH_EVERY: Duration = Duration::from_secs(600);
pub const UPDATE_MAX: usize = 1000;

pub fn list(c: &Client) -> ApiResult<Value> {
    c.get("v1/roadmap")
}

/// Votes (`on`) or takes the vote back. The page changes the count at once and rolls it back if this fails.
pub fn vote(c: &Client, id: &str, on: bool) -> ApiResult<Value> {
    if on { c.post(&format!("v1/roadmap/{}/vote", enc(id)), &json!({})) } else { c.delete(&format!("v1/roadmap/{}/vote", enc(id))) }
}

/// What a vote does to an item as the page shows it before the answer: the new `voted` and `votes`.
pub fn optimistic(voted: bool, votes: i64, on: bool) -> (bool, i64) {
    if voted == on { (voted, votes) } else { (on, votes + if on { 1 } else { -1 }) }
}

pub fn build(c: &Client) -> ApiResult<Value> {
    c.get("v1/build")
}

pub fn updates(c: &Client, task: &str) -> ApiResult<Value> {
    c.get(&format!("v1/build/{}/updates", enc(task)))
}

/// How a task goes, with every update.
pub const STATUSES: [&str; 3] = ["on_track", "at_risk", "off_track"];

pub fn post_update(c: &Client, task: &str, status: &str, text: &str) -> ApiResult<Value> {
    let t = text.trim();
    if t.is_empty() {
        return Err(ApiError::new("empty"));
    }
    if t.encode_utf16().count() > UPDATE_MAX {
        return Err(ApiError::new("too_long"));
    }
    c.post(&format!("v1/build/{}/updates", enc(task)), &json!({ "status": status, "body": t }))
}

pub fn delete_update(c: &Client, task: &str, update: &str) -> ApiResult<Value> {
    c.delete(&format!("v1/build/{}/updates/{}", enc(task), enc(update)))
}

/// Asks to take a task (`on`), or takes the request back.
pub fn ask(c: &Client, task: &str, on: bool) -> ApiResult<Value> {
    if on { c.post(&format!("v1/build/{}/ask", enc(task)), &json!({})) } else { c.delete(&format!("v1/build/{}/ask", enc(task))) }
}

pub fn extend(c: &Client, task: &str) -> ApiResult<Value> {
    c.post(&format!("v1/build/{}/extend", enc(task)), &json!({}))
}

pub fn follow(c: &Client, task: &str, on: bool) -> ApiResult<Value> {
    if on { c.post(&format!("v1/build/{}/follow", enc(task)), &json!({})) } else { c.delete(&format!("v1/build/{}/follow", enc(task))) }
}

pub fn give_back(c: &Client, task: &str) -> ApiResult<Value> {
    c.post(&format!("v1/build/{}/give-back", enc(task)), &json!({}))
}
