//! Friends: the list, requests, nicknames, nudges, attacks, rivalries, blocks, shared notes and env invites, and the
//! snapshot that every live event updates. Ports social.js's data side.

mod events;

use crate::client::{ApiResult, Client, enc};
use orbiterm_base::json::{int as count, millis, text, truthy};
use orbiterm_base::t;
use orbiterm_base::text::cut_utf16;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};

pub const HANDLE_MAX: usize = 21;
pub const NICKNAME_MAX: usize = 32;

/// What an app can show, for `announce_caps`. The API greys a friend's button out ("needs to update") for what is missing.
pub mod can {
    /// Shows a nudge it gets.
    pub const NUDGE: &str = "nudge";
    /// Tells which chats are open (`open_chats`), so a nudge only works while the chat with that friend is.
    pub const NUDGE_CHAT: &str = "nudge-chat";
    /// The full-screen ship attack.
    pub const ATTACK_SCREEN: &str = "attack-screen";
    /// A fire back shows even on do not disturb.
    pub const ATTACK_REVENGE: &str = "attack-revenge";
}

/// What a message says in one line, for the friends list and the notices (`Social.preview`): code is left out, or named when
/// there is nothing else, so are the lines it quotes; an older sealed one says that it is.
pub fn preview(body: &str, sealed: bool) -> String {
    if sealed {
        return t("social.preview.sealed");
    }
    let text = without_code(body);
    if text.is_empty() && body.contains("```") { t("social.preview.code") } else { text }
}

/// A message without its code and its quoted lines, in one line.
pub fn without_code(body: &str) -> String {
    let said = body.split("```").step_by(2).collect::<Vec<_>>().join(" ");
    said.lines().filter(|l| !l.starts_with("> ")).flat_map(str::split_whitespace).collect::<Vec<_>>().join(" ")
}

/// `GET v1/social`: the whole picture in one answer (`me`, `friends`, `incoming`, `outgoing`, `now`), for `Friends::set`.
pub fn snapshot(c: &Client) -> ApiResult<Value> {
    c.get("v1/social")
}

/// What this app can show, on every connect (Cloud says it, from `Host::caps`). Not while the app this one replaces runs
/// beside it: the API keeps one word per computer, and the last one would stand for both.
pub fn announce_caps(c: &Client, caps: &[&str]) -> ApiResult<()> {
    if c.beside() {
        return Ok(());
    }
    c.post::<Value>("v1/social/caps", &json!({ "caps": caps })).map(drop)
}

/// The friends whose chats are open on screen (32 at most), on every change and every connect; only from an app that says
/// `can::NUDGE_CHAT`. Not sent beside the old app, as `announce_caps`.
pub fn open_chats(c: &Client, with: &[String]) -> ApiResult<()> {
    if c.beside() {
        return Ok(());
    }
    c.post::<Value>("v1/social/chats", &json!({ "with": &with[..with.len().min(32)] })).map(drop)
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

/// Your own name for a friend; empty takes it off. The name as kept.
pub fn set_nickname(c: &Client, id: &str, nickname: &str) -> ApiResult<Option<String>> {
    let v: Value = c.put(&format!("v1/friends/{}/nickname", enc(id)), &json!({ "nick": cut_utf16(nickname.trim(), NICKNAME_MAX) }))?;
    Ok(v.get("nick").and_then(Value::as_str).map(str::to_owned))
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

/// Marks these attacks on you as seen, on all your computers.
pub fn attacks_seen(c: &Client, ids: &[String]) -> ApiResult<()> {
    for some in ids.chunks(20) {
        c.post::<Value>("v1/attacks/seen", &json!({ "ids": some }))?;
    }
    Ok(())
}

pub fn blocks(c: &Client) -> ApiResult<Value> {
    c.get("v1/social/blocks")
}

pub fn block(c: &Client, id: &str) -> ApiResult<Value> {
    c.post(&format!("v1/social/blocks/{}", enc(id)), &json!({}))
}

pub fn unblock(c: &Client, id: &str) -> ApiResult<Value> {
    c.delete(&format!("v1/social/blocks/{}", enc(id)))
}

// ----- an admin's powers (the API decides every one) -----

/// Curbs someone's rockets for `minutes`: `kind` "ban", "slow" (one rocket every `cooldown_min`) or "shield" (no `reason`).
pub fn admin_curb(c: &Client, id: &str, kind: &str, minutes: i64, cooldown_min: Option<u32>, reason: Option<&str>) -> ApiResult<Value> {
    let mut body = json!({ "kind": kind, "minutes": minutes });
    if let Some(n) = cooldown_min {
        body["cooldownMin"] = json!(n);
    }
    if let Some(r) = reason {
        body["reason"] = json!(r);
    }
    c.post(&format!("v1/social/admin/users/{}/curbs", enc(id)), &body)
}

pub fn admin_lift(c: &Client, id: &str, kind: &str) -> ApiResult<Value> {
    c.delete(&format!("v1/social/admin/users/{}/curbs/{}", enc(id), enc(kind)))
}

/// Your own admin shield; answers whether it is on now.
pub fn set_admin_shield(c: &Client, on: bool) -> ApiResult<bool> {
    let r = c.call("PUT", "v1/social/admin/shield", Some(&json!({ "on": on })))?;
    Ok(r.get("adminShield").and_then(Value::as_bool).unwrap_or(false))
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

// ----- the snapshot and its live events -----

/// What an event asks of whoever keeps the friends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct After {
    /// Load the snapshot again (`snapshot`, then `Friends::set`).
    pub reload: bool,
    /// A nudge already shown, or a second one from that friend within a minute: its line and count, no shake, card or sound.
    pub floored: bool,
}

const RELOAD: After = After { reload: true, floored: false };

/// The friends snapshot, kept up by the live events the way social.js's `event()` does it. The notifications (`feed`), the
/// notes' and the env's events aren't in it.
#[derive(Default)]
pub struct Friends {
    snap: Option<Value>,
    /// Which friend each unseen attack on you is from, so a seen one (`attack_seen`, from another of your computers too)
    /// lowers that friend's count.
    owners: HashMap<String, String>,
    /// The ones counted down here already.
    seen: HashSet<String>,
}

/// `v[k]` as an object, made when it isn't one.
fn part<'a>(v: &'a mut Value, k: &str) -> &'a mut Map<String, Value> {
    if !v.is_object() {
        *v = json!({});
    }
    let x = v.as_object_mut().expect("made one above").entry(k.to_owned()).or_insert(Value::Null);
    if !x.is_object() {
        *x = json!({});
    }
    x.as_object_mut().expect("made one above")
}

