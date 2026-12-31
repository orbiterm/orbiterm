//! What the server answers to a shot: the orb, the clock, the reasons and the cancel.
use super::*;

impl Moments {
    /// The API's answer to a fire.
    pub(super) fn answered(&mut self, seq: u64, r: Value, cx: &mut Context<Self>) {
        self.take_orb(&r, cx);
        let fired = flag(&r, "fired");
        if let Some(l) = self.attacks.taken_back.take_if(|l| l.seq == seq) {
            if !text(&r, "error").is_empty() || !fired {
                self.learn(&l.id, &r);
                return self.say(tp("attack.cancelled", &[("name", &l.name)]), cx);
            }
            self.learn(&l.id, &r);
            return self.cancel_fired(l, Instant::now(), cx);
        }
        let Some(l) = self.attacks.lock.as_mut().filter(|l| l.seq == seq) else { return };
        if !fired {
            // Refused at once (their state changed): no waiting for the lock to run out.
            let id = l.id.clone();
            self.attacks.lock = None;
            cx.notify();
            return self.explain(&id, &r, cx);
        }
        // The ship is on its way: its timeline runs from this answer; a cancel still stops it.
        let now = Instant::now();
        l.fired = Some((r, now));
        let (id, name, late) = (l.id.clone(), l.name.clone(), l.t0.elapsed().as_millis() >= LOCK_MS as u128);
        self.start_flight(&id, &name, now, cx);
        if late {
            self.settle(cx);
        }
    }

    /// The lock is over and the ship flew: their cooldown and shield begin, and what they fired at you is seen.
    pub(super) fn settle(&mut self, cx: &mut Context<Self>) {
        let Some(l) = self.attacks.lock.take() else { return };
        if let Some((r, _)) = &l.fired {
            self.learn(&l.id, r);
        }
        self.seen_from(&l.id, cx);
        self.ticking(cx);
        cx.notify();
    }

    pub(super) fn take_orb(&mut self, r: &Value, cx: &mut Context<Self>) {
        if let Some(o) = r.get("orb").and_then(|o| serde_json::from_value::<Orb>(o.clone()).ok()) {
            self.world.orb.merge(&o);
            cx.emit(MomentEvent::Orb(o));
        }
    }

    pub(super) fn sync_clock(&mut self, r: &Value) {
        if let Some(now) = r.get("now").and_then(Value::as_f64) {
            self.world.skew = now as i64 - crate::now_ms();
        }
    }

    /// What an answer to a fire says about the world: the clock, their shield and cooldown, what a refusal teaches.
    pub(super) fn learn(&mut self, id: &str, r: &Value) {
        self.sync_clock(r);
        let (why, ready, fired) = (text(r, "why"), int(r, "readyAt"), flag(r, "fired"));
        match why {
            "funds" => {
                self.world.orb.attack_price = r["price"].as_i64().or(self.world.orb.attack_price);
                self.world.orb.balance = r["balance"].as_i64().or(self.world.orb.balance);
            }
            "target_daily_max" => {
                self.world.orb.hits_per_day_max = r["max"].as_i64().or(self.world.orb.hits_per_day_max);
                if ready > 0 {
                    self.attacks.daily_max.insert(id.to_owned(), ready);
                }
            }
            "mine_busy" if matches!(text(r, "status"), "idle" | "dnd" | "invisible") => self.world.me.status = text(r, "status").to_owned(),
            "banned" => self.world.me.ban = Some((int(r, "until"), text(r, "reason").to_owned())),
            _ => {}
        }
        let Some(f) = self.world.friend_mut(id) else { return };
        let a = &mut f.rules;
        if ready > 0 && (why == "cooldown" || fired) {
            a.cooldown_until = ready;
        }
        if ready > 0 && why == "shield" {
            a.shield_until = ready;
        }
        if fired {
            a.shield_until = int(r, "shieldUntil").max(a.shield_until);
            // The right to fire back is used up by a fire.
            a.revenge_until = 0;
        }
        a.off |= why == "off";
        a.outdated |= why == "outdated";
        a.admin_shield |= flag(r, "adminShield");
    }

    /// How a fire that didn't happen is said.
    pub(super) fn explain(&mut self, id: &str, r: &Value, cx: &mut Context<Self>) {
        let Some(name) = self.world.friend(id).map(Friend::short) else { return };
        let error = text(r, "error");
        if !error.is_empty() {
            let said = match error {
                "offline" => t("common.error.offline"),
                "not_friends" => tp("attack.notFriends", &[("name", &name)]),
                "rate_limited" => t("attack.rateLimited"),
                _ => t("attack.fireFailed"),
            };
            return self.say(said, cx);
        }
        self.learn(id, r);
        let why = refused(r);
        let now = self.block_of(id);
        let of_answer = || self.world.friend(id).map(|f| block(&self.world, f, why.unwrap_or(Why::Offline), if why == Some(Why::DailyMax) { int(r, "readyAt") } else { 0 }).tip);
        let said = match why {
            Some(Why::Funds | Why::DailyMax) => now.filter(|b| Some(b.why) == why).map(|b| b.tip).or_else(of_answer),
            // Their state had changed as you pressed: said as such.
            Some(Why::Away | Why::Dnd | Why::Offline) => why.map(|w| tp(&format!("attack.changed.{}", w.key()), &[("name", &name)])),
            _ => now.map(|b| b.tip).or_else(of_answer),
        };
        self.say(said.unwrap_or_default(), cx);
    }

    pub(crate) fn say(&mut self, text: String, cx: &mut Context<Self>) {
        layer::toast(text, cx);
    }

    /// Cancel within the lock-on: their warning turns to LOCK LOST and the price comes back.
    pub fn cancel_lock(&mut self, cx: &mut Context<Self>) {
        let Some(l) = self.attacks.lock.take() else { return };
        self.attacks.flights.remove(&l.id);
        self.ticking(cx);
        cx.notify();
        match l.fired.clone() {
            Some((r, at)) => {
                self.learn(&l.id, &r);
                self.cancel_fired(l, at, cx);
            }
            None => self.attacks.taken_back = Some(l),
        }
    }

    /// Said once the API answers: a cancel that came too late means the ship flew, and its timeline goes on.
    pub(super) fn cancel_fired(&mut self, l: Lock, at: Instant, cx: &mut Context<Self>) {
        let ask = online::ask(cx, {
            let id = l.id.clone();
            move |c| social::cancel_attack(c, &id)
        });
        cx.spawn(async move |this, cx| {
            let r = ask.await.unwrap_or_else(|e| e.to_value());
            let _ = this.update(cx, |m, cx| {
                m.take_orb(&r, cx);
                if !flag(&r, "cancelled") {
                    return m.start_flight(&l.id, &l.name, at, cx);
                }
                if let Some(f) = m.world.friend_mut(&l.id) {
                    f.rules.shield_until = 0;
                    // The longer cooldown of a cancel.
                    if int(&r, "readyAt") > 0 {
                        f.rules.cooldown_until = int(&r, "readyAt");
                    }
                }
                m.sync_clock(&r);
                let back = int(&r, "refunded");
                m.say(if back > 0 { tp("attack.cancelled.back", &[("name", &l.name), ("back", &orb_text(back, false))]) } else { tp("attack.cancelled", &[("name", &l.name)]) }, cx);
                m.ticking(cx);
                cx.notify();
            });
        })
        .detach();
    }
}
