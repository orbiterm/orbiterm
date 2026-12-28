//! Comments on profiles. Ports comments.js's data side: the list, posting, deleting, reporting, the settings.

use crate::client::{ApiError, ApiResult, Client, enc};
use serde::Deserialize;
use serde_json::{Value, json};

pub const MAX: usize = 1000;
/// The most in one answer.
pub const PAGE: u32 = 50;
/// How many are shown before "show more".
pub const HEAD: usize = 6;

/// Who may comment (`profile.comments`) and who sees them (`profile.commentsVisible`).
pub const WHO_VALUES: [&str; 3] = ["everyone", "friends", "off"];
pub const VISIBLE_VALUES: [&str; 2] = ["everyone", "nobody"];

/// A profile's comments, the newest first.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Page {
    pub comments: Vec<Comment>,
    pub more: bool,
    pub total: i64,
    pub page: i64,
    /// Who may comment, or "off".
    pub setting: String,
    pub can_post: bool,
    /// Why not (`self_off`, `off`, `friends_only`, `comments_banned`, `min_hours`…), and what goes with it.
    pub why: Option<String>,
    pub until: Option<String>,
    pub need_hours: Option<f64>,
    /// How many of them you have, in seconds.
    pub active_seconds: Option<f64>,
    /// Only the owner sees them. An API from before this setting says nothing: "off" hid them then.
    pub hidden: Option<bool>,
    /// The owner's own switch, told to the owner alone.
    pub visible: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Comment {
    pub id: i64,
    pub body: String,
    pub at: String,
    pub by: By,
    pub mine: bool,
    pub can_delete: bool,
    pub can_report: bool,
    /// Held until someone has looked at it: only its writer sees it.
    pub pending: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct By {
    pub id: String,
    pub name: String,
    pub tag: Option<i64>,
    pub avatar: Option<String>,
    /// The admin plate.
    pub admin: bool,
}

/// `page` from 1; or the ones before a comment's id.
pub fn list(c: &Client, profile: &str, limit: u32, page: u32, before: Option<i64>) -> ApiResult<Page> {
    let mut p = format!("v1/social/profile/{}/comments?limit={}&page={}", enc(profile), limit.clamp(1, PAGE), page.max(1));
    if let Some(b) = before {
        p.push_str(&format!("&before={b}"));
    }
    c.get(&p)
}

/// Posts a comment (1 to `MAX` characters). `uuid`: one per comment written, the same again on a retry, so it is never
/// there twice. 429 `too_frequent` carries `retry_after`.
pub fn post(c: &Client, profile: &str, text: &str, uuid: &str) -> ApiResult<Value> {
    let t = text.trim();
    if t.is_empty() {
        return Err(ApiError::new("empty"));
    }
    if t.chars().count() > MAX {
        return Err(ApiError::new("too_long"));
    }
    c.post(&format!("v1/social/profile/{}/comments", enc(profile)), &json!({ "body": t, "uuid": uuid }))
}

pub fn delete(c: &Client, profile: &str, id: i64) -> ApiResult<()> {
    c.delete::<Value>(&format!("v1/social/profile/{}/comments/{id}", enc(profile))).map(drop)
}

pub const REASONS: [&str; 4] = ["spam", "harass", "hate", "other"];

/// Reports a comment (it is gone for you). `note`: 300 characters at most.
pub fn report(c: &Client, profile: &str, id: i64, reason: &str, note: Option<&str>) -> ApiResult<()> {
    let mut body = json!({ "reason": reason });
    if let Some(n) = note.map(str::trim).filter(|n| !n.is_empty()) {
        body["note"] = json!(crate::messages::cut(n, 300));
    }
    c.post::<Value>(&format!("v1/social/profile/{}/comments/{id}/report", enc(profile)), &body).map(drop)
}

/// The comment text as it is shown: the profanity filter's mask when `filter` (`content.filterProfanity`) is on.
pub fn shown(text: &str, filter: bool) -> String {
    if filter { crate::profanity::mask(text) } else { text.to_owned() }
}
