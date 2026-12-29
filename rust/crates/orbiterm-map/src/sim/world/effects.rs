//! Sparks, ripples, floating words, a tool call's bolt, the nudge.
use super::*;

impl World {
    pub fn sparks(&mut self, p: Vec3, col: Color, n: usize, speed: f32, now: f64) {
        for _ in 0..n {
            let v = Vec3::new(self.rng.next() - 0.5, self.rng.next() - 0.5, self.rng.next() - 0.5).normalize_or_zero() * (speed * (0.3 + self.rng.next()));
            self.sparks.push(Spark { p, v, t0: now, life: 380.0 + self.rng.next() as f64 * 480.0, col });
        }
        if self.sparks.len() > 1500 {
            let cut = self.sparks.len() - 1500;
            self.sparks.drain(..cut);
        }
    }
    pub fn ripple(&mut self, node: Ref, col: Color, max_r: f32, life: f64, t0: f64, face: bool) {
        self.ripples.push(Ripple { node, col, max_r, life, t0, face });
        if self.ripples.len() > 160 {
            self.ripples.remove(0);
        }
    }
    pub fn float_text(&mut self, sid: &str, text: String, color: Color, life: f64, bold: bool, now: f64) {
        let Some(i) = self.si(sid) else { return };
        let f = &mut self.sessions[i].floats;
        while f.len() >= 3 {
            f.remove(0);
        }
        f.push(Float { text, color, bold, t0: now, life });
    }
    pub(super) fn wire_hit(&mut self, ev: &EventIn, t: f64) {
        let key = format!("{}|{}|{}", ev.s, ev.a.as_deref().unwrap_or(""), ev.c);
        let w = self.wires.entry(key).or_insert((0.0, 0));
        w.0 = w.0.max(t);
        w.1 += 1;
    }
    pub(super) fn node_of(&self, ev: &EventIn) -> Option<Ref> {
        let i = self.si(&ev.s).filter(|&i| self.sessions[i].dying == 0.0)?;
        if let Some(a) = &ev.a {
            if self.sessions[i].drones.iter().any(|d| d.ag.id == *a && d.dying == 0.0) {
                return Some(Ref::Drone(ev.s.clone(), a.clone()));
            }
        }
        Some(Ref::Session(ev.s.clone()))
    }
    pub(super) fn part_label(ev: &EventIn) -> String {
        let l = clip(&ev.l, 34);
        match ev.c.as_str() {
            "web" => format!("{} {l}", if ev.n == "WebSearch" { '⌕' } else { '↓' }),
            "edit" => format!("✎ {l}"),
            "read" => format!("▤ {l}"),
            "bash" => format!("$ {l}"),
            "agent" => format!("◆ {l}"),
            "plan" => if l.is_empty() { ev.n.clone() } else { format!("{} {l}", ev.n) },
            _ => if l.is_empty() { ev.n.clone() } else { l },
        }
    }
    pub(super) fn cat_index(c: &str) -> Option<usize> {
        CATS.iter().position(|x| x.0 == c)
    }