fn drop_id(snap: &mut Value, list: &str, id: &str) {
    if let Some(a) = snap.get_mut(list).and_then(Value::as_array_mut) {
        a.retain(|x| text(x, "id") != id);
    }
}

fn add_first(snap: &mut Value, list: &str, item: Value) {
    if !snap.get(list).is_some_and(Value::is_array) {
        snap[list] = json!([]);
    }
    if let Some(a) = snap.get_mut(list).and_then(Value::as_array_mut)
        && !a.iter().any(|x| text(x, "id") == text(&item, "id")) {
            a.insert(0, item);
        }
}

fn friend<'a>(snap: &'a mut Value, id: &str) -> Option<&'a mut Value> {
    snap.get_mut("friends")?.as_array_mut()?.iter_mut().find(|f| text(f, "id") == id)
}

/// They wrote or nudged: your three unanswered nudges are answered, so only the minute after your last one still waits.
fn answered(f: &mut Value) {
    if f.get("nudge").is_none_or(|n| text(n, "why") != "unanswered") {
        return;
    }
    let n = part(f, "nudge");
    let mine_at = n.get("last").filter(|l| truthy(l.get("mine"))).map_or(0, |l| millis(l.get("at")));
    n.insert("why".into(), json!("cooldown"));
    n.insert("readyAt".into(), if mine_at > 0 { json!(mine_at + 60_000) } else { Value::Null });
}

impl Friends {
    pub fn get(&self) -> Option<&Value> {
        self.snap.as_ref()
    }

    /// A snapshot just loaded.
    pub fn set(&mut self, snap: Value) {
        for a in snap["me"]["attacksUnseen"].as_array().into_iter().flatten() {
            let (id, from) = (text(a, "id"), text(&a["from"], "id"));
            if !id.is_empty() && !from.is_empty() {
                self.owners.insert(id.to_owned(), from.to_owned());
            }
        }
        self.snap = Some(snap);
    }

    /// Signed out: nobody's friends are here.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Unread things: the friends' unread messages, unseen attacks and unread nudges.
    pub fn unread(&self) -> i64 {
        let friends = self.snap.as_ref().and_then(|s| s.get("friends")).and_then(Value::as_array);
        friends.into_iter().flatten().map(|f| count(f, "unread") + count(&f["attack"], "unseen") + count(&f["nudge"], "unread")).sum()
    }

    /// What `nudge` answered: how long until the next one, its price and your balance, or the switch that kept it from going.
    pub fn nudge_answer(&mut self, id: &str, r: &Value) {
        let Some(s) = self.snap.as_mut().filter(|s| s.is_object()) else { return };
        let (sent, why) = (r.get("sent") != Some(&Value::Bool(false)), text(r, "why"));
        if r.get("balance").is_some_and(Value::is_number) && (count(r, "price") > 0 || why == "orb") {
            part(&mut s["me"], "orb").extend([("nudgePrice".to_owned(), r["price"].clone()), ("balance".to_owned(), r["balance"].clone())]);
        }
        if why == "mine_off" {
            part(s, "me").insert("nudges".into(), json!(false));
        }
        let Some(f) = friend(s, id) else { return };
        let n = part(f, "nudge");
        if sent || (matches!(why, "cooldown" | "unanswered") && truthy(r.get("readyAt"))) {
            n.insert("readyAt".into(), r["readyAt"].clone());
            n.insert("why".into(), json!(if why == "unanswered" { "unanswered" } else { "cooldown" }));
        }
        if sent {
            n.insert("last".into(), json!({ "mine": true, "at": r["nudge"]["at"] }));
        } else if matches!(why, "off" | "outdated" | "away") {
            n.insert(why.to_owned(), json!(true));
        }
    }
}
