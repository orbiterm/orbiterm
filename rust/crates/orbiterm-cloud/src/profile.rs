//! Your profile and other people's: the card, the links, the avatar, the whole-screen profile answer.

use crate::client::{ApiError, ApiResult, Client, enc};
use base64::Engine;
use serde_json::{Map, Value, json};
use std::time::Duration;

pub const MAX_URL: usize = 200;
pub const AVATAR_PX: u32 = 512;
/// The biggest picture file the app opens to make one of, and the biggest JPEG the API takes.
pub const AVATAR_FILE_MAX: usize = 15 << 20;
pub const AVATAR_MAX_BYTES: usize = 300 << 10;
/// A profile kept this long is not asked for again; its stats are refreshed every 5 minutes.
pub const CACHE_FOR: Duration = Duration::from_secs(60);
pub const STATS_EVERY: Duration = Duration::from_secs(300);

/// Your own page, as others see it.
pub fn me(c: &Client) -> ApiResult<Value> {
    of(c, "me")
}

/// Your card's links, by site (`""` takes one off). `sites` are the ones this app knows: a site added later keeps its link.
/// The links as kept.
pub fn save_links(c: &Client, links: &Map<String, Value>, sites: &[&str]) -> ApiResult<Map<String, Value>> {
    if links.values().any(|v| v.as_str().is_some_and(|s| s.len() > MAX_URL)) {
        return Err(ApiError::new("too_long"));
    }
    let mut v: Value = c.put("v1/me/profile", &json!({ "links": links, "sites": sites }))?;
    Ok(v.get_mut("links").and_then(Value::as_object_mut).map(std::mem::take).unwrap_or_default())
}

/// Whether anyone who opens the page sees GitHub's contribution calendar (403 `no_github` without a GitHub sign-in).
pub fn show_github_calendar(c: &Client, show: bool) -> ApiResult<Value> {
    c.put("v1/me/profile", &json!({ "githubCalendar": show }))
}

/// Sends a picture as the avatar: a JPEG the caller has made, `AVATAR_PX` a side and `AVATAR_MAX_BYTES` at most. Its address.
pub fn set_avatar(c: &Client, jpeg: &[u8]) -> ApiResult<Value> {
    if !jpeg.starts_with(&[0xff, 0xd8, 0xff]) {
        return Err(ApiError::new("bad_image"));
    }
    if jpeg.len() > AVATAR_MAX_BYTES {
        return Err(ApiError::new("too_large"));
    }
    let data = base64::engine::general_purpose::STANDARD.encode(jpeg);
    c.put("v1/me/avatar", &json!({ "image": format!("data:image/jpeg;base64,{data}") }))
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

/// A link a profile may show: http or https only, with a host, at most `MAX_URL` characters.
pub fn safe_link(s: &str) -> Option<String> {
    let t = s.trim();
    if t.len() > MAX_URL {
        return None;
    }
    let u = url::Url::parse(t).ok()?;
    (matches!(u.scheme(), "http" | "https") && u.host_str().is_some()).then(|| u.to_string())
}
