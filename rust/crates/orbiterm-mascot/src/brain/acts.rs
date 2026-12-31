//! Her mischief: what she does by herself, how often, and the switch she flips in Settings.
use super::*;

/// Every timer and probability of her naughtiness, by level. Ranges are [min, max] seconds, None = never.
pub(super) struct Mischief {
    pub(super) wander: Option<[f64; 2]>,
    pub(super) jump: Option<[f64; 2]>,
    pub(super) nav: Option<[f64; 2]>,
    pub(super) term: Option<[f64; 2]>,
    pub(super) screen: Option<[f64; 2]>,
    pub(super) greet: Option<[f64; 2]>,
    pub(super) cheeky: f64,
    pub(super) nav_idle: f64,
    pub(super) typing: f64,
    pub(super) typing_cool: f64,
    pub(super) rr: Option<[f64; 2]>,
    pub(super) ignore_busy: bool,
}

pub(super) const MISCHIEF: [Mischief; 4] = [
    Mischief { wander: Some([10.0, 20.0]), jump: None, nav: None, term: None, screen: None, greet: Some([300.0, 420.0]), cheeky: 0.0, nav_idle: f64::INFINITY, typing: 0.0, typing_cool: 0.0, rr: None, ignore_busy: false },
    Mischief { wander: Some([8.0, 17.0]), jump: Some([20.0, 60.0]), nav: Some([180.0, 300.0]), term: Some([150.0, 270.0]), screen: Some([180.0, 420.0]), greet: Some([135.0, 180.0]), cheeky: 0.65, nav_idle: 120.0, typing: 0.12, typing_cool: 240.0, rr: None, ignore_busy: false },
    Mischief { wander: Some([6.0, 12.0]), jump: Some([10.0, 25.0]), nav: Some([60.0, 110.0]), term: Some([60.0, 110.0]), screen: Some([90.0, 180.0]), greet: Some([70.0, 100.0]), cheeky: 0.85, nav_idle: 30.0, typing: 0.35, typing_cool: 90.0, rr: None, ignore_busy: false },
    Mischief { wander: Some([6.0, 10.0]), jump: None, nav: None, term: None, screen: None, greet: Some([60.0, 90.0]), cheeky: 1.0, nav_idle: 0.0, typing: 0.85, typing_cool: 25.0, rr: Some([8.0, 15.0]), ignore_busy: true },
];

impl Brain {
    pub(super) fn try_visit_screen(&mut self) -> bool {
        let floor = self.bottom_y();
        let dirs: Vec<i32> = [-1, 1].into_iter().filter(|d| self.edge_open(*d, floor, true)).collect();
        if dirs.is_empty() {
            return false;
        }
        let dir = dirs[self.pick_index(dirs.len())];
        let w = self.vw();
        let x = if dir < 0 { EDGE_MARGIN } else { EDGE_MARGIN.max(w - EDGE_MARGIN) };
        self.current_plat_id = None;
        self.pending_cross = Some(PendingCross { dir, x, y: floor, until: self.elapsed + 45.0 });
        self.move_to(x, floor);
        true
    }

    pub(super) fn any_busy(&self) -> bool {
        self.terminals.iter().any(|t| t.status == "waiting" || t.status == "busy")
    }

    pub(super) fn act_nav(&mut self, m: &Mischief) -> bool {
        if self.nav_targets.is_empty() || self.idle_seconds < m.nav_idle || (!m.ignore_busy && self.any_busy()) {
            return false;
        }
        let choices: Vec<usize> = (0..self.nav_targets.len()).filter(|i| self.nav_targets[*i].id != "view:dash").collect();
        let i = if choices.is_empty() { self.pick_index(self.nav_targets.len()) } else { choices[self.pick_index(choices.len())] };
        let target = self.nav_targets[i].clone();
        self.current_plat_id = None;
        let (tx, ty) = (target.x + target.w * 0.5, clamp(target.y + target.h, MIN_STAND_Y, self.bottom_y()));
        self.pending_nav = Some(target);
        self.move_to(tx, ty);
        true
    }