    /// One thing the engine saw. `texts` gives the words the map shows (they come from the app's catalogs).
    pub fn event(&mut self, ev: &EventIn, now: f64, t: &dyn Fn(&str, &[(&str, String)]) -> String) {
        self.poke(now, 1600.0);
        let node = self.node_of(ev);
        let owner = node.as_ref().map(|r| match r {
            Ref::Session(s) | Ref::Drone(s, _) => s.clone(),
            _ => String::new(),
        });
        match ev.k.as_str() {
            "tool" => {
                self.wire_hit(ev, now);
                let (Some(n), Some(si)) = (node.clone(), Self::cat_index(&ev.c)) else { return };
                let labelled = self.bolts.iter().filter(|b| b.label.is_some()).count() < 6;
                let col = color(CATS[si].1);
                let text = Self::part_label(ev);
                let dur = 1100.0 + self.rng.next() as f64 * 450.0;
                self.bolts.push(Bolt { a: n.clone(), b: Ref::Station(si), col, t0: now, dur, size: 4.4, dir: 1, text: text.clone(), ok: None, label: labelled.then(|| (text, col)) });
                let o = owner.clone().unwrap_or_default();
                if let Some(i) = self.si(&o) {
                    self.sessions[i].kick = (self.sessions[i].kick + 0.6).min(1.5);
                }
                if ev.n == "Agent" || ev.n == "Task" {
                    self.ripple(n, color(CATS[6].1), 70.0, 1400.0, now, true);
                    self.float_text(&o, t("orbit.spawn", &[("what", clip(&ev.l, 40))]), color(CATS[6].1), 3400.0, true, now);
                }
            }
            "result" => {
                let (Some(n), Some(si)) = (node, Self::cat_index(&ev.c)) else { return };
                let dur = 780.0 + self.rng.next() as f64 * 300.0;
                let (col, label) = if ev.ok { (color(0x3dffa8), None) } else { (color(0xff4d4d), Some((t("orbit.failed", &[]), color(0xff4d4d)))) };
                self.bolts.push(Bolt { a: Ref::Station(si), b: n, col, t0: now, dur, size: 3.2, dir: -1, text: String::new(), ok: Some(ev.ok), label });
            }
            "prompt" => {
                let Some(n) = node else { return };
                let p = self.ref_at(&n).0;
                self.ripple(n.clone(), self.pal.warm_white, 110.0, 1700.0, now, true);
                self.ripple(n, self.pal.accent, 80.0, 1400.0, now + 200.0, true);
                let w = self.pal.warm_white;
                self.sparks(p, w, 18, 70.0, now);
                self.float_text(&owner.unwrap_or_default(), format!("› {}", clip(&ev.l, 70)), Color::WHITE, 5600.0, true, now);
            }
            "say" => {
                if node.is_some() {
                    let c = self.pal.txt2;
                    self.float_text(&owner.unwrap_or_default(), format!("“{}”", clip(&ev.l, 60)), c, 3800.0, false, now);
                }
            }
            "think" => {
                if let Some(n) = node {
                    self.ripple(n, color(VIOLET), 34.0, 900.0, now, true);
                }
            }
            "usage" => {
                let Some(o) = owner else { return };
                let Some(i) = self.si(&o) else { return };
                if now - self.sessions[i].last_usage_fx < 700.0 {
                    return;
                }
                self.sessions[i].last_usage_fx = now;
                let c = self.pal.soft;
                self.float_text(&o, t("orbit.out", &[("out", tokens(ev.out as f64)), ("usd", usd(ev.usd))]), c, 2200.0, false, now);
            }
            "sys" => {
                let Some(n) = node else { return };
                let col = if ev.err { color(0xff4d4d) } else { color(0xffd23f) };
                self.float_text(&owner.unwrap_or_default(), format!("{}{}", if ev.err { "⚠ " } else { "" }, clip(&ev.l, 48)), col, 4400.0, true, now);
                if ev.err {
                    let p = self.ref_at(&n).0;
                    self.sparks(p, color(0xff4d4d), 16, 70.0, now);
                }
            }
            _ => {}
        }
    }

    pub fn nudge_core(&mut self, now: f64) -> bool {
        if self.cam.w == 0.0 || !self.act.visible || self.act.covered {
            return false;
        }
        self.nudge.t0 = now;
        self.poke(now, NUDGE_MS + 140.0);
        true
    }
    pub(super) fn update_nudge(&mut self, now: f64) {
        if self.nudge.t0 == 0.0 {
            return;
        }
        let t = now - self.nudge.t0;
        let (mut dx, mut dy) = (0.0f32, 0.0f32);
        if t < NUDGE_MS {
            // Legs of ~50 ms that slowly lengthen to ~100 ms; the swing alternates sides and fades out.
            const YS: [f32; 8] = [-5.0, 4.0, 5.0, -3.0, -4.0, 3.0, 2.0, -2.0];
            let (mut t0, mut x0, mut y0) = (0.0f64, 0.0f32, 0.0f32);
            let mut tt = 0.0f64;
            let mut i = 0usize;
            loop {
                let (t1, x1, y1) = if tt < NUDGE_MS - 110.0 {
                    tt += 45.0 + 55.0 * (tt / NUDGE_MS);
                    let fade = (1.0 - tt / NUDGE_MS).powf(1.3) as f32;
                    let sign = if i % 2 == 1 { -1.0 } else { 1.0 };
                    let r = (tt.round(), 8.0 * fade * sign, YS[i % 8] * fade * sign);
                    i += 1;
                    r
                } else {
                    (NUDGE_MS, 0.0, 0.0)
                };
                if t1 >= t || t1 >= NUDGE_MS {
                    let kk = ((1.0 - (PI * ((t - t0) / (t1 - t0).max(1.0)) as f32).cos()) / 2.0).clamp(0.0, 1.0);
                    dx = x0 + (x1 - x0) * kk;
                    dy = y0 + (y1 - y0) * kk;
                    break;
                }
                (t0, x0, y0) = (t1, x1, y1);
            }
            self.act.until = self.act.until.max(now + 120.0);
        } else {
            self.nudge.t0 = 0.0;
        }
        let ppu = self.cam.px_per_unit(Vec3::ZERO);
        let unit = 1.25 / if ppu > 0.0 { ppu } else { 1.0 };
        self.core_offset = self.cam.right * (dx * unit) + self.cam.up * (-dy * unit);
    }
}
