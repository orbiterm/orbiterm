//! Friends: the list, requests, nicknames, nudges, attacks, rivalries, blocks, shared notes and env invites, and the
//! snapshot that every live event updates. Ports social.js's data side.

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

    pub fn event(&mut self, ev: &Value) -> After {
        let kind = text(ev, "type");
        // (Re)connected: anything that happened while the line was down is in a fresh snapshot. The price or the rules
        // changed, or older messages were opened: the same.
        if matches!(kind, "hello" | "orb_settings" | "unsealed") {
            return RELOAD;
        }
        let Some(s) = self.snap.as_mut().filter(|s| s.is_object()) else { return RELOAD };
        let id = text(ev, "id");
        let mut after = After::default();
        match kind {
            "request" | "outgoing" => {
                if let Some(r) = ev.get("request") {
                    add_first(s, if kind == "request" { "incoming" } else { "outgoing" }, r.clone());
                }
            }
            "request_gone" => {
                drop_id(s, "incoming", id);
                drop_id(s, "outgoing", id);
            }
            "friend" => {
                drop_id(s, "incoming", text(ev, "requestId"));
                drop_id(s, "outgoing", text(ev, "requestId"));
                if let Some(mut f) = ev.get("friend").filter(|f| f.is_object()).cloned() {
                    f["unread"] = json!(0);
                    f["last"] = Value::Null;
                    add_first(s, "friends", f);
                }
            }
            "unfriended" => drop_id(s, "friends", id),
            "presence" => {
                if let Some(f) = friend(s, id) {
                    f["presence"] = ev["presence"].clone();
                    f["afk"] = json!(truthy(ev.get("afk")));
                }
            }
            "status" => _ = part(s, "me").insert("status".into(), ev["status"].clone()),
            // Your ORB changed (an earn, a grant, a nudge's or an attack's price): `me.orb` is what greys the nudge button out.
            "orb" => {
                if let Some(o) = ev.get("orb").and_then(Value::as_object) {
                    part(&mut s["me"], "orb").extend(o.clone());
                }
            }
            "attack_curbs" => _ = part(s, "me").insert("curbs".into(), ev.get("curbs").filter(|c| c.is_object()).cloned().unwrap_or_else(|| json!({}))),
            "attack_state" => {
                let mine = text(&s["me"], "id") == id;
                let copy = |o: &mut Map<String, Value>, names: &[&str], flags: &[&str]| {
                    for k in names {
                        if let Some(v) = ev.get(*k) {
                            o.insert((*k).to_owned(), v.clone());
                        }
                    }
                    for k in flags.iter().filter(|k| ev.get(**k).is_some()) {
                        o.insert((*k).to_owned(), json!(truthy(ev.get(*k))));
                    }
                };
                if mine {
                    copy(part(s, "me"), &["shieldUntil"], &["adminShield"]);
                } else if let Some(f) = friend(s, id) {
                    copy(part(f, "attack"), &["shieldUntil", "shieldGiven", "revengeUntil", "cooldownUntil"], &["off", "adminShield", "afk"]);
                }
            }
            "attack_landed" => {
                let a = &ev["attack"];
                let (who, aid, mine) = (text(a, "with"), text(a, "id"), truthy(a.get("mine")));
                if let Some(f) = friend(s, who) {
                    let had = count(&f["attack"], "unseen");
                    let o = part(f, "attack");
                    o.insert("last".into(), json!({ "mine": mine, "at": a["at"] }));
                    // Once: a snapshot loaded just after it landed already counted it.
                    if !mine && !self.owners.contains_key(aid) && !self.seen.contains(aid) {
                        o.insert("unseen".into(), json!(had + 1));
                        self.owners.insert(aid.to_owned(), who.to_owned());
                    }
                }
            }
            "attack_seen" => {
                for aid in ev["ids"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    if self.seen.contains(aid) {
                        continue;
                    }
                    let owner = self.owners.get(aid).cloned().unwrap_or_default();
                    match friend(s, &owner).filter(|f| f["attack"].is_object()) {
                        Some(f) => {
                            let left = (count(&f["attack"], "unseen") - 1).max(0);
                            part(f, "attack").insert("unseen".into(), json!(left));
                            self.owners.remove(aid);
                            self.seen.insert(aid.to_owned());
                        }
                        // A count beyond the ones the snapshot names.
                        None => after.reload = true,
                    }
                }
            }
            "nudge" => {
                let n = &ev["nudge"];
                if let Some(f) = friend(s, text(n, "with")) {
                    let had = f["nudge"].clone();
                    if n.get("id").is_some() && had.get("lastId") == n.get("id") {
                        return After { reload: false, floored: true };
                    }
                    let (mine, at) = (truthy(n.get("mine")), millis(n.get("at")));
                    let o = part(f, "nudge");
                    o.insert("lastId".into(), n["id"].clone());
                    o.insert("last".into(), json!({ "mine": mine, "at": n["at"] }));
                    if mine {
                        if truthy(n.get("readyAt")) {
                            o.insert("readyAt".into(), n["readyAt"].clone());
                            o.insert("why".into(), json!(if text(n, "why") == "unanswered" { "unanswered" } else { "cooldown" }));
                        }
                    } else {
                        let last_in = count(&had, "lastIn");
                        after.floored = last_in > 0 && at - last_in < 60_000;
                        // What answers it is your last one, so it is read before this one takes its place.
                        if text(&had, "why") == "unanswered" {
                            let mine_at = had.get("last").filter(|l| truthy(l.get("mine"))).map_or(0, |l| millis(l.get("at")));
                            o.insert("why".into(), json!("cooldown"));
                            o.insert("readyAt".into(), if mine_at > 0 { json!(mine_at + 60_000) } else { Value::Null });
                        }
                        o.insert("unread".into(), json!(count(&had, "unread") + 1));
                        o.insert("lastIn".into(), json!(at));
                    }
                }
            }
            "nudge_reset" => {
                if let Some(f) = friend(s, id).filter(|f| f["nudge"].is_object()) {
                    let o = part(f, "nudge");
                    for k in ["why", "readyAt", "last", "lastId", "lastIn"] {
                        o.insert(k.to_owned(), Value::Null);
                    }
                    o.insert("unread".into(), json!(0));
                }
            }
            "caps" => {
                let has = |c: &str| ev["caps"].as_array().is_some_and(|a| a.iter().any(|x| x == c));
                if let Some(f) = friend(s, id) {
                    let n = part(f, "nudge");
                    n.insert("outdated".into(), json!(!has(can::NUDGE)));
                    n.insert("away".into(), json!(has(can::NUDGE_CHAT) && truthy(ev.get("away"))));
                    part(f, "attack").insert("outdated".into(), json!(!has(can::ATTACK_SCREEN)));
                }
            }
            "nudge_chat" | "nudge_state" => {
                let k = if kind == "nudge_chat" { "away" } else { "off" };
                if let Some(f) = friend(s, id) {
                    part(f, "nudge").insert(k.to_owned(), json!(truthy(ev.get(k))));
                }
            }
            "message" => {
                let (who, m) = (text(ev, "with"), &ev["message"]);
                if let Some(f) = friend(s, who) {
                    f["last"] = json!({ "body": m["body"], "at": m["at"], "mine": m["mine"], "sealed": m["sealed"], "enc": m["enc"] });
                    if !truthy(m.get("mine")) {
                        f["unread"] = json!(count(f, "unread") + 1);
                        answered(f);
                    }
                }
                if let Some(a) = s.get_mut("friends").and_then(Value::as_array_mut)
                    && let Some(at) = a.iter().position(|f| text(f, "id") == who) {
                        a[..=at].rotate_right(1);
                    }
            }
            "read" => {
                if let Some(f) = friend(s, text(ev, "with")) {
                    f["unread"] = json!(0);
                    for (k, n) in [("attack", "unseen"), ("nudge", "unread")] {
                        if count(&f[k], n) > 0 {
                            part(f, k).insert(n.to_owned(), json!(0));
                        }
                    }
                }
            }
            "nickname" => {
                if let Some(f) = friend(s, id) {
                    f["nick"] = ev.get("nick").filter(|n| truthy(Some(n))).cloned().unwrap_or(Value::Null);
                }
            }
            "friend_xp" => {
                if let Some(f) = friend(s, id) {
                    let x = part(f, "xp");
                    x.insert("level".into(), ev["level"].clone());
                    x.insert("rank".into(), ev["rank"].clone());
                }
            }
            // Your own switches, changed on another of your computers (synced settings, `account`).
            "settings" => {
                if let Some(set) = ev.get("set").and_then(Value::as_object) {
                    let me = s.as_object_mut().expect("looked at above").entry("me").or_insert_with(|| json!({}));
                    for k in ["feed", "tokensName", "tokensDetail", "hitCard"] {
                        if let Some(v) = set.get(&format!("social.{k}")) {
                            part(me, "prefs").insert(k.to_owned(), json!(*v != Value::Bool(false)));
                        }
                    }
                    if let Some(v) = set.get("social.nudges") {
                        me["nudges"] = json!(*v != Value::Bool(false));
                    }
                }
            }
            _ => {}
        }
        after
    }
}
