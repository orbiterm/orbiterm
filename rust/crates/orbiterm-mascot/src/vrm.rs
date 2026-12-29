//! A VRM 1.0 model read from its GLB: nodes, skins, meshes, MToon materials, the humanoid (with three-vrm's normalized rig),
//! expressions, look-at and spring bones. No GPU in here: `figure` turns it into a scene.

use crate::gltf::{Glb, node_trs};
use crate::spring::{Collider, Settings, Shape, Springs};
use crate::tree::Tree;
use anyhow::{Context, Result, bail};
use orbiterm_gpu::{Mat4, Quat, Vec3};
use serde_json::Value;
use std::collections::HashMap;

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

fn arr3(v: Option<&Value>, d: [f32; 3]) -> [f32; 3] {
    let Some(a) = v.and_then(Value::as_array) else { return d };
    if a.len() < 3 {
        return d;
    }
    [a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32, a[2].as_f64().unwrap_or(0.0) as f32]
}

fn num(v: Option<&Value>, d: f32) -> f32 {
    v.and_then(Value::as_f64).map_or(d, |n| n as f32)
}

fn vec3(v: Option<&Value>, d: Vec3) -> Vec3 {
    let a = arr3(v, d.to_array());
    Vec3::from_array(a)
}

/// three's `setUvTransform(offset, repeat, rotation, centre)` as rows of an affine transform.
fn uv_transform(ox: f32, oy: f32, sx: f32, sy: f32, rot: f32) -> [f32; 6] {
    let (c, s) = (rot.cos(), rot.sin());
    [sx * c, sx * s, -sx * (c * 0.0 + s * 0.0) + 0.0 + ox, -sy * s, sy * c, -sy * (-s * 0.0 + c * 0.0) + 0.0 + oy]
}

fn tex_ref(glb: &Glb, v: Option<&Value>, scale_key: &str) -> Option<TexRef> {
    let v = v?;
    let index = v.get("index")?.as_u64()? as usize;
    let image = glb.array("textures").get(index)?.get("source")?.as_u64()? as usize;
    let tt = v.get("extensions").and_then(|e| e.get("KHR_texture_transform"));
    let (mut ox, mut oy, mut sx, mut sy, mut rot) = (0.0, 0.0, 1.0, 1.0, 0.0);
    let mut uv_set = v.get("texCoord").and_then(Value::as_u64).unwrap_or(0) as u32;
    if let Some(t) = tt {
        let o = arr2(t.get("offset"), [0.0, 0.0]);
        let s = arr2(t.get("scale"), [1.0, 1.0]);
        (ox, oy, sx, sy) = (o[0], o[1], s[0], s[1]);
        rot = num(t.get("rotation"), 0.0);
        if let Some(tc) = t.get("texCoord").and_then(Value::as_u64) {
            uv_set = tc as u32;
        }
    }
    Some(TexRef { image, uv_set, xf: uv_transform(ox, oy, sx, sy, rot), scale: num(v.get(scale_key), 1.0) })
}

fn arr2(v: Option<&Value>, d: [f32; 2]) -> [f32; 2] {
    let Some(a) = v.and_then(Value::as_array) else { return d };
    if a.len() < 2 {
        return d;
    }
    [a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32]
}