    /// She goes to the terminal's title bar, walks to its close button, presses it, and only then does the terminal close.
    pub(super) fn start_hide(&mut self, term: &Terminal, line: &str) {
        self.go_to_terminal_title_bar(term);
        self.pending_hide = Some(Hide { id: term.id.clone(), line: line.to_owned(), until: self.elapsed + 30.0, at: 0.0, stage: 0, last_post: -1.0 });
    }

    pub(super) fn act_term(&mut self, m: &Mischief) -> bool {
        if !m.ignore_busy && self.any_busy() {
            return false;
        }
        let Some(t) = self.terminals.iter().find(|x| x.status == "idle" && x.can_close).cloned() else { return false };
        self.start_hide(&t, "mascot.l.peekaboo");
        true
    }

    pub(super) fn act_typing(&mut self) -> bool {
        let tp = self.typing_pending.take();
        let Some((id, at)) = tp else { return false };
        if self.elapsed - at > 30.0 {
            return false;
        }
        let Some(t) = self.find_terminal(Some(&id)) else { return false };
        if t.status != "idle" || !t.can_close {
            return false;
        }
        self.start_hide(&t, LINE_TYPING);
        true
    }

    pub(super) fn act_bubble(&mut self) -> bool {
        let line = CHEEKY_BUBBLES[self.pick_index(CHEEKY_BUBBLES.len())];
        self.say(line, 2600.0, false);
        true
    }

    /// The right hand's page point, corrected by how far she moved since the last render.
    pub(super) fn hand_point(&self, rig: &mut dyn Rig) -> Option<(f64, f64)> {
        let (hx, hy) = rig.hand_point()?;
        let x = f64::from(hx) + (self.pos.x - self.rendered_pos.0);
        let y = f64::from(hy) + (self.pos.y - self.rendered_pos.1);
        (x.is_finite() && y.is_finite()).then_some((x, y))
    }

    pub(super) fn trigger_settings_flip(&mut self) {
        self.settings_timers.clear();
        let count = 2 + (self.random() * 2.0).floor() as usize;
        let mut panes = SETTINGS_PANES;
        for i in (1..panes.len()).rev() {
            let j = self.pick_index(i + 1);
            panes.swap(i, j);
        }
        for (idx, pane) in panes.iter().take(count).enumerate() {
            self.settings_timers.push(SettingsTimer { at: self.elapsed + 1.1 * (idx + 1) as f64, pane: Some(pane) });
        }
        self.settings_timers.push(SettingsTimer { at: self.elapsed + 1.1 * (count + 1) as f64 + 0.4, pane: None });
    }

    pub(super) fn run_settings_timers(&mut self) {
        if self.settings_timers.is_empty() {
            return;
        }
        let (due, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.settings_timers).into_iter().partition(|t| self.elapsed >= t.at);
        self.settings_timers = rest;
        for t in due {
            match t.pane {
                Some(pane) => {
                    if !self.active || self.waiting_term_id.is_some() || self.idle_seconds < 120.0_f64.min(self.m().nav_idle) {
                        continue;
                    }
                    self.post(json!({ "type": "navTap", "id": format!("settings:pane:{pane}") }));
                }
                None => {
                    self.settings_opened = false;
                    self.post(json!({ "type": "navTap", "id": "settings:close" }));
                }
            }
        }
    }

    pub(super) fn execute_nav_target(&mut self, target: &NavTarget) {
        self.set_mode(Mode::Tap, 0.55);
        if self.random() < self.m().cheeky {
            let line = CHEEKY_BUBBLES[self.pick_index(CHEEKY_BUBBLES.len())];
            self.say(line, 2600.0, false);
        }
        if let Some(v) = target.id.strip_prefix("view:") {
            self.post(json!({ "type": "openView", "view": v }));
            if v != "dash" {
                self.roam_view = Some(v.to_owned());
                self.roam_return_at = self.elapsed + 6.5;
            }
        } else if target.id == "settings:open" {
            self.post(json!({ "type": "navTap", "id": "settings:open" }));
            self.settings_opened = true;
            self.trigger_settings_flip();
        } else {
            self.post(json!({ "type": "navTap", "id": target.id }));
        }
    }

