//! How she gets from place to place: leaps, falls, throws, arcs and walks.
use super::*;

impl Brain {
    pub(super) fn request_cross(&mut self, dir: i32) {
        if self.elapsed < self.cross_lock {
            return;
        }
        self.cross_lock = self.elapsed + 1.5;
        self.pending_cross = None;
        self.post(json!({ "type": "crossScreen", "dir": dir, "y": js_round(self.pos.y) as i64 }));
    }

    /// Ballistic leap: solves her velocity so the hand reaches the cursor in T seconds.
    pub(super) fn begin_leap(&mut self, rig: &mut dyn Rig) {
        let Some(g) = self.grab.as_ref() else { return };
        let (cx, cy) = (g.cx, g.cy);
        let hp = self.hand_point(rig).unwrap_or((self.pos.x + if cx < self.pos.x { -55.0 } else { 55.0 }, self.pos.y - TARGET_HEIGHT * 0.5));
        let off = (hp.0 - self.pos.x, hp.1 - self.pos.y);
        let dist = (cx - off.0 - self.pos.x).hypot(cy - off.1 - self.pos.y);
        if let Some(g) = self.grab.as_mut() {
            g.off = off;
            g.big_t = clamp(dist / 1700.0 + 0.25, 0.35, 0.6);
            g.t = 0.0;
            g.state = GrabState::Leap;
        }
        self.pos.facing_left = cx < self.pos.x;
        self.current_plat_id = None;
        self.slide = None;
        self.need_spring_reset = true;
    }

    pub(super) fn step_leap(&mut self, dt: f64, rig: &mut dyn Rig) {
        let Some(g) = self.grab.as_mut() else { return };
        g.t += dt;
        let (cx, cy, t, big_t, goff) = (g.cx, g.cy, g.t, g.big_t, g.off);
        let hp = self.hand_point(rig);
        if let Some(hp) = hp {
            if (hp.0 - cx).hypot(hp.1 - cy) <= 12.0 {
                self.start_hold(hp);
                return;
            }
        }
        if t > big_t + 1.2 {
            self.end_grab(false); // missed it for good
            return;
        }
        let off = hp.map_or(goff, |h| (h.0 - self.pos.x, h.1 - self.pos.y));
        let r = 0.06_f64.max(big_t - t);
        let mut vx = (cx - off.0 - self.pos.x) / r;
        let mut vy = (cy - off.1 - self.pos.y - 0.5 * GRAVITY * r * r) / r;
        let sp = vx.hypot(vy);
        if sp > 3200.0 {
            vx *= 3200.0 / sp;
            vy *= 3200.0 / sp;
        }
        self.pos.x += vx * dt;
        self.pos.y += vy * dt + 0.5 * GRAVITY * dt * dt;
        self.pos.tx = self.pos.x;
        self.pos.ty = self.pos.y;
        self.phys.vx = vx;
        self.phys.vy = vy + GRAVITY * dt;
        if vx.abs() > 40.0 {
            self.pos.facing_left = vx < 0.0;
        }
    }

    pub(super) fn start_hold(&mut self, hp: (f64, f64)) {
        let dur = 2.0 + self.random() * 0.9;
        let elapsed = self.elapsed;
        if let Some(g) = self.grab.as_mut() {
            g.state = GrabState::Hold;
            g.t0h = elapsed;
            g.dur = dur;
            g.ax = g.cx;
            g.ay = g.cy;
        }
        self.phys.vx = 0.0;
        self.phys.vy = 0.0;
        self.set_mode(Mode::Point, 0.0);
        self.post(json!({ "type": "grabReady", "x": js_round(hp.0) as i64, "y": js_round(hp.1) as i64, "ms": js_round(dur * 1000.0) as i64 }));
    }

    /// Hanging from the cursor: her hand stays on the point (with a little dangling sway) and that point is streamed to native.
    pub(super) fn step_hold(&mut self, rig: &mut dyn Rig) {
        let Some(g) = self.grab.clone() else { return };
        if self.elapsed - g.t0h >= g.dur {
            self.end_grab(true);
            return;
        }
        let tx = g.ax + (self.elapsed * 2.6).sin() * 7.0;
        let ty = g.ay + (self.elapsed * 3.1).sin() * 3.0;
        if let Some(hp) = self.hand_point(rig) {
            self.pos.x += (tx - hp.0) * 0.7;
            self.pos.y += (ty - hp.1) * 0.7;
        }
        self.pos.tx = self.pos.x;
        self.pos.ty = self.pos.y;
        self.post(json!({ "type": "grabHand", "x": js_round(tx) as i64, "y": js_round(ty) as i64 }));
    }

