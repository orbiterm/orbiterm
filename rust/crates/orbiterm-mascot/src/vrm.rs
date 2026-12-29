//! A VRM 1.0 model read from its GLB: nodes, skins, meshes, MToon materials, the humanoid (with three-vrm's normalized rig),
//! expressions, look-at and spring bones. No GPU in here: `figure` turns it into a scene.

use crate::spring::{Settings, Springs};
use crate::tree::Tree;
use orbiterm_gpu::{Mat4, Quat, Vec3};
use std::collections::HashMap;

mod read;

/// Every VRM 1.0 humanoid bone with the bone it hangs from (three-vrm's VRMHumanBoneParentMap).
pub const BONES: &[(&str, Option<&str>)] = &[
    ("hips", None),
    ("spine", Some("hips")),
    ("chest", Some("spine")),
    ("upperChest", Some("chest")),
    ("neck", Some("upperChest")),
    ("head", Some("neck")),
    ("leftEye", Some("head")),
    ("rightEye", Some("head")),
    ("jaw", Some("head")),
    ("leftUpperLeg", Some("hips")),
    ("leftLowerLeg", Some("leftUpperLeg")),
    ("leftFoot", Some("leftLowerLeg")),
    ("leftToes", Some("leftFoot")),
    ("rightUpperLeg", Some("hips")),
    ("rightLowerLeg", Some("rightUpperLeg")),
    ("rightFoot", Some("rightLowerLeg")),
    ("rightToes", Some("rightFoot")),
    ("leftShoulder", Some("upperChest")),
    ("leftUpperArm", Some("leftShoulder")),
    ("leftLowerArm", Some("leftUpperArm")),
    ("leftHand", Some("leftLowerArm")),
    ("rightShoulder", Some("upperChest")),
    ("rightUpperArm", Some("rightShoulder")),
    ("rightLowerArm", Some("rightUpperArm")),
    ("rightHand", Some("rightLowerArm")),
    ("leftThumbMetacarpal", Some("leftHand")),
    ("leftThumbProximal", Some("leftThumbMetacarpal")),
    ("leftThumbDistal", Some("leftThumbProximal")),
    ("leftIndexProximal", Some("leftHand")),
    ("leftIndexIntermediate", Some("leftIndexProximal")),
    ("leftIndexDistal", Some("leftIndexIntermediate")),
    ("leftMiddleProximal", Some("leftHand")),
    ("leftMiddleIntermediate", Some("leftMiddleProximal")),
    ("leftMiddleDistal", Some("leftMiddleIntermediate")),
    ("leftRingProximal", Some("leftHand")),
    ("leftRingIntermediate", Some("leftRingProximal")),
    ("leftRingDistal", Some("leftRingIntermediate")),
    ("leftLittleProximal", Some("leftHand")),
    ("leftLittleIntermediate", Some("leftLittleProximal")),
    ("leftLittleDistal", Some("leftLittleIntermediate")),
    ("rightThumbMetacarpal", Some("rightHand")),
    ("rightThumbProximal", Some("rightThumbMetacarpal")),
    ("rightThumbDistal", Some("rightThumbProximal")),
    ("rightIndexProximal", Some("rightHand")),
    ("rightIndexIntermediate", Some("rightIndexProximal")),
    ("rightIndexDistal", Some("rightIndexIntermediate")),
    ("rightMiddleProximal", Some("rightHand")),
    ("rightMiddleIntermediate", Some("rightMiddleProximal")),
    ("rightMiddleDistal", Some("rightMiddleIntermediate")),
    ("rightRingProximal", Some("rightHand")),
    ("rightRingIntermediate", Some("rightRingProximal")),
    ("rightRingDistal", Some("rightRingIntermediate")),
    ("rightLittleProximal", Some("rightHand")),
    ("rightLittleIntermediate", Some("rightLittleProximal")),
    ("rightLittleDistal", Some("rightLittleIntermediate")),
];

