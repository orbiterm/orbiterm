//! Clashes, hits taken and the runaway alarm.
use super::*;

impl Moments {
    /// files.heat's collision: it comes as a chat that needs you does, after those, and stays until the collision is over or it's
    /// put away. Not held back on do-not-disturb either.
    pub fn add_clash(&mut self, c: Clash, cx: &mut Context<Self>) {
        if c.key.is_empty() || self.clash_shut.contains(&c.key) {
            return;
        }
        self.clashes.retain(|x| x.key != c.key);
        self.clashes.push(c);
        orbiterm_ui::sound::play("clash");
        self.show_clash(cx);
    }

    pub fn clash_over(&mut self, key: &str, cx: &mut Context<Self>) {
        self.clash_shut.remove(key);
        let before = self.clashes.len();
        self.clashes.retain(|x| x.key != key);
        if self.clashes.len() == before || self.up() != Some(&Card::Clash) {
            return;
        }
        if self.clashes.is_empty() { self.hide(cx) } else { self.sync(cx) }
    }

    pub(super) fn show_clash(&mut self, cx: &mut Context<Self>) {
        if self.alarm_on || self.progress.takeover.is_some() {
            return;
        }
        if self.hold {
            return cx.emit(MomentEvent::Clash);
        }
        match self.up().cloned() {
            Some(Card::Clash) => return self.sync(cx),
            Some(old) => self.enqueue_front(old),
            None => {}
        }
        self.show(Card::Clash, cx);
    }

    pub(super) fn shut_clashes(&mut self) {
        for c in self.clashes.drain(..) {
            self.clash_shut.insert(c.key);
        }
    }

    /// The blast came, 10 s after the fire (a cancelled lock never sends it): the card for it. Their chat open: that is where it
    /// shows. Off in Settings, or do not disturb: only the line in the chat.
    pub(super) fn attack_landed(&mut self, a: &Value, cx: &mut Context<Self>) {
        if flag(a, "mine") || !a["from"].is_object() {
            return;
        }
        let h = Hit::from(a);
        // Your own shield on the card: this attack's end, if later than the one known.
        if h.shield_until > self.world.me.shield_until {
            self.world.me.shield_until = h.shield_until;
        }
        if !self.world.me.hit_card || self.world.dnd() || self.showing.contains(&h.fid) {
            return;
        }
        if self.hit_known(&h.id) {
            return;
        }
        // The banner, or the ship's show, is up now: the card follows it. Its banner ended a moment ago: now. None showed (DANGER
        // already came, or an old app): after 20 s anyway.
        if !self.danger_up() && crate::now_ms() - self.attacks.danger_end < HIT_AFTER_MS {
            self.add_hit(h, cx);
        } else {
            self.wait_hit(h, cx);
        }
    }

    pub(super) fn hit_known(&self, id: &str) -> bool {
        self.hit_gone.contains(id) || self.hits.iter().any(|x| x.id == id) || self.waiting_hits.iter().any(|x| x.id == id)
    }

