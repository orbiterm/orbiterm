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
    c.put("v1/badges/featured", &json!({ "id": id }))
}

pub fn prestige(c: &Client, id: &str) -> ApiResult<Value> {
    c.post("v1/badges/prestige", &json!({ "id": id }))
}
