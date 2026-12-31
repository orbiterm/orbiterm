//! What the line says changed, on top of the last snapshot.
use super::*;

impl Friends {
    pub fn event(&mut self, ev: &Value) -> After {
        let kind = text(ev, "type");
        // (Re)connected: anything that happened while the line was down is in a fresh snapshot. The price or the rules
        // changed, or older messages were opened: the same.
        if matches!(kind, "hello" | "orb_settings" | "unsealed") {
            return RELOAD;
        }
        let Some(s) = self.snap.as_mut().filter(|s| s.is_object()) else { return RELOAD };
        let id = text(ev, "id");
        match kind {
            "attack_state" | "attack_landed" | "attack_seen" => return self.attack_event(kind, ev),
            "nudge" | "nudge_reset" | "nudge_chat" | "nudge_state" | "caps" => return nudge_event(s, kind, ev),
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
                    own_switches(s, set);
                }
            }
            _ => {}
        }
        After::default()
    }

    fn attack_event(&mut self, kind: &str, ev: &Value) -> After {
        let Some(s) = self.snap.as_mut() else { return RELOAD };
        let id = text(ev, "id");
        let mut after = After::default();
        match kind {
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
            _ => {}
        }
        after
    }
}

fn nudge_event(s: &mut Value, kind: &str, ev: &Value) -> After {
    let id = text(ev, "id");
    let mut after = After::default();
    match kind {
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
        _ => {}
    }
    after
}

fn own_switches(s: &mut Value, set: &Map<String, Value>) {
    let Some(me) = s.as_object_mut().map(|s| s.entry("me").or_insert_with(|| json!({}))) else { return };
    for k in ["feed", "tokensName", "tokensDetail", "hitCard"] {
        if let Some(v) = set.get(&format!("social.{k}")) {
            part(me, "prefs").insert(k.to_owned(), json!(*v != Value::Bool(false)));
        }
    }
    if let Some(v) = set.get("social.nudges") {
        me["nudges"] = json!(*v != Value::Bool(false));
    }
}
