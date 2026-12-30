//! Her clips on her skeleton: Mixamo FBX clips (retargeted) and VRMA motions, as tracks on the normalized rig.

use crate::anim::{Clip, Target, Track};
use crate::fbx::{self, FbxAsset, TrackKind};
use crate::gltf::{Glb, node_trs};
use crate::vrm::{BONES, Model};
use anyhow::{Context, Result};
use orbiterm_gpu::{Mat4, Quat, Vec3};
use serde_json::Value;
use std::collections::HashMap;

/// Mixamo bone names (without the `mixamorig` prefix) and the humanoid bones they stand for.
const MIXAMO: &[(&str, &str)] = &[
    ("Hips", "hips"),
    ("Spine", "spine"),
    ("Spine1", "chest"),
    ("Spine2", "upperChest"),
    ("Neck", "neck"),
    ("Head", "head"),
    ("LeftShoulder", "leftShoulder"),
    ("LeftArm", "leftUpperArm"),
    ("LeftForeArm", "leftLowerArm"),
    ("LeftHand", "leftHand"),
    ("LeftHandThumb1", "leftThumbMetacarpal"),
    ("LeftHandThumb2", "leftThumbProximal"),
    ("LeftHandThumb3", "leftThumbDistal"),
    ("LeftHandIndex1", "leftIndexProximal"),
    ("LeftHandIndex2", "leftIndexIntermediate"),
    ("LeftHandIndex3", "leftIndexDistal"),
    ("LeftHandMiddle1", "leftMiddleProximal"),
    ("LeftHandMiddle2", "leftMiddleIntermediate"),
    ("LeftHandMiddle3", "leftMiddleDistal"),
    ("LeftHandRing1", "leftRingProximal"),
    ("LeftHandRing2", "leftRingIntermediate"),
    ("LeftHandRing3", "leftRingDistal"),
    ("LeftHandPinky1", "leftLittleProximal"),
    ("LeftHandPinky2", "leftLittleIntermediate"),
    ("LeftHandPinky3", "leftLittleDistal"),
    ("RightShoulder", "rightShoulder"),
    ("RightArm", "rightUpperArm"),
    ("RightForeArm", "rightLowerArm"),
    ("RightHand", "rightHand"),
    ("RightHandThumb1", "rightThumbMetacarpal"),
    ("RightHandThumb2", "rightThumbProximal"),
    ("RightHandThumb3", "rightThumbDistal"),
    ("RightHandIndex1", "rightIndexProximal"),
    ("RightHandIndex2", "rightIndexIntermediate"),
    ("RightHandIndex3", "rightIndexDistal"),
    ("RightHandMiddle1", "rightMiddleProximal"),
    ("RightHandMiddle2", "rightMiddleIntermediate"),
    ("RightHandMiddle3", "rightMiddleDistal"),
    ("RightHandRing1", "rightRingProximal"),
    ("RightHandRing2", "rightRingIntermediate"),
    ("RightHandRing3", "rightRingDistal"),
    ("RightHandPinky1", "rightLittleProximal"),
    ("RightHandPinky2", "rightLittleIntermediate"),
    ("RightHandPinky3", "rightLittleDistal"),
    ("LeftUpLeg", "leftUpperLeg"),
    ("LeftLeg", "leftLowerLeg"),
    ("LeftFoot", "leftFoot"),
    ("LeftToeBase", "leftToes"),
    ("RightUpLeg", "rightUpperLeg"),
    ("RightLeg", "rightLowerLeg"),
    ("RightFoot", "rightFoot"),
    ("RightToeBase", "rightToes"),
];

fn bone_of(mixamo: &str) -> Option<&'static str> {
    let name = mixamo.strip_prefix("mixamorig").unwrap_or(mixamo);
    MIXAMO.iter().find(|(m, _)| *m == name).map(|(_, b)| *b)
}

