//! Badges: yours, someone's, the catalogue, the one you feature, prestige. Ports badges.js's data side.

use crate::client::{ApiResult, Client, enc};
use serde_json::{Value, json};

pub fn mine(c: &Client) -> ApiResult<Value> {
    c.get("v1/badges")
}

pub fn of(c: &Client, owner: &str) -> ApiResult<Value> {
    c.get(&format!("v1/badges/{}", enc(owner)))
}

pub fn catalog(c: &Client) -> ApiResult<Value> {
    c.get("v1/badges/catalog")
}

/// The badge shown next to your name (None takes it off).
pub fn feature(c: &Client, id: Option<&str>) -> ApiResult<Value> {
    c.put("v1/badges/featured", &json!({ "badge": id }))
}

/// Level 60: back to level 1 for this year's Service Medal (`not_yet` before it). The XP total keeps counting.
pub fn prestige(c: &Client) -> ApiResult<Value> {
    c.post("v1/badges/prestige", &json!({}))
}

/// The key of a badge's texts (badge-art.js `keyOf`): the seasons' and the Service Medals' ids carry their period and share one each.
pub fn key_of(id: &str) -> &str {
    if id.starts_with("season-") {
        "season"
    } else if id.starts_with("service-") {
        "service"
    } else {
        id
    }
}
