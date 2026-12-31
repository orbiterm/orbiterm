//! Who works for whom, and so where everyone lives.
use super::*;
use crate::sim::family::{GIVER_R, STAY_MS};
use orbiterm_gpu::glam::Vec3;

impl World {
    /// The live session that gave `s` its work. A loop (A helps B helps A) counts as none.
    pub(super) fn giver_of(&self, s: &SessIn) -> Option<usize> {
        let up = |s: &SessIn| s.helper_of.as_deref().and_then(|id| self.si(id));
        let giver = up(s).filter(|&g| self.sessions[g].dying == 0.0 && self.sessions[g].sid != s.id)?;
        let mut at = Some(giver);
        for _ in 0..8 {
            let Some(i) = at else { break };
            if self.sessions[i].s.helper_of.as_deref() == Some(&s.id) {
                return None;
            }
            at = up(&self.sessions[i].s);
        }
        Some(giver)
    }

    /// After a state, and once a giver has waited long enough for its next turn (`relink_at`). `first`: the map is just starting.
    pub(super) fn link(&mut self, now: f64, first: bool) {
        self.relink_at = None;
        for i in 0..self.sessions.len() {
            if self.sessions[i].dying == 0.0 {
                self.sessions[i].fam.giver = self.giver_of(&self.sessions[i].s).map(|g| self.sessions[g].sid.clone());
            }
        }
        for i in 0..self.sessions.len() {
            let mut up = self.sessions[i].fam.giver.as_deref().and_then(|g| self.si(g));
            let mut depth = 0;
            while let Some(g) = up.filter(|_| depth < 9) {
                depth += 1;
                up = self.sessions[g].fam.giver.as_deref().and_then(|g| self.si(g));
            }
            self.sessions[i].fam.depth = depth;
        }
        // Each after its giver: a helper's place follows from its giver's.
        self.sessions.sort_by_key(|s| (s.fam.depth, s.ci));
        // From the last helpers up: whether one still works depends on its own helpers.
        let mut order: Vec<usize> = (0..self.sessions.len()).filter(|&i| self.sessions[i].dying == 0.0).collect();
        order.sort_by_key(|&i| (std::cmp::Reverse(self.sessions[i].fam.depth), self.sessions[i].ci));
        let mut kids: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in order {
            self.link_moons(i, &kids.remove(&i).unwrap_or_default(), now);
            let giver = self.sessions[i].fam.giver.as_deref().and_then(|g| self.si(g)).filter(|&g| self.sessions[g].status != "ended" && self.sessions[i].status != "ended");
            self.sessions[i].fam.join(giver.is_some());
            if let Some(g) = giver {
                kids.entry(g).or_default().push(i);
            }
        }
        for i in 0..self.sessions.len() {
            if self.sessions[i].dying != 0.0 {
                continue;
            }
            if self.sessions[i].rehome(now) {
                self.act.until = self.act.until.max(now + 1600.0);
            }
            let s = &self.sessions[i];
            let giver = s.fam.giver.as_deref().filter(|_| s.fam.joined).and_then(|g| self.si(g));
            self.sessions[i].fam.parked = giver.map_or(s.home_kind == Some(HomeKind::Park), |g| self.sessions[g].fam.parked);
        }
        self.bridges.sync(&self.sessions, now, first);
        self.assign_orbits();
        self.assign_parking();
    }

    /// The helpers joined to one session, and whether it waits for them.
    fn link_moons(&mut self, i: usize, kids: &[usize], now: f64) {
        let effs: Vec<f32> = kids.iter().map(|&k| self.sessions[k].fam.eff).collect();
        self.sessions[i].fam.take(&effs, &self.cam);
        // Each gets as much of the circle as it takes up.
        let all: f32 = effs.iter().sum();
        let mut at = 0.0;
        for (nth, (&k, eff)) in kids.iter().zip(&effs).enumerate() {
            let f = &mut self.sessions[k].fam;
            (f.nth, f.at) = (nth, (at + (eff - effs[0]) / 2.0) / all * TAU);
            at += eff;
        }
        // From the moment it hands the work over, before the helper is even on the map, until a moment after the answer is back:
        // it doesn't park in between.
        let works = kids.iter().any(|&k| self.sessions[k].on_job());
        let s = &mut self.sessions[i];
        if works || s.s.helping {
            (s.fam.gives, s.fam.stay_until) = (true, 0.0);
        } else if s.fam.gives {
            if s.fam.stay_until == 0.0 {
                s.fam.stay_until = now + STAY_MS;
            }
            if s.status != "idle" || now >= s.fam.stay_until {
                (s.fam.gives, s.fam.stay_until) = (false, 0.0);
            } else {
                let until = s.fam.stay_until;
                self.relink_at = Some(self.relink_at.map_or(until, |at| at.min(until)));
            }
        }
    }