fn parent_bone(name: &str) -> Option<&'static str> {
    BONES.iter().find(|(n, _)| *n == name).and_then(|(_, p)| *p)
}

/// A texture reference of a material: which image, which uv set, and three's uv matrix for it.
#[derive(Clone, Copy, Debug)]
pub struct TexRef {
    pub image: usize,
    pub uv_set: u32,
    /// Rows of the affine uv transform: `u' = a*u + b*v + c`, `v' = d*u + e*v + f`.
    pub xf: [f32; 6],
    pub scale: f32,
}

#[derive(Clone, Debug, Default)]
pub struct MToon {
    pub name: String,
    pub color: [f32; 3],
    pub opacity: f32,
    pub map: Option<TexRef>,
    pub normal: Option<TexRef>,
    pub normal_scale: f32,
    pub emissive: [f32; 3],
    pub emissive_map: Option<TexRef>,
    pub shade_color: [f32; 3],
    pub shade_map: Option<TexRef>,
    pub shift: f32,
    pub shift_map: Option<TexRef>,
    pub toony: f32,
    pub matcap_factor: [f32; 3],
    pub matcap: Option<TexRef>,
    pub rim_color: [f32; 3],
    pub rim_map: Option<TexRef>,
    pub rim_fresnel_power: f32,
    pub rim_lift: f32,
    pub outline_mode: String,
    pub outline_width: f32,
    pub outline_map: Option<TexRef>,
    pub outline_color: [f32; 3],
    pub outline_mix: f32,
    pub blend: bool,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub z_write: bool,
    pub render_order: i32,
}

pub struct Prim {
    /// The tree node of the mesh (its morph weights are the node's).
    pub node: usize,
    pub skin: usize,
    pub material: usize,
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub uvs: Vec<f32>,
    pub joints: Vec<f32>,
    pub weights: Vec<f32>,
    pub indices: Vec<u32>,
    pub morphs: Vec<(Vec<f32>, Vec<f32>)>,
}

pub struct Skin {
    /// Tree nodes.
    pub joints: Vec<usize>,
    pub inverse_bind: Vec<Mat4>,
}

pub struct Expression {
    pub name: String,
    pub weight: f32,
    pub binary: bool,
    pub override_blink: Override,
    pub override_look: Override,
    pub override_mouth: Override,
    /// (tree node of the mesh, morph index, weight)
    pub binds: Vec<(usize, usize, f32)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Override {
    None,
    Block,
    Blend,
}

impl Expression {
    fn output(&self) -> f32 {
        if self.binary { if self.weight > 0.5 { 1.0 } else { 0.0 } } else { self.weight }
    }
    fn amount(&self, o: Override) -> f32 {
        match o {
            Override::Block => (self.output() > 0.0) as u8 as f32,
            Override::Blend => self.output(),
            Override::None => 0.0,
        }
    }
}

#[derive(Clone, Copy)]
struct RangeMap {
    input_max: f32,
    output_scale: f32,
}

impl RangeMap {
    fn map(&self, v: f32) -> f32 {
        self.output_scale * (v / self.input_max).clamp(0.0, 1.0)
    }
}

pub struct LookAt {
    offset: Vec3,
    horizontal_inner: RangeMap,
    horizontal_outer: RangeMap,
    vertical_down: RangeMap,
    vertical_up: RangeMap,
    rest_head_quat: Quat,
    left_eye: Option<EyeRest>,
    right_eye: Option<EyeRest>,
    pub target: Vec3,
}

struct EyeRest {
    raw: usize,
    norm: usize,
    rest_quat: Quat,
    rest_parent_world: Quat,
}

pub struct Humanoid {
    pub raw: HashMap<&'static str, usize>,
    pub norm: HashMap<&'static str, usize>,
    parent_world_rot: HashMap<&'static str, Quat>,
    bone_rot: HashMap<&'static str, Quat>,
}

pub struct Model {
    pub tree: Tree,
    /// The group `modelRoot` of the page: everything is moved with it.
    pub root: usize,
    /// three's `vrm.scene`.
    pub scene: usize,
    pub prims: Vec<Prim>,
    pub skins: Vec<Skin>,
    pub materials: Vec<MToon>,
    /// The model's pictures as they are in the file (png, jpeg): they are decoded one at a time, when they are drawn.
    pub images: Vec<Option<Vec<u8>>>,
    pub humanoid: Humanoid,
    pub expressions: Vec<Expression>,
    /// Morph influences by mesh node.
    pub morph: HashMap<usize, Vec<f32>>,
    pub look: LookAt,
    pub springs: Springs,
    /// Joints whose bone is named like a skirt or an apron, with the settings they started with.
    pub skirt: Vec<(usize, Settings)>,
    /// Each mesh's box at rest in its own space (three keeps the first one it works out), for the hit rectangle.
    pub mesh_boxes: Vec<(usize, Vec3, Vec3)>,
    pub hips_rest_y: f32,
    pub head_crown_offset: f32,
    pub meters_height: f32,
}

impl Model {
    pub fn expression_mut(&mut self, name: &str) -> Option<&mut Expression> {
        self.expressions.iter_mut().find(|e| e.name == name)
    }