    /// She lets go (or gives up) and falls with the normal fall and land physics.
    pub(super) fn end_grab(&mut self, held: bool) {
        self.grab = None;
        if held {
            self.set_mode(Mode::Idle, 0.0);
        }
        self.start_fall(false);
    }

    /// Velocity of the drag in px/s from the last ~100 ms of pointer samples, or None when it is not a throw.
    pub(super) fn drag_velocity(&self) -> Option<(f64, f64)> {
        let now = self.last_ptr_t + (self.elapsed - self.last_ptr_elapsed);
        let s: Vec<&(f64, f64, f64)> = self.drag_samples.iter().filter(|q| now - q.0 <= 0.1).collect();
        if s.len() < 2 || now - s[s.len() - 1].0 > 0.07 {
            return None; // she was held still before the release
        }
        let a = s[0];
        let b = s[s.len() - 1];
        let dt_s = 0.016_f64.max(b.0 - a.0);
        let mut vx = (b.1 - a.1) / dt_s;
        let mut vy = (b.2 - a.2) / dt_s;
        let sp = vx.hypot(vy);
        if sp < THROW_MIN {
            return None;
        }
        if sp > THROW_MAX {
            vx *= THROW_MAX / sp;
            vy *= THROW_MAX / sp;
        }
        Some((vx, vy))
    }

    pub(super) fn start_throw(&mut self, vx: f64, vy: f64) {
        self.start_fall(false);
        // Released near a side edge: start inside the walls, so the first step is not already a "hit".
        self.pos.x = self.clamp_x(self.pos.x);
        self.pos.tx = self.pos.x;
        self.pos.ty = self.pos.y;
        self.phys.thrown = true;
        self.phys.vx = vx;
        self.phys.vy = vy;
        self.pos.facing_left = vx < 0.0;
    }

