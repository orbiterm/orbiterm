//! What the app tells the map: states, terminals, runaways.
use super::*;
use orbiterm_engine::view::StateView;

impl World {
    pub fn state(&mut self, day: &StateView, now: f64) {
        let st = StateIn::from(day);
        self.sync_sessions(&st, now);
        for s in &mut self.stations {
            s.live = st.pending_by_cat.get(s.c).copied().unwrap_or(0);
            s.count = st.by_cat.get(s.c).copied().unwrap_or(0);
        }
        self.state = Some(st);
    }
    /// What each station's last call says now.
    pub fn station_last(&self, i: usize) -> String {
        let st = &self.stations[i];
        if !st.last.is_empty() {
            return clip(&st.last, 26);
        }
        clip(self.state.as_ref().and_then(|s| s.last_by_cat.get(st.c)).map_or("", |l| l.l.as_str()), 26)
    }
    /// The names changed (streamer mode): each station's last call is named again from the state.
    pub fn relabel(&mut self) {
        for s in &mut self.stations {
            s.last.clear();
        }
    }
    /// A session's status changed: rings go out from it when it needs you or is done.
    pub(super) fn status(&mut self, sid: &str, status: &str, now: f64) {
        self.poke(now, 2000.0);
        if status == "waiting" {
            for j in 0..3 {
                self.ripple(Ref::Session(sid.to_string()), color(0xff2e63), 90.0, 1400.0, now + j as f64 * 260.0, true);
            }
        } else if status == "idle" && !self.si(sid).is_some_and(|i| self.sessions[i].fam.gives) {
            self.ripple(Ref::Session(sid.to_string()), color(0x00e5ff), 80.0, 1500.0, now, true);
        }
    }
    pub fn seed(&mut self, events: &[EventIn], now: f64, wall: f64) {
        for ev in events {
            if ev.k == "tool" && wall - ev.t < 600_000.0 {
                self.wire_hit(ev, now - (wall - ev.t));
            }
        }
    }
    pub fn terminals(&mut self, list: &[TermIn], now: f64) {
        let listed: HashSet<&str> = list.iter().map(|t| t.id.as_str()).collect();
        let burning: HashSet<i64> = self.boxes.iter().filter(|b| b.dying == 0.0).map(|b| b.r.pid).collect();
        self.gone.retain(|id, until| *until >= now && listed.contains(id.as_str()));
        let mut seen: HashSet<String> = HashSet::new();
        for t in list {
            if self.gone.contains_key(&t.id) || (t.left && t.pid.is_some_and(|p| burning.contains(&p))) {
                continue;
            }
            seen.insert(t.id.clone());
            let mut idx = self.ships.iter().position(|s| s.id == t.id);
            if let Some(i) = idx {
                if self.ships[i].dying != 0.0 {
                    self.ships.remove(i);
                    idx = None;
                }
            }
            let i = match idx {
                Some(i) => i,
                None => {
                    self.ship_seq += 1;
                    self.ships.push(Ship::new(t, self.ship_seq - 1));
                    self.ships.len() - 1
                }
            };
            let kind = if t.running { "lane" } else { "park" };
            let free = self.free_angle();
            let s = &mut self.ships[i];
            s.t = t.clone();
            if Some(kind) != s.home_kind {
                // A car that was already somewhere flies over; a new one appears in place.
                if s.home_kind.is_some() {
                    s.fly = Some(ShipFly { t0: now, from: s.pos, from_q: s.quat, from_scale: s.base });
                }
                if kind == "lane" {
                    s.theta = free;
                    s.speed = 0.0;
                    s.lift = 0.0;
                } else {
                    s.parked_at = now;
                }
                s.home_kind = Some(kind);
            }
        }
        let gone: Vec<usize> = (0..self.ships.len()).filter(|&i| !seen.contains(&self.ships[i].id) && self.ships[i].dying == 0.0).collect();
        for i in gone {
            self.explode(i, now);
        }
        self.assign_parking();
    }
    pub fn terminal_gone(&mut self, id: &str, now: f64) {
        self.gone.insert(id.to_string(), now + 30_000.0);
        if let Some(i) = self.ships.iter().position(|s| s.id == id && s.dying == 0.0) {
            self.explode(i, now);
        }
    }
    pub(super) fn free_angle(&self) -> f32 {
        let mut a: Vec<f32> = self.ships.iter().filter(|s| s.on_lane()).map(|s| ((s.theta % TAU) + TAU) % TAU).collect();
        a.sort_by(|x, y| x.total_cmp(y));
        if a.is_empty() {
            return TAU * 0.12;
        }
        let (mut gap, mut at) = (0.0, 0.0);
        for i in 0..a.len() {
            let b = if i + 1 < a.len() { a[i + 1] } else { a[0] + TAU };
            if b - a[i] > gap {
                gap = b - a[i];
                at = a[i] + gap / 2.0;
            }
        }
        at
    }
    /// A terminal ended: the car blows up where it is.
    pub(super) fn explode(&mut self, i: usize, now: f64) {
        self.ships[i].dying = now;
        let (p, size) = (self.ships[i].pos, self.ships[i].size);
        self.sparks(p, color(ICE), 44, 260.0, now);
        self.sparks(p, color(0xffb057), 30, 170.0, now);
        self.sparks(p, Color::WHITE, 18, 110.0, now);
        self.ripple(Ref::Fixed(p, size / LANE_SIZE), color(0x8fd3ff), 70.0, 650.0, now, true);
        self.poke(now, 1500.0);
    }
    pub fn runaways(&mut self, list: &[RunawayIn], now: f64) {
        self.killed.retain(|_, until| now <= *until);
        let mut seen: HashSet<String> = HashSet::new();
        for r in list {
            let key = r.key();
            seen.insert(key.clone());
            if self.killed.contains_key(&key) {
                continue;
            }
            self.ships.retain(|s| !(s.t.left && s.t.pid == Some(r.pid)));
            match self.boxes.iter_mut().find(|b| b.k == key) {
                Some(b) => b.r = r.clone(),
                None => {
                    let b = BlueBox::new(r, now, &mut self.rng);
                    self.boxes.push(b);
                    // The camera follows it in; with the dashboard out of sight, as soon as it's back in sight.
                    if self.act.visible {
                        self.follow_box(&key, now);
                    } else {
                        self.pending_follow = Some(key.clone());
                    }
                }
            }
        }
        let burst: Vec<usize> = (0..self.boxes.len()).filter(|&i| !seen.contains(&self.boxes[i].k) && self.boxes[i].dying == 0.0).collect();
        for i in burst {
            self.boxes[i].dying = now;
            let p = self.boxes[i].pos;
            self.sparks(p, color(HOT), 40, 220.0, now);
            self.sparks(p, color(EMBER), 24, 140.0, now);
            self.sparks(p, color(0x6f9cff), 18, 160.0, now);
        }
    }
    /// END IT on the Details card: the box blows up at once, a big blast with a shockwave, and the camera shakes.
    pub fn blow_up(&mut self, pid: i64, now: f64) {
        for i in 0..self.boxes.len() {
            if self.boxes[i].dying != 0.0 || self.boxes[i].r.pid != pid {
                continue;
            }
            let key = self.boxes[i].k.clone();
            self.killed.insert(key, now + 15000.0);
            self.boxes[i].dying = now;
            let p = self.boxes[i].pos;
            self.sparks(p, color(HOT), 90, 320.0, now);
            self.sparks(p, color(EMBER), 60, 220.0, now);
            self.sparks(p, color(0x6f9cff), 36, 260.0, now);
            self.sparks(p, Color::WHITE, 30, 140.0, now);
            self.ripple(Ref::Fixed(p, 1.6), color(0xff5a3c), 140.0, 700.0, now, true);
            self.ripple(Ref::Fixed(p, 1.6), Color::WHITE, 90.0, 420.0, now, true);
            self.shake_camera(now, 14.0, 520.0);
        }
        self.poke(now, 1500.0);
    }
    pub fn focus_runaway(&mut self, pid: i64, now: f64) {
        if let Some(k) = self.boxes.iter().find(|b| b.dying == 0.0 && b.r.pid == pid).map(|b| b.k.clone()) {
            self.follow_box(&k, now);
        }
    }
    /// A box just turned up: the camera flies over and follows it in for a few seconds, then goes home.
    pub(super) fn follow_box(&mut self, key: &str, now: f64) {
        self.pending_follow = None;
        if self.press.is_some() || !self.view_ready || !self.boxes.iter().any(|b| b.k == key && b.dying == 0.0) {
            return;
        }
        self.cine = Some(Cine { kind: "box", key: key.to_string(), style: "chase", t0: now, until: now + BOX_FOLLOW_MS, ang: self.rng.next() * TAU, prev: None, alarm: true });
        self.flight = None;
        self.poke(now, BOX_FOLLOW_MS);
    }
}
