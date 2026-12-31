//! What moves is drawn into the batches, and the labels get their places.
use super::*;

impl World {
    pub(super) fn arc_ctrl(a: Vec3, b: Vec3) -> Vec3 {
        let d = a.distance(b);
        let mut c = (a + b) * 0.5 * 0.8;
        c.y += 14.0 + d * 0.2;
        c
    }
    pub(super) fn bezier(a: Vec3, c: Vec3, b: Vec3, t: f32) -> Vec3 {
        let u = 1.0 - t;
        a * (u * u) + c * (2.0 * u * t) + b * (t * t)
    }

    pub(super) fn draw_bolts(&mut self, now: f64) {
        self.bolt_labels.clear();
        let mut i = self.bolts.len();
        while i > 0 {
            i -= 1;
            let (a, b) = (self.ref_at(&self.bolts[i].a), self.ref_at(&self.bolts[i].b));
            let u = ((now - self.bolts[i].t0) / self.bolts[i].dur) as f32;
            if a.2 || b.2 || u >= 1.0 {
                if u >= 1.0 && !a.2 && !b.2 {
                    self.arrive(i, now);
                }
                self.bolts.remove(i);
                continue;
            }
            if u < 0.0 {
                continue;
            }
            let bolt = &self.bolts[i];
            let (pa, pb) = (a.0, b.0);
            let ctl = Self::arc_ctrl(pa, pb);
            let e = ease_in_out(u);
            for kk in (1..=12).rev() {
                let uu = e - kk as f32 * 0.016;
                if uu > 0.0 {
                    self.fx.glow(Self::bezier(pa, ctl, pb, uu), bolt.col, (1.0 - kk as f32 / 13.0) * 1.2, bolt.size * (1.0 - kk as f32 / 16.0));
                }
            }
            let head = Self::bezier(pa, ctl, pb, e);
            self.fx.glow(head, bolt.col, 1.6, bolt.size * 2.6);
            self.fx.glow(head, Color::WHITE, 2.6, bolt.size * 0.85);
            if let Some((text, col)) = &bolt.label {
                self.bolt_labels.push(BoltLabel { text: text.clone(), color: *col, pos: head, opacity: ((u * PI).sin() * 1.5).min(1.0) });
            }
        }
    }

    pub(super) fn arrive(&mut self, i: usize, now: f64) {
        let (col, dir, text, ok, b) = {
            let b = &self.bolts[i];
            (b.col, b.dir, b.text.clone(), b.ok, b.b.clone())
        };
        let p = self.ref_at(&b).0;
        if dir > 0 {
            if let Ref::Station(si) = b {
                self.stations[si].hit_at = now;
                if !text.is_empty() {
                    // Without the sign its label has in front.
                    self.stations[si].last = text.strip_prefix(['⌕', '↓', '✎', '▤', '$', '◆']).and_then(|t| t.strip_prefix(' ')).unwrap_or(&text).to_owned();
                }
            }
            self.sparks(p, col, 12, 60.0, now);
        } else {
            self.ripple(b, col, if ok == Some(false) { 40.0 } else { 16.0 }, 650.0, now, true);
            if ok == Some(false) {
                self.sparks(p, color(0xff4d4d), 12, 70.0, now);
            }
        }
    }

    pub(super) fn draw_sparks(&mut self, dt: f32, now: f64) {
        let fx = &mut self.fx;
        self.sparks.retain_mut(|s| {
            let u = ((now - s.t0) / s.life) as f32;
            if u >= 1.0 {
                return false;
            }
            s.p += s.v * dt;
            s.v *= 0.04f32.powf(dt);
            fx.glow(s.p, s.col, (1.0 - u) * 1.8, 2.4);
            true
        });
    }

