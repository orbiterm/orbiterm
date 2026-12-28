//! Comments on profiles. Ports comments.js's data side: the list, posting, deleting, the settings.

use crate::client::{ApiError, ApiResult, Client, enc};
use serde_json::{Value, json};

pub const MAX: usize = 1000;
pub const PAGE: u32 = 50;
/// How many are shown before "show more".
pub const HEAD: usize = 6;

/// Who may comment (`profile.comments`) and who sees them (`profile.commentsVisible`).
pub const WHO_VALUES: [&str; 3] = ["everyone", "friends", "off"];
pub const VISIBLE_VALUES: [&str; 2] = ["everyone", "nobody"];

pub fn list(c: &Client, profile: &str, before: Option<&str>) -> ApiResult<Value> {
    let mut p = format!("v1/social/profile/{}/comments?limit={PAGE}", enc(profile));
    if let Some(b) = before {
        p.push_str(&format!("&before={}", enc(b)));
    }
    c.get(&p)
}

/// Posts a comment (1 to `MAX` characters, no empty ones). 429 `too_frequent` carries `retry_after`.
pub fn post(c: &Client, profile: &str, text: &str, reply_to: Option<&str>) -> ApiResult<Value> {
    let t = text.trim();
    if t.is_empty() || t.chars().count() > MAX {
        return Err(ApiError::new("bad_text"));
    }
    let mut body = json!({ "text": t });
    if let Some(r) = reply_to {
        body["replyTo"] = json!(r);
    }
    c.post(&format!("v1/social/profile/{}/comments", enc(profile)), &body)
}

pub fn delete(c: &Client, profile: &str, id: &str) -> ApiResult<Value> {
    c.delete(&format!("v1/social/profile/{}/comments/{}", enc(profile), enc(id)))
}

pub fn pin(c: &Client, profile: &str, id: &str, pinned: bool) -> ApiResult<Value> {
    c.put(&format!("v1/social/profile/{}/comments/{}/pin", enc(profile), enc(id)), &json!({ "pinned": pinned }))
}

/// The comment text as it is shown: the profanity filter's mask when `filter` (`content.filterProfanity`) is on.
pub fn shown(text: &str, filter: bool) -> String {
    if filter { crate::profanity::mask(text) } else { text.to_owned() }
}
