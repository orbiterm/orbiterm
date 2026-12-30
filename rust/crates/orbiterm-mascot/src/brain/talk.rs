//! What she says and shows around her: the bubble, sparkles and Zzz.
use super::*;

// Which motion a line plays.
pub(super) fn line_motion(line: &str) -> Option<&'static str> {
    Some(match line {
        "mascot.l.lonely" => "wink",
        "mascot.l.missed" => "kiss",
        "mascot.l.here" => "greet",
        "mascot.l.hear" => "hello",
        "mascot.l.special" => "pose",
        "mascot.l.happy" => "kiss",
        "mascot.l.real" => "pose",
        "mascot.l.yare" => "hello",
        "mascot.l.up" => "wink",
        "mascot.l.late" => "wink",
        "mascot.l.back" => "hello",
        "mascot.l.success" => "spin",
        "mascot.l.badge" => "heart",
        _ => return None,
    })
}

impl Brain {
    /// The index of the first-appearance line she says next; the caller keeps it (the page kept it in localStorage).
    pub fn first_greeting(&self) -> u64 {
        self.first_idx
    }

    pub(super) fn bug_line(&mut self, loc: &str) -> String {
        if loc.is_empty() {
            LINE_BUG.to_owned()
        } else {
            i18n::tp("mascot.bug.at", &[("loc", loc.trim())])
        }
    }

    pub(super) fn say(&mut self, text: &str, ms: f64, alert: bool) {
        let resolved = if text.starts_with("mascot.l.") { i18n::t(text) } else { text.to_owned() };
        let b = &mut self.bubble;
        b.text = resolved;
        b.alert = alert;
        b.hidden = false;
        b.placement = Placement::Above;
        b.ever = true;
        b.until = self.elapsed + ms / 1000.0;
    }

    pub(super) fn place_bubble(&mut self, rig: &mut dyn Rig) {
        if self.bubble.hidden {
            return;
        }
        let w = self.vw();
        let h = self.vh();
        let (bw, bh) = rig.bubble_size(&self.bubble.text);
        let bw = if bw == 0.0 { 160.0 } else { f64::from(bw) };
        let bh = if bh == 0.0 { 34.0 } else { f64::from(bh) };
        let head: Option<HeadPts> = rig.head_points();
        let head_top_y = head.map_or(self.pos.y - TARGET_HEIGHT, |p| f64::from(p.top_y));
        let head_center_y = head.map_or(self.pos.y - TARGET_HEIGHT * 0.82, |p| f64::from(p.center_y));
        let head_x = head.map_or(self.pos.x, |p| f64::from(p.x));
        // The tail tip hangs about 6 px below the bubble box: box bottom = hair crown - 6 (gap) - 6 (tail).
        let anchor_y = head_top_y - 6.0 - 6.0;

        // Hysteresis: only switch above/side when the margin passes the threshold by more than 12 px.
        let margin = anchor_y - bh - 10.0;
        if self.bubble.above && margin < -12.0 {
            self.bubble.above = false;
        } else if !self.bubble.above && margin > 12.0 {
            self.bubble.above = true;
        }

        if self.bubble.above {
            let bx = clamp(head_x, bw / 2.0 + 10.0, (bw / 2.0 + 10.0).max(w - bw / 2.0 - 10.0));
            let by = clamp(anchor_y, bh + 10.0, (bh + 10.0).max(h - 12.0));
            self.bubble.placement = Placement::Above;
            self.bubble.left = js_round(bx);
            self.bubble.top = js_round(by);
        } else {
            // Sticky left/right too: flip only when the other side is clearly better (12 px).
            let right_room = w - head_x - (bw + 72.0);
            if self.bubble.right && head_x >= w * 0.5 + 12.0 && right_room < -12.0 {
                self.bubble.right = false;
            } else if !self.bubble.right && (head_x < w * 0.5 - 12.0 || right_room > 12.0) {
                self.bubble.right = true;
            }
            let use_right = self.bubble.right;
            self.bubble.placement = if use_right { Placement::SideRight } else { Placement::SideLeft };
            let bx = if use_right {
                clamp(head_x + 56.0, 10.0, 10.0_f64.max(w - bw - 10.0))
            } else {
                clamp(head_x - 56.0, bw + 10.0, (bw + 10.0).max(w - 10.0))
            };
            let by = clamp(head_center_y, bh / 2.0 + 10.0, (bh / 2.0 + 10.0).max(h - bh / 2.0 - 10.0));
            self.bubble.left = js_round(bx);
            self.bubble.top = js_round(by);
        }
    }

    pub(super) fn spawn_sparkles(&mut self, count: usize) {
        const GLYPHS: [char; 3] = ['✦', '✧', '★'];
        for i in 0..count {
            let ox = (self.random() - 0.5) * 140.0;
            let oy = -TARGET_HEIGHT * (0.35 + self.random() * 0.55);
            self.fx.push(Fx {
                kind: FxKind::Spark(GLYPHS[i % 3]),
                x: js_round(self.pos.x + ox) as f32,
                y: js_round(self.pos.y + oy) as f32,
                born: self.elapsed,
                delay: (i as f64 * 0.08) as f32,
                life: 1.4,
            });
        }
    }

    pub(super) fn spawn_zzz(&mut self) {
        let dx = if self.pos.facing_left { -28.0 } else { 28.0 };
        self.fx.push(Fx {
            kind: FxKind::Zzz,
            x: js_round(self.pos.x + dx) as f32,
            y: js_round(self.pos.y - TARGET_HEIGHT * 0.85) as f32,
            born: self.elapsed,
            delay: 0.0,
            life: 2.5,
        });
    }

    pub(super) fn greet(&mut self, force: bool) {
        if !force && self.elapsed - self.last_greet_at < 8.0 {
            return;
        }
        self.last_greet_at = self.elapsed;
        let h = chrono::Local::now().hour();
        let night = h >= 23 || h < 5;
        let line = if night && self.random() < 0.5 { self.pick_new(1, &LATE_NIGHT) } else { self.pick_new(0, &GREETINGS) };
        self.say(line, 3000.0, false);
        self.start_motion(line_motion(line), false, None, 0.0);
    }

    pub(super) fn show_first_greeting(&mut self) {
        let idx = self.first_idx;
        self.first_idx = (idx + 1) % FIRST_GREETINGS.len() as u64;
        self.last_greet_at = self.elapsed;
        let line = FIRST_GREETINGS[(idx % FIRST_GREETINGS.len() as u64) as usize];
        self.say(line, 4200.0, false);
        self.start_motion(line_motion(line), false, None, 0.0);
    }
}