    /// One step of a thrown flight: gravity, light air drag, walls (bounce, or fly on into a neighbouring screen), the
    /// ceiling, and landing on a platform top only when falling through it from above. The step is sub-divided so a slow
    /// frame can neither tunnel her through a platform nor past a wall.
    pub(super) fn step_throw(&mut self, dt: f64) {
        if let Some((t0, vx, _)) = self.cross_flight {
            if self.elapsed - t0 < 1.5 {
                return; // waiting for native to move the panel and send arrive
            }
            self.phys.vx = -vx * 0.45; // it never answered: bounce off the wall instead
            self.cross_flight = None;
        }
        let w = self.vw();
        let floor = self.bottom_y();
        let left = EDGE_MARGIN;
        let right = EDGE_MARGIN.max(w - EDGE_MARGIN);
        let ceil = TARGET_HEIGHT * 0.85;
        let n = clamp(((self.phys.vx.abs().max(self.phys.vy.abs()) * dt) / 10.0).ceil(), 1.0, 12.0) as usize;
        let h = dt / n as f64;
        for _ in 0..n {
            if !self.phys.active {
                break;
            }
            self.phys.vy += GRAVITY * h;
            self.phys.vx *= 0.0_f64.max(1.0 - 0.35 * h);
            self.phys.vy *= 0.0_f64.max(1.0 - 0.12 * h);
            if self.phys.vx.abs() > 40.0 {
                self.pos.facing_left = self.phys.vx < 0.0;
            }
            let px = self.pos.x;
            let py = self.pos.y;
            let mut nx = px + self.phys.vx * h;
            let mut ny = py + self.phys.vy * h;

            if (nx < left && self.phys.vx < 0.0) || (nx > right && self.phys.vx > 0.0) {
                // Only moving toward that wall counts: a bounce or a crossing.
                let dir = if nx < left { -1 } else { 1 };
                if self.elapsed >= self.cross_lock && self.edge_open(dir, ny, false) {
                    self.cross_flight = Some((self.elapsed, self.phys.vx, self.phys.vy));
                    self.cross_lock = self.elapsed + 1.5;
                    self.pos.x = if dir < 0 { left } else { right };
                    self.pos.y = ny;
                    self.post(json!({ "type": "crossScreen", "dir": dir, "y": js_round(ny) as i64 }));
                    return;
                }
                nx = if dir < 0 { left } else { right };
                let hit = self.phys.vx.abs();
                self.phys.vx = -self.phys.vx * 0.45;
                self.hit_squash = 1.0;
                if hit > 300.0 {
                    self.set_mode(Mode::Alert, 0.7);
                    if self.random() < 0.5 {
                        let line = OUCH[self.pick_index(OUCH.len())];
                        self.say(line, 1800.0, false);
                    }
                }
            } else {
                nx = clamp(nx, left, right);
            }
            if ny < ceil {
                ny = ceil;
                if self.phys.vy < 0.0 {
                    self.phys.vy = -self.phys.vy * 0.3;
                }
            }

            if self.phys.vy > 0.0 && ny > py {
                // (id, y, x, floor)
                let mut best: Option<(Option<String>, f64, f64, bool)> = None;
                for surf in self.all_surfaces() {
                    if py > surf.y + 6.0 || ny < surf.y {
                        continue; // the same 6 px as find_surface_below
                    }
                    let t = clamp((surf.y - py) / 1e-6_f64.max(ny - py), 0.0, 1.0);
                    let xa = px + (nx - px) * t;
                    if xa < surf.x + 8.0 || xa > surf.x + surf.w - 8.0 {
                        continue;
                    }
                    if best.as_ref().is_none_or(|b| surf.y < b.1) {
                        best = Some((Some(surf.id.clone()), surf.y, xa, false));
                    }
                }
                if best.is_none() && ny >= floor {
                    best = Some((None, floor, nx, true));
                }
                if let Some((id, by, bx, on_floor)) = best {
                    let hard = self.phys.vy;
                    let lvx = self.phys.vx;
                    self.pos.x = bx;
                    self.pos.y = by;
                    self.pos.tx = self.pos.x;
                    self.pos.ty = self.pos.y;
                    self.phys.active = false;
                    self.phys.thrown = false;
                    self.phys.vx = 0.0;
                    self.phys.vy = 0.0;
                    self.current_plat_id = if on_floor { None } else { id };
                    self.land_squash = 1.0;
                    self.need_spring_reset = true;
                    if lvx.abs() > 120.0 {
                        self.slide = Some(lvx * 0.7);
                    }
                    if self.arrive_walk != 0.0 {
                        // the normal landing's pending actions, so none of them fires later
                        if self.slide.is_none() {
                            let x = self.clamp_x(self.pos.x + self.arrive_walk * 190.0);
                            self.move_to(x, self.pos.y);
                        }
                        self.arrive_walk = 0.0;
                    }
                    if self.pending_first_greeting {
                        self.pending_first_greeting = false;
                        self.show_first_greeting();
                    } else if hard > 900.0 && self.random() < 0.7 {
                        self.say("mascot.l.oof", 1600.0, false);
                    }
                    return;
                }
            }
            self.pos.x = nx;
            self.pos.y = ny;
        }
        // In the air she goes nowhere on her own: no stale walking target while she flies.
        self.pos.tx = self.pos.x;
        self.pos.ty = self.pos.y;
    }

    pub(super) fn start_fall(&mut self, is_drop: bool) {
        self.pending_jump = None;
        self.pending_nav = None;
        self.current_plat_id = None;
        self.phys.active = true;
        self.phys.arc = None;
        self.phys.vx = 0.0;
        self.phys.vy = 0.0;
        self.phys.thrown = false;
        self.phys.is_drop = is_drop;
    }

    pub(super) fn start_jump_off(&mut self, dir: f64) {
        self.pending_jump = None;
        self.current_plat_id = None;
        self.phys.active = true;
        self.phys.arc = None;
        self.phys.thrown = false;
        self.phys.vx = dir * 135.0;
        self.phys.vy = -255.0;
        self.phys.is_drop = false;
        self.pos.facing_left = dir < 0.0;
    }

