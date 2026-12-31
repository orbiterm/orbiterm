//! One frame of her life: time goes on, and everything that moves with it.
use super::*;

mod body;
mod tasks;

impl Brain {
    /// One frame of the simulation, and the rig calls that follow from it (the caller renders after).
    pub fn step(&mut self, dt: f32, rig: &mut dyn Rig) {
        self.step_sim(f64::from(dt), rig);
    }

    pub(super) fn step_sim(&mut self, dt: f64, rig: &mut dyn Rig) {
        self.elapsed += dt;
        let now = self.elapsed;
        self.fx.retain(|f| now < f.born + f64::from(f.life));
        self.run_settings_timers();
        if self.land_squash > 0.0 {
            self.land_squash = 0.0_f64.max(self.land_squash - dt * 4.5);
        }

        if self.bubble.until > 0.0 && self.elapsed >= self.bubble.until {
            self.bubble.hidden = true;
            self.bubble.until = 0.0;
        }

        if self.mode_until > 0.0 && self.elapsed >= self.mode_until {
            if self.mode == Mode::Point {
                self.set_mode(Mode::Sit, 0.0);
            } else {
                self.set_mode(if self.waiting_term_id.is_some() { Mode::Sit } else { Mode::Idle }, 0.0);
            }
        }

        if self.mode == Mode::Sleep && self.elapsed >= self.zzz_at {
            self.zzz_at = self.elapsed + 1.6;
            self.spawn_zzz();
        }

        self.step_flight(dt);
        self.step_pending();
        self.step_hide();

        // Sulking at the theme chooser: she panics, leaps at the cursor, hangs from it by her hand while native keeps the
        // real cursor at her hand for 2-3 s, then lets go and falls.
        if let Some(g) = self.grab.as_ref() {
            let (state, until, t0) = (g.state, g.until, g.t0);
            if self.elapsed > until || self.dragging {
                self.end_grab(false);
            } else if state == GrabState::React {
                if self.elapsed - t0 >= 0.12 {
                    self.begin_leap(rig);
                }
            } else if state == GrabState::Leap {
                self.step_leap(dt, rig);
            } else {
                self.step_hold(rig);
            }
        }
        if self.pending_jump.as_ref().and_then(|p| p.until).is_some_and(|u| self.elapsed > u) {
            self.pending_jump = None;
        }

        self.step_idle_clip();
        if self.mode == Mode::Idle
            && !self.dragging
            && !self.phys.active
            && self.slide.is_none()
            && self.waiting_term_id.is_none()
            && self.roam_view.is_none()
            && self.pending_jump.is_none()
            && self.pending_nav.is_none()
            && self.pending_cross.is_none()
            && self.pending_hide.is_none()
            && self.grab.is_none()
            && self.motion.is_none()
        {
            self.step_idle();
        }

        if self.roam_view.is_some() && self.elapsed >= self.roam_return_at {
            self.roam_view = None;
            self.post(json!({ "type": "openView", "view": "dash" }));
        }

        self.step_slide(dt);

        let walking = self.step_walk(dt);

        if self.vrm {
            self.step_body(walking, dt, rig);
        }

        self.place_bubble(rig);
        self.report_hit_rect(rig);
    }

    /// A smooth slide toward the target when grounded: whether she walks.
    fn step_walk(&mut self, dt: f64) -> bool {
        let mut walking = false;
        if !self.dragging && !self.phys.active {
            let dx = self.pos.tx - self.pos.x;
            let dy = self.pos.ty - self.pos.y;
            let dist = dx.hypot(dy);
            // Another height: walk along what she stands on to the take-off point, then jump (never a walk through the air).
            let climb = dy.abs() > CLIMB_STEP && self.mode != Mode::Sleep;
            let sup = if climb { self.support_under() } else { None };
            let take_off = sup.map_or(0.0, |(lo, hi)| clamp(self.pos.tx - sign(dx) * dx.abs().min(ARC_REACH), lo, hi));
            if climb && (sup.is_none() || (take_off - self.pos.x).abs() <= 3.0) {
                self.start_arc(self.pos.tx, self.pos.ty);
            } else if sup.is_some() {
                walking = true;
                self.pos.x += sign(take_off - self.pos.x) * (take_off - self.pos.x).abs().min(210.0 * dt);
            } else if dist > 1.0 {
                if dist > 6.0 && self.mode != Mode::Sleep {
                    walking = true;
                }
                let step = dist.min(210.0 * dt);
                self.pos.x += (dx / dist) * step;
                self.pos.y += (dy / dist) * step;
            } else {
                self.pos.x = self.pos.tx;
                self.pos.y = self.pos.ty;
            }
        }
        walking
    }

