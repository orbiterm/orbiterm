//! What she has set out to do, looked at every frame: a jump, a way to the next screen, a tap, a terminal to hide, the cursor.
use super::super::*;

impl Brain {
    /// A jump, a step onto the next screen, a tap: done when she is there.
    pub(super) fn step_pending(&mut self) {
        // Pending jump trigger when reaching edge
        let ready = !self.dragging && !self.phys.active && self.mode == Mode::Idle;
        if let Some(pj) = self.pending_jump.clone().filter(|_| ready)
            && (self.pos.x - pj.edge_x).abs() <= 8.0
        {
            self.pending_jump = None;
            match (pj.kind, &pj.surf) {
                (JumpKind::Down, _) => self.start_jump_off(pj.dir),
                (JumpKind::Up, Some(s)) => self.start_hop_up(s, pj.target_x),
                _ => {}
            }
        }

        // Walking to a screen edge to step onto the neighbouring monitor
        if let Some(pc) = self.pending_cross.as_ref() {
            let (dir, px, py, until) = (pc.dir, pc.x, pc.y, pc.until);
            if self.dragging || self.elapsed > until {
                self.pending_cross = None;
            } else if !self.phys.active && (self.pos.x - px).abs() <= 4.0 && (self.pos.y - py).abs() <= 8.0 {
                if self.edge_open(dir, self.pos.y, true) {
                    self.request_cross(dir);
                } else {
                    self.pending_cross = None;
                }
            }
        }

        // Pending navigation tap when reaching target
        let there = !self.dragging && !self.phys.active && self.mode == Mode::Idle && (self.pos.tx - self.pos.x).hypot(self.pos.ty - self.pos.y) <= 10.0;
        if let Some(target) = self.pending_nav.take_if(|_| there) {
            self.execute_nav_target(&target);
        }
    }

    /// She reaches the terminal's title bar, says her line, and only then hides it.
    pub(super) fn step_hide(&mut self) {
        let Some(mut ph) = self.pending_hide.clone() else { return };
        // can_close false: native can't close it now (the dashboard minimized or hidden), so she gives up, not later.
        let t = self.find_terminal(Some(&ph.id)).filter(|t| t.status == "idle" && t.can_close);
        let Some(t) = t.filter(|_| self.waiting_term_id.is_none() && !self.dragging && self.elapsed <= ph.until) else {
            self.pending_hide = None;
            return;
        };
        if self.phys.active || (self.pos.tx - self.pos.x).hypot(self.pos.ty - self.pos.y) > 10.0 {
            return;
        }
        // The X button is only used when she can stand on it: it must lie on the visible part of the title bar.
        let w = self.vw();
        let c = t.close.filter(|c| c.0 >= t.x && c.0 + c.2 <= t.x + t.w && c.0 + c.2 / 2.0 >= EDGE_MARGIN && c.0 + c.2 / 2.0 <= w - EDGE_MARGIN);
        if ph.stage == 0 {
            ph.stage = 1;
            ph.at = self.elapsed;
            self.say(&ph.line, 2200.0, false);
        } else if ph.stage == 1 && self.elapsed - ph.at >= 0.9 {
            if let Some(c) = c {
                let stand_y = if t.y >= MIN_STAND_Y { t.y + 6.0 } else { clamp(t.y + 36.0, MIN_STAND_Y, self.bottom_y()) };
                ph.stage = 2;
                self.move_to(c.0 + c.2 / 2.0, stand_y);
                self.pos.facing_left = c.0 + c.2 / 2.0 < self.pos.x;
            } else {
                // No X she can stand on: native still closes it the same way, after the user stopped typing.
                ph.stage = 4;
                ph.until = self.elapsed + 20.0;
                ph.last_post = -1.0;
            }
        } else if ph.stage == 2 {
            ph.stage = 3;
            ph.at = self.elapsed;
            self.set_mode(Mode::Tap, 1.0);
        } else if ph.stage == 3 && self.elapsed - ph.at >= 0.95 {
            // Native closes it once the user has not typed there for 1.2 s and answers closeDone; she waits at the X.
            ph.stage = 4;
            ph.until = self.elapsed + 20.0;
            ph.last_post = -1.0;
        }
        if ph.stage == 4 && self.elapsed - ph.last_post >= 0.4 {
            ph.last_post = self.elapsed;
            if self.active {
                self.post(json!({ "type": "closeTerminal", "id": ph.id }));
            }
        }
        self.pending_hide = Some(ph);
    }

    /// Idle behaviors on platforms / floor, scaled by the mischief level.
    pub(super) fn step_idle(&mut self) {
        let w = self.vw();
        let m = self.m();
        if self.elapsed >= self.next_fidget_at {
            self.next_fidget_at = self.elapsed + self.rnd(Some(FIDGET_EVERY));
            let f = FIDGETS[self.pick_index(FIDGETS.len())];
            self.start_motion(Some(f), false, None, 0.0);
        }
        if self.elapsed >= self.next_wander_at {
            self.next_wander_at = self.elapsed + self.rnd(m.wander);
            let cur = self.cur_surface();
            if let Some(c) = cur.as_ref().filter(|c| c.w >= 72.0) {
                let lo = clamp(c.x + 28.0, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
                let hi = clamp(c.x + c.w - 28.0, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
                if hi > lo + 8.0 {
                    let x = lo + self.random() * (hi - lo);
                    self.move_to(x, c.y);
                }
            } else if cur.is_none() {
                let x = 90.0 + self.random() * 40.0_f64.max(w - 180.0);
                self.move_to(x, self.bottom_y());
            }
        }

        if self.elapsed >= self.next_idle_greet_at && self.idle_seconds < 600.0 {
            self.next_idle_greet_at = self.elapsed + self.rnd(m.greet);
            self.greet(false);
        }

        if m.rr.is_some() {
            // Crazy: a round-robin, one behaviour every rr seconds; impossible ones are skipped until the next round.
            // A pending typing-close does not wait for its turn: she goes right away.
            if self.typing_pending.is_some() {
                self.act_typing();
            }
            if self.elapsed >= self.next_act_at {
                for k in 0..RR_COUNT {
                    let i = (self.rr_index + k) % RR_COUNT;
                    if self.run_act(i, m) {
                        self.rr_index = (i + 1) % RR_COUNT;
                        break;
                    }
                }
                self.next_act_at = self.elapsed + self.rnd(m.rr);
            }
        } else {
            if self.elapsed >= self.next_jump_at {
                self.next_jump_at = self.elapsed + self.rnd(m.jump);
                self.schedule_idle_jump(false);
            }
            if self.elapsed >= self.next_screen_at {
                self.next_screen_at = self.elapsed + self.rnd(m.screen);
                self.try_visit_screen();
            }
            if self.elapsed >= self.next_nav_at {
                self.next_nav_at = self.elapsed + self.rnd(m.nav);
                self.act_nav(m);
            }
            if self.elapsed >= self.next_joke_at {
                self.next_joke_at = self.elapsed + self.rnd(m.term);
                self.act_term(m);
            }
            if self.typing_pending.is_some() {
                self.act_typing();
            }
        }
    }
}
