//! Sessions, their drones, and which orbit or parking place each gets.
use super::*;

impl World {
    pub(super) fn sync_sessions(&mut self, st: &StateIn, now: f64) {
        let mut list: Vec<&SessIn> = st.sessions.iter().collect();
        for s in &list {
            self.color_index(&s.id);
        }
        list.sort_by_key(|s| self.color_idx[&s.id]);
        let mut delay = 0.0;
        let mut seen: HashSet<String> = HashSet::new();
        for s in list {
            if self.si(&s.id).is_none() {
                let ci = self.color_idx[&s.id];
                let n = Session::new(s, ci, &self.pal.colors, now, if self.booted { 0.0 } else { delay });
                delay += 160.0;
                self.sessions.push(n);
                if self.booted {
                    self.ripple(Ref::Sun, self.pal.accent, 70.0, 1200.0, now, true);
                }
            }
            let i = self.si(&s.id).unwrap();
            if self.sessions[i].status != s.status {
                self.status(&s.id, &s.status, now);
            }
            if self.sessions[i].set_session(s, &self.pal.colors, now) {
                self.act.until = self.act.until.max(now + 1600.0);
            }
            self.sync_drones(i, s, now);
            seen.insert(s.id.clone());
        }
        self.booted = true;
        for i in 0..self.sessions.len() {
            if !seen.contains(&self.sessions[i].sid) && self.sessions[i].dying == 0.0 {
                self.sessions[i].die(now);
                let (p, c) = (self.sessions[i].pos, self.sessions[i].color);
                self.sparks(p, c, 26, 90.0, now);
            }
        }
        self.assign_orbits(now);
        self.assign_parking();
    }

    pub(super) fn sync_drones(&mut self, i: usize, s: &SessIn, now: f64) {
        let sid = self.sessions[i].sid.clone();
        // A subagent that has finished leaves the map at once; one the viewer dismissed stays away until it writes again.
        let agents: Vec<&AgentIn> = s.agents.iter().filter(|a| !a.ended && !(self.dismissed.get(&format!("{sid}:{}", a.id)).is_some_and(|t| *t >= a.last_ts))).collect();
        let mut burst = Vec::new();
        for a in &s.agents {
            if let Some(d) = self.sessions[i].drones.iter_mut().find(|d| d.ag.id == a.id) {
                if a.ended && d.dying == 0.0 {
                    d.dying = now;
                    burst.push(d.pos);
                }
            }
        }
        for p in burst {
            self.sparks(p, color(VIOLET), 10, 40.0, now);
        }
        let n = agents.len();
        let owner_pos = self.sessions[i].pos;
        let mut seen = HashSet::new();
        for (j, a) in agents.iter().enumerate() {
            let ds = &mut self.sessions[i].drones;
            let at = match ds.iter().position(|d| d.ag.id == a.id) {
                Some(p) => p,
                None => {
                    ds.push(Drone::new(owner_pos, a, now));
                    ds.len() - 1
                }
            };
            let d = &mut ds[at];
            d.ag = (*a).clone();
            d.idx = j;
            d.count = n;
            d.dying = 0.0;
            seen.insert(a.id.clone());
        }
        for d in &mut self.sessions[i].drones {
            if !seen.contains(&d.ag.id) && d.dying == 0.0 {
                d.dying = now;
            }
        }
    }

    pub(super) fn assign_orbits(&mut self, now: f64) {
        let plan = self.view0.plan;
        let mut orb: Vec<usize> = (0..self.sessions.len()).filter(|&i| self.sessions[i].dying == 0.0 && self.sessions[i].home_kind == Some(HomeKind::Orbit)).collect();
        orb.sort_by(|&a, &b| {
            let (x, y) = (&self.sessions[a], &self.sessions[b]);
            (x.status == "ended").cmp(&(y.status == "ended")).then(x.ci.cmp(&y.ci))
        });
        let n = orb.len();
        for (i, &o) in orb.iter().enumerate() {
            let s = &mut self.sessions[o];
            s.phi_target = i as f32 * PI / n.max(1) as f32;
            s.r_target = plan.radius(i, n);
            s.share = i as f32 / n as f32;
            if s.fresh {
                s.phi = s.phi_target;
                s.r = s.r_target;
                s.theta = plan.place(now, s.share).unwrap_or(s.theta);
            }
        }
        for s in &mut self.sessions {
            s.fresh = false;
        }
    }

