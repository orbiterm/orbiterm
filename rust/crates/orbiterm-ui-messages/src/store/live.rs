//! The live line: what the server tells while the app runs, and the cards and sounds it brings.
use super::*;

impl Messages {
    /// A notice in the corner; none on do not disturb.
    pub(super) fn notice(&mut self, kind: NoticeKind, at: i64, cx: &mut Context<Self>) {
        if !self.dnd() && !Self::beside(cx) {
            cx.emit(MessagesEvent::Notice(Box::new(Notice { kind, at })));
        }
    }

    /// One thing the live line said.
    pub fn live(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let kind = text(ev, "type");
        let was_offline = kind == "presence" && self.friend(text(ev, "id")).is_some_and(|f| f.presence == "offline");
        let after = self.friends.event(ev);
        if after.reload {
            match kind {
                "hello" => self.hello = true,
                "unsealed" => {
                    if let Some(c) = self.convs.get_mut(text(ev, "with")) {
                        c.loaded = false;
                    }
                }
                "orb_settings" | "attack_seen" => {}
                // Before the friends are here: heard once they are.
                _ => self.late.push(ev.clone()),
            }
            return self.load(cx);
        }
        self.happened(ev, after.floored, was_offline, cx);
    }

    pub(super) fn happened(&mut self, ev: &Value, floored: bool, was_offline: bool, cx: &mut Context<Self>) {
        const SHOWN: [&str; 20] = [
            "request", "outgoing", "request_gone", "friend", "unfriended", "presence", "status", "attack_state", "attack_curbs", "attack_landed",
            "attack_seen", "nudge", "nudge_reset", "caps", "nudge_chat", "nudge_state", "message", "read", "nickname", "friend_xp",
        ];
        let kind = text(ev, "type");
        // The rest of the line (the feed, notes, XP) isn't on these screens: nothing is drawn again for it.
        if !SHOWN.contains(&kind) && !matches!(kind, "settings" | "orb") {
            return;
        }
        self.apply(Value::Null);
        match kind {
            "message" => self.message(ev, cx),
            "nudge" => self.nudge_came(&ev["nudge"], floored, cx),
            "attack_landed" => {
                let a = &ev["attack"];
                let (who, mine) = (text(a, "with"), flag(a, "mine"));
                self.put(who, Entry::Attack { id: id_text(a), mine, at: millis(a.get("at")) }, cx);
                if !mine && self.front.as_deref() == Some(who) {
                    self.read(who, cx);
                }
            }
            "request" => {
                let r = Request::from(&ev["request"], "from");
                self.fresh.insert(r.id.clone());
                Self::heard("request", cx);
                let at = r.at;
                self.notice(NoticeKind::Request(r), at, cx);
            }
            "request_gone" => cx.emit(MessagesEvent::RequestGone(text(ev, "id").into())),
            "friend" => {
                if let Some(id) = ev.get("requestId").and_then(Value::as_str) {
                    cx.emit(MessagesEvent::RequestGone(id.into()));
                }
                if flag(ev, "accepted") {
                    Self::heard("friend", cx);
                    let f = Friend::from(&ev["friend"]);
                    self.notice(NoticeKind::Friend { friend: f.id.clone(), who: Who::from(&f) }, self.now(), cx);
                }
            }
            "presence" => {
                let id = text(ev, "id");
                if text(ev, "presence") == "offline" {
                    self.offline_at.insert(id.into(), data::now());
                } else if was_offline
                    && self.friend(id).is_some_and(Friend::on)
                    && data::now() - self.offline_at.get(id).copied().unwrap_or(0) >= BACK_MS
                    && !self.tabs.iter().any(|t| t == id)
                {
                    self.notice(NoticeKind::Online { friend: id.into() }, self.now(), cx);
                }
            }
            _ => {}
        }
        self.changed(cx);
    }

    pub(super) fn message(&mut self, ev: &Value, cx: &mut Context<Self>) {
        let who = text(ev, "with");
        let Ok(m) = serde_json::from_value::<Message>(ev["message"].clone()) else { return };
        let m = msg_from(&m);
        let (mine, at, body) = (m.mine, m.at, orbiterm_cloud::social::preview(&m.body, m.sealed));
        self.put(who, Entry::Msg(m), cx);
        if mine {
            return;
        }
        // In front it is read; another tab lights up. No notice for either.
        Self::heard("message", cx);
        if self.front.as_deref() == Some(who) {
            self.read(who, cx);
        } else if !self.tabs.iter().any(|t| t == who) {
            let from = match self.friend(who) {
                Some(f) => Who::from(f),
                None => Who::from(&Friend::from(&ev["from"])),
            };
            self.notice(NoticeKind::Message { friend: who.into(), who: from, body }, at, cx);
        }
    }

    /// A friend's nudge shows only in their open chat: its line, a buzz and a shake. `floored`: a second one within a minute has
    /// only its line. With the chat closed nothing is said of it (their app was told that it is closed).
    pub(super) fn nudge_came(&mut self, n: &Value, floored: bool, cx: &mut Context<Self>) {
        let (who, mine) = (text(n, "with"), flag(n, "mine"));
        let id = id_text(n);
        self.put(who, Entry::Nudge { key: id.clone(), id: Some(id), mine, at: millis(n.get("at")) }, cx);
        if mine {
            return;
        }
        let here = self.tabs.iter().any(|t| t == who);
        // Without `nudge-chat` (Windows) only their chat in front and seen takes the buzz; otherwise a card comes (messages.js `nudge`).
        let watching = here && (!cfg!(windows) || (self.seen && self.front.as_deref() == Some(who)));
        if !watching {
            if cfg!(windows) && !floored && !self.dnd() {
                let from = self.who(who, cx);
                self.nudge_card(from, millis(n.get("at")), 0, cx);
            }
            if here {
                self.nudged.insert(who.into());
            }
            return;
        }
        if self.front.as_deref() == Some(who) {
            self.read(who, cx);
        } else {
            self.nudged.insert(who.into());
        }
        if !floored {
            if self.seen && !self.held && !self.dnd() {
                Self::heard("nudge", cx);
            }
            cx.emit(MessagesEvent::Shake(who.into()));
        }
    }

    /// The corner card of a nudge (Windows, no `nudge-chat`): up when nothing holds the screen. Under a level-up, the flames or an
    /// attack it waits, looked at every 400 ms for 30 s, and then comes quiet: no buzz, no jolt, no shake.
    pub(super) fn nudge_card(&mut self, from: Who, at: i64, tries: u32, cx: &mut Context<Self>) {
        if self.held {
            if tries < 75 {
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(400)).await;
                    let _ = this.update(cx, |m, cx| m.nudge_card(from, at, tries + 1, cx));
                })
                .detach();
            }
            return;
        }
        let quiet = tries > 0;
        if !quiet {
            Self::heard("nudge", cx);
            cx.emit(MessagesEvent::NudgeCard);
        }
        self.notice(NoticeKind::Nudge { friend: from.id.clone(), who: from, quiet }, at, cx);
    }
}
