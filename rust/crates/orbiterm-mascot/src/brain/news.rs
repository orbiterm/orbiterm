//! What the app tells her, and the pointer.
use super::*;

impl Brain {
    pub fn on_event(&mut self, ev: &Value, _rig: &mut dyn Rig) {
        let Some(kind) = ev.get("type").and_then(Value::as_str).filter(|t| !t.is_empty()) else { return };
        match kind {
            "appeared" => {
                self.appeared_at = self.elapsed;
                let w = self.vw();
                let drop_x = clamp(w * 0.68, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
                self.pos.x = drop_x;
                self.pos.tx = drop_x;
                self.pos.y = 90.0;
                self.pos.ty = 90.0;
                self.pending_first_greeting = true;
                self.need_spring_reset = true;
                self.start_fall(false);
            }
            "appActive" => {
                if self.elapsed - self.appeared_at > 6.0 && self.mode == Mode::Idle && !self.phys.active && !self.dragging {
                    self.greet(false);
                }
            }
            "platforms" => self.on_platforms(ev),
            "mischief" => {
                let n = js_round(number(ev.get("level")));
                self.mischief = if n.is_finite() { clamp(n, 0.0, 3.0) as usize } else { 3 };
                self.reset_mischief_timers();
            }
            "typing" => self.on_typing(ev),
            "screen" => self.on_screen(ev),
            "closeDone" => {
                let id = id_of(ev.get("id"));
                if self.pending_hide.as_ref().is_some_and(|p| Some(&p.id) == id.as_ref()) {
                    self.pending_hide = None;
                }
            }
            "grabCursor" => self.on_theme_chooser(ev),
            "cursorAt" => {
                // The cursor's position now (native streams it while she sulks), so she can steer toward it.
                if let Some(g) = self.grab.as_mut() {
                    g.cx = number(ev.get("x"));
                    g.cy = number(ev.get("y"));
                }
            }
            "dragArrive" => self.on_drag_arrive(ev),
            "dragEnd" => self.on_drag_end(ev),
            "arrive" => self.on_arrive(ev),
            "terminals" => self.on_terminals(ev),
            "sessionStatus" => self.on_status(ev),
            "toolResult" => self.on_tool(ev),
            "sysErr" => self.on_bug(ev),
            "levelup" => {
                self.cheer_clip = "cheer".into();
                self.set_mode(Mode::Cheer, 3.5);
                self.spawn_sparkles(12);
                let text = match ev.get("level").filter(|l| truthy(Some(l))) {
                    Some(l) => i18n::tp("mascot.levelup.n", &[("n", &value_text(l))]),
                    None => i18n::t("mascot.levelup"),
                };
                self.say(&text, 3200.0, false);
                self.start_motion(Some("spin"), true, None, 0.0);
            }
            "badge" => {
                self.cheer_clip = "cheer".into();
                self.set_mode(Mode::Cheer, 3.2);
                self.spawn_sparkles(10);
                self.say("mascot.l.badge", 3000.0, false);
                self.start_motion(line_motion("mascot.l.badge"), true, None, 0.0);
            }
            "idle" => {
                let prev = self.idle_seconds;
                self.idle_seconds = number_or_zero(ev.get("seconds"));
                if prev >= 2.0 && self.idle_seconds < 2.0 {
                    self.wake_up();
                } else if self.idle_seconds >= 600.0 && self.mode != Mode::Sleep && self.waiting_term_id.is_none() {
                    self.cancel_motion_tasks(false);
                    self.set_mode(Mode::Sleep, 0.0);
                    self.start_fall(false);
                    self.say(LINE_SLEEP, 4000.0, false);
                }
            }
            "activity" => {
                self.idle_seconds = 0.0;
                self.wake_up();
            }
            "resize" => self.handle_resize(),
            _ => {}
        }
    }

    /// The user is typing into a terminal; with some luck she goes and closes (hides) it.
    fn on_typing(&mut self, ev: &Value) {
        let m = self.m();
        let id = id_of(ev.get("id"));
        if m.typing != 0.0 && self.typing_pending.is_some() {
            // still typing: keep the pending close fresh
            if let Some(pt) = self.find_terminal(id.as_deref()) {
                let elapsed = self.elapsed;
                if let Some(p) = self.typing_pending.as_mut() {
                    if pt.id == p.0 {
                        p.1 = elapsed;
                    }
                }
            }
            return;
        }
        if m.typing == 0.0 || self.elapsed < self.next_typing_at {
            return;
        }
        let Some(t) = self.find_terminal(id.as_deref()) else { return };
        if t.status != "idle" {
            return;
        }
        if self.random() < m.typing {
            self.typing_pending = Some((t.id, self.elapsed));
            self.next_typing_at = self.elapsed + m.typing_cool;
        } else {
            self.next_typing_at = self.elapsed + 10.0;
        }
    }

    /// The screen she is on: its size and where its edges lead to another.
    fn on_screen(&mut self, ev: &Value) {
        let edges = |k: &str| -> Vec<(f64, f64)> {
            ev.get("edges")
                .and_then(|e| e.get(k))
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(|r| Some((r.get(0)?.as_f64()?, r.get(1)?.as_f64()?))).collect())
                .unwrap_or_default()
        };
        self.screen = Screen { w: number_or_zero(ev.get("w")), h: number_or_zero(ev.get("h")), left: edges("left"), right: edges("right") };
        self.pending_cross = None;
        self.handle_resize();
    }

