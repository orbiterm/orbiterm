//! Which motion she plays, and how her body, face and eyes go with it.
use super::*;

impl Brain {
    pub(super) fn walking_now(&self) -> bool {
        !self.dragging && !self.phys.active && self.mode != Mode::Sleep && (self.pos.tx - self.pos.x).hypot(self.pos.ty - self.pos.y) > 6.0
    }

    /// Never while walking, falling, dragged, thrown, sliding or holding the cursor; and only in her plain idle (or the
    /// cheer an event just started), not in a pose of her own.
    pub(super) fn can_motion(&self) -> bool {
        !self.dragging && !self.phys.active && self.grab.is_none() && self.slide.is_none() && !self.walking_now() && (self.mode == Mode::Idle || self.mode == Mode::Cheer)
    }

    /// Starts the motion `key` if she can play one now; false when not. force: replaces a motion that is already playing.
    /// then / then_p: the chance of a second motion after this one ends by itself.
    pub(super) fn start_motion(&mut self, key: Option<&str>, force: bool, then: Option<&str>, then_p: f64) -> bool {
        let Some(key) = key else { return false };
        let name = format!("m:{key}");
        let Some(def) = self.motion_defs.get(key).copied() else { return false };
        if def.looped || def.idle || !self.actions.contains(&name) || !self.can_motion() || (self.motion.is_some() && !force) {
            return false;
        }
        if self.motion.as_ref().is_some_and(|m| m.key == key) {
            // Already playing: rewind it, or it would run past its window.
            self.rewinds.push((name.clone(), def.start, def.rate.unwrap_or(1.0)));
        }
        let until = self.elapsed + f64::from(def.end - def.start) + f64::from(def.hold);
        self.motion = Some(Motion { key: key.to_owned(), name, def, until, then: then.map(str::to_owned), then_p });
        true
    }

    /// A motion ends when its window is over, or at once when she has to move.
    pub(super) fn update_motion(&mut self) {
        if self.motion.is_some() && !self.can_motion() {
            self.motion = None;
        }
        let now = self.elapsed;
        let Some(m) = self.motion.take_if(|m| now >= m.until) else { return };
        if self.mode == Mode::Cheer {
            self.set_mode(if self.waiting_term_id.is_some() { Mode::Sit } else { Mode::Idle }, 0.0);
        }
        if let Some(then) = &m.then {
            if self.random() < m.then_p {
                self.start_motion(Some(then), false, None, 0.0);
            }
        }
    }

    pub(super) fn desired_anim_name(&self, walking: bool) -> String {
        if self.grab.as_ref().is_some_and(|g| g.state == GrabState::Leap) {
            return "fall".into();
        }
        if self.phys.active && self.phys.thrown {
            return "fall".into();
        }
        if self.phys.active {
            return if self.phys.vy < -20.0 { "jump" } else { "fall" }.into();
        }
        if self.land_squash > 0.35 && !self.phys.active && self.actions.contains("land") {
            return "land".into();
        }
        if let Some(m) = &self.motion {
            if !walking {
                return m.name.clone();
            }
        }
        if walking {
            return if self.actions.contains("m:walk2") { "m:walk2" } else { "walk" }.into();
        }
        match self.mode {
            Mode::Sit => "sit".into(),
            Mode::Point => "point".into(),
            Mode::Tap => "press".into(),
            Mode::Alert => "surprised".into(),
            Mode::Cheer => if self.actions.contains(&self.cheer_clip) { self.cheer_clip.clone() } else { "cheer".into() },
            Mode::Sleep => "sleep".into(),
            Mode::Idle => if self.idle_alt && self.actions.contains("m:idle2") { "m:idle2" } else { "idle" }.into(),
        }
    }

    pub(super) fn sync_animation_action(&mut self, name: &str, rig: &mut dyn Rig) {
        if self.active_anim.as_deref() == Some(name) {
            return;
        }
        let was_motion = self.active_anim.as_deref().is_some_and(|a| a.starts_with("m:"));
        self.active_anim = Some(name.to_owned());
        if self.actions.contains(name) {
            let md = name.strip_prefix("m:").and_then(|k| self.motion_defs.get(k));
            let start = md.map_or(0.0, |d| d.start);
            let rate = md.and_then(|d| d.rate).filter(|r| *r != 0.0).unwrap_or(1.0);
            let fade_out = if was_motion { MOTION_FADE_OUT } else { CROSSFADE_SEC };
            rig.switch_action(Some(name), CROSSFADE_SEC as f32, fade_out as f32, start, rate);
        } else {
            // No clip for this state: the figure drops the mixer pose so the procedural fallback starts from the rest pose.
            rig.switch_action(None, CROSSFADE_SEC as f32, CROSSFADE_SEC as f32, 0.0, 1.0);
        }
    }