    pub(super) fn schedule_idle_jump(&mut self, win_only: bool) -> bool {
        let w = self.vw();
        let cur = self.cur_surface();
        let surfs = self.all_surfaces();
        let hop: Vec<Surface> = surfs
            .into_iter()
            .filter(|s| {
                if cur.as_ref().is_some_and(|c| c.id == s.id) {
                    return false;
                }
                if win_only && !s.id.starts_with("win:") {
                    return false;
                }
                let dy = self.pos.y - s.y;
                if dy < 24.0 || dy > TARGET_HEIGHT * 1.5 {
                    return false;
                }
                let cx = clamp(self.pos.x, s.x + 28.0, s.x + s.w - 28.0);
                (cx - self.pos.x).abs() <= if win_only && cur.is_none() { 700.0 } else { 260.0 }
            })
            .collect();

        if !hop.is_empty() && (cur.is_none() || self.random() < 0.35) {
            let target = hop[self.pick_index(hop.len())].clone();
            let target_x = clamp(clamp(self.pos.x, target.x + 28.0, target.x + target.w - 28.0), EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
            if let Some(c) = &cur {
                let take_off_x = clamp(target_x, c.x + 24.0, c.x + c.w - 24.0);
                self.pending_jump = Some(PendingJump { kind: JumpKind::Up, dir: 0.0, edge_x: take_off_x, surf: Some(target), target_x, until: None });
                self.move_to(take_off_x, self.pos.y);
            } else if (target_x - self.pos.x).abs() > 260.0 {
                // too far to jump from here: walk under it first, then hop (the pending jump expires if she never gets there)
                self.pending_jump = Some(PendingJump { kind: JumpKind::Up, dir: 0.0, edge_x: target_x, surf: Some(target), target_x, until: Some(self.elapsed + 20.0) });
                self.move_to(target_x, self.pos.y);
            } else {
                self.start_hop_up(&target, target_x);
            }
            return true;
        }

        if win_only {
            return false;
        }
        if let Some(c) = cur {
            let can_left = c.x - 24.0 >= EDGE_MARGIN;
            let can_right = c.x + c.w + 24.0 <= w - EDGE_MARGIN;
            if !can_left && !can_right {
                return false;
            }
            let dir = if can_left && can_right {
                if self.random() < 0.5 {
                    -1.0
                } else {
                    1.0
                }
            } else if can_right {
                1.0
            } else {
                -1.0
            };
            let edge_x = clamp(if dir < 0.0 { c.x + 16.0 } else { c.x + c.w - 16.0 }, EDGE_MARGIN, EDGE_MARGIN.max(w - EDGE_MARGIN));
            self.pending_jump = Some(PendingJump { kind: JumpKind::Down, dir, edge_x, surf: None, target_x: 0.0, until: None });
            self.move_to(edge_x, self.pos.y);
            return true;
        }
        false
    }

    pub(super) fn reset_mischief_timers(&mut self) {
        let m = self.m();
        let wander = self.rnd(m.wander);
        self.next_wander_at = self.elapsed + 7.0_f64.min(wander);
        self.next_jump_at = self.elapsed + self.rnd(m.jump);
        self.next_nav_at = self.elapsed + self.rnd(m.nav);
        self.next_joke_at = self.elapsed + self.rnd(m.term);
        self.next_screen_at = self.elapsed + self.rnd(m.screen);
        self.next_idle_greet_at = self.elapsed + self.rnd(m.greet);
        self.next_act_at = if m.rr.is_some() { self.elapsed + 6.0 } else { f64::INFINITY };
        self.rr_index = 0;
        if m.typing == 0.0 {
            self.typing_pending = None;
        }
        if m.nav.is_none() && m.rr.is_none() {
            self.pending_nav = None;
        }
        if m.screen.is_none() && m.rr.is_none() {
            self.pending_cross = None;
        }
        if m.term.is_none() && m.rr.is_none() && m.typing == 0.0 {
            self.pending_hide = None;
        }
    }

    pub(super) fn run_act(&mut self, kind: usize, m: &Mischief) -> bool {
        match kind {
            0 => self.act_nav(m),
            1 => self.act_term(m),
            2 => self.schedule_idle_jump(false),
            3 => self.schedule_idle_jump(true),
            4 => self.try_visit_screen(),
            5 => self.act_typing(),
            _ => self.act_bubble(),
        }
    }
}
