//! One frame: everything moves on by a step.
use super::*;

impl World {
    /// One frame of everything. `controls` lets the orbit controls move the camera (they own the user's drag and wheel).
    pub fn frame(&mut self, dt: f32, now: f64, controls: &mut dyn FnMut(&mut Cam)) {
        self.shake.remove(&mut self.cam);
        if let Some(f) = self.flight.clone() {
            if f.step(now, &mut self.cam) {
                self.flight = None;
            }
        }
        self.step_cinematic(dt, now);
        controls(&mut self.cam);
        clamp_pan(&mut self.cam);
        self.cam.update();
        self.shake.apply(now, &mut self.rng, &mut self.cam);
        self.cam.shift();

        self.core_num += (self.state.as_ref().map_or(0.0, |s| s.tools_per_min) - self.core_num) * if self.state.is_some() { damp(3.0, dt) } else { 0.0 };
        if let Some(s) = &self.state {
            self.heat = clamp(s.tools_per_min / 18.0, 0.0, 1.0);
        }
        self.update_sessions(dt, now);
        if self.relink_at.is_some_and(|at| now >= at) {
            self.link(now, false);
        }
        self.bridges.update(&self.sessions, now);
        self.act.until = self.act.until.max(self.bridges.until);
        self.update_stations(dt, now);
        self.update_ships(dt, now);
        self.update_boxes(dt, now);

        self.fx.begin();
        self.draw_wires(now);
        self.draw_tethers();
        self.draw_bolts(now);
        self.draw_ripples(now);
        self.draw_moon_paths();
        self.clear_stations();
        self.draw_status_fx(now);
        self.draw_sparks(dt, now);
        self.draw_ships();
        self.draw_boxes(now);
        for i in 0..self.sessions.len() {
            self.place_label(i);
        }
    }

    pub(super) fn update_sessions(&mut self, dt: f32, now: f64) {
        let mut i = 0;
        let mut removed = false;
        while i < self.sessions.len() {
            let hovered = matches!(&self.hover, Some(Hover::Session(s)) if *s == self.sessions[i].sid);
            let hd = match &self.hover {
                Some(Hover::Drone(s, a)) if *s == self.sessions[i].sid => Some(a.clone()),
                _ => None,
            };
            let env = Env { cam: &self.cam, view0: &self.view0, now };
            let fam = &self.sessions[i].fam;
            let giver = fam.giver.as_deref().and_then(|g| self.si(g)).map(|g| self.sessions[g].as_giver());
            let lead = fam.lead.as_ref().and_then(|(sid, _)| self.si(sid)).map(|l| self.sessions[l].theta);
            if self.sessions[i].update(dt, &env, giver.as_ref(), lead, hovered, hd.as_deref()) {
                i += 1;
            } else {
                let gone = self.sessions.remove(i);
                if matches!(&self.hover, Some(Hover::Session(s) | Hover::Drone(s, _)) if *s == gone.sid) {
                    self.hover = None;
                }
                removed = true;
            }
        }
        if removed {
            self.assign_orbits();
            self.assign_parking();
        }
    }

    pub(super) fn update_stations(&mut self, dt: f32, now: f64) {
        for st in &mut self.stations {
            let flash = (1.0 - (now - st.hit_at) as f32 / 700.0).max(0.0);
            let live = if st.live > 0 { 0.5 + 0.5 * wave(now, 160.0, 0.0) } else { 0.0 };
            let i = st.i as f32;
            st.core_emissive = 0.75 + flash * 3.2 + live * 1.2;
            st.core_rot_y += dt * (0.6 + flash * 4.0);
            st.core_y = 11.0 + wave(now, 900.0, i) * 1.3;
            st.ring_rot_y += dt * (0.5 + if st.live > 0 { 1.6 } else { 0.0 });
            st.ring_rot_x = 1.15 + 0.25 * wave(now, 2100.0, i);
            st.ring2_rot_z += dt * 0.22;
            st.halo_opacity = 0.2 + flash * 0.8 + live * 0.3;
            st.halo_scale = 50.0 + flash * 30.0;
            st.label_pos = st.pos - self.cam.up * 26.0;
        }
    }

    pub(super) fn update_ships(&mut self, dt: f32, now: f64) {
        let cam = &self.cam;
        let mut gone = Vec::new();
        for (i, s) in self.ships.iter_mut().enumerate() {
            if !s.update(dt, now, cam) {
                gone.push(i);
            }
        }
        for i in gone.into_iter().rev() {
            let s = self.ships.remove(i);
            if self.hover == Some(Hover::Ship(s.id)) {
                self.hover = None;
            }
        }
    }

    pub(super) fn update_boxes(&mut self, dt: f32, now: f64) {
        let mut gone = Vec::new();
        for (i, b) in self.boxes.iter_mut().enumerate() {
            if !b.update(dt, now) {
                gone.push(i);
            }
        }
        for i in gone.into_iter().rev() {
            let b = self.boxes.remove(i);
            if self.hover == Some(Hover::Box(b.k)) {
                self.hover = None;
            }
        }
    }
}