fn read_material(glb: &Glb, m: &Value) -> MToon {
    let mt = m.get("extensions").and_then(|e| e.get("VRMC_materials_mtoon"));
    let get = |k: &str| mt.and_then(|e| e.get(k));
    let pbr = m.get("pbrMetallicRoughness");
    let base = pbr.and_then(|p| p.get("baseColorFactor")).and_then(Value::as_array);
    let bf = |i: usize| base.and_then(|a| a.get(i)).and_then(Value::as_f64).map_or(1.0, |n| n as f32);
    let mode = m.get("alphaMode").and_then(Value::as_str).unwrap_or("OPAQUE");
    let z_write = get("transparentWithZWrite").and_then(Value::as_bool).unwrap_or(false);
    MToon {
        name: m.get("name").and_then(Value::as_str).unwrap_or("").to_owned(),
        color: [bf(0), bf(1), bf(2)],
        opacity: bf(3),
        map: tex_ref(glb, pbr.and_then(|p| p.get("baseColorTexture")), "scale"),
        normal: tex_ref(glb, m.get("normalTexture"), "scale"),
        normal_scale: num(m.get("normalTexture").and_then(|n| n.get("scale")), 1.0),
        emissive: arr3(m.get("emissiveFactor"), [0.0; 3]),
        emissive_map: tex_ref(glb, m.get("emissiveTexture"), "scale"),
        shade_color: arr3(get("shadeColorFactor"), [0.0; 3]),
        shade_map: tex_ref(glb, get("shadeMultiplyTexture"), "scale"),
        shift: num(get("shadingShiftFactor"), 0.0),
        shift_map: tex_ref(glb, get("shadingShiftTexture"), "scale"),
        toony: num(get("shadingToonyFactor"), 0.9),
        matcap_factor: arr3(get("matcapFactor"), [1.0; 3]),
        matcap: tex_ref(glb, get("matcapTexture"), "scale"),
        rim_color: arr3(get("parametricRimColorFactor"), [0.0; 3]),
        rim_map: tex_ref(glb, get("rimMultiplyTexture"), "scale"),
        rim_fresnel_power: num(get("parametricRimFresnelPowerFactor"), 5.0),
        rim_lift: num(get("parametricRimLiftFactor"), 0.0),
        outline_mode: get("outlineWidthMode").and_then(Value::as_str).unwrap_or("none").to_owned(),
        outline_width: num(get("outlineWidthFactor"), 0.0),
        outline_map: tex_ref(glb, get("outlineWidthMultiplyTexture"), "scale"),
        outline_color: arr3(get("outlineColorFactor"), [0.0; 3]),
        outline_mix: num(get("outlineLightingMixFactor"), 1.0),
        blend: mode == "BLEND",
        alpha_cutoff: if mode == "MASK" { num(m.get("alphaCutoff"), 0.5) } else { 0.0 },
        double_sided: m.get("doubleSided").and_then(Value::as_bool).unwrap_or(false),
        z_write,
        render_order: (if z_write { 0 } else { 19 }) + get("renderQueueOffsetNumber").and_then(Value::as_i64).unwrap_or(0) as i32,
    }
}