/// A Mixamo clip on her skeleton. The jump, fall and land clips keep the hips at rest height (the page's physics moves her).
pub fn from_fbx(asset: &FbxAsset, model: &Model, name: &str) -> Option<Clip> {
    let flatten = matches!(name, "jump" | "fall" | "land");
    let clip = asset.clips.iter().find(|c| c.name == "mixamo.com").or(asset.clips.first())?;
    let hips = asset.find("mixamorigHips").or_else(|| asset.find("Hips"));
    let motion_hips = hips.map_or(100.0, |h| {
        let y = asset.nodes[h].position.y.abs();
        if y == 0.0 { 100.0 } else { y }
    });
    let vrm_hips = model.hips_rest_y.abs().max(0.1);
    let scale = vrm_hips / motion_hips;
    let mut tracks = Vec::new();
    for t in &clip.tracks {
        let Some(bone) = bone_of(&t.node) else { continue };
        let Some(&norm) = model.humanoid.norm.get(bone) else { continue };
        let Some(i) = asset.find(&t.node) else { continue };
        match t.kind {
            TrackKind::Quaternion => {
                let rest_inv = asset.world_quat(i).inverse();
                // The file's root group has no turn of its own.
                let parent_rest = asset.nodes[i].parent.map_or(Quat::IDENTITY, |p| asset.world_quat(p));
                let mut values = Vec::with_capacity(t.values.len());
                for q in t.values.chunks(4) {
                    let q = parent_rest * Quat::from_xyzw(q[0], q[1], q[2], q[3]) * rest_inv;
                    values.extend_from_slice(&[q.x, q.y, q.z, q.w]);
                }
                tracks.push(Track { target: Target::Rotation(norm), times: t.times.clone(), values });
            }
            TrackKind::Position if bone == "hips" => {
                let mut values = Vec::with_capacity(t.values.len());
                for v in t.values.chunks(3) {
                    values.extend_from_slice(&[0.0, if flatten { model.hips_rest_y } else { v[1] * scale }, 0.0]);
                }
                tracks.push(Track { target: Target::Position(norm), times: t.times.clone(), values });
            }
            _ => {}
        }
    }
    (!tracks.is_empty()).then_some(Clip { duration: clip.duration, tracks })
}

/// Parses a FBX entry of the pack.
pub fn parse_fbx(bytes: &[u8]) -> Result<FbxAsset> {
    fbx::parse(bytes)
}

fn parent_bone(name: &str) -> Option<&'static str> {
    BONES.iter().find(|(n, _)| *n == name).and_then(|(_, p)| *p)
}

/// The nodes of an animation file at rest.
struct Rest {
    parent: Vec<Option<usize>>,
    local: Vec<Mat4>,
}

impl Rest {
    fn read(nodes: &[Value]) -> Rest {
        let mut parent = vec![None; nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            for c in n.get("children").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_u64) {
                if let Some(p) = parent.get_mut(c as usize) {
                    *p = Some(i);
                }
            }
        }
        let local = nodes.iter().map(node_trs).map(|(p, r, s)| Mat4::from_scale_rotation_translation(s, r, p)).collect();
        Rest { parent, local }
    }

    /// Node `i` in the file's world.
    fn world(&self, mut i: usize) -> Mat4 {
        let mut m = self.local[i];
        while let Some(p) = self.parent[i] {
            m = self.local[p] * m;
            i = p;
        }
        m
    }
}

/// Which nodes of an animation file stand for her bones, and which for her expressions.
struct Parts<'a> {
    bone_node: HashMap<&'a str, usize>,
    node_bone: HashMap<usize, &'a str>,
    node_expr: HashMap<usize, &'a str>,
}

impl<'a> Parts<'a> {
    /// `count`: how many nodes the file has.
    fn read(ext: &'a Value, count: usize) -> Parts<'a> {
        let named = |of: Option<&'a Value>| {
            let of = of.and_then(Value::as_object).into_iter().flatten();
            of.filter_map(|(name, v)| Some((name.as_str(), v.get("node").and_then(Value::as_u64)? as usize))).filter(move |(_, n)| *n < count)
        };
        let bone_node: HashMap<&str, usize> = named(ext.get("humanoid").and_then(|h| h.get("humanBones"))).collect();
        let node_bone = bone_node.iter().map(|(name, n)| (*n, *name)).collect();
        let node_expr = ["preset", "custom"].into_iter().flat_map(|group| named(ext.get("expressions").and_then(|e| e.get(group)))).map(|(name, n)| (n, name)).collect();
        Parts { bone_node, node_bone, node_expr }
    }