    /// The user opened the theme chooser: she panics at once (surprised face, a bubble), then leaps at the cursor.
    fn on_theme_chooser(&mut self, ev: &Value) {
        if self.dragging || self.grab.is_some() {
            return;
        }
        self.cancel_motion_tasks(true);
        self.pending_hide = None;
        self.typing_pending = None;
        self.current_plat_id = None;
        let (cx, cy) = (number(ev.get("x")), number(ev.get("y")));
        self.grab = Some(Grab { state: GrabState::React, cx, cy, t0: self.elapsed, until: self.elapsed + 8.0, off: (0.0, 0.0), big_t: 0.0, t: 0.0, t0h: 0.0, dur: 0.0, ax: 0.0, ay: 0.0 });
        self.pos.facing_left = cx < self.pos.x;
        self.set_mode(Mode::Alert, 0.5);
        let line = self.pick_new(2, &GRAB_LINES);
        self.say(line, 2800.0, false);
    }

    /// The panel moved to the screen under her held button: she snaps to the cursor and the drag goes on.
    fn on_drag_arrive(&mut self, ev: &Value) {
        let Some(ds) = self.drag_start.filter(|_| self.dragging) else { return };
        let gx = ds.0 - ds.2;
        let gy = ds.1 - ds.3;
        let (ex, ey) = (number(ev.get("x")), number(ev.get("y")));
        self.pos.x = clamp(ex - gx, 0.0, self.vw());
        self.pos.tx = self.pos.x;
        self.pos.y = clamp(ey - gy, MIN_STAND_Y, self.bottom_y());
        self.pos.ty = self.pos.y;
        self.drag_start = Some((ex, ey, self.pos.x, self.pos.y));
        self.drag_samples.clear();
        self.drag_moved = true;
        self.current_plat_id = None;
        self.need_spring_reset = true;
    }

    /// Native saw the button's release, which she may not have got: she drops where the cursor is.
    fn on_drag_end(&mut self, ev: &Value) {
        let Some(ds) = self.drag_start.filter(|_| self.dragging) else { return };
        let gx = ds.0 - ds.2;
        let gy = ds.1 - ds.3;
        let (px, py) = self.clamp_pos(number(ev.get("x")) - gx, number(ev.get("y")) - gy);
        self.pos.x = px;
        self.pos.tx = px;
        self.pos.y = py;
        self.pos.ty = py;
        self.dragging = false;
        self.post(json!({ "type": "dragging", "on": false }));
        self.drag_start = None;
        self.need_spring_reset = true;
        match self.drag_velocity() {
            Some((vx, vy)) => self.start_throw(vx, vy),
            None => self.start_fall(true),
        }
    }