    /// Sliding on friction after a hard landing, then standing still.
    fn step_slide(&mut self, dt: f64) {
        if let Some(vx) = self.slide {
            if self.phys.active || self.dragging {
                self.slide = None;
            } else {
                let lo = EDGE_MARGIN;
                let hi = EDGE_MARGIN.max(self.vw() - EDGE_MARGIN);
                self.pos.x = clamp(self.pos.x + vx * dt, lo, hi);
                let vx = vx * (-5.0 * dt).exp();
                self.slide = Some(vx);
                self.pos.tx = self.pos.x;
                let sf = self.cur_surface();
                if self.current_plat_id.is_some() && sf.as_ref().is_none_or(|s| self.pos.x < s.x + 10.0 || self.pos.x > s.x + s.w - 10.0) {
                    self.slide = None;
                    self.start_fall(false);
                } else if vx.abs() < 12.0 || self.pos.x == lo || self.pos.x == hi {
                    self.slide = None;
                }
            }
        }
    }

    /// Which of the two idle clips she stands in.
    fn step_idle_clip(&mut self) {
        if self.elapsed >= self.next_idle_switch_at {
            self.next_idle_switch_at = self.elapsed + self.rnd(Some(IDLE_SWITCH_EVERY));
            let was = self.idle_alt;
            self.idle_alt = self.random() < 0.5;
            let d2 = self.motion_defs.get("idle2").copied();
            // The variant plays once: a fresh start gets the next flip no later than its end, a running one keeps its time left.
            if let (true, Some(d2), false) = (self.idle_alt, d2, was) {
                self.next_idle_switch_at = self.next_idle_switch_at.min(self.elapsed + f64::from(d2.end - d2.start) - 0.5);
            }
        }
    }

    /// Physics: drop / jump-down / hop-up.
    fn step_flight(&mut self, dt: f64) {
        if self.phys.active && self.phys.thrown && !self.dragging {
            self.step_throw(dt);
        } else if self.phys.active && self.phys.arc.is_some() && !self.dragging {
            self.step_arc(dt);
        } else if self.phys.active && !self.dragging {
            let w = self.vw();
            let prev_y = self.pos.y;
            self.phys.vy += GRAVITY * dt;
            self.pos.x = clamp(self.pos.x + self.phys.vx * dt, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
            self.pos.y += self.phys.vy * dt;

            if self.phys.vy >= 0.0 {
                let surf = self.find_surface_below(self.pos.x, prev_y);
                if self.pos.y >= surf.y {
                    self.pos.y = surf.y;
                    self.pos.tx = self.pos.x;
                    self.pos.ty = self.pos.y;
                    self.phys.active = false;
                    self.phys.vx = 0.0;
                    self.phys.vy = 0.0;
                    self.current_plat_id = if surf.kind == SurfKind::Floor { None } else { Some(surf.id) };
                    self.land_squash = 1.0;
                    self.need_spring_reset = true;
                    if self.arrive_walk != 0.0 {
                        let x = self.clamp_x(self.pos.x + self.arrive_walk * 190.0);
                        self.move_to(x, self.pos.y);
                        self.arrive_walk = 0.0;
                    }
                    if self.pending_first_greeting {
                        self.pending_first_greeting = false;
                        self.show_first_greeting();
                    } else if self.phys.is_drop {
                        self.greet(true);
                    }
                }
            }
        }
    }
}