    /// `expressionManager.update()`.
    pub fn update_expressions(&mut self) {
        let (mut blink, mut look, mut mouth) = (1.0f32, 1.0f32, 1.0f32);
        for e in &self.expressions {
            blink -= e.amount(e.override_blink);
            look -= e.amount(e.override_look);
            mouth -= e.amount(e.override_mouth);
        }
        let (blink, look, mouth) = (blink.max(0.0), look.max(0.0), mouth.max(0.0));
        for e in &self.expressions {
            for (node, index, _) in &e.binds {
                if let Some(v) = self.morph.get_mut(node).and_then(|m| m.get_mut(*index)) {
                    *v = 0.0;
                }
            }
        }
        for e in &self.expressions {
            let mut mult = 1.0;
            if matches!(e.name.as_str(), "blink" | "blinkLeft" | "blinkRight") {
                mult *= blink;
            }
            if matches!(e.name.as_str(), "lookLeft" | "lookRight" | "lookUp" | "lookDown") {
                mult *= look;
            }
            if matches!(e.name.as_str(), "aa" | "ee" | "ih" | "oh" | "ou") {
                mult *= mouth;
            }
            let mut w = e.output() * mult;
            if e.binary && w < 1.0 {
                w = 0.0;
            }
            for (node, index, weight) in &e.binds {
                if let Some(v) = self.morph.get_mut(node).and_then(|m| m.get_mut(*index)) {
                    *v += weight * w;
                }
            }
        }
    }

    /// `vrm.update(dt)`: the normalized rig into the real bones, the eyes, the expressions, the spring bones.
    pub fn update(&mut self, dt: f32) {
        self.humanoid.update(&mut self.tree);
        self.look.update(&self.humanoid, &mut self.tree);
        self.update_expressions();
        self.springs.update(&mut self.tree, dt);
    }

