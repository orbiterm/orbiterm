//! The pointer: what is under it, dragging, clicks.
use super::*;

impl World {
    pub fn pick(&self, m: Vec2, on_title: Option<&str>) -> Option<Hover> {
        if let Some(sid) = on_title {
            if self.si(sid).is_some_and(|i| self.sessions[i].dying == 0.0) {
                return Some(Hover::Session(sid.to_string()));
            }
        }
        let cam = &self.cam;
        let mut best: Option<Hover> = None;
        let mut bd = 1.0f32;
        let mut consider = |h: Hover, pos: Vec3, radius: f32, bias: f32| {
            let s = cam.to_screen(pos);
            if s.z > 1.0 || s.z < -1.0 {
                return;
            }
            let rp = (radius * cam.px_per_unit(pos) + 3.0).max(9.0);
            let d = (s.x - m.x).hypot(s.y - m.y) / rp * bias;
            if d < bd {
                bd = d;
                best = Some(h);
            }
        };
        for n in &self.sessions {
            if n.dying != 0.0 || !n.visible {
                continue;
            }
            consider(Hover::Session(n.sid.clone()), n.pos, k::HEX * n.scale, 1.0);
            for d in &n.drones {
                if d.dying == 0.0 {
                    consider(Hover::Drone(n.sid.clone(), d.ag.id.clone()), d.pos, k::DRONE_HEX * 1.2 * n.scale, 0.7);
                }
            }
        }
        for s in &self.stations {
            consider(Hover::Station(s.i), s.pos, 20.0, 1.2);
        }
        for s in &self.ships {
            if s.dying == 0.0 {
                consider(Hover::Ship(s.id.clone()), s.pos, 12.0 * s.size, 0.9);
            }
        }
        for b in &self.boxes {
            if b.dying == 0.0 {
                consider(Hover::Box(b.k.clone()), b.pos, 22.0, 0.8);
            }
        }
        best
    }
    /// A press with the main button. True when the map took it (something was under it), else the orbit controls get it.
    pub fn pointer_down(&mut self, m: Vec2, on_title: Option<&str>, now: f64) -> bool {
        self.note_input(now, false);
        let Some(h) = self.pick(m, on_title) else { return false };
        self.press = Some(Press { h, x: m.x, y: m.y, moved: false });
        self.flight = None;
        self.poke(now, 1500.0);
        true
    }
    pub fn pointer_move(&mut self, m: Vec2, buttons: bool, on_title: Option<&str>, now: f64) -> bool {
        self.note_input(now, true);
        self.mouse = Some(m);
        self.poke(now, 600.0);
        if self.press.is_some() {
            let (px, py) = { let p = self.press.as_ref().unwrap(); (p.x, p.y) };
            if !self.press.as_ref().unwrap().moved && (m.x - px).hypot(m.y - py) > 4.0 {
                self.press.as_mut().unwrap().moved = true;
                if let Hover::Session(sid) = self.press.as_ref().unwrap().h.clone() {
                    if let Some(i) = self.si(&sid) {
                        let ray = self.cam.ray(m);
                        let cam = self.cam.clone();
                        self.sessions[i].begin_drag(Some(ray), &cam);
                    }
                }
            }
            if self.press.as_ref().unwrap().moved {
                if let Hover::Session(sid) = self.press.as_ref().unwrap().h.clone() {
                    if let Some(i) = self.si(&sid).filter(|&i| self.sessions[i].mode == Mode::Drag) {
                        let ray = self.cam.ray(m);
                        self.sessions[i].drag_to(ray);
                    }
                }
            }
            return true;
        }
        if buttons {
            return false;
        }
        self.hover = self.pick(m, on_title);
        false
    }
    pub fn pointer_up(&mut self, cancel: bool, now: f64) {
        let Some(p) = self.press.take() else { return };
        if let Hover::Session(sid) = &p.h {
            if let Some(i) = self.si(sid).filter(|&i| self.sessions[i].mode == Mode::Drag) {
                self.sessions[i].end_drag();
            }
        }
        if p.moved || cancel {
            return;
        }
        match p.h {
            Hover::Session(ref sid) | Hover::Drone(ref sid, _) => {
                let sid = sid.clone();
                let r = match &p.h {
                    Hover::Drone(s, a) => Ref::Drone(s.clone(), a.clone()),
                    _ => Ref::Session(sid.clone()),
                };
                self.ripple(r, Color::WHITE, 36.0, 600.0, now, true);
                // Party mode's sessions are only drawn: nothing to open.
                if !sid.starts_with("party:") {
                    self.out.push(Out::Open(sid));
                }
            }
            Hover::Station(i) => self.stations[i].hit_at = now,
            Hover::Ship(id) => {
                if let Some(i) = self.ships.iter().position(|s| s.id == id) {
                    let (pos, left, pid) = (self.ships[i].pos, self.ships[i].t.left, self.ships[i].t.pid);
                    self.sparks(pos, color(if left { LEFT_CAR } else { ICE }), 12, 55.0, now);
                    if left {
                        self.out.push(Out::OpenDanger { pid, left: true });
                    } else {
                        self.out.push(Out::OpenTerminal(id));
                    }
                }
            }
            Hover::Box(k) => {
                if let Some(b) = self.boxes.iter().find(|b| b.k == k) {
                    let (pos, pid) = (b.pos, b.r.pid);
                    self.sparks(pos, color(HOT), 14, 60.0, now);
                    self.focus_runaway(pid, now);
                    self.out.push(Out::OpenDanger { pid: Some(pid), left: false });
                }
            }
        }
    }
    pub fn pointer_leave(&mut self) {
        self.mouse = None;
        if self.press.is_none() {
            self.hover = None;
        }
    }
    pub fn double_click(&mut self, m: Vec2, on_title: Option<&str>, now: f64) {
        if self.pick(m, on_title).is_none() {
            self.reset_view(now);
        }
    }
    /// Dismiss a subagent: only the picture; nothing is stopped.
    pub fn dismiss_drone(&mut self, sid: &str, aid: &str, now: f64) {
        let Some(i) = self.si(sid) else { return };
        let Some(d) = self.sessions[i].drones.iter_mut().find(|d| d.ag.id == aid) else { return };
        self.dismissed.insert(format!("{sid}:{aid}"), if d.ag.last_ts > 0.0 { d.ag.last_ts } else { now });
        let p = d.pos;
        if d.dying == 0.0 {
            d.dying = now;
            self.sparks(p, color(VIOLET), 10, 40.0, now);
        }
        self.hover = None;
        self.poke(now, 1500.0);
    }
}