    pub(super) fn apply_procedural_pose(&self, state: &str, rig: &mut dyn Rig) {
        fn rot(rig: &mut dyn Rig, name: &str, x: f64, y: f64, z: f64) {
            rig.set_bone_euler(name, x as f32, y as f32, z as f32);
        }
        let s = if rig.is_vrm0() { 1.0 } else { -1.0 };
        let t = self.elapsed;
        let breath = (t * 1.8).sin();
        let rest = f64::from(rig.hips_rest_y());

        // Reset base humanoid pose (arms down from T-pose)
        rot(rig, "hips", 0.0, 0.0, 0.0);
        rot(rig, "spine", breath * 0.015, 0.0, 0.0);
        rot(rig, "chest", 0.0, 0.0, 0.0);
        rot(rig, "head", 0.0, 0.0, 0.0);
        rot(rig, "leftUpperArm", 0.0, 0.0, s * (1.22 - breath * 0.02));
        rot(rig, "rightUpperArm", 0.0, 0.0, s * (-1.22 + breath * 0.02));
        rot(rig, "leftLowerArm", 0.0, 0.0, s * 0.14);
        rot(rig, "rightLowerArm", 0.0, 0.0, s * -0.14);
        for b in ["leftUpperLeg", "rightUpperLeg", "leftLowerLeg", "rightLowerLeg", "leftFoot", "rightFoot"] {
            rot(rig, b, 0.0, 0.0, 0.0);
        }
        rig.set_hips_y(rest as f32);
        let hips = |rig: &mut dyn Rig, y: f64| rig.set_hips_y(y as f32);

        match state {
            "idle" => {
                rot(rig, "head", (t * 0.6).sin() * 0.04, (t * 0.45).sin() * 0.12, 0.0);
                rot(rig, "spine", breath * 0.02, 0.0, (t * 0.7).sin() * 0.025);
            }
            "walk" => {
                let w = t * 9.5;
                let step = w.sin();
                rot(rig, "leftUpperLeg", step * 0.55, 0.0, 0.0);
                rot(rig, "rightUpperLeg", -step * 0.55, 0.0, 0.0);
                rot(rig, "leftLowerLeg", (-step).max(0.0) * 0.65, 0.0, 0.0);
                rot(rig, "rightLowerLeg", step.max(0.0) * 0.65, 0.0, 0.0);
                rot(rig, "leftUpperArm", -step * 0.4, 0.0, s * 1.15);
                rot(rig, "rightUpperArm", step * 0.4, 0.0, s * -1.15);
                rot(rig, "spine", 0.06, 0.0, step * 0.04);
                hips(rig, rest + w.sin().abs() * 0.03);
            }
            "jump" => {
                rot(rig, "leftUpperLeg", -0.65, 0.0, 0.0);
                rot(rig, "rightUpperLeg", -0.45, 0.0, 0.0);
                rot(rig, "leftLowerLeg", 1.1, 0.0, 0.0);
                rot(rig, "rightLowerLeg", 0.85, 0.0, 0.0);
                rot(rig, "leftUpperArm", -0.5, 0.0, s * 0.45);
                rot(rig, "rightUpperArm", -0.5, 0.0, s * -0.45);
                rot(rig, "spine", 0.12, 0.0, 0.0);
            }
            "fall" => {
                rot(rig, "leftUpperArm", -0.2, 0.0, s * 0.35);
                rot(rig, "rightUpperArm", -0.2, 0.0, s * -0.35);
                rot(rig, "leftUpperLeg", -0.25, 0.0, 0.0);
                rot(rig, "rightUpperLeg", -0.15, 0.0, 0.0);
                rot(rig, "leftLowerLeg", 0.45, 0.0, 0.0);
                rot(rig, "rightLowerLeg", 0.3, 0.0, 0.0);
            }
            "land" => {
                rot(rig, "leftUpperLeg", -0.45, 0.0, 0.0);
                rot(rig, "rightUpperLeg", -0.45, 0.0, 0.0);
                rot(rig, "leftLowerLeg", 0.85, 0.0, 0.0);
                rot(rig, "rightLowerLeg", 0.85, 0.0, 0.0);
                rot(rig, "spine", 0.18, 0.0, 0.0);
                hips(rig, rest - 0.1);
            }
            "sit" => {
                rot(rig, "leftUpperLeg", -1.45, 0.0, 0.0);
                rot(rig, "rightUpperLeg", -1.45, 0.0, 0.0);
                rot(rig, "leftLowerLeg", 1.45, 0.0, 0.0);
                rot(rig, "rightLowerLeg", 1.45, 0.0, 0.0);
                rot(rig, "spine", (t * 1.4).sin() * 0.03, 0.0, 0.0);
                hips(rig, rest - 0.36);
            }
            "point" => {
                rot(rig, "rightUpperArm", -1.35, 0.0, s * -0.15);
                rot(rig, "rightLowerArm", 0.0, 0.0, s * -0.05);
                rot(rig, "head", 0.0, if self.pos.facing_left { -0.28 } else { 0.28 }, 0.0);
            }
            "press" => {
                let jab = (t * 14.0).sin() * 0.25;
                rot(rig, "rightUpperArm", -1.25 - jab, 0.0, s * -0.2);
                rot(rig, "rightLowerArm", -0.3 + jab, 0.0, s * -0.1);
            }
            "wave" => {
                rot(rig, "rightUpperArm", 0.0, 0.0, s * 1.15);
                rot(rig, "rightLowerArm", 0.0, 0.0, s * (0.45 + (t * 12.0).sin() * 0.4));
            }
            "cheer" => {
                rot(rig, "leftUpperArm", 0.0, 0.0, s * -1.1);
                rot(rig, "rightUpperArm", 0.0, 0.0, s * 1.1);
                rot(rig, "leftLowerArm", 0.0, 0.0, s * 0.25);
                rot(rig, "rightLowerArm", 0.0, 0.0, s * -0.25);
                hips(rig, rest + (t * 8.0).sin().abs() * 0.08);
            }
            "surprised" => {
                rot(rig, "spine", -0.12, 0.0, 0.0);
                rot(rig, "leftUpperArm", -0.4, 0.0, s * 0.55);
                rot(rig, "rightUpperArm", -0.4, 0.0, s * -0.55);
            }
            "sleep" => {
                rot(rig, "hips", -std::f64::consts::PI * 0.46, 0.0, 0.0);
                rot(rig, "head", 0.15, 0.2, 0.12);
                rot(rig, "leftUpperArm", 0.2, 0.0, s * 1.3);
                rot(rig, "rightUpperArm", 0.2, 0.0, s * -1.3);
                hips(rig, rest - 0.62);
            }
            _ => {}
        }
    }

