//! The figure: her model, her clips and the root transform, answering the brain's `Rig`. No GPU here; `draw` puts it on screen.

use crate::anim::{Mixer, Pose, Target};
use crate::clips;
use crate::rig::{HeadPts, HitRect, MotionDef, Rig};
use crate::vrm::Model;
use anyhow::{Context, Result};
use orbiterm_gpu::{Mat4, Quat, Vec3};
use std::collections::{HashMap, HashSet};

/// The page's size in px of her height.
pub const TARGET_HEIGHT: f32 = 240.0;

/// The Mixamo clips the page loads and the ones that play once.
const FBX_NAMES: &[&str] = &["idle", "walk", "jump", "fall", "land", "sit", "point", "press", "sleep", "surprised", "cheer", "wave"];
const ONE_SHOT: &[&str] = &["jump", "land", "wave", "press"];

/// The VRMA motions: key, whether it loops, the window of the clip that plays, speed and hold (the page's MOTIONS table).
pub const MOTIONS: &[(&str, MotionDef)] = &[
    ("greet", MotionDef { start: 0.0, end: 7.2, rate: None, hold: 0.0, looped: false, idle: false }),
    ("hello", MotionDef { start: 8.1, end: 11.2, rate: None, hold: 0.0, looped: false, idle: false }),
    ("idle2", MotionDef { start: 2.5, end: 18.0, rate: None, hold: 0.0, looped: true, idle: true }),
    ("spin", MotionDef { start: 2.2, end: 5.5, rate: None, hold: 0.0, looped: false, idle: false }),
    ("fidget1", MotionDef { start: 2.0, end: 6.0, rate: None, hold: 0.0, looped: false, idle: false }),
    ("fidget2", MotionDef { start: 0.0, end: 5.0, rate: None, hold: 0.0, looped: false, idle: false }),
    ("wave2", MotionDef { start: 0.3, end: 3.3, rate: None, hold: 0.0, looped: false, idle: false }),
    ("pose", MotionDef { start: 0.3, end: 3.4, rate: None, hold: 0.0, looped: false, idle: false }),
    ("wink", MotionDef { start: 0.0, end: 2.5, rate: None, hold: 0.0, looped: false, idle: false }),
    ("kiss", MotionDef { start: 0.0, end: 3.5, rate: None, hold: 0.0, looped: false, idle: false }),
    ("walk2", MotionDef { start: 0.0, end: 0.0, rate: Some(2.2), hold: 0.0, looped: true, idle: false }),
    ("heart", MotionDef { start: 0.0, end: 0.25, rate: None, hold: 0.8, looped: false, idle: false }),
];

struct Skirt {
    joint: usize,
    stiffness: f32,
    gravity: f32,
    drag: f32,
}

pub struct Figure {
    pub model: Model,
    mixer: Mixer,
    actions: HashMap<String, usize>,
    defs: HashMap<String, MotionDef>,
    active: Option<usize>,
    orig: HashMap<Target, [f32; 4]>,
    driven: HashSet<Target>,
    skirt: Vec<Skirt>,
    mpp: f32,
    page: (f32, f32),
    x: f32,
    y: f32,
    rot: (f32, f32),
    scale: (f32, f32),
    /// Width and height of a text in the bubble, given by the host once it can measure.
    measure: Option<Box<dyn Fn(&str) -> (f32, f32) + Send>>,
}

