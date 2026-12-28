//! Your profile and other people's: the card, the links, the avatar, the whole-screen profile answer.

use crate::client::{ApiError, ApiResult, Client, enc};
use base64::Engine;
use serde_json::{Value, json};
use std::time::Duration;

pub const MAX_URL: usize = 200;
pub const AVATAR_PX: u32 = 512;
pub const AVATAR_MAX_BYTES: usize = 15 << 20;
/// A profile kept this long is not asked for again; its stats are refreshed every 5 minutes.
pub const CACHE_FOR: Duration = Duration::from_secs(60);
pub const STATS_EVERY: Duration = Duration::from_secs(300);

pub fn me(c: &Client) -> ApiResult<Value> {
    c.get("v1/me/profile")
}

/// Saves the card's fields (name line, links, what is shown). Link fields over `MAX_URL` are refused before sending.
pub fn save(c: &Client, fields: &Value) -> ApiResult<Value> {
    if let Some(o) = fields.as_object()
        && o.values().any(|v| v.as_str().is_some_and(|s| s.len() > MAX_URL && s.contains("://"))) {
            return Err(ApiError::new("too_long"));
        }
    c.patch("v1/me/profile", fields)
}

/// Sends a picture as the avatar. `png` or `jpeg` bytes the caller has already scaled to `AVATAR_PX`.
pub fn set_avatar(c: &Client, mime: &str, bytes: &[u8]) -> ApiResult<Value> {
    if bytes.len() > AVATAR_MAX_BYTES {
        return Err(ApiError::new("too_big"));
    }
    c.put("v1/me/avatar", &json!({ "mime": mime, "data": base64::engine::general_purpose::STANDARD.encode(bytes) }))
}

pub fn remove_avatar(c: &Client) -> ApiResult<Value> {
    c.delete("v1/me/avatar")
}

/// `GET v1/social/profile/<id|me>`: a person's page: their card, stats, badges and what you may see of them.
pub fn of(c: &Client, id: &str) -> ApiResult<Value> {
    c.get(&format!("v1/social/profile/{}", enc(id)))
}

/// `GET v1/screens/profile/<id|me>`: the same page in one answer, with everything it shows.
pub fn screen(c: &Client, id: &str) -> ApiResult<Value> {
    c.get(&format!("v1/screens/profile/{}", enc(id)))
}

/// The GitHub part of a profile screen, loaded after it.
pub fn screen_github(c: &Client, id: &str) -> ApiResult<Value> {
    c.get(&format!("v1/screens/profile/{}/github", enc(id)))
}

/// A link a profile may show: http or https only, with a host, at most `MAX_URL` characters.
pub fn safe_link(s: &str) -> Option<String> {
    let t = s.trim();
    if t.len() > MAX_URL {
        return None;
    }
    let u = url::Url::parse(t).ok()?;
    (matches!(u.scheme(), "http" | "https") && u.host_str().is_some()).then(|| u.to_string())
}
