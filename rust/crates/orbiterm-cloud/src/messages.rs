//! Messages between friends: one chat, sending, marking read (the list of chats is the friends', `social::snapshot`). Ports
//! the data side of messages.js and Messages.swift (the windows are the UI's). The old end-to-end copies are `unseal`'s.

use crate::client::{ApiError, ApiResult, Client, enc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;

/// A message's length; longer only with a code block in it, up to `CODE_MAX` (messages.js stops a little earlier).
pub const TEXT_MAX: usize = 2000;
pub const CODE_MAX: usize = 7990;
/// A quoted message's words are cut to this.
pub const QUOTE_MAX: usize = 400;
/// Messages from one sender within this gap are grouped; a gap over `QUIET_GAP` gets a time line.
pub const GROUP_GAP: Duration = Duration::from_secs(300);
pub const QUIET_GAP: Duration = Duration::from_secs(3600);

/// The API's social.ts messageView.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Message {
    pub id: i64,
    pub mine: bool,
    pub at: String,
    pub uuid: Option<String>,
    /// The text; in English what the API says in its place for the two below, which the app says in its own language.
    pub body: String,
    /// Sealed before 2026-11-15 and not opened yet (`unseal`): it shows as an older encrypted message.
    pub sealed: Option<bool>,
    /// The API couldn't open it itself.
    pub unreadable: Option<bool>,
    pub reply: Option<Quote>,
}

/// The message a message answers. `who`: "me" or "them".
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Quote {
    pub uuid: Option<String>,
    pub who: String,
    pub text: String,
}

/// A page of a chat, 50 messages, oldest first; the attacks and nudges between the two in the same stretch of time.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Chat {
    pub messages: Vec<Message>,
    pub more: bool,
    pub attacks: Vec<Value>,
    pub nudges: Vec<Value>,
}

/// `GET v1/messages/<friend>[?before=<id>]`: a page of a chat, older than the message `before` when given.
pub fn chat(c: &Client, friend: &str, before: Option<i64>) -> ApiResult<Chat> {
    let mut p = format!("v1/messages/{}", enc(friend));
    if let Some(b) = before.filter(|b| *b > 0) {
        p.push_str(&format!("?before={b}"));
    }
    c.get(&p)
}

/// What a message answers: the quoted message's uuid, whether it is yours, its words.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply<'a> {
    pub uuid: &'a str,
    pub mine: bool,
    pub text: &'a str,
}

/// Whether a text can go out: something in it, and its length (counted as JavaScript does).
pub fn length_ok(body: &str) -> bool {
    let n = body.encode_utf16().count();
    !body.trim().is_empty() && n <= if body.contains("```") { CODE_MAX } else { TEXT_MAX }
}

/// Sends a message; the API's copy of it. `uuid`: made once for a message and sent again with it when no answer came, so it
/// can't arrive twice.
pub fn send(c: &Client, friend: &str, uuid: &str, body: &str, reply: Option<&Reply>) -> ApiResult<Message> {
    if !length_ok(body) {
        return Err(ApiError::new(if body.trim().is_empty() { "empty" } else { "too_long" }));
    }
    let mut b = json!({ "to": friend, "body": body, "uuid": uuid });
    if let Some(r) = reply {
        b["reply"] = json!({ "uuid": r.uuid, "mine": r.mine, "text": cut(r.text, QUOTE_MAX) });
    }
    #[derive(Default, Deserialize)]
    #[serde(default)]
    struct Answer {
        message: Message,
    }
    c.post::<Answer>("v1/messages", &b).map(|a| a.message)
}

/// The start of a text, at most `max` UTF-16 units (JavaScript's and the API's length), never half a character.
pub(crate) fn cut(s: &str, max: usize) -> String {
    let mut n = 0;
    s.chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= max
        })
        .collect()
}

/// Marks a chat read up to now, its attacks and nudges too.
pub fn mark_read(c: &Client, friend: &str) -> ApiResult<Value> {
    c.post("v1/messages/read", &json!({ "with": friend }))
}

/// Whether a message goes under the previous one: the same sender, within `GROUP_GAP`.
pub fn groups_with(prev_mine: bool, prev_at_ms: i64, mine: bool, at_ms: i64) -> bool {
    prev_mine == mine && at_ms.abs_diff(prev_at_ms) < GROUP_GAP.as_millis() as u64
}

/// Whether a time line goes between two messages.
pub fn needs_time_line(prev_at_ms: i64, at_ms: i64) -> bool {
    at_ms.abs_diff(prev_at_ms) >= QUIET_GAP.as_millis() as u64
}