    /// Native moved the panel to the neighbouring screen: she comes in at the opposite edge and keeps walking.
    fn on_arrive(&mut self, ev: &Value) {
        let dir = if number(ev.get("dir")) < 0.0 { -1.0 } else { 1.0 };
        let w = self.vw();
        let cf = self.cross_flight;
        self.cancel_motion_tasks(true);
        let x = if dir > 0.0 { EDGE_MARGIN } else { EDGE_MARGIN.max(w - EDGE_MARGIN) };
        self.pos.x = x;
        self.pos.tx = x;
        let ey = number_or_zero(ev.get("y"));
        let y = clamp(if ey == 0.0 { self.bottom_y() } else { ey }, MIN_STAND_Y, self.bottom_y());
        self.pos.y = y;
        self.pos.ty = y;
        self.pos.facing_left = dir < 0.0;
        self.cross_lock = 0.0;
        self.arrive_walk = dir;
        self.need_spring_reset = true;
        self.start_fall(false);
        if let Some((_, cvx, cvy)) = cf {
            // A throw that flew on into this screen keeps its speed and direction.
            self.phys.thrown = true;
            self.phys.vx = cvx;
            self.phys.vy = cvy;
            self.arrive_walk = 0.0;
            let x = if dir > 0.0 { EDGE_MARGIN + 2.0 } else { EDGE_MARGIN.max(w - EDGE_MARGIN - 2.0) };
            self.pos.x = x;
            self.pos.tx = x;
        }
    }

    fn on_terminals(&mut self, ev: &Value) {
        self.terminals = parse_terminals(ev.get("list"));
        let waiting = self.terminals.iter().find(|t| t.status == "waiting").cloned();
        if let Some(w) = waiting {
            if self.waiting_term_id.as_deref() != Some(w.id.as_str()) && self.mode != Mode::Alert {
                self.enter_waiting(Some(w));
            } else if (self.mode == Mode::Point || self.mode == Mode::Sit) && !self.dragging {
                self.go_to_terminal_title_bar(&w);
            }
        } else if self.waiting_term_id.is_some() {
            self.waiting_term_id = None;
            if self.mode == Mode::Point || self.mode == Mode::Sit {
                self.set_mode(Mode::Idle, 0.0);
                self.start_fall(false);
            }
        } else {
            self.validate_current_platform();
        }
    }

    fn on_status(&mut self, ev: &Value) {
        let status = ev.get("status").and_then(Value::as_str).unwrap_or_default();
        let sid = id_of(ev.get("sid"));
        if status == "waiting" {
            let term = self.find_terminal(sid.as_deref()).or_else(|| self.terminals.iter().find(|t| t.status == "waiting").cloned());
            self.enter_waiting(term);
        } else if status == "idle" && matches!(ev.get("prev").and_then(Value::as_str), Some("busy" | "waiting")) {
            if self.waiting_term_id.is_some() && (sid.is_none() || self.find_terminal(sid.as_deref()).map(|t| t.id) == self.waiting_term_id) {
                self.waiting_term_id = None;
            }
            self.cancel_motion_tasks(false);
            self.cheer_clip = "cheer".into();
            self.set_mode(Mode::Cheer, 2.8);
            self.spawn_sparkles(7);
            self.say(LINE_SUCCESS, 2400.0, false);
            self.start_motion(line_motion(LINE_SUCCESS), true, Some("heart"), SUCCESS_THEN_HEART);
        } else if status == "failed" || status == "error" {
            if let Some(t) = self.find_terminal(sid.as_deref()) {
                self.go_to_terminal_title_bar(&t);
            }
            self.set_mode(Mode::Alert, 4.5);
            let line = self.bug_line("");
            self.say(&line, 4500.0, true);
        }
    }

    /// A tool of a session is done: a row of good ones is a feast.
    fn on_tool(&mut self, ev: &Value) {
        let ok = truthy(ev.get("ok"));
        let (n, mark) = if ok {
            let n = self.streak + 1;
            (n, if STREAK_MARKS.contains(&n) { n } else { 0 })
        } else {
            (0, 0)
        };
        self.streak = n;
        if mark > 0 {
            self.cheer_clip = "cheer".into();
            self.set_mode(Mode::Cheer, 3.0);
            self.spawn_sparkles(9);
            let text = i18n::tp("mascot.streak", &[("n", &mark.to_string())]);
            self.say(&text, 2800.0, false);
            self.start_motion(Some("heart"), true, None, 0.0);
        }
        if !ok {
            self.on_bug(ev);
        }
    }

    /// A failed tool or a system error: she goes to its terminal and winces.
    pub(super) fn on_bug(&mut self, ev: &Value) {
        if let Some(t) = self.find_terminal(id_of(ev.get("sid")).as_deref()) {
            self.go_to_terminal_title_bar(&t);
        }
        self.set_mode(Mode::Alert, 4.5);
        let loc = match ev.get("loc").filter(|l| truthy(Some(l))) {
            Some(l) => format!(" {}", value_text(l)),
            None => String::new(),
        };
        let line = self.bug_line(&loc);
        self.say(&line, 4500.0, true);
    }