    pub(super) fn draw_ripples(&mut self, now: f64) {
        let mut i = self.ripples.len();
        while i > 0 {
            i -= 1;
            let r = &self.ripples[i];
            let u = ((now - r.t0) / r.life) as f32;
            if u < 0.0 {
                continue;
            }
            let (p, sc, gone) = self.ref_at(&r.node);
            if u >= 1.0 || gone {
                self.ripples.remove(i);
                continue;
            }
            let base = match r.node {
                Ref::Sun => k::CORE_R,
                Ref::Drone(..) => k::DRONE_HEX,
                _ => k::HEX,
            };
            let rad = (base + ease_out(u) * r.max_r) * sc;
            let a = 0.85 * (1.0 - u);
            let (ax, ay) = if r.face { (self.cam.right, self.cam.up) } else { (Vec3::X, Vec3::Z) };
            self.fx.circle(p, rad, ax, ay, r.col, a, 56);
            self.fx.circle(p, rad * 0.985, ax, ay, r.col, a * 0.6, 56);
        }
    }

    pub(super) fn draw_wires(&mut self, now: f64) {
        self.wires.retain(|_, w| now - w.0 <= 600_000.0);
        for (key, w) in &self.wires {
            let age = now - w.0;
            let mut it = key.split('|');
            let (sid, aid, c) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next().unwrap_or(""));
            let (Some(n), Some(si)) = (self.sessions.iter().find(|s| s.sid == sid), Self::cat_index(c)) else { continue };
            if n.dying != 0.0 || !n.visible {
                continue;
            }
            let from = if aid.is_empty() { n.pos } else { n.drones.iter().find(|d| d.ag.id == aid).map_or(n.pos, |d| d.pos) };
            let st = &self.stations[si];
            let hot = age < 25_000.0;
            let ctl = Self::arc_ctrl(from, st.pos);
            let pts: Vec<Vec3> = (0..=16).map(|k| Self::bezier(from, ctl, st.pos, k as f32 / 16.0)).collect();
            let base = if hot { 0.42 } else { 0.05 + 0.16 * (1.0 - age as f32 / 600_000.0) };
            self.fx.path(&pts, st.col, |t| base * (t * 6.0).min(1.0).min((1.0 - t) * 6.0 + 0.25), hot);
        }
    }

    pub(super) fn draw_tethers(&mut self) {
        for n in &self.sessions {
            if n.dying != 0.0 || !n.visible {
                continue;
            }
            for d in &n.drones {
                if d.dying == 0.0 {
                    self.fx.path(&[n.pos, d.pos], color(VIOLET), |_| if d.ag.running { 0.45 } else { 0.12 }, d.ag.running);
                }
            }
            if n.mode == Mode::Drag || n.mode == Mode::Spring {
                self.fx.path(&[n.pos, n.home_pos], n.color, |_| 0.4, true);
                self.fx.circle(n.home_pos, k::HEX * 0.5 * n.home_scale, self.cam.right, self.cam.up, n.color, 0.45, 32);
            }
        }
    }

    pub(super) fn draw_status_fx(&mut self, now: f64) {
        let turn = turned(now, 520.0);
        for n in &self.sessions {
            if n.dying != 0.0 || !n.visible {
                continue;
            }
            if n.look() == "busy" {
                // The shell says it.
                if n.shell() > 0.0 {
                    continue;
                }
                let rad = k::HEX * 1.62 * n.scale;
                for i in 0..3 {
                    let a = turn + i as f32 * TAU / 3.0;
                    let p = n.pos + self.cam.right * (a.cos() * rad) + self.cam.up * (a.sin() * rad);
                    self.fx.glow(p, n.color, 1.5, 5.0 * n.scale);
                }
            } else if n.home_kind == Some(HomeKind::Park) || n.status == "waiting" {
                let waiting = n.status == "waiting";
                let (period, count) = if waiting { (1300.0f64, 3) } else { (2200.0, 2) };
                for kk in 0..count {
                    let u = (((now + kk as f64 * period / count as f64 + n.ci as f64 * 300.0) % period) / period) as f32;
                    let rad = k::HEX * (1.3 + ease_out(u) * if waiting { 1.6 } else { 1.1 }) * n.scale;
                    self.fx.circle(n.pos, rad, self.cam.right, self.cam.up, n.color, (1.0 - u) * if waiting { 0.95 } else { 0.55 }, 56);
                }
            }
        }
    }

    pub(super) fn draw_ships(&mut self) {
        if !self.ships.iter().any(|s| s.on_lane()) {
            return;
        }
        let ice = color(ICE);
        self.fx.circle(Vec3::new(0.0, LANE_Y, 0.0), LANE_R, Vec3::X, Vec3::Z, ice, 0.09, 128);
        for s in &self.ships {
            if !s.on_lane() || s.fly.is_some() || !s.t.running {
                continue;
            }
            let step = 0.006 + s.speed * 0.05;
            for kk in 1..=14 {
                let a = s.theta - kk as f32 * step;
                let p = Vec3::new(a.cos() * LANE_R, s.pos.y, a.sin() * LANE_R);
                self.fx.glow(p, ice, 0.45 * (1.0 - kk as f32 / 15.0) * s.thrust, 5.5 * (1.0 - kk as f32 / 18.0));
            }
        }
    }

    pub(super) fn draw_boxes(&mut self, now: f64) {
        let (hot, ember) = (color(HOT), color(EMBER));
        for b in &self.boxes {
            let v = (b.r.cpu / 100.0).min(1.5) * b.grow;
            let flick = 0.85 + 0.15 * wave(now, 45.0, b.spin);
            self.fx.glow(b.pos, hot, 1.2 * v * flick, 44.0 + 14.0 * v);
            for kk in 0..7 {
                let at = kk as f32 * 0.9 + b.spin;
                let a = turned(now, 140.0) + at;
                let r = 9.0 + 4.0 * wave(now, 90.0, kk as f32);
                let p = Vec3::new(a.cos() * r, wave(now, 140.0 / 1.3, at * 1.3) * r, a.sin() * r) + b.pos;
                self.fx.glow(p, if kk % 2 == 1 { ember } else { hot }, 1.1 * v * (0.6 + 0.4 * wave(now, 37.0, kk as f32 * 2.0)), 11.0 + 5.0 * v);
            }
            for kk in 0..b.trail_n {
                let u = (kk + 1) as f32 / (b.trail.len() + 1) as f32;
                self.fx.glow(b.trail[kk], if kk < 5 { ember } else { hot }, 1.3 * (1.0 - u) * v, (16.0 + 10.0 * v) * (1.0 - u * 0.75));
            }
        }
    }

    /// True when p is behind the core and inside its disc on screen (the core hides it like a planet).
    pub(super) fn hidden_by_core(&self, p: Vec3) -> bool {
        let cam = &self.cam;
        let core_depth = -cam.pos.dot(cam.fwd);
        if (p - cam.pos).dot(cam.fwd) <= core_depth || core_depth <= 1.0 {
            return false;
        }
        let (a, b) = (cam.to_screen(p), cam.to_screen(Vec3::ZERO));
        (a.x - b.x).hypot(a.y - b.y) < k::CORE_R * 1.1 * cam.focal / core_depth
    }

    pub(super) fn place_label(&mut self, i: usize) {
        let hidden = self.hidden_by_core(self.sessions[i].pos);
        let cam = &self.cam;
        let s = &self.sessions[i];
        let visible = s.visible && s.dying == 0.0 && !s.fam.parked && !hidden;
        // Clear of the hexagon, and of the shell round it. In a shell the title goes to the side away from the core, a helper's to
        // the side away from its giver.
        let (r, shell) = (k::HEX * s.scale, s.shell() * s.scale);
        let giver = s.fam.giver.as_deref().filter(|_| s.fam.joined).and_then(|g| self.si(g)).map_or(Vec3::ZERO, |g| self.sessions[g].pos);
        let up = shell > 0.0 && (s.pos - giver).dot(cam.up) > if s.label_up { -12.0 } else { 12.0 };
        let lp = s.pos + cam.up * if up { shell * 1.08 } else { -(r * 1.28).max(shell * 1.06) };
        let fp = s.pos + cam.up * if shell > 0.0 && !up { shell * 1.08 } else { r * 1.32 };
        let s = &mut self.sessions[i];
        (s.label_vis, s.label_up) = (visible, up);
        (s.label_pos, s.ft_pos) = (lp, fp);
        let over = visible && !self.bridges.list.is_empty() && self.title_over(i);
        self.sessions[i].title_hid = over;
    }
}
