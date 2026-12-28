//! Messages between friends: the list of chats, one chat, sending, marking read. Ports the data side of messages.js and
//! Messages.swift (the windows are the UI's). The old end-to-end copies are `unseal`'s.

use crate::client::{ApiResult, Client, enc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

pub const TEXT_MAX: usize = 2000;
pub const CODE_MAX: usize = 7990;
/// Messages from one sender within this gap are grouped; a gap over `QUIET_GAP` gets a time line.
pub const GROUP_GAP: Duration = Duration::from_secs(300);
pub const QUIET_GAP: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Message {
    pub id: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub kind: Option<String>,
    pub text: Option<String>,
    pub code: Option<Value>,
    pub reply_to: Option<Value>,
    pub created_at: Option<String>,
    pub read_at: Option<String>,
    pub mine: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Chat {
    pub messages: Vec<Message>,
    pub has_more: bool,
}

/// `GET v1/social/chats`: the chats, newest first, with their unread counts.
pub fn chats(c: &Client) -> ApiResult<Value> {
    c.get("v1/social/chats")
}

/// `GET v1/messages/<friend>[?before=<id>]`: a page of a chat, older than `before` when given.
pub fn chat(c: &Client, friend: &str, before: Option<&str>) -> ApiResult<Chat> {
    let mut p = format!("v1/messages/{}", enc(friend));
    if let Some(b) = before {
        p.push_str(&format!("?before={}", enc(b)));
    }
    c.get(&p)
}

/// Sends a message: text (at most `TEXT_MAX`), or code (at most `CODE_MAX`), or an effect (a nudge, a shake).
pub fn send(c: &Client, friend: &str, body: &Value) -> ApiResult<Value> {
    let too_long = |k: &str, max: usize| body.get(k).and_then(Value::as_str).is_some_and(|s| s.chars().count() > max);
    if too_long("text", TEXT_MAX) || too_long("code", CODE_MAX) {
        return Err(crate::client::ApiError::new("too_long"));
    }
    c.post(&format!("v1/messages/{}", enc(friend)), body)
}

/// Marks a chat read up to now.
pub fn mark_read(c: &Client, friend: &str) -> ApiResult<Value> {
    c.post("v1/messages/read", &json!({ "with": friend }))
}

/// Whether a message goes under the previous one: the same sender, within `GROUP_GAP`.
pub fn groups_with(prev_from: &str, prev_at_ms: i64, from: &str, at_ms: i64) -> bool {
    prev_from == from && (at_ms - prev_at_ms).unsigned_abs() < GROUP_GAP.as_millis() as u64
}

/// Whether a time line goes between two messages.
pub fn needs_time_line(prev_at_ms: i64, at_ms: i64) -> bool {
    (at_ms - prev_at_ms).unsigned_abs() >= QUIET_GAP.as_millis() as u64
}
