//! The cinematic camera.
use super::*;

impl World {
    pub(super) fn subjects(&self) -> Vec<(&'static str, String)> {
        let mut out = vec![("core", "core".to_string())];
        for n in &self.sessions {
            if n.dying == 0.0 && n.visible && n.home_kind == Some(HomeKind::Orbit) {
                out.push(("session", n.sid.clone()));
            }
        }
        for s in &self.ships {
            if s.on_lane() && s.fly.is_none() {
                out.push(("car", s.id.clone()));
            }
        }
        for b in &self.boxes {
            if b.dying == 0.0 {
                out.push(("box", b.k.clone()));
            }
        }
        out
    }
    pub(super) fn next_shot(&mut self, now: f64) -> Cine {
        let all = self.subjects();
        let cur = self.cine.as_ref().map(|c| c.key.clone());
        let pool: Vec<&(&'static str, String)> = all.iter().filter(|x| Some(&x.1) != cur.as_ref()).collect();
        let moving: Vec<&&(&'static str, String)> = pool.iter().filter(|x| x.0 != "core").collect();
        let pick = if !moving.is_empty() && self.rng.next() < 0.8 {
            (**moving[(self.rng.next() * moving.len() as f32) as usize % moving.len()]).clone()
        } else if !pool.is_empty() {
            (*pool[(self.rng.next() * pool.len() as f32) as usize % pool.len()]).clone()
        } else {
            all[0].clone()
        };
        let (kind, key) = (pick.0, pick.1.clone());
        let style = if kind == "core" || self.rng.next() < 0.4 { "orbit" } else { "chase" };
        Cine { kind, key, style, t0: now, until: now + CINE_SHOT_MS + self.rng.next() as f64 * CINE_SHOT_JITTER, ang: self.rng.next() * TAU, prev: None, alarm: false }
    }
    pub(super) fn subject_pos(&self, c: &Cine) -> Option<Vec3> {
        match c.kind {
            "core" => Some(Vec3::ZERO),
            "session" => self.si(&c.key).filter(|&i| self.sessions[i].dying == 0.0).map(|i| self.sessions[i].pos),
            "box" => self.boxes.iter().find(|b| b.k == c.key && b.dying == 0.0).map(|b| b.pos),
            _ => self.ships.iter().find(|s| s.id == c.key && s.on_lane()).map(|s| s.pos),
        }
    }
    pub fn start_cinematic(&mut self, now: f64) -> bool {
        if !self.cine_on || self.press.is_some() || !self.view_ready {
            return false;
        }
        self.cine = Some(self.next_shot(now));
        self.flight = None;
        true
    }
    pub(super) fn step_cinematic(&mut self, dt: f32, now: f64) {
        let Some(mut c) = self.cine.clone() else {
            if now - self.last_input > CINE_IDLE_MS && !self.act.saver {
                self.start_cinematic(now);
            }
            return;
        };
        if now > c.until || (c.alarm && self.subject_pos(&c).is_none()) {
            // The alarm's shot is over: home, unless you're away and the idle camera goes on (not in power save).
            if c.alarm && (now - self.last_input < CINE_IDLE_MS || self.act.saver) {
                self.cine = None;
                self.reset_view(now);
                return;
            }
            c = self.next_shot(now);
        }
        let p = match self.subject_pos(&c) {
            Some(p) => p,
            None => {
                c = self.next_shot(now);
                match self.subject_pos(&c) {
                    Some(p) => p,
                    None => {
                        self.cine = Some(c);
                        return;
                    }
                }
            }
        };
        let far = match c.kind {
            "core" => 620.0,
            "car" => 260.0,
            "box" => 220.0,
            _ => 360.0,
        };
        let cam_to = if c.style == "chase" {
            // behind it along the way it moves, out from the core and above
            let mut dir = c.prev.map_or(Vec3::ZERO, |q| p - q);
            if c.prev.is_none() || dir.length_squared() < 1e-6 {
                dir = Vec3::new(-p.z, 0.0, p.x);
            }
            dir.y = 0.0;
            let dir = dir.normalize_or_zero();
            let mut side = Vec3::new(p.x, 0.0, p.z);
            if side.length_squared() < 1.0 {
                side = Vec3::X;
            }
            let side = side.normalize();
            c.prev = Some(p);
            p - dir * (far * 0.75) + side * (far * 0.5) + Vec3::new(0.0, far * 0.4, 0.0)
        } else {
            c.ang += dt * 0.12;
            Vec3::new(p.x + c.ang.cos() * far, p.y + far * 0.42, p.z + c.ang.sin() * far)
        };
        // The aim follows quickly, the camera glides.
        self.cam.target = lerp3(self.cam.target, p, damp(3.0, dt));
        self.cam.pos = lerp3(self.cam.pos, cam_to, damp(1.1, dt));
        self.cine = Some(c);
        self.act.until = self.act.until.max(now + 600.0);
    }
}
