//! The figure itself in a frame: the clip that plays, the way she faces, how she leans and squashes.
use super::super::*;

impl Brain {
    pub(super) fn step_body(&mut self, walking: bool, dt: f64, rig: &mut dyn Rig) {
        self.update_motion();
        self.step_clip(walking, dt, rig);

        // Facing: turn body toward walk/jump direction (~80 deg), face camera otherwise
        let target_yaw = if walking || self.phys.active {
            if self.pos.facing_left {
                -std::f64::consts::PI * 0.44
            } else {
                std::f64::consts::PI * 0.44
            }
        } else if self.mode == Mode::Sit {
            if self.pos.facing_left {
                -0.55
            } else {
                0.55
            }
        } else if self.mode == Mode::Point {
            if self.pos.facing_left {
                -0.42
            } else {
                0.42
            }
        } else {
            0.0
        };
        self.model_yaw = lerp(self.model_yaw, target_yaw, 1.0_f64.min(dt * 12.0));

        if self.hit_squash > 0.0 {
            self.hit_squash = 0.0_f64.max(self.hit_squash - dt * 4.0);
        }
        let landing = self.land_squash > 0.01 && !self.phys.active;
        let squash_y = (if landing { 1.0 - self.land_squash * 0.08 } else { 1.0 }) * (1.0 - self.hit_squash * 0.1);
        let squash_xz = (if landing { 1.0 + self.land_squash * 0.05 } else { 1.0 }) * (1.0 + self.hit_squash * 0.06);
        // Leans with the throw: a slight roll in proportion to the horizontal speed while she flies.
        let holding = self.grab.as_ref().is_some_and(|g| g.state == GrabState::Hold);
        let leaping = self.grab.as_ref().is_some_and(|g| g.state == GrabState::Leap);
        let roll_target = if holding {
            (self.elapsed * 2.6).sin() * 0.14
        } else if (self.phys.active && self.phys.thrown) || leaping {
            -clamp(self.phys.vx / THROW_MAX, -1.0, 1.0) * 0.5
        } else {
            0.0
        };
        self.flight_roll = lerp(self.flight_roll, roll_target, 1.0_f64.min(dt * 10.0));
        rig.set_root(self.pos.x as f32, self.pos.y as f32, self.model_yaw as f32, self.flight_roll as f32, squash_xz as f32, squash_y as f32);
        self.rendered_pos = (self.pos.x, self.pos.y);

        self.apply_expressions(rig);
        self.update_look_at(rig);
        rig.set_skirt_falling(self.phys.active);
        if self.need_spring_reset {
            rig.reset_springs();
            self.need_spring_reset = false;
        }
        rig.update_vrm(dt.min(1.0 / 30.0) as f32);
    }

    /// The clip that plays now, or the pose worked out where there is none.
    fn step_clip(&mut self, walking: bool, dt: f64, rig: &mut dyn Rig) {
        let anim = self.desired_anim_name(walking);
        self.sync_animation_action(&anim, rig);
        for (name, time, scale) in std::mem::take(&mut self.rewinds) {
            if name == anim {
                rig.set_action_time(&name, time);
                rig.set_action_scale(&name, scale);
            }
        }

        if self.actions.contains(&anim) {
            rig.advance(dt as f32);
            // The idle variant never wraps: when its window is over, back to the normal idle.
            if self.idle_alt && anim == "m:idle2" {
                if let Some(d) = self.motion_defs.get("idle2") {
                    if rig.action_time(&anim) >= d.end {
                        self.idle_alt = false;
                    }
                }
            }
            // A held pose (finger heart): freeze on the last frame of its window until the hold is over.
            if let Some(m) = &self.motion {
                if m.name == anim && m.def.hold != 0.0 && rig.action_time(&anim) >= m.def.end {
                    rig.set_action_scale(&anim, 0.0);
                }
            }
        } else {
            self.apply_procedural_pose(&anim, rig);
        }
    }
}
