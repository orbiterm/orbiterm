//! Friends: the list, requests, nicknames, nudges, attacks, rivalries, blocks, shared notes and env invites, and the
//! snapshot that every live event updates. Ports social.js's data side.

use crate::client::{ApiResult, Client, enc};
use serde::Deserialize;
use serde_json::{Map, Value, json};

pub const HANDLE_MAX: usize = 21;
pub const NICKNAME_MAX: usize = 32;

/// `GET v1/social`: the whole picture in one answer (me, friends, requests, attacks, nudges, notes invites).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Snapshot {
    pub me: Option<Value>,
    pub friends: Vec<Value>,
    pub incoming: Vec<Value>,
    pub outgoing: Vec<Value>,
    pub attack: Option<Value>,
    pub nudge: Option<Value>,
}

pub fn snapshot(c: &Client) -> ApiResult<Value> {
    c.get("v1/social")
}

/// Unread things in a snapshot: the friends' unread messages, unseen attacks and unread nudges.
pub fn unread(snap: &Value) -> i64 {
    let n = |v: &Value| v.as_i64().unwrap_or(0);
    let friends: i64 = snap.get("friends").and_then(Value::as_array).map_or(0, |f| f.iter().map(|x| n(&x["unread"])).sum());
    friends + n(&snap["attack"]["unseen"]) + n(&snap["nudge"]["unread"])
}

pub fn caps(c: &Client) -> ApiResult<Value> {
    c.get("v1/social/caps")
}

pub fn request_friend(c: &Client, handle: &str) -> ApiResult<Value> {
    c.post("v1/friends/requests", &json!({ "handle": handle.trim().chars().take(HANDLE_MAX).collect::<String>() }))
}

pub fn accept(c: &Client, id: &str) -> ApiResult<Value> {
    c.post(&format!("v1/friends/requests/{}/accept", enc(id)), &json!({}))
}

pub fn decline_request(c: &Client, id: &str) -> ApiResult<Value> {
    c.delete(&format!("v1/friends/requests/{}", enc(id)))
}

pub fn remove_friend(c: &Client, id: &str) -> ApiResult<Value> {
    c.delete(&format!("v1/friends/{}", enc(id)))
}

pub fn set_nickname(c: &Client, id: &str, nickname: &str) -> ApiResult<Value> {
    c.put(&format!("v1/friends/{}/nickname", enc(id)), &json!({ "nickname": nickname.trim().chars().take(NICKNAME_MAX).collect::<String>() }))
}

pub fn nudge(c: &Client, id: &str) -> ApiResult<Value> {
    c.post(&format!("v1/friends/{}/nudge", enc(id)), &json!({}))
}

pub fn attack(c: &Client, id: &str) -> ApiResult<Value> {
    c.post(&format!("v1/friends/{}/attack", enc(id)), &json!({}))
}

pub fn cancel_attack(c: &Client, id: &str) -> ApiResult<Value> {
    c.post(&format!("v1/friends/{}/attack/cancel", enc(id)), &json!({}))
}

pub fn rivalry(c: &Client, id: &str) -> ApiResult<Value> {
    c.get(&format!("v1/friends/{}/rivalry", enc(id)))
}

/// Marks the attacks on you as seen.
pub fn attacks_seen(c: &Client) -> ApiResult<Value> {
    c.post("v1/attacks/seen", &json!({}))
}

pub fn blocks(c: &Client) -> ApiResult<Value> {
    c.get("v1/social/blocks")
}

pub fn block(c: &Client, id: &str) -> ApiResult<Value> {
    c.post("v1/social/blocks", &json!({ "id": id }))
}

pub fn unblock(c: &Client, id: &str) -> ApiResult<Value> {
    c.delete(&format!("v1/social/blocks/{}", enc(id)))
}

// ----- shared notes and the shared env -----

pub fn notes(c: &Client) -> ApiResult<Value> {
    c.get("v1/notes")
}

pub fn accept_note(c: &Client, id: &str) -> ApiResult<Value> {
    c.post(&format!("v1/notes/{}/accept", enc(id)), &json!({}))
}

/// Leaves a shared note (`me` is your own account id).
pub fn leave_note(c: &Client, id: &str, me: &str) -> ApiResult<Value> {
    c.delete(&format!("v1/notes/{}/members/{}", enc(id), enc(me)))
}

/// The shared env's list, for the invites: the one env route a page may reach.
pub fn env_shares(c: &Client) -> ApiResult<Value> {
    c.get("v1/env/shares")
}

/// A snapshot changed by one live event, the way social.js's `event()` does it: friend came online or went away, a
/// request came or went, a message arrived, an attack or a nudge, a note invite. Anything not listed asks for a new snapshot.
/// Returns true when the whole snapshot is to be loaded again.
pub fn apply_event(snap: &mut Value, ev: &Value) -> bool {
    let kind = ev.get("type").and_then(Value::as_str).unwrap_or("");
    let id = ev.get("id").or_else(|| ev.get("from")).and_then(Value::as_str).unwrap_or("").to_owned();
    let list = |v: &mut Value, k: &str| -> Vec<Value> { v.get(k).and_then(Value::as_array).cloned().unwrap_or_default() };
    let set = |v: &mut Value, k: &str, items: Vec<Value>| {
        if let Some(o) = v.as_object_mut() {
            o.insert(k.to_owned(), Value::Array(items));
        }
    };
    let patch_friend = |snap: &mut Value, f: &dyn Fn(&mut Map<String, Value>)| {
        let mut friends = snap.get("friends").and_then(Value::as_array).cloned().unwrap_or_default();
        for x in friends.iter_mut() {
            if x.get("id").and_then(Value::as_str) == Some(id.as_str())
                && let Some(o) = x.as_object_mut() {
                    f(o);
                }
        }
        if let Some(o) = snap.as_object_mut() {
            o.insert("friends".into(), Value::Array(friends));
        }
    };
    match kind {
        "presence" | "friend_status" => {
            let status = ev.get("status").cloned().unwrap_or(Value::Null);
            patch_friend(snap, &|o| {
                o.insert("status".into(), status.clone());
            });
            false
        }
        "friend_removed" | "friend_gone" => {
            let rest: Vec<Value> = list(snap, "friends").into_iter().filter(|x| x.get("id").and_then(Value::as_str) != Some(id.as_str())).collect();
            set(snap, "friends", rest);
            false
        }
        "request" | "friend_request" => {
            let mut inc = list(snap, "incoming");
            if let Some(r) = ev.get("request") {
                inc.retain(|x| x.get("id") != r.get("id"));
                inc.push(r.clone());
            }
            set(snap, "incoming", inc);
            false
        }
        "request_gone" | "request_declined" => {
            for k in ["incoming", "outgoing"] {
                let rest: Vec<Value> = list(snap, k).into_iter().filter(|x| x.get("id").and_then(Value::as_str) != Some(id.as_str())).collect();
                set(snap, k, rest);
            }
            false
        }
        "message" => {
            patch_friend(snap, &|o| {
                let n = o.get("unread").and_then(Value::as_i64).unwrap_or(0) + 1;
                o.insert("unread".into(), json!(n));
            });
            false
        }
        "read" => {
            patch_friend(snap, &|o| {
                o.insert("unread".into(), json!(0));
            });
            false
        }
        "attack" | "nudge" => {
            if let (Some(o), Some(v)) = (snap.as_object_mut(), ev.get(kind)) {
                o.insert(kind.to_owned(), v.clone());
            }
            false
        }
        "friend_accepted" | "snapshot" | "account" | "orb_settings" => true,
        _ => false,
    }
}