impl Model {
    /// Reads the model and every picture a material uses.
    pub fn load(bytes: &[u8]) -> Result<Model> {
        let glb = Glb::parse(bytes)?;
        let ext = glb.json.get("extensions").context("no extensions")?;
        let vrm = ext.get("VRMC_vrm").context("not a VRM 1.0 model")?;

        // Nodes: 0 is the page's modelRoot, 1 the glTF scene (`vrm.scene`), glTF node i is i + 2.
        let mut tree = Tree::default();
        let root = tree.add("modelRoot", None, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
        let scene = tree.add("Scene", Some(root), Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
        let nodes = glb.array("nodes");
        for (i, n) in nodes.iter().enumerate() {
            let (p, r, s) = node_trs(n);
            let name = n.get("name").and_then(Value::as_str).map_or_else(|| format!("node{i}"), sanitize);
            tree.add(&name, None, p, r, s);
        }
        let scene_def = glb.array("scenes").get(glb.json.get("scene").and_then(Value::as_u64).unwrap_or(0) as usize).context("no scene")?;
        let top: Vec<usize> = scene_def.get("nodes").and_then(Value::as_array).map_or(vec![], |a| a.iter().filter_map(|x| x.as_u64().map(|x| x as usize)).collect());
        for (i, n) in nodes.iter().enumerate() {
            if let Some(children) = n.get("children").and_then(Value::as_array) {
                for c in children.iter().filter_map(Value::as_u64) {
                    tree.attach(c as usize + 2, i + 2);
                }
            }
        }
        for t in top {
            tree.attach(t + 2, scene);
        }
        tree.update_all();

        // Humanoid.
        let human = vrm.get("humanoid").and_then(|h| h.get("humanBones")).context("no humanoid")?;
        let mut raw: HashMap<&'static str, usize> = HashMap::new();
        for (name, _) in BONES {
            if let Some(n) = human.get(*name).and_then(|b| b.get("node")).and_then(Value::as_u64) {
                raw.insert(name, n as usize + 2);
            }
        }
        let humanoid = Humanoid::build(&mut tree, scene, raw);

        // Skins and meshes.
        let mut skins = Vec::new();
        for s in glb.array("skins") {
            let joints: Vec<usize> = s.get("joints").and_then(Value::as_array).context("skin joints")?.iter().filter_map(|j| j.as_u64().map(|j| j as usize + 2)).collect();
            let ibm = match s.get("inverseBindMatrices").and_then(Value::as_u64) {
                Some(a) => glb.floats(a as usize)?.0.chunks(16).map(Mat4::from_cols_slice).collect(),
                None => vec![Mat4::IDENTITY; joints.len()],
            };
            skins.push(Skin { joints, inverse_bind: ibm });
        }
        let materials: Vec<MToon> = glb.array("materials").iter().map(|m| read_material(&glb, m)).collect();
        let mut prims = Vec::new();
        let mut morph: HashMap<usize, Vec<f32>> = HashMap::new();
        for (ni, n) in nodes.iter().enumerate() {
            let Some(mesh) = n.get("mesh").and_then(Value::as_u64) else { continue };
            let skin = n.get("skin").and_then(Value::as_u64).context("a mesh without a skin")? as usize;
            let def = &glb.array("meshes")[mesh as usize];
            let tn = ni + 2;
            let n_targets = def.get("extras").and_then(|e| e.get("targetNames")).and_then(Value::as_array).map_or(0, Vec::len);
            let mut max_targets = n_targets;
            for p in def.get("primitives").and_then(Value::as_array).context("no primitives")? {
                let attrs = p.get("attributes").context("no attributes")?;
                let acc = |k: &str| attrs.get(k).and_then(Value::as_u64).map(|a| a as usize);
                let positions = glb.floats(acc("POSITION").context("no position")?)?.0;
                let nv = positions.len() / 3;
                let normals = match acc("NORMAL") {
                    Some(a) => glb.floats(a)?.0,
                    None => vec![0.0; nv * 3],
                };
                let uvs = match acc("TEXCOORD_0") {
                    Some(a) => glb.floats(a)?.0,
                    None => vec![0.0; nv * 2],
                };
                let joints = glb.floats(acc("JOINTS_0").context("no joints")?)?.0;
                let weights = glb.floats(acc("WEIGHTS_0").context("no weights")?)?.0;
                let indices = match p.get("indices").and_then(Value::as_u64) {
                    Some(a) => glb.indices(a as usize)?,
                    None => (0..nv as u32).collect(),
                };
                let mut morphs = Vec::new();
                for t in p.get("targets").and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
                    let tp = match t.get("POSITION").and_then(Value::as_u64) {
                        Some(a) => glb.floats(a as usize)?.0,
                        None => vec![0.0; nv * 3],
                    };
                    let tn_ = match t.get("NORMAL").and_then(Value::as_u64) {
                        Some(a) => glb.floats(a as usize)?.0,
                        None => vec![0.0; nv * 3],
                    };
                    morphs.push((tp, tn_));
                }
                max_targets = max_targets.max(morphs.len());
                prims.push(Prim {
                    node: tn,
                    skin,
                    material: p.get("material").and_then(Value::as_u64).map_or(0, |m| m as usize),
                    positions,
                    normals,
                    uvs,
                    joints,
                    weights,
                    indices,
                    morphs,
                });
            }
            if max_targets > 0 {
                morph.insert(tn, vec![0.0; max_targets]);
            }
        }

        // Images only the materials use.
        let mut wanted = vec![false; glb.array("images").len()];
        for m in &materials {
            for t in [&m.map, &m.normal, &m.emissive_map, &m.shade_map, &m.shift_map, &m.matcap, &m.rim_map, &m.outline_map].into_iter().flatten() {
                if t.image < wanted.len() {
                    wanted[t.image] = true;
                }
            }
        }
        let mut images: Vec<Option<Vec<u8>>> = Vec::new();
        for (i, w) in wanted.iter().enumerate() {
            images.push(if *w { Some(glb.image(i)?.to_vec()) } else { None });
        }

        // Expressions.
        let mut expressions = Vec::new();
        if let Some(ex) = vrm.get("expressions") {
            let mut add = |name: &str, e: &Value| {
                let ov = |k: &str| match e.get(k).and_then(Value::as_str) {
                    Some("block") => Override::Block,
                    Some("blend") => Override::Blend,
                    _ => Override::None,
                };
                let mut binds = Vec::new();
                for b in e.get("morphTargetBinds").and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
                    let (Some(n), Some(i)) = (b.get("node").and_then(Value::as_u64), b.get("index").and_then(Value::as_u64)) else { continue };
                    binds.push((n as usize + 2, i as usize, num(b.get("weight"), 1.0)));
                }
                expressions.push(Expression {
                    name: name.to_owned(),
                    weight: 0.0,
                    binary: e.get("isBinary").and_then(Value::as_bool).unwrap_or(false),
                    override_blink: ov("overrideBlink"),
                    override_look: ov("overrideLookAt"),
                    override_mouth: ov("overrideMouth"),
                    binds,
                });
            };
            if let Some(p) = ex.get("preset").and_then(Value::as_object) {
                for (k, v) in p {
                    add(k, v);
                }
            }
            if let Some(c) = ex.get("custom").and_then(Value::as_object) {
                for (k, v) in c {
                    add(k, v);
                }
            }
        }

        // Look-at.
        let look = LookAt::read(vrm.get("lookAt"), &humanoid, &tree);

        // Spring bones.
        let (springs, skirt) = read_springs(ext.get("VRMC_springBone"), &mut tree)?;

        // Her measures at rest: the height of the model from its skin, and where the head and the hips are.
        let mut min_y = f32::MAX;
        let mut max_y = f32::MIN;
        let mut boxes: Vec<(usize, Vec3, Vec3)> = Vec::new();
        for p in &prims {
            let skin = &skins[p.skin];
            let mats: Vec<Mat4> = skin.joints.iter().zip(&skin.inverse_bind).map(|(j, ib)| tree.nodes[*j].world * *ib).collect();
            let mut used = vec![false; p.positions.len() / 3];
            for i in &p.indices {
                used[*i as usize] = true;
            }
            let to_local = tree.nodes[p.node].world.inverse();
            // One box per primitive: three has a mesh for each.
            boxes.push((p.node, Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)));
            let slot = boxes.len() - 1;
            for v in 0..used.len() {
                if !used[v] {
                    continue;
                }
                let pos = Vec3::new(p.positions[v * 3], p.positions[v * 3 + 1], p.positions[v * 3 + 2]);
                let mut m = Mat4::ZERO;
                for k in 0..4 {
                    let w = p.weights[v * 4 + k];
                    if w != 0.0 {
                        m += mats[p.joints[v * 4 + k] as usize] * w;
                    }
                }
                let world = m.transform_point3(pos);
                let local = to_local.transform_point3(world);
                boxes[slot].1 = boxes[slot].1.min(local);
                boxes[slot].2 = boxes[slot].2.max(local);
                min_y = min_y.min(world.y);
                max_y = max_y.max(world.y);
            }
        }
        if min_y > max_y {
            bail!("a model without a body");
        }
        let hips = humanoid.norm["hips"];
        let head = humanoid.norm.get("head").copied();
        let hips_rest_y = tree.nodes[hips].pos.y;
        let head_y = head.map_or(0.0, |h| tree.world_position(h).y);
        let off = max_y - head_y;
        let head_crown_offset = if head.is_some() && off > 0.05 && off < 0.6 { off } else { 0.244 };
        let meters_height = (max_y - min_y).max(0.1);
        // Her feet at the bottom of the box: the scene is lifted by what is below zero.
        tree.nodes[scene].pos = Vec3::new(0.0, -min_y, 0.0);
        tree.update_all();