impl Figure {
    /// Reads the pack's entries (`model`, `fbx:*`, VRMA by key) and builds her; `model` bytes are the GLB.
    pub fn new(pak: &HashMap<String, Vec<u8>>) -> Result<Figure> {
        let mut model = Model::load(pak.get("model").context("no model in the pack")?)?;
        // Her size on the page: 240 px is her whole height.
        let mpp = model.meters_height / TARGET_HEIGHT;
        model.tree.update_all();
        let mut mixer = Mixer::default();
        let mut actions = HashMap::new();
        for name in FBX_NAMES {
            let Some(bytes) = pak.get(&format!("fbx:{name}")) else { continue };
            let asset = match clips::parse_fbx(bytes) {
                Ok(a) => a,
                Err(e) => {
                    tracing::warn!("mascot: clip {name} failed: {e}");
                    continue;
                }
            };
            if let Some(clip) = clips::from_fbx(&asset, &model, name) {
                let a = mixer.add_clip(clip, !ONE_SHOT.contains(name));
                actions.insert((*name).to_owned(), a);
            }
        }
        let mut defs = HashMap::new();
        for (key, spec) in MOTIONS {
            let Some(bytes) = pak.get(*key) else { continue };
            let clip = match clips::from_vrma(&patch_spec(bytes), &model) {
                Ok(Some(c)) => c,
                Ok(None) => continue,
                Err(e) => {
                    tracing::warn!("mascot: motion {key} failed: {e}");
                    continue;
                }
            };
            let mut def = *spec;
            if !def.looped {
                def.start = def.start.clamp(0.0, clip.duration);
                def.end = def.end.clamp(def.start, clip.duration);
            }
            let a = mixer.add_clip(clip, def.looped);
            actions.insert(format!("m:{key}"), a);
            defs.insert((*key).to_owned(), def);
        }
        let skirt = model
            .skirt
            .iter()
            .map(|(bone, s)| {
                let joint = model.springs.joints.iter().position(|j| j.bone == *bone).unwrap_or(0);
                Skirt { joint, stiffness: s.stiffness, gravity: s.gravity_power, drag: s.drag_force }
            })
            .collect();
        Ok(Figure {
            model,
            mixer,
            actions,
            defs,
            active: None,
            orig: HashMap::new(),
            driven: HashSet::new(),
            skirt,
            mpp,
            page: (800.0, 600.0),
            x: 0.0,
            y: 0.0,
            rot: (0.0, 0.0),
            scale: (1.0, 1.0),
            measure: None,
        })
    }

    pub fn set_page(&mut self, w: f32, h: f32) {
        self.page = (w.max(1.0), h.max(1.0));
    }

    pub fn page(&self) -> (f32, f32) {
        self.page
    }

    pub fn set_measure(&mut self, f: impl Fn(&str) -> (f32, f32) + Send + 'static) {
        self.measure = Some(Box::new(f));
    }

    fn read(&self, t: Target) -> [f32; 4] {
        match t {
            Target::Rotation(n) => {
                let q = self.model.tree.nodes[n].rot;
                [q.x, q.y, q.z, q.w]
            }
            Target::Position(n) => {
                let p = self.model.tree.nodes[n].pos;
                [p.x, p.y, p.z, 0.0]
            }
            Target::Weight(i) => [self.model.expressions[i].weight, 0.0, 0.0, 0.0],
        }
    }

    fn write(&mut self, t: Target, v: [f32; 4]) {
        match t {
            Target::Rotation(n) => self.model.tree.nodes[n].rot = Quat::from_xyzw(v[0], v[1], v[2], v[3]),
            Target::Position(n) => self.model.tree.nodes[n].pos = Vec3::new(v[0], v[1], v[2]),
            Target::Weight(i) => self.model.expressions[i].weight = v[0],
        }
    }

    /// What the mixer wrote goes onto the nodes; a property nothing drives any more goes back to what it was.
    fn apply(&mut self, pose: Pose) {
        let mut now: HashSet<Target> = HashSet::new();
        let mut put = |me: &mut Figure, t: Target, v: [f32; 4]| {
            if !me.driven.contains(&t) {
                let o = me.read(t);
                me.orig.insert(t, o);
            }
            me.write(t, v);
            now.insert(t);
        };
        for (n, q) in pose.rotations {
            put(self, Target::Rotation(n), [q.x, q.y, q.z, q.w]);
        }
        for (n, p) in pose.positions {
            put(self, Target::Position(n), [p.x, p.y, p.z, 0.0]);
        }
        for (i, w) in pose.weights {
            put(self, Target::Weight(i), [w, 0.0, 0.0, 0.0]);
        }
        let gone: Vec<Target> = self.driven.iter().filter(|t| !now.contains(t)).copied().collect();
        for t in gone {
            if let Some(o) = self.orig.get(&t).copied() {
                self.write(t, o);
            }
        }
        self.driven = now;
    }