    pub fn reset_springs(&mut self) {
        self.tree.update_all();
        self.springs.reset(&mut self.tree);
    }
}

impl Humanoid {
    fn build(tree: &mut Tree, scene: usize, raw: HashMap<&'static str, usize>) -> Humanoid {
        let mut world_pos = HashMap::new();
        let mut bone_rot = HashMap::new();
        let mut parent_world_rot = HashMap::new();
        for (name, _) in BONES {
            let Some(&n) = raw.get(name) else { continue };
            tree.update_chain(n);
            world_pos.insert(*name, tree.world_position(n));
            bone_rot.insert(*name, tree.nodes[n].rot);
            let pw = tree.nodes[n].parent.map_or(Quat::IDENTITY, |p| tree.world_quat(p));
            parent_world_rot.insert(*name, pw);
        }
        let rig_root = tree.add("VRMHumanoidRig", Some(scene), Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
        let mut norm: HashMap<&'static str, usize> = HashMap::new();
        for (name, _) in BONES {
            let Some(&n) = raw.get(name) else { continue };
            let mut cur = *name;
            let mut parent_pos = None;
            let mut parent_node = rig_root;
            while parent_pos.is_none() {
                match parent_bone(cur) {
                    Some(p) => {
                        cur = p;
                        parent_pos = world_pos.get(p).copied();
                        if parent_pos.is_some() {
                            parent_node = norm[p];
                        }
                    }
                    None => break,
                }
            }
            let mut pos = world_pos[name];
            if let Some(pp) = parent_pos {
                pos -= pp;
            }
            let node_name = format!("Normalized_{}", tree.nodes[n].name);
            let id = tree.add(&node_name, Some(parent_node), pos, Quat::IDENTITY, Vec3::ONE);
            norm.insert(name, id);
        }
        tree.update_all();
        Humanoid { raw, norm, parent_world_rot, bone_rot }
    }

    /// `humanoid.update()`: what the animation did to the normalized bones goes to the real ones.
    pub fn update(&self, tree: &mut Tree) {
        for (name, _) in BONES {
            let (Some(&raw), Some(&norm)) = (self.raw.get(name), self.norm.get(name)) else { continue };
            let pw = self.parent_world_rot[name];
            let rot = pw.inverse() * (tree.nodes[norm].rot * pw) * self.bone_rot[name];
            tree.nodes[raw].rot = rot;
            if *name == "hips" {
                tree.update_chain(norm);
                let world = tree.world_position(norm);
                if let Some(parent) = tree.nodes[raw].parent {
                    tree.update_chain(parent);
                    tree.nodes[raw].pos = tree.nodes[parent].world.inverse().transform_point3(world);
                }
            }
        }
    }
}

impl LookAt {
    fn azimuth_altitude(v: Vec3) -> (f32, f32) {
        ((-v.z).atan2(v.x), v.y.atan2((v.x * v.x + v.z * v.z).sqrt()))
    }

    fn sanitize(angle: f32) -> f32 {
        let turn = (angle / 2.0 / std::f32::consts::PI).round();
        angle - 2.0 * std::f32::consts::PI * turn
    }

    /// `lookAt.update()`: the eyes turn to the target, read from the head's world matrix as it stands (not freshly worked out).
    pub fn update(&mut self, h: &Humanoid, tree: &mut Tree) {
        let Some(&head) = h.raw.get("head") else { return };
        let head_world = tree.nodes[head].world;
        let head_quat = tree.world_quat(head);
        let diff_inv = self.rest_head_quat * head_quat.inverse();
        let head_pos = head_world.transform_point3(self.offset);
        let dir = (diff_inv * (self.target - head_pos)).normalize_or_zero();
        let (az_from, alt_from) = Self::azimuth_altitude(Vec3::Z);
        let (az_to, alt_to) = Self::azimuth_altitude(dir);
        let yaw = (Self::sanitize(az_to - az_from)).to_degrees();
        let pitch = (Self::sanitize(alt_from - alt_to)).to_degrees();
        let pitch_x = if pitch < 0.0 { -self.vertical_down.map(-pitch) } else { self.vertical_up.map(pitch) }.to_radians();
        for (eye, left) in [(&self.left_eye, true), (&self.right_eye, false)] {
            let Some(e) = eye else { continue };
            let y = if yaw < 0.0 {
                -(if left { self.horizontal_inner } else { self.horizontal_outer }).map(-yaw)
            } else {
                (if left { self.horizontal_outer } else { self.horizontal_inner }).map(yaw)
            }
            .to_radians();
            let q = Quat::from_euler(glam_yxz(), y, pitch_x, 0.0);
            tree.nodes[e.norm].rot = q;
            tree.nodes[e.raw].rot = e.rest_parent_world.inverse() * (q * e.rest_parent_world) * e.rest_quat;
        }
    }
}

fn glam_yxz() -> orbiterm_gpu::glam::EulerRot {
    orbiterm_gpu::glam::EulerRot::YXZ
}
