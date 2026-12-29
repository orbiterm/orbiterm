//! The camera from outside: flights, zoom, shaking, and what keeps the map awake.
use super::*;

impl World {
    pub fn fly_camera(&mut self, now: f64, target: Vec3, pos: Vec3, ms: f64) {
        self.flight = Some(Flight::new(now, ms, &self.cam, target, pos));
        self.poke(now, ms);
    }
    pub fn reset_view(&mut self, now: f64) {
        let p = Cam::view_at(self.cam.fit, k::POLAR, 0.0);
        self.fly_camera(now, Vec3::ZERO, p, 1100.0);
    }
    pub(super) fn intro(&mut self, now: f64) {
        self.cam.pos = Cam::view_at(self.cam.fit * 2.4, 0.5, -0.9);
        self.cam.target = Vec3::ZERO;
        let p = Cam::view_at(self.cam.fit, k::POLAR, 0.0);
        self.fly_camera(now, Vec3::ZERO, p, 2600.0);
    }
    /// A jump by the minimap: the view moves over the ground (the point is clamped to 700 units).
    pub fn jump_to(&mut self, wx: f32, wz: f32, now: f64) {
        let len = wx.hypot(wz);
        let kk = if len > 700.0 { 700.0 / len } else { 1.0 };
        let d = Vec3::new(wx * kk, 0.0, wz * kk) - self.cam.target;
        self.cam.target += d;
        self.cam.pos += d;
        self.flight = None;
        self.poke(now, 1500.0);
    }
    /// The zoom buttons.
    pub fn zoom_by(&mut self, factor: f32, now: f64) {
        let off = self.cam.pos - self.cam.target;
        let off = off.normalize() * clamp(off.length() * factor, MIN_DIST, MAX_DIST);
        let (t, p) = (self.cam.target, self.cam.target + off);
        self.fly_camera(now, t, p, 420.0);
    }
    /// A step of a trackpad's pinch: `by` is how much larger things get (0.1: 10 %).
    pub fn pinch(&mut self, by: f32, now: f64) {
        self.note_input(now, false);
        self.flight = None;
        let off = self.cam.pos - self.cam.target;
        let to = clamp(off.length() / (1.0 + by).max(0.1), MIN_DIST, MAX_DIST);
        self.cam.pos = self.cam.target + off.normalize_or(Vec3::Z) * to;
        self.poke(now, 1500.0);
    }
    pub fn shake_camera(&mut self, now: f64, amp: f32, ms: f64) {
        self.shake.start(now, amp, ms);
    }
    /// A touch of the user's, anywhere: the idle camera gives the view back.
    pub fn note_input(&mut self, now: f64, pointer_move: bool) {
        self.last_input = now;
        let Some(c) = &self.cine else { return };
        // The alarm's shot isn't given up for a mouse going by.
        if c.alarm && pointer_move {
            return;
        }
        self.cine = None;
        self.reset_view(now);
    }
    /// The app's word on the last input anywhere on the computer (seconds ago).
    pub fn system_idle(&mut self, sec: f64, now: f64) {
        let at = now - sec * 1000.0;
        if at > self.last_input {
            self.last_input = at;
        }
        if self.cine.as_ref().is_some_and(|c| !c.alarm) && sec < 3.0 {
            self.note_input(now, false);
        }
    }
    pub fn set_cinematic(&mut self, on: bool, now: f64) {
        self.cine_on = on;
        if !on && self.cine.is_some() {
            self.note_input(now, false);
        }
    }
    pub fn activity(&mut self, visible: bool, focused: bool, covered: bool, now: f64) {
        self.act.visible = visible;
        self.act.focused = focused;
        self.act.covered = covered;
        if visible {
            if let Some(k) = self.pending_follow.clone() {
                self.follow_box(&k, now);
            }
        }
    }
    pub fn power(&mut self, saver: bool, now: f64) {
        self.act.saver = saver;
        if saver && self.cine.as_ref().is_some_and(|c| !c.alarm) {
            self.cine = None;
            self.reset_view(now);
        }
    }
}