    fn project(&self, p: Vec3) -> (f32, f32) {
        (p.x / self.mpp, -p.y / self.mpp)
    }

    fn norm_world(&mut self, bone: &str) -> Option<Vec3> {
        let n = *self.model.humanoid.norm.get(bone)?;
        self.model.tree.update_all();
        Some(self.model.tree.world_position(n))
    }

    pub fn meters_per_px(&self) -> f32 {
        self.mpp
    }

    /// The root's world matrix, as the page sets it up.
    pub fn root_matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::new(self.scale.0, self.scale.1, self.scale.0),
            Quat::from_euler(orbiterm_gpu::glam::EulerRot::XYZ, 0.0, self.rot.0, self.rot.1),
            Vec3::new(self.x * self.mpp, -self.y * self.mpp, 0.0),
        )
    }
}

/// Some VRMA files lack `specVersion`; nothing here depends on it, so the bytes stay as they are.
fn patch_spec(bytes: &[u8]) -> Vec<u8> {
    bytes.to_vec()
}

impl Rig for Figure {
    fn has_action(&self, name: &str) -> bool {
        self.actions.contains_key(name)
    }

    fn motion_def(&self, key: &str) -> Option<MotionDef> {
        self.defs.get(key).copied()
    }

    fn switch_action(&mut self, name: Option<&str>, fade_in: f32, fade_out: f32, start: f32, rate: f32) {
        let next = name.and_then(|n| self.actions.get(n).copied());
        if let Some(prev) = self.active {
            if Some(prev) != next {
                self.mixer.fade_out(prev, fade_out);
            }
        }
        match next {
            Some(a) => self.mixer.play(a, fade_in, start, rate),
            None => self.mixer.stop_all(),
        }
        self.active = next;
    }

    fn action_time(&self, name: &str) -> f32 {
        self.actions.get(name).map_or(0.0, |a| self.mixer.actions[*a].time)
    }

    fn set_action_time(&mut self, name: &str, t: f32) {
        if let Some(a) = self.actions.get(name).copied() {
            self.mixer.actions[a].time = t;
        }
    }

    fn set_action_scale(&mut self, name: &str, s: f32) {
        if let Some(a) = self.actions.get(name).copied() {
            self.mixer.actions[a].rate = s;
        }
    }

    fn advance(&mut self, dt: f32) {
        self.mixer.advance(dt);
        let orig = self.orig.clone();
        let pose = self.mixer.pose(&|t| orig.get(&t).copied().unwrap_or([0.0, 0.0, 0.0, 1.0]));
        self.apply(pose);
    }

    fn set_bone_euler(&mut self, bone: &str, x: f32, y: f32, z: f32) {
        if let Some(n) = self.model.humanoid.norm.get(bone) {
            self.model.tree.nodes[*n].rot = Quat::from_euler(orbiterm_gpu::glam::EulerRot::XYZ, x, y, z);
        }
    }

    fn set_hips_y(&mut self, y: f32) {
        if let Some(n) = self.model.humanoid.norm.get("hips") {
            self.model.tree.nodes[*n].pos.y = y;
        }
    }

    fn hips_rest_y(&self) -> f32 {
        self.model.hips_rest_y
    }

    fn is_vrm0(&self) -> bool {
        false
    }

    fn set_expression(&mut self, name: &str, v: f32) {
        if let Some(e) = self.model.expression_mut(name) {
            e.weight = v.clamp(0.0, 1.0);
        }
    }

    fn set_look_target(&mut self, x: f32, y: f32, z: f32) {
        self.model.look.target = Vec3::new(x, y, z);
    }

    fn metres_per_px(&self) -> f32 {
        self.mpp
    }