    pub(super) fn start_hop_up(&mut self, surf: &Surface, target_x: f64) {
        self.pending_jump = None;
        self.current_plat_id = None;
        let dy = 10.0_f64.max(self.pos.y - surf.y);
        let apex_extra = 28.0;
        let vy0 = -(2.0 * GRAVITY * (dy + apex_extra)).sqrt();
        let flight_time = (-vy0 + (2.0 * GRAVITY * apex_extra).sqrt()) / GRAVITY;
        self.phys.active = true;
        self.phys.arc = None;
        self.phys.thrown = false;
        self.phys.vx = (target_x - self.pos.x) / 0.25_f64.max(flight_time);
        self.phys.vy = vy0;
        self.phys.is_drop = false;
        self.pos.facing_left = target_x < self.pos.x;
    }

    /// A jump that lands exactly on (x1, y1): up to ARC_APEX over the higher end, higher when the spot is far to the side.
    pub(super) fn start_arc(&mut self, x1: f64, y1: f64) {
        let x0 = self.pos.x;
        let y0 = self.pos.y;
        let dur = |top: f64| (2.0 * (y0 - top) / GRAVITY).sqrt() + (2.0 * (y1 - top) / GRAVITY).sqrt();
        let mut top = y0.min(y1) - ARC_APEX;
        // Never so high that her head leaves the screen (the throw's ceiling): a far spot near the top is a faster jump.
        let highest = top.min((TARGET_HEIGHT * 0.85).max(y0.min(y1) - 400.0));
        while (x1 - x0).abs() / dur(top) > ARC_VX && top - 20.0 >= highest {
            top -= 20.0;
        }
        let big_t = dur(top);
        let arc = Arc { x0, y0, x1, y1, vy0: -(2.0 * GRAVITY * (y0 - top)).sqrt(), big_t, t: 0.0 };
        self.phys.arc = Some(arc);
        self.phys.active = true;
        self.phys.thrown = false;
        self.phys.is_drop = false;
        self.phys.vx = (x1 - x0) / big_t;
        self.phys.vy = arc.vy0;
        if (x1 - x0).abs() > 8.0 {
            self.pos.facing_left = x1 < x0;
        }
    }

    /// The arc by time, so she lands on the spot exactly (no snap); what she stood on is whatever is there on landing.
    pub(super) fn step_arc(&mut self, dt: f64) {
        let Some(mut a) = self.phys.arc else { return };
        a.t = a.big_t.min(a.t + dt);
        self.pos.x = a.x0 + (a.x1 - a.x0) * (a.t / a.big_t);
        self.pos.y = a.y0 + a.vy0 * a.t + 0.5 * GRAVITY * a.t * a.t;
        self.phys.vy = a.vy0 + GRAVITY * a.t;
        if a.t < a.big_t {
            self.phys.arc = Some(a);
            return;
        }
        self.pos.x = a.x1;
        self.pos.tx = a.x1;
        self.pos.y = a.y1;
        self.pos.ty = a.y1;
        self.phys.arc = None;
        self.phys.active = false;
        self.phys.vx = 0.0;
        self.phys.vy = 0.0;
        self.land_squash = 1.0;
        self.need_spring_reset = true;
        let (px, py) = (self.pos.x, self.pos.y);
        if let Some(s) = self.all_surfaces().into_iter().find(|q| (q.y - py).abs() <= 2.0 && px >= q.x + 10.0 && px <= q.x + q.w - 10.0) {
            self.current_plat_id = Some(s.id);
        }
    }

    pub(super) fn move_to(&mut self, x: f64, y: f64) {
        let (px, py) = self.clamp_pos(x, y);
        if (px - self.pos.x).abs() > 8.0 {
            self.pos.facing_left = px < self.pos.x;
        }
        self.pos.tx = px;
        self.pos.ty = py;
    }

    pub(super) fn go_to_terminal_title_bar(&mut self, term: &Terminal) {
        self.cancel_motion_tasks(true);
        let w = self.vw();
        let stand_y = if term.y >= MIN_STAND_Y { term.y + 6.0 } else { clamp(term.y + 36.0, MIN_STAND_Y, self.bottom_y()) };
        let stand_x = clamp(term.x + term.w * 0.78, 84.0, 84.0_f64.max(w - 84.0));
        self.current_plat_id = Some(format!("term:{}", term.id));
        self.move_to(stand_x, stand_y);
        self.pos.facing_left = stand_x > term.x + term.w * 0.5;
        self.focus_point = Some((term.x + term.w * 0.5, term.y + (term.h * 0.35).min(120.0)));
    }
}
