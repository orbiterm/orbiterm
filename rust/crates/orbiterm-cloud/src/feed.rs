//! Notifications and the releases' notes. Ports inbox.js's data side.

use crate::client::{ApiResult, Client};
use serde::Deserialize;
use serde_json::{Value, json};

/// The inbox lists your badges of this many days, and friends' moments of this many (inbox.js).
pub const BADGE_DAYS: i64 = 60;
pub const FRIEND_DAYS: i64 = 14;

/// One notification: `kind` and `params` for the ones the app words itself, else `title` and `body` as they came.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Notification {
    pub id: i64,
    pub title: String,
    pub body: String,
    pub at: String,
    pub read: bool,
    pub kind: Option<String>,
    pub params: Option<Value>,
}

/// `GET v1/notifications`: the newest 100, and how many are unread in all.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Notifications {
    pub notifications: Vec<Notification>,
    pub unread: i64,
}

impl Notifications {
    /// A live event: `notification` (a new one) and `notification_gone` (an admin took one back). Whether it changed.
    pub fn event(&mut self, ev: &Value) -> bool {
        match ev.get("type").and_then(Value::as_str) {
            Some("notification") => {
                let Some(n) = ev.get("notification").and_then(|n| crate::client::decode::<Notification>(n.clone()).ok()) else { return false };
                if n.id == 0 || self.notifications.iter().any(|x| x.id == n.id) {
                    return false;
                }
                self.unread += i64::from(!n.read);
                self.notifications.insert(0, n);
                true
            }
            Some("notification_gone") => {
                let id = ev.get("id").and_then(Value::as_i64);
                let Some(at) = self.notifications.iter().position(|x| Some(x.id) == id) else { return false };
                let gone = self.notifications.remove(at);
                self.unread = (self.unread - i64::from(!gone.read)).max(0);
                true
            }
            _ => false,
        }
    }
}

pub fn list(c: &Client) -> ApiResult<Notifications> {
    c.get("v1/notifications")
}

/// Marks notifications read: the given ids (200 at most a call), or all of them.
pub fn mark_read(c: &Client, ids: Option<&[i64]>) -> ApiResult<()> {
    let Some(ids) = ids else {
        return c.post::<Value>("v1/notifications/read", &json!({})).map(drop);
    };
    for some in ids.chunks(200) {
        c.post::<Value>("v1/notifications/read", &json!({ "ids": some }))?;
    }
    Ok(())
}

/// A published build's notes.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReleaseNotes {
    pub build: i64,
    pub version: String,
    pub notes: String,
    pub published_at: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Releases {
    releases: Vec<ReleaseNotes>,
}

/// The newest releases' notes, 50 at most, for the "what's new" list.
pub fn releases(c: &Client, limit: u32) -> ApiResult<Vec<ReleaseNotes>> {
    c.get::<Releases>(&format!("v1/releases?limit={}", limit.clamp(1, 50))).map(|r| r.releases)
}

pub fn release_of_build(c: &Client, build: i64) -> ApiResult<Option<ReleaseNotes>> {
    c.get::<Releases>(&format!("v1/releases?build={build}")).map(|r| r.releases.into_iter().find(|x| x.build == build))
}