    fn set_skirt_falling(&mut self, falling: bool) {
        // (stiffness factor, stiffness floor, gravity floor, drag floor)
        let (mult, floor, gravity, drag) = if falling { (2.6, 1.6, 0.4, 0.65) } else { (1.8, 1.1, 0.35, 0.4) };
        for s in &self.skirt {
            let j = &mut self.model.springs.joints[s.joint].settings;
            j.stiffness = (s.stiffness * mult).max(floor);
            j.gravity_power = s.gravity.max(gravity);
            j.drag_force = s.drag.max(drag);
        }
    }

    fn reset_springs(&mut self) {
        self.model.reset_springs();
    }

    fn set_root(&mut self, x: f32, y: f32, yaw: f32, roll: f32, scale_xz: f32, scale_y: f32) {
        self.x = x;
        self.y = y;
        self.rot = (yaw, roll);
        self.scale = (scale_xz, scale_y);
        let root = self.model.root;
        let n = &mut self.model.tree.nodes[root];
        n.pos = Vec3::new(x * self.mpp, -y * self.mpp, 0.0);
        n.rot = Quat::from_euler(orbiterm_gpu::glam::EulerRot::XYZ, 0.0, yaw, roll);
        n.scale = Vec3::new(scale_xz, scale_y, scale_xz);
    }

    fn update_vrm(&mut self, dt: f32) {
        self.model.update(dt);
    }

    fn head_points(&mut self) -> Option<HeadPts> {
        let head = self.norm_world("head")?;
        let sy = self.scale.1;
        let crown = self.model.head_crown_offset;
        let top = self.project(Vec3::new(head.x, head.y + crown * sy, head.z));
        let center = self.project(Vec3::new(head.x, head.y + crown / 2.0 * sy, head.z));
        (top.0.is_finite() && top.1.is_finite()).then_some(HeadPts { x: top.0, top_y: top.1, center_y: center.1 })
    }

    fn hand_point(&mut self) -> Option<(f32, f32)> {
        let p = self.norm_world("rightHand")?;
        let (x, y) = self.project(p);
        (x.is_finite() && y.is_finite()).then_some((x, y))
    }

    fn hit_rect(&mut self) -> Option<HitRect> {
        let (w, h) = self.page;
        let fallback = HitRect { x: (self.x - 68.0).round(), y: (self.y - TARGET_HEIGHT - 16.0).round(), w: 136.0, h: TARGET_HEIGHT + 16.0 };
        self.model.tree.update_all();
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let mut any = false;
        for (node, lo, hi) in &self.model.mesh_boxes {
            if lo.x > hi.x {
                continue;
            }
            let m = self.model.tree.nodes[*node].world;
            for i in 0..8 {
                let c = Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
                let (sx, sy) = self.project(m.transform_point3(c));
                min_x = min_x.min(sx);
                max_x = max_x.max(sx);
                min_y = min_y.min(sy);
                max_y = max_y.max(sy);
                any = true;
            }
        }
        if !any {
            return Some(fallback);
        }
        let pad = 8.0;
        let rx = (min_x - pad).clamp(0.0, w).round();
        let ry = (min_y - pad).clamp(0.0, h).round();
        let rx2 = (max_x + pad).clamp(0.0, w).round();
        let ry2 = (max_y + pad).clamp(0.0, h).round();
        Some(HitRect { x: rx, y: ry, w: (rx2 - rx).max(48.0), h: (ry2 - ry).max(48.0) })
    }

    fn bubble_size(&self, text: &str) -> (f32, f32) {
        if let Some(f) = &self.measure {
            return f(text);
        }
        // About 6.6 px a letter at 12 px semibold; the box adds padding 10 and 6, border 1, and wraps at 240.
        let inner = (text.chars().count() as f32 * 6.6).max(1.0);
        let max_inner = 240.0 - 22.0;
        let lines = (inner / max_inner).ceil().max(1.0);
        let w = if lines > 1.0 { 240.0 } else { inner + 22.0 };
        (w.round(), (lines * 16.0 + 14.0).round())
    }
}
