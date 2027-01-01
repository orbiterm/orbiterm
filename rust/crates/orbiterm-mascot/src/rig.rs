//! What her behaviour (`brain`) asks of the figure on the screen (`figure`), in the page's pixels and the model's metres.

/// A VRMA motion's window, as `MOTIONS` of the page says it (end already clipped to the clip's length).
#[derive(Clone, Copy, Debug, Default)]
pub struct MotionDef {
    pub start: f32,
    pub end: f32,
    pub rate: Option<f32>,
    pub hold: f32,
    pub looped: bool,
    pub idle: bool,
}

/// Page pixels of the head: x of the bone, y of the hair crown, y of half way down to the bone.
#[derive(Clone, Copy, Debug)]
pub struct HeadPts {
    pub x: f32,
    pub top_y: f32,
    pub center_y: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct HitRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// The figure. All times in seconds, all "page" positions in page pixels with y down.
pub trait Rig {
    /// Whether the clip `name` (`idle`, `walk`, ..., `m:<motion key>`) exists.
    fn has_action(&self, name: &str) -> bool;
    fn motion_def(&self, key: &str) -> Option<MotionDef>;
    /// `syncAnimationAction`: crossfade from the clip that plays to `name` (None: no clip, stop all). `fade_out` is how long the old
    /// one takes to leave; the new one fades in over `fade_in`, restarts, and starts at `start` seconds at speed `rate`.
    fn switch_action(&mut self, name: Option<&str>, fade_in: f32, fade_out: f32, start: f32, rate: f32);
    fn action_time(&self, name: &str) -> f32;
    fn set_action_time(&mut self, name: &str, t: f32);
    fn set_action_scale(&mut self, name: &str, s: f32);
    /// `updateFadingOut(dt)` and `mixer.update(dt)`: the clips move on.
    fn advance(&mut self, dt: f32);
    /// The procedural fallback pose: euler XYZ of a humanoid bone, and the hips height.
    fn set_bone_euler(&mut self, bone: &str, x: f32, y: f32, z: f32);
    fn set_hips_y(&mut self, y: f32);
    fn hips_rest_y(&self) -> f32;
    fn is_vrm0(&self) -> bool;
    /// `vrm.expressionManager.setValue(name, v)` (unknown names are ignored).
    fn set_expression(&mut self, name: &str, v: f32);
    /// The look-at target, in metres of the scene.
    fn set_look_target(&mut self, x: f32, y: f32, z: f32);
    fn metres_per_px(&self) -> f32;
    /// `updateSkirtSprings(falling)`.
    fn set_skirt_falling(&mut self, falling: bool);
    fn reset_springs(&mut self);
    /// `modelRoot.position/rotation/scale`: `x`,`y` in page px (feet), the yaw and roll in radians, the squash.
    fn set_root(&mut self, x: f32, y: f32, yaw: f32, roll: f32, scale_xz: f32, scale_y: f32);
    /// `vrm.update(dt)`: expressions, look-at, spring bones.
    fn update_vrm(&mut self, dt: f32);
    /// Where the head and the right hand are on the page now (None before she is loaded); the hit rectangle too.
    fn head_points(&mut self) -> Option<HeadPts>;
    fn hand_point(&mut self) -> Option<(f32, f32)>;
    fn hit_rect(&mut self) -> Option<HitRect>;
    /// How large the bubble with this text is on the page, in px.
    fn bubble_size(&self, text: &str) -> (f32, f32);
}