    /// Those with helpers share one orbit, wider and rounder than the others': there is room for a moon all the way round between
    /// it and the core, and the moon stays in the picture.
    pub(super) fn assign_orbits(&mut self) {
        let mut orb: Vec<usize> = (0..self.sessions.len()).filter(|&i| self.sessions[i].dying == 0.0 && self.sessions[i].home_kind == Some(HomeKind::Orbit)).collect();
        orb.sort_by_key(|&i| (!self.sessions[i].fam.roomy(), self.sessions[i].status == "ended", self.sessions[i].ci));
        let givers = orb.iter().filter(|&&i| self.sessions[i].fam.roomy()).count();
        let far = orb[..givers].iter().map(|&i| self.sessions[i].fam.plan.far).fold(0.0, f32::max);
        let first = orb.first().map(|&i| self.sessions[i].sid.clone());
        for (i, &o) in orb.iter().enumerate() {
            let s = &mut self.sessions[o];
            if i < givers {
                s.fam.lead = first.clone().filter(|_| i > 0).map(|lead| (lead, i as f32 / givers as f32 * TAU));
                (s.phi_target, s.r_target, s.fam.far_target) = (0.0, GIVER_R, far);
            } else {
                s.fam.lead = None;
                (s.phi_target, s.r_target, s.fam.far_target) = (i as f32 * PI / orb.len() as f32, k::ATOM_R + i as f32 * k::ATOM_STEP, 0.0);
            }
            if s.fresh {
                (s.phi, s.r, s.fam.far) = (s.phi_target, s.r_target, s.fam.far_target);
            }
        }
        for s in &mut self.sessions {
            s.fresh = false;
        }
    }

    /// The circle helpers go on round their giver, as faint as the orbits round the core are.
    pub(super) fn draw_moon_paths(&mut self) {
        for i in 0..self.sessions.len() {
            let g = &self.sessions[i];
            let still = g.fam.circle.still;
            if g.fam.circle.moons == 0 || g.dying != 0.0 || !g.visible || still > 0.95 {
                continue;
            }
            let last = self.sessions.iter().rfind(|n| n.fam.joined && n.mode == Mode::Locked && n.fam.giver.as_ref() == Some(&g.sid)).map(|n| n.hue);
            let Some(hue) = last.or(g.fam.path) else { continue };
            let giver = g.as_giver();
            let round: Vec<Vec3> = (0..=64).map(|i| giver.moon_at(i as f32 / 64.0 * TAU, &self.cam)).collect();
            self.fx.path(&round, hue, |_| 0.4 * (1.0 - still), false);
            self.sessions[i].fam.path = Some(hue);
        }
    }

    /// A station's words step back while a chat in a shell passes under them: they would lie across its name.
    pub(super) fn clear_stations(&mut self) {
        let cam = &self.cam;
        let over: Vec<(Vec3, f32)> = self
            .sessions
            .iter()
            .filter(|n| n.shell() > 0.0 && n.dying == 0.0 && n.visible)
            .map(|n| (cam.to_screen(n.pos), k::HEX * n.scale * cam.px_per_unit(n.pos)))
            .collect();
        for st in &mut self.stations {
            let at = cam.to_screen(st.label_pos);
            st.hid = over.iter().any(|(p, r)| (p.x - at.x).abs() < r + 30.0 && (p.y - at.y - 8.0).abs() < r + 8.0);
        }
    }

    /// Is there another planet, or the core, where this one's title is? Only while there is a bridge.
    pub(super) fn title_over(&self, i: usize) -> bool {
        let (cam, s) = (&self.cam, &self.sessions[i]);
        let (px, wide) = (cam.px_per_unit(s.pos), s.title().chars().count() as f32 * 3.2 + 6.0);
        let at = cam.to_screen(s.label_pos);
        let mid = at.y + if s.label_up { -8.0 } else { 8.0 };
        let hits = |p: Vec3, r: f32| {
            let p = cam.to_screen(p);
            (p.x - at.x).abs() < wide + r * px && (p.y - mid).abs() < 9.0 + r * px
        };
        let shell = s.shell() > 0.0;
        (shell && hits(Vec3::ZERO, k::CORE_R)) || self.sessions.iter().any(|n| n.sid != s.sid && n.dying == 0.0 && (shell || n.shell() > 0.0) && n.visible && hits(n.pos, k::HEX * n.scale))
    }
}