    pub(super) fn apply_expressions(&self, rig: &mut dyn Rig) {
        for n in ["happy", "surprised", "relaxed", "blink", "aa"] {
            rig.set_expression(n, 0.0);
        }
        let is_talking = !self.bubble.hidden;
        if is_talking && self.mode != Mode::Sleep {
            let mouth = ((self.elapsed * 16.0).sin() * 0.5 + 0.35).max(0.0) * 0.65;
            rig.set_expression("aa", mouth as f32);
        }
        if self.mode == Mode::Sleep {
            rig.set_expression("relaxed", 0.85);
            rig.set_expression("blink", 1.0);
            return;
        }
        if self.mode == Mode::Alert {
            rig.set_expression("surprised", 1.0);
            return;
        }
        if self.mode == Mode::Cheer || (is_talking && self.mode == Mode::Idle) {
            rig.set_expression("happy", if self.mode == Mode::Cheer { 0.95 } else { 0.45 });
        }
        let bp = self.elapsed % 4.0;
        if bp > 3.85 && self.mode != Mode::Cheer {
            let blink = (((bp - 3.85) / 0.15) * std::f64::consts::PI).sin();
            rig.set_expression("blink", blink as f32);
        }
    }

    pub(super) fn update_look_at(&self, rig: &mut dyn Rig) {
        let mpp = f64::from(rig.metres_per_px());
        match self.focus_point {
            Some((fx, fy)) if matches!(self.mode, Mode::Point | Mode::Alert | Mode::Sit) => {
                rig.set_look_target((fx * mpp) as f32, (-fy * mpp) as f32, 1.2);
            }
            _ => {
                rig.set_look_target((self.pos.x * mpp) as f32, (-(self.pos.y - TARGET_HEIGHT * 0.82) * mpp) as f32, 2.0);
            }
        }
    }
}
