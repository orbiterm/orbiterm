//! The flight of a shot and the show around it: lock-on, hit, danger and end of the run.
use super::*;

impl Moments {
    /// The ship is on its way: its sounds, its blast and the toast, each once and on time; one that comes too late is left out.
    pub(super) fn start_flight(&mut self, id: &str, name: &str, t0: Instant, cx: &mut Context<Self>) {
        self.attacks.flights.insert(id.to_owned(), Flight { t0, name: name.to_owned(), blasted: false });
        let mut at = |ms: u64, stale: bool, f: fn(&mut Moments, &str, &mut Context<Moments>)| {
            let id = id.to_owned();
            self.later(ms.saturating_sub(t0.elapsed().as_millis() as u64), cx, move |m, cx| {
                let late = t0.elapsed().as_millis() as u64 > ms + hit_ms::STALE;
                if (stale || !late) && m.attacks.flights.get(&id).is_some_and(|f| f.t0 == t0) {
                    f(m, &id, cx);
                }
            });
        };
        at(hit_ms::LAUNCH, false, |_, _, cx| {
            orbiterm_ui::sound::sample("attack-launch", 0.5, 0.0);
            cx.notify();
        });
        for ms in hit_ms::MARKS {
            at(ms, false, |_, _, cx| {
                orbiterm_ui::sound::sample("attack-hitmark", 0.4, 0.0);
                cx.notify();
            });
        }
        at(hit_ms::BOOM, false, |m, id, cx| {
            orbiterm_ui::sound::sample("attack-confirm", 0.5, 0.0);
            if let Some(f) = m.attacks.flights.get_mut(id) {
                f.blasted = true;
            }
            cx.notify();
        });
        at(hit_ms::TOAST, false, |m, id, cx| m.hit_said(id, cx));
        // The cards stand still by now: they are drawn again for the cracks to seal (strike.rs).
        at(hit_ms::CRACK - hit_ms::SEAL, false, |_, _, cx| cx.notify());
        at(hit_ms::CRACK + 300, true, |m, id, cx| {
            m.attacks.flights.remove(id);
            cx.notify();
        });
        self.ticking(cx);
        cx.notify();
    }

    /// Their row in sight gets a toast; out of sight the plate says it on the screen, never over a warning about you.
    pub(super) fn hit_said(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(name) = self.attacks.flights.get(id).map(|f| f.name.clone()) else { return };
        // The buttons are drawn again every second while a ship flies.
        if self.attacks.seen.get(id).is_some_and(|at| at.elapsed().as_millis() < 1600) {
            return self.say(tp("attack.hitToast", &[("name", &name)]), cx);
        }
        if self.attacks.run.is_some() || self.attacks.danger.is_some() {
            return;
        }
        let avatar = self.world.friend(id).and_then(|f| f.who.avatar.clone());
        let t0 = Instant::now();
        self.attacks.plate = Some(Plate { name, avatar, t0 });
        self.attack_window(cx);
        self.later(HIT_PLATE_MS, cx, move |m, cx| {
            if m.attacks.plate.take_if(|p| p.t0 == t0).is_some() {
                m.attack_window(cx);
            }
        });
    }

    /// An `attack` event: a ship at you. One already on its way when you went on do not disturb is let go, unless it is a fire back
    /// (`revenge`) or the staging preview (`local`). The newest of each friend, three at most, one at a time.
    pub(crate) fn arrive(&mut self, ev: &Value, local: bool, cx: &mut Context<Self>) {
        if !ev["from"].is_object() || (self.world.dnd() && !local && !flag(ev, "revenge")) {
            return;
        }
        let from = Person::from(&ev["from"]);
        let nick = self.world.friend(&from.id).and_then(|f| f.nick.clone()).or_else(|| Some(text(ev, "nick").to_owned()).filter(|n| !n.is_empty()));
        let queue = &mut self.attacks.queue;
        queue.retain(|q| q.from.id != from.id);
        queue.push_back(Incoming { from, nick });
        if queue.len() > 3 {
            queue.pop_front();
        }
        self.next_attack(cx);
    }

    /// Something later in the attack that is on now.
    pub(super) fn in_run(&self, ms: u64, cx: &mut Context<Self>, f: impl FnOnce(&mut Moments, &mut Context<Self>) + 'static) {
        let Some(seq) = self.attacks.run.as_ref().map(|r| r.seq) else { return };
        self.later(ms, cx, move |m, cx| {
            if m.attacks.run.as_ref().is_some_and(|r| r.seq == seq) {
                f(m, cx);
            }
        });
    }

    /// The sender took it back during the lock-on: LOCK LOST, no ship.
    pub(crate) fn cancelled(&mut self, id: &Value, cx: &mut Context<Self>) {
        let id = id.as_str().unwrap_or("");
        self.attacks.queue.retain(|q| q.from.id != id);
        if let Some(r) = self.attacks.run.as_mut().filter(|r| r.id == id && r.stage == Stage::Lock) {
            r.stage = Stage::Lost;
            r.held = false;
            r.t0 = Instant::now();
            cx.notify();
            self.later(LOST_MS, cx, |m, cx| m.end_run(cx));
        }
    }

