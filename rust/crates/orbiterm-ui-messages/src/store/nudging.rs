//! The nudge: what its button can do, sending one, and what the server answers.
use super::*;

/// What the nudge button can do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Nudge {
    Ready,
    /// Seconds left of the minute after a nudge.
    Wait(i64),
    /// Seconds left after three with no answer.
    Streak(i64),
    Offline,
    Dnd,
    Off,
    Outdated,
    Away,
    MineOff,
    Down,
    NotFriends,
    Orb,
}

impl Nudge {
    pub fn mmss(secs: i64) -> String {
        format!("{}:{:02}", secs / 60, secs % 60)
    }

    /// Why it can't, in words; empty when it can.
    pub fn text(&self, name: &str, store: &Messages) -> String {
        let n = [("name", name)];
        match self {
            Nudge::Ready => String::new(),
            Nudge::Wait(s) => tp("messages.ndg.wait", &[("name", name), ("time", &Self::mmss(*s))]),
            Nudge::Streak(s) => tp("messages.ndg.streak", &[("name", name), ("time", &Self::mmss(*s))]),
            Nudge::Offline => tp("messages.ndg.offline", &n),
            Nudge::Dnd => tp("messages.ndg.dnd", &n),
            Nudge::Off => tp("messages.ndg.off", &n),
            Nudge::Outdated => tp("messages.ndg.outdated", &n),
            Nudge::Away => tp("messages.ndg.away", &n),
            Nudge::MineOff => t("messages.ndg.mine_off"),
            Nudge::Down => t("messages.ndg.down"),
            Nudge::NotFriends => t("messages.ndg.not_friends"),
            Nudge::Orb => match (store.me.nudge_price, store.me.balance) {
                (Some(p), Some(b)) => tp("messages.ndg.orb", &[("price", &orbs::orb_text(p, false)), ("balance", &orbs::orb_text(b, false))]),
                _ => t("messages.ndg.orb.plain"),
            },
        }
    }
}

impl Messages {
    /// What the nudge button can do now.
    pub fn nudge_state(&self, f: &Friend) -> Nudge {
        if !self.loaded {
            return Nudge::Down;
        }
        if !self.me.nudges {
            return Nudge::MineOff;
        }
        match f.presence.as_str() {
            "offline" | "" => return Nudge::Offline,
            "dnd" => return Nudge::Dnd,
            _ => {}
        }
        if f.nudge.off {
            return Nudge::Off;
        }
        if f.nudge.outdated {
            return Nudge::Outdated;
        }
        let left = (f.nudge.ready_at - self.now() + 999).div_euclid(1000);
        if left > 0 {
            return if f.nudge.why == "unanswered" { Nudge::Streak(left) } else { Nudge::Wait(left) };
        }
        if f.nudge.away {
            return Nudge::Away;
        }
        match (self.me.nudge_price, self.me.balance) {
            (Some(price), Some(balance)) if balance < price => Nudge::Orb,
            _ => Nudge::Ready,
        }
    }

    /// Sends a nudge: the line at once, then the server. Says why when it doesn't go; `Nudged` when it does.
    pub fn nudge(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(f) = self.friend(id) else { return };
        let state = self.nudge_state(f);
        if state != Nudge::Ready {
            return layer::toast(state.text(&self.name_of(id), self), cx);
        }
        // One at a time: a double click sends one and sounds once.
        if std::mem::replace(&mut self.nudging, true) {
            return;
        }
        let key = format!("tmp{}", uuid::Uuid::new_v4());
        let at = self.now();
        self.conv(id).entries.push(Entry::Nudge { id: None, key: key.clone(), mine: true, at });
        self.settle(id, Some(format!("ndg:{key}")), cx);
        sfx("nudgeOut");
        let who = id.to_owned();
        let task = {
            let who = who.clone();
            online::ask(cx, move |cl| social::nudge(cl, &who))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| m.nudge_answered(&who, &key, r.map_err(|e| e.code), cx));
        })
        .detach();
    }

    pub(super) fn nudge_answered(&mut self, who: &str, key: &str, r: Result<Value, String>, cx: &mut Context<Self>) {
        self.nudging = false;
        let why = match &r {
            Err(code) if code == "not_friends" => "not_friends",
            Err(_) => "down",
            Ok(v) if v.get("sent") == Some(&Value::Bool(false)) => text(v, "why"),
            Ok(_) => "",
        };
        if let Ok(v) = &r {
            if let Some(now) = v.get("now").and_then(Value::as_i64) {
                self.skew = now - data::now();
            }
            self.friends.nudge_answer(who, v);
            self.apply(Value::Null);
        }
        let went = r.is_ok() && why.is_empty();
        if let Some(c) = self.convs.get_mut(who) {
            let ours = |e: &Entry| matches!(e, Entry::Nudge { key: k, .. } if k == key);
            let id = r.as_ref().map(|v| id_text(&v["nudge"])).unwrap_or_default();
            // The live echo may have come first, as a line of its own: that one stays.
            let twice = c.entries.iter().any(|e| !ours(e) && matches!(e, Entry::Nudge { id: Some(i), .. } if *i == id));
            if !went || twice {
                c.entries.retain(|e| !ours(e));
            } else if let (Some(Entry::Nudge { id: old, at, .. }), Ok(v)) = (c.entries.iter_mut().find(|e| ours(e)), &r) {
                *old = Some(id);
                *at = millis(v["nudge"].get("at"));
            }
            self.settle(who, None, cx);
        }
        if went {
            cx.emit(MessagesEvent::Nudged(who.to_owned()));
        } else if self.front.as_deref() == Some(who) {
            let now = self.friend(who).map(|f| self.nudge_state(f)).filter(|n| *n != Nudge::Ready).unwrap_or(match why {
                "not_friends" => Nudge::NotFriends,
                "off" => Nudge::Off,
                "outdated" => Nudge::Outdated,
                "away" => Nudge::Away,
                "mine_off" => Nudge::MineOff,
                "orb" => Nudge::Orb,
                "offline" => Nudge::Offline,
                "dnd" => Nudge::Dnd,
                "down" => Nudge::Down,
                _ => Nudge::Ready,
            });
            let said = now.text(&self.name_of(who), self);
            layer::toast(if said.is_empty() { t("messages.ndg.fail") } else { said }, cx);
        }
        self.changed(cx);
    }
}
