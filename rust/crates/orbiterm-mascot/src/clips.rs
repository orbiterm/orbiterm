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

/// A VRMA motion on her skeleton: rotations of the humanoid bones, hips height (x and z cleared), expression weights.
pub fn from_vrma(bytes: &[u8], model: &Model) -> Result<Option<Clip>> {
    let glb = Glb::parse(bytes)?;
    let ext = glb.json.get("extensions").and_then(|e| e.get("VRMC_vrm_animation")).context("not a VRM animation")?;
    let nodes = glb.array("nodes");
    // World matrices of the animation file's nodes at rest.
    let mut parent: Vec<Option<usize>> = vec![None; nodes.len()];
    for (i, n) in nodes.iter().enumerate() {
        for c in n.get("children").and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
            if let Some(c) = c.as_u64() {
                parent[c as usize] = Some(i);
            }
        }
    }
    let local: Vec<Mat4> = nodes
        .iter()
        .map(|n| {
            let (p, r, s) = node_trs(n);
            Mat4::from_scale_rotation_translation(s, r, p)
        })
        .collect();
    let world = |mut i: usize| {
        let mut m = local[i];
        while let Some(p) = parent[i] {
            m = local[p] * m;
            i = p;
        }
        m
    };
    let mut bone_node: HashMap<&str, usize> = HashMap::new();
    let mut node_bone: HashMap<usize, &str> = HashMap::new();
    if let Some(hb) = ext.get("humanoid").and_then(|h| h.get("humanBones")).and_then(Value::as_object) {
        for (name, b) in hb {
            if let Some(n) = b.get("node").and_then(Value::as_u64) {
                bone_node.insert(name.as_str(), n as usize);
                node_bone.insert(n as usize, name.as_str());
            }
        }
    }
    let mut node_expr: HashMap<usize, &str> = HashMap::new();
    for group in ["preset", "custom"] {
        if let Some(p) = ext.get("expressions").and_then(|e| e.get(group)).and_then(Value::as_object) {
            for (name, e) in p {
                if let Some(n) = e.get("node").and_then(Value::as_u64) {
                    node_expr.insert(n as usize, name.as_str());
                }
            }
        }
    }
    let hips_node = *bone_node.get("hips").context("no hips")?;
    let hips_parent_world = parent[hips_node].map_or(Mat4::IDENTITY, world);
    let anim_hips_y = world(hips_node).w_axis.y;
    let scale = model.hips_rest_y / anim_hips_y;

    let anim = glb.array("animations").first().context("no animation")?;
    let samplers = anim.get("samplers").and_then(Value::as_array).context("no samplers")?;
    let mut tracks = Vec::new();
    let mut duration = 0.0f32;
    for ch in anim.get("channels").and_then(Value::as_array).map_or(&[][..], Vec::as_slice) {
        let target = ch.get("target").context("channel target")?;
        let (Some(node), Some(path)) = (target.get("node").and_then(Value::as_u64), target.get("path").and_then(Value::as_str)) else { continue };
        let node = node as usize;
        let s = &samplers[ch.get("sampler").and_then(Value::as_u64).context("sampler")? as usize];
        let times = glb.floats(s.get("input").and_then(Value::as_u64).context("input")? as usize)?.0;
        let (values, _) = glb.floats(s.get("output").and_then(Value::as_u64).context("output")? as usize)?;
        if let Some(t) = times.last() {
            duration = duration.max(*t);
        }
        if let Some(&bone) = node_bone.get(&node) {
            let Some(&norm) = model.humanoid.norm.get(bone) else { continue };
            match path {
                "translation" if bone == "hips" => {
                    let mut out = Vec::with_capacity(values.len());
                    for v in values.chunks(3) {
                        let p = hips_parent_world.transform_point3(Vec3::new(v[0], v[1], v[2])) * scale;
                        out.extend_from_slice(&[0.0, p.y, 0.0]);
                    }
                    tracks.push(Track { target: Target::Position(norm), times, values: out });
                }
                "rotation" => {
                    let mut pb = parent_bone(bone);
                    while let Some(p) = pb {
                        if bone_node.contains_key(p) {
                            break;
                        }
                        pb = parent_bone(p);
                    }
                    let parent_world = pb.and_then(|p| bone_node.get(p)).map_or(hips_parent_world, |n| world(*n));
                    let (_, parent_q, _) = parent_world.to_scale_rotation_translation();
                    let (_, own_q, _) = world(node).to_scale_rotation_translation();
                    let own_inv = own_q.inverse();
                    let mut out = Vec::with_capacity(values.len());
                    for q in values.chunks(4) {
                        let q = parent_q * Quat::from_xyzw(q[0], q[1], q[2], q[3]) * own_inv;
                        out.extend_from_slice(&[q.x, q.y, q.z, q.w]);
                    }
                    tracks.push(Track { target: Target::Rotation(norm), times, values: out });
                }
                _ => {}
            }
        } else if let Some(&name) = node_expr.get(&node) {
            if path != "translation" {
                continue;
            }
            let Some(index) = model.expressions.iter().position(|e| e.name == name) else { continue };
            let out: Vec<f32> = values.chunks(3).map(|v| v[0]).collect();
            tracks.push(Track { target: Target::Weight(index), times, values: out });
        }
    }
    Ok((!tracks.is_empty()).then_some(Clip { duration, tracks }))
}