    pub(super) fn next_attack(&mut self, cx: &mut Context<Self>) {
        if self.attacks.run.is_some() {
            return;
        }
        let Some(inc) = self.attacks.queue.pop_front() else { return };
        self.attacks.seq += 1;
        let now = Instant::now();
        let name = inc.nick.filter(|n| !n.is_empty()).unwrap_or(inc.from.name);
        let name: String = if name.is_empty() { t("attack.aFriend") } else { name.chars().take(40).collect() };
        // The live show is a Mac thing, and not for reduced motion; the lock-on waits for it to be made ready.
        let live = cfg!(not(windows)) && !cx.reduce_motion();
        let seq = self.attacks.seq;
        self.attacks.run = Some(Run { stage: Stage::Lock, began: now, t0: now, id: inc.from.id, name, admin: inc.from.admin, seq, held: live });
        self.attacks.live = live.then_some((seq, Live::Pending));
        self.attacks.plate = None;
        self.attack_window(cx);
        if live {
            self.in_run(LIVE_WAIT_MS, cx, move |m, cx| m.live_done(seq, false, cx));
        } else {
            self.lock_on(cx);
        }
    }

    /// The live show is ready (or could not be made): the held lock-on goes.
    pub fn live_done(&mut self, seq: u64, ok: bool, cx: &mut Context<Self>) {
        let Some(slot) = self.attacks.live.as_mut().filter(|l| l.0 == seq && l.1 == Live::Pending) else { return };
        slot.1 = if ok { Live::Ready } else { Live::Skipped };
        if self.attacks.run.as_ref().is_some_and(|r| r.seq == seq && r.held) {
            self.lock_on(cx);
        }
    }

    /// The lock-on itself: the warning strip, its sound, and after it the show.
    pub(super) fn lock_on(&mut self, cx: &mut Context<Self>) {
        let now = Instant::now();
        let Some(r) = self.attacks.run.as_mut() else { return };
        r.held = false;
        r.began = now;
        r.t0 = now;
        orbiterm_ui::sound::play("lockon");
        cx.notify();
        // Held a moment past the lock for a cancel sent at its last instant.
        self.in_run(LOCK_MS + HOLD_MS, cx, |m, cx| {
            if m.attacks.run.as_ref().is_some_and(|r| r.stage == Stage::Lock) {
                m.start_show(cx);
            }
        });
    }

    /// The ship, and DANGER with its alarm at the blast.
    pub(super) fn start_show(&mut self, cx: &mut Context<Self>) {
        use t_ms::*;
        let Some(r) = self.attacks.run.as_mut() else { return };
        r.stage = Stage::Show;
        r.t0 = Instant::now();
        // A live show that is not ready by now stays out.
        if let Some(l) = self.attacks.live.as_mut().filter(|l| l.1 == Live::Pending) {
            l.1 = Live::Skipped;
        }
        cx.notify();
        let calm = cx.reduce_motion();
        let mut sounds = vec![(HITS[2], "attack-boom", 1.0), (SEAL, "attack-rebuild", 0.7)];
        if !calm {
            // The silent one wakes the computer's audio, which rests between sounds: the first shot would come late.
            sounds.extend([(0.0, "attack-flyby", 0.8), (SHOTS[0] - 400.0, "attack-crack", 0.0), (FLYBY, "attack-flyby", 0.4)]);
            sounds.extend(SHOTS.into_iter().zip([0.85, 0.85, 0.95]).map(|(at, v)| (at, "attack-shot", v)));
            sounds.extend(HITS.into_iter().zip([1.0, 1.0, 0.9]).map(|(at, v)| (at, "attack-crack", v)));
        }
        for (at, name, volume) in sounds {
            self.in_run(at as u64, cx, move |m, _| {
                let late = m.attacks.clock().unwrap_or(at) - at;
                if late < LATE_MS {
                    orbiterm_ui::sound::sample(name, volume, if late > 100.0 { late / 1000.0 } else { 0.0 });
                }
            });
        }
        self.in_run(DANGER_AT as u64, cx, |m, cx| m.danger_on(cx));
        self.in_run(END as u64, cx, |m, cx| m.end_run(cx));
    }

    /// Nothing of this one is left on the screen; the next one comes after a moment.
    pub(super) fn end_run(&mut self, cx: &mut Context<Self>) {
        self.attacks.run = None;
        self.attacks.live = None;
        self.attack_window(cx);
        if std::mem::take(&mut self.attacks.card_waits) {
            self.attacks.danger_end = crate::now_ms();
            self.after_danger(cx);
        }
        self.later(300, cx, |m, cx| m.next_attack(cx));
    }

    /// DANGER, with who fired and the taunt, and the alarm.
    pub(super) fn danger_on(&mut self, cx: &mut Context<Self>) {
        let Some(r) = &self.attacks.run else { return };
        self.attacks.danger = Some(Danger { name: r.name.clone(), admin: r.admin, t0: Instant::now() });
        orbiterm_ui::sound::sample("attack-alarm", 0.85, 0.0);
        self.attack_window(cx);
        self.later(BANNER_MS, cx, |m, cx| {
            m.attacks.danger = None;
            m.attacks.danger_end = crate::now_ms();
            // The card for who fired follows the show if it is still up.
            if m.attacks.run.is_some() {
                m.attacks.card_waits = true;
            } else {
                m.after_danger(cx);
            }
            m.attack_window(cx);
        });
    }

    /// The window of the screen's size is up while anything of the attack shows, and goes when nothing does.
    pub(crate) fn attack_window(&mut self, cx: &mut Context<Self>) {
        let a = &mut self.attacks;
        let on = a.run.is_some() || a.danger.is_some() || a.plate.is_some();
        if on != a.window_on {
            a.window_on = on;
            cx.emit(MomentEvent::Attack { on });
        }
        cx.notify();
    }

    /// The staging preview: the whole show, over do not disturb too, with no API and no friend.
    pub fn preview_attack(&mut self, cx: &mut Context<Self>) {
        self.arrive(&json!({ "from": { "id": "preview-pilot", "name": "Preview Pilot" } }), true, cx);
    }
}