        Ok(Model {
            tree,
            root,
            scene,
            prims,
            skins,
            materials,
            images,
            humanoid,
            expressions,
            morph,
            look,
            springs,
            skirt,
            mesh_boxes: boxes,
            hips_rest_y,
            head_crown_offset,
            meters_height,
        })
    }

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

fn sanitize(name: &str) -> String {
    name.replace(' ', "_").chars().filter(|c| !matches!(c, '[' | ']' | '.' | ':' | '/')).collect()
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
    fn read(v: Option<&Value>, h: &Humanoid, tree: &Tree) -> LookAt {
        let map = |k: &str| {
            let r = v.and_then(|l| l.get(k));
            RangeMap { input_max: num(r.and_then(|r| r.get("inputMaxValue")), 90.0).max(0.01), output_scale: num(r.and_then(|r| r.get("outputScale")), 10.0) }
        };
        let eye = |name: &str| {
            let raw = *h.raw.get(name)?;
            let norm = *h.norm.get(name)?;
            let parent_world = tree.nodes[raw].parent.map_or(Quat::IDENTITY, |p| tree.world_quat(p));
            Some(EyeRest { raw, norm, rest_quat: tree.nodes[raw].rot, rest_parent_world: parent_world })
        };
        LookAt {
            offset: vec3(v.and_then(|l| l.get("offsetFromHeadBone")), Vec3::new(0.0, 0.06, 0.0)),
            horizontal_inner: map("rangeMapHorizontalInner"),
            horizontal_outer: map("rangeMapHorizontalOuter"),
            vertical_down: map("rangeMapVerticalDown"),
            vertical_up: map("rangeMapVerticalUp"),
            rest_head_quat: h.raw.get("head").map_or(Quat::IDENTITY, |n| tree.world_quat(*n)),
            left_eye: eye("leftEye"),
            right_eye: eye("rightEye"),
            target: Vec3::ZERO,
        }
    }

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

fn read_springs(sb: Option<&Value>, tree: &mut Tree) -> Result<(Springs, Vec<(usize, Settings)>)> {
    let mut colliders = Vec::new();
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut joints = Vec::new();
    if let Some(sb) = sb {
        for c in sb.get("colliders").and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
            let node = c.get("node").and_then(Value::as_u64).context("collider node")? as usize + 2;
            let shape = c.get("shape").context("collider shape")?;
            let shape = if let Some(s) = shape.get("sphere") {
                Shape::Sphere { offset: vec3(s.get("offset"), Vec3::ZERO), radius: num(s.get("radius"), 0.0), inside: false }
            } else if let Some(s) = shape.get("capsule") {
                Shape::Capsule { offset: vec3(s.get("offset"), Vec3::ZERO), tail: vec3(s.get("tail"), Vec3::ZERO), radius: num(s.get("radius"), 0.0), inside: false }
            } else {
                bail!("a collider without a shape");
            };
            colliders.push(Collider { node, shape });
        }
        for g in sb.get("colliderGroups").and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
            groups.push(g.get("colliders").and_then(Value::as_array).map_or(vec![], |a| a.iter().filter_map(|x| x.as_u64().map(|x| x as usize)).collect()));
        }
        for s in sb.get("springs").and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
            let sj = s.get("joints").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            let cg: Vec<Vec<usize>> = s.get("colliderGroups").and_then(Value::as_array).map_or(vec![], |a| a.iter().filter_map(|x| x.as_u64().and_then(|i| groups.get(i as usize).cloned())).collect());
            for w in sj.windows(2) {
                let (prev, next) = (&w[0], &w[1]);
                let settings = Settings {
                    hit_radius: num(prev.get("hitRadius"), 0.0),
                    stiffness: num(prev.get("stiffness"), 1.0),
                    gravity_power: num(prev.get("gravityPower"), 0.0),
                    gravity_dir: vec3(prev.get("gravityDir"), Vec3::new(0.0, -1.0, 0.0)),
                    drag_force: num(prev.get("dragForce"), 0.4),
                };
                let bone = prev.get("node").and_then(Value::as_u64).context("joint node")? as usize + 2;
                let child = next.get("node").and_then(Value::as_u64).map(|c| c as usize + 2);
                joints.push((bone, child, settings, cg.clone()));
            }
        }
    }
    let skirt = joints
        .iter()
        .filter(|(b, ..)| {
            let n = tree.nodes[*b].name.to_lowercase();
            n.contains("skirt") || n.contains("apron")
        })
        .map(|(b, _, s, _)| (*b, *s))
        .collect();
    // The joints' collider groups name colliders by index.
    let joints = joints.into_iter().map(|(b, c, s, g)| (b, c, s, g)).collect();
    Ok((Springs::new(tree, colliders, joints), skirt))
}