    pub(super) fn wait_hit(&mut self, h: Hit, cx: &mut Context<Self>) {
        self.waiting_hits.push(h);
        if self.hit_timer.is_none() {
            self.hit_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HIT_WAIT).await;
                let _ = this.update(cx, |m, cx| m.after_danger(cx));
            }));
        }
    }

    /// A DANGER banner just ended (and the show with it): the card that says who fired comes now, never over the banner, never
    /// before the blast.
    pub(crate) fn after_danger(&mut self, cx: &mut Context<Self>) {
        self.hit_timer = None;
        for h in std::mem::take(&mut self.waiting_hits) {
            if self.world.me.hit_card && !self.world.dnd() && !self.showing.contains(&h.fid) {
                self.add_hit(h, cx);
            }
        }
    }

    pub(super) fn add_hit(&mut self, h: Hit, cx: &mut Context<Self>) {
        if self.hits.iter().any(|x| x.id == h.id) {
            return;
        }
        self.hits.push(h);
        self.hits.sort_by_key(|h| std::cmp::Reverse(h.at));
        self.hits.truncate(8);
        self.show_fired(cx);
    }

    /// The friends list came with the rockets not seen yet: the card after a restart or an update.
    pub(super) fn restore_hits(&mut self, cx: &mut Context<Self>) {
        let list = self.world.me.unseen.clone();
        if list.is_empty() || !self.world.me.hit_card || self.world.dnd() {
            return;
        }
        for h in list {
            if self.hit_known(&h.id) || self.showing.contains(&h.fid) {
                continue;
            }
            if self.danger_up() { self.wait_hit(h, cx) } else { self.add_hit(h, cx) }
        }
    }

    /// The card as it stands now: put up, drawn again in place, or taken down. Behind something that is on screen it waits.
    pub(super) fn show_fired(&mut self, cx: &mut Context<Self>) {
        if self.hits.is_empty() {
            self.queue.retain(|c| *c != Card::Fired);
            if self.up() == Some(&Card::Fired) {
                self.hide(cx);
            }
        } else if self.up() == Some(&Card::Fired) {
            self.sync(cx);
        } else if self.now.is_some() || self.progress.takeover.is_some() {
            self.enqueue(Card::Fired);
        } else {
            self.show(Card::Fired, cx);
        }
    }

    /// Seen: those rockets leave the card (and the API, so your other computers follow). Kept in `hit_gone`, so a friends list
    /// loaded before the API took it doesn't bring the card back.
    pub(super) fn seen_ids(&mut self, ids: Vec<String>, cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        self.hit_gone.extend(ids.iter().cloned());
        let send = ids.clone();
        online::ask(cx, move |c| social::attacks_seen(c, &send)).detach();
        self.show_fired(cx);
    }

    /// The card's × (or Esc): the ones on it.
    pub fn seen_all(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.hits.drain(..).map(|h| h.id).collect();
        self.seen_ids(ids, cx);
    }

    /// Their chat opened or Fire back pressed: their rockets are seen.
    pub fn seen_from(&mut self, fid: &str, cx: &mut Context<Self>) {
        let ids: Vec<String> = self.hits.iter().filter(|h| h.fid == fid).map(|h| h.id.clone()).collect();
        self.hits.retain(|h| h.fid != fid);
        self.waiting_hits.retain(|h| h.fid != fid);
        self.seen_ids(ids, cx);
    }

    /// Another of your computers saw them.
    pub(super) fn attack_seen(&mut self, ids: &[String], cx: &mut Context<Self>) {
        self.hit_gone.extend(ids.iter().cloned());
        let n = self.hits.len();
        self.hits.retain(|h| !ids.contains(&h.id));
        self.waiting_hits.retain(|h| !ids.contains(&h.id));
        if self.hits.len() != n {
            self.show_fired(cx);
        }
    }

    /// A click on a row of the card, or its picture: that chat.
    pub fn open_chat_of_hit(&mut self, fid: &str, cx: &mut Context<Self>) {
        self.seen_from(fid, cx);
        cx.emit(MomentEvent::Open(What::Chat(fid.to_owned())));
    }

    /// The processes the app finds burning a core (`Runaways`), now. A new one sounds the alarm in the middle of the screen; it
    /// stays until Ignore (that puts them away until another one starts), Details, or the processes are gone. The corner's cards
    /// wait under it.
    pub fn set_runaways(&mut self, list: Vec<Runaway>, cx: &mut Context<Self>) {
        let now: HashSet<String> = list.iter().map(Runaway::key).collect();
        self.alarmed.retain(|k| now.contains(k));
        self.runaways = list;
        let fresh = self.loud().iter().any(|r| !self.alarmed.contains(&r.key()));
        for r in &self.runaways {
            self.alarmed.insert(r.key());
        }
        if fresh {
            return self.alarm(true, cx);
        }
        if self.alarm_on {
            if self.loud().is_empty() { self.alarm_over(cx) } else { self.alarm(false, cx) }
        }
    }

    pub(crate) fn loud(&self) -> Vec<&Runaway> {
        self.runaways.iter().filter(|r| !self.quiet.contains(&r.key())).collect()
    }

    pub(super) fn alarm(&mut self, sound: bool, cx: &mut Context<Self>) {
        self.alarm_on = true;
        if sound {
            self.alarm_rang = Some(Instant::now());
        }
        cx.emit(MomentEvent::Alarm { size: Some(crate::alarm::SIZE) });
        if sound {
            // sample: an alarm is not held back by do not disturb
            orbiterm_ui::sound::sample("alarm", 1.0, 0.0);
        }
        self.sync(cx);
    }

    pub(super) fn alarm_over(&mut self, cx: &mut Context<Self>) {
        self.alarm_on = false;
        cx.emit(MomentEvent::Alarm { size: None });
        self.sync(cx);
        self.resume(cx);
    }

    pub fn alarm_ignore(&mut self, cx: &mut Context<Self>) {
        let keys: Vec<String> = self.runaways.iter().map(Runaway::key).collect();
        self.quiet.extend(keys);
        self.alarm_over(cx);
    }

    pub fn alarm_details(&mut self, cx: &mut Context<Self>) {
        self.alarm_over(cx);
        cx.emit(MomentEvent::Open(What::Danger));
    }

    pub fn alarm_text(&self) -> (usize, i64) {
        let list = self.loud();
        (list.len(), list.iter().map(|r| r.cpu).fold(0.0, f64::max).round() as i64)
    }

    /// A ship is at you, or its DANGER is up.
    pub(super) fn danger_up(&self) -> bool {
        self.attacks.run.is_some() || self.attacks.danger.is_some()
    }

    /// A view that shows a countdown is up, or gone: the clock runs only for those.
    pub fn watch(&mut self, on: bool, cx: &mut Context<Self>) {
        self.watchers = if on { self.watchers + 1 } else { self.watchers.saturating_sub(1) };
        self.ticking(cx);
    }

    /// Starts, keeps or stops the clock the countdowns are drawn again by.
    pub(crate) fn ticking(&mut self, cx: &mut Context<Self>) {
        let Some(ms) = self.next_tick() else {
            self.ticker = None;
            return;
        };
        if self.ticker.as_ref().is_none_or(|t| t.0 > ms) {
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(ms)).await;
                let _ = this.update(cx, |m, cx| {
                    m.ticker = None;
                    cx.notify();
                    m.ticking(cx);
                });
            });
            self.ticker = Some((ms, task));
        }
    }

    /// When something a view shows reads differently: in a second while one counts m:ss, later for hours and for "2 min ago".
    pub(super) fn next_tick(&self) -> Option<u64> {
        let left = (self.watchers > 0).then(|| if self.attacks.counting() { Some(0) } else { self.world.ends().chain(self.attacks.day_ends()).map(|t| t - self.world.api_now()).filter(|t| *t > 0).min() }).flatten();
        match left {
            Some(ms) if ms < 3_600_000 => Some(1000),
            Some(_) => Some(20_000),
            None => (self.up() == Some(&Card::Fired)).then_some(30_000),
        }
    }
}