    pub fn set_active(&mut self, on: bool, rig: &mut dyn Rig) {
        let resumed = on && !self.active;
        self.active = on;
        if !self.active {
            // Switched off: nothing she started may fire later (Settings closing by itself, a stale return to the dashboard).
            self.settings_timers.clear();
            self.settings_opened = false;
            self.roam_view = None;
        } else if resumed {
            self.need_spring_reset = true;
        }
        self.report_hit_rect(rig);
    }

    /// What the page does once the model and the clips are ready.
    pub fn loaded(&mut self, rig: &mut dyn Rig) {
        self.vrm = true;
        self.actions.clear();
        self.motion_defs.clear();
        for n in ANIM_NAMES {
            if rig.has_action(n) {
                self.actions.insert(n.to_owned());
            }
        }
        for k in MOTION_KEYS {
            let name = format!("m:{k}");
            if rig.has_action(&name) {
                self.actions.insert(name);
            }
            if let Some(d) = rig.motion_def(k) {
                self.motion_defs.insert(k.to_owned(), d);
            }
        }
        let (px, py) = self.clamp_pos(self.vw() * 0.72, self.bottom_y());
        self.pos.x = px;
        self.pos.tx = px;
        self.pos.y = py;
        self.pos.ty = py;
        rig.set_root(px as f32, py as f32, 0.0, 0.0, 1.0, 1.0);
        let mpp = f64::from(rig.metres_per_px());
        rig.set_look_target((px * mpp) as f32, (-(py - TARGET_HEIGHT * 0.82) * mpp) as f32, 2.0);
        self.need_spring_reset = true;
        self.step(1.0 / 30.0, rig);
        self.report_hit_rect(rig);
    }

    pub fn pointer_down(&mut self, x: f32, y: f32, t: f64, _rig: &mut dyn Rig) {
        if !self.vrm {
            return;
        }
        let (x, y) = (f64::from(x), f64::from(y));
        self.dragging = true;
        self.drag_moved = false;
        self.motion = None;
        self.cancel_motion_tasks(true);
        self.current_plat_id = None;
        self.drag_start = Some((x, y, self.pos.x, self.pos.y));
        self.drag_samples = vec![(t, x, y)];
        self.last_ptr_t = t;
        self.last_ptr_elapsed = self.elapsed;
        self.post(json!({ "type": "dragging", "on": true }));
        self.wake_up();
    }

    pub fn pointer_move(&mut self, x: f32, y: f32, t: f64) {
        let Some(ds) = self.drag_start.filter(|_| self.dragging) else { return };
        let (x, y) = (f64::from(x), f64::from(y));
        let dx = x - ds.0;
        let dy = y - ds.1;
        if dx.hypot(dy) > 5.0 {
            self.drag_moved = true;
        }
        self.drag_samples.push((t, x, y));
        if self.drag_samples.len() > 24 {
            let extra = self.drag_samples.len() - 24;
            self.drag_samples.drain(..extra);
        }
        self.last_ptr_t = t;
        self.last_ptr_elapsed = self.elapsed;
        // While held she just follows the cursor (native moves the panel to the screen under it): no edge wall here.
        let px = clamp(ds.2 + dx, 0.0, self.vw());
        let py = clamp(ds.3 + dy, MIN_STAND_Y, self.bottom_y());
        if (px - self.pos.x).abs() > 2.0 {
            self.pos.facing_left = px < self.pos.x;
        }
        self.pos.x = px;
        self.pos.y = py;
        self.pos.tx = px;
        self.pos.ty = py;
    }

    pub fn pointer_up(&mut self, _rig: &mut dyn Rig) {
        if !self.dragging {
            return;
        }
        self.dragging = false;
        self.post(json!({ "type": "dragging", "on": false }));
        if !self.drag_moved {
            self.cheer_clip = if self.actions.contains("wave") { "wave".into() } else { "cheer".into() };
            self.set_mode(Mode::Cheer, 2.0);
            self.start_motion(Some("wave2"), true, None, 0.0);
            self.spawn_sparkles(6);
            self.greet(true);
        } else {
            self.need_spring_reset = true;
            match self.drag_velocity() {
                Some((vx, vy)) => self.start_throw(vx, vy),
                None => self.start_fall(true),
            }
        }
        self.drag_start = None;
    }
}