    /// The nearest bone above this one that the file has.
    fn above(&self, bone: &str) -> Option<usize> {
        let mut up = parent_bone(bone);
        while let Some(p) = up {
            if let Some(n) = self.bone_node.get(p) {
                return Some(*n);
            }
            up = parent_bone(p);
        }
        None
    }
}

/// A VRMA motion on her skeleton: rotations of the humanoid bones, hips height (x and z cleared), expression weights.
pub fn from_vrma(bytes: &[u8], model: &Model) -> Result<Option<Clip>> {
    let glb = Glb::parse(bytes)?;
    let ext = glb.json.get("extensions").and_then(|e| e.get("VRMC_vrm_animation")).context("not a VRM animation")?;
    let nodes = glb.array("nodes");
    let rest = Rest::read(nodes);
    let parts = Parts::read(ext, nodes.len());
    let hips = *parts.bone_node.get("hips").context("no hips")?;
    let over_hips = rest.parent[hips].map_or(Mat4::IDENTITY, |p| rest.world(p));
    let scale = model.hips_rest_y / rest.world(hips).w_axis.y;

    let anim = glb.array("animations").first().context("no animation")?;
    let samplers = anim.get("samplers").and_then(Value::as_array).context("no samplers")?;
    let mut tracks = Vec::new();
    let mut duration = 0.0f32;
    for ch in anim.get("channels").and_then(Value::as_array).into_iter().flatten() {
        let target = ch.get("target").context("channel target")?;
        let (Some(node), Some(path)) = (target.get("node").and_then(Value::as_u64), target.get("path").and_then(Value::as_str)) else { continue };
        let node = node as usize;
        let s = ch.get("sampler").and_then(Value::as_u64).and_then(|i| samplers.get(i as usize)).context("sampler")?;
        let times = glb.floats(s.get("input").and_then(Value::as_u64).context("input")? as usize)?.0;
        let (values, _) = glb.floats(s.get("output").and_then(Value::as_u64).context("output")? as usize)?;
        if let Some(t) = times.last() {
            duration = duration.max(*t);
        }
        if let Some(&bone) = parts.node_bone.get(&node) {
            let Some(&norm) = model.humanoid.norm.get(bone) else { continue };
            match path {
                "translation" if bone == "hips" => {
                    let up = |v: &[f32]| (over_hips.transform_point3(Vec3::new(v[0], v[1], v[2])) * scale).y;
                    let values = values.chunks_exact(3).flat_map(|v| [0.0, up(v), 0.0]).collect();
                    tracks.push(Track { target: Target::Position(norm), times, values });
                }
                "rotation" => {
                    let (_, over, _) = parts.above(bone).map_or(over_hips, |n| rest.world(n)).to_scale_rotation_translation();
                    let (_, own, _) = rest.world(node).to_scale_rotation_translation();
                    let own = own.inverse();
                    let values = values.chunks_exact(4).flat_map(|q| (over * Quat::from_xyzw(q[0], q[1], q[2], q[3]) * own).to_array()).collect();
                    tracks.push(Track { target: Target::Rotation(norm), times, values });
                }
                _ => {}
            }
        } else if let Some(&name) = parts.node_expr.get(&node).filter(|_| path == "translation") {
            let Some(index) = model.expressions.iter().position(|e| e.name == name) else { continue };
            tracks.push(Track { target: Target::Weight(index), times, values: values.chunks_exact(3).map(|v| v[0]).collect() });
        }
    }
    Ok((!tracks.is_empty()).then_some(Clip { duration, tracks }))
}