    /// Sessions take the spots from the top down and cars from the bottom up. The spot a chat or a car takes the first time it
    /// parks is its own until it ends, like a tab.
    pub(super) fn assign_parking(&mut self) {
        const CAR_SLOTS: [usize; 13] = [6, 7, 4, 5, 2, 3, 0, 1, 13, 14, 15, 16, 17];
        let key_s = |s: &Session| format!("s:{}", s.sid);
        let key_c = |s: &Ship| format!("c:{}", s.id);
        let live: HashSet<String> = self.sessions.iter().filter(|s| s.dying == 0.0).map(key_s).chain(self.ships.iter().filter(|s| s.dying == 0.0).map(key_c)).collect();
        for slot in self.slot_owner.iter_mut() {
            if let Some(k) = slot {
                let keep = live.contains(k) && (if let Some(id) = k.strip_prefix("s:") { self.sessions.iter().any(|s| s.sid == id && s.home_kind == Some(HomeKind::Park)) } else { self.ships.iter().any(|s| Some(s.id.as_str()) == k.strip_prefix("c:") && s.home_kind == Some("park")) });
                if !keep {
                    *slot = None;
                }
            }
        }
        self.home_slot.retain(|k, _| live.contains(k));
        let mut reserved: HashSet<usize> = self.home_slot.values().copied().collect();
        for s in &mut self.sessions {
            if s.home_kind != Some(HomeKind::Park) || s.dying != 0.0 {
                s.slot = -1;
            }
        }
        for s in &mut self.ships {
            if s.home_kind != Some("park") || s.dying != 0.0 {
                s.slot = -1;
            }
        }
        let mut sessions: Vec<usize> = (0..self.sessions.len()).filter(|&i| self.sessions[i].dying == 0.0 && self.sessions[i].home_kind == Some(HomeKind::Park)).collect();
        sessions.sort_by(|&a, &b| {
            let (x, y) = (&self.sessions[a], &self.sessions[b]);
            ((x.status != "waiting") as u8).cmp(&((y.status != "waiting") as u8)).then(x.s.status_since.total_cmp(&y.s.status_since))
        });
        let mut cars: Vec<usize> = (0..self.ships.len()).filter(|&i| self.ships[i].dying == 0.0 && self.ships[i].home_kind == Some("park")).collect();
        cars.sort_by(|&a, &b| self.ships[a].parked_at.total_cmp(&self.ships[b].parked_at));
        for (is_car, list, order) in [(false, sessions, &[][..]), (true, cars, &CAR_SLOTS[..])] {
            for o in list {
                let (key, cur) = if is_car { (key_c(&self.ships[o]), self.ships[o].slot) } else { (key_s(&self.sessions[o]), self.sessions[o].slot) };
                if cur >= 0 && self.slot_owner.get(cur as usize).and_then(|x| x.as_ref()) == Some(&key) {
                    continue;
                }
                let owner = &self.slot_owner;
                let taken = |k: usize| owner.get(k).is_some_and(|x| x.is_some());
                let mine = self.home_slot.get(&key).copied().filter(|m| !taken(*m));
                let slot = mine.unwrap_or_else(|| {
                    let open = |k: usize| !taken(k) && !reserved.contains(&k);
                    order.iter().copied().find(|&k| open(k)).unwrap_or_else(|| (0..).find(|&k| open(k)).unwrap())
                });
                if self.slot_owner.len() <= slot {
                    self.slot_owner.resize(slot + 1, None);
                }
                self.slot_owner[slot] = Some(key.clone());
                if is_car { self.ships[o].slot = slot as i32 } else { self.sessions[o].slot = slot as i32 }
                if !self.home_slot.contains_key(&key) {
                    self.home_slot.insert(key, slot);
                    reserved.insert(slot);
                }
            }
        }
    }
}
