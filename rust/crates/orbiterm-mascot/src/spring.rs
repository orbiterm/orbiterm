//! Spring bones with colliders: three-vrm's Verlet step (VRMSpringBoneJoint, VRMSpringBoneManager), so hair and skirt move alike.

use crate::tree::Tree;
use orbiterm_gpu::{Mat4, Quat, Vec3};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub hit_radius: f32,
    pub stiffness: f32,
    pub gravity_power: f32,
    pub gravity_dir: Vec3,
    pub drag_force: f32,
}

#[derive(Clone, Copy, Debug)]
pub enum Shape {
    Sphere { offset: Vec3, radius: f32, inside: bool },
    Capsule { offset: Vec3, tail: Vec3, radius: f32, inside: bool },
}

pub struct Collider {
    pub node: usize,
    pub shape: Shape,
}

impl Collider {
    fn matrix(&self, tree: &Tree) -> Mat4 {
        let mut m = tree.nodes[self.node].world;
        let offset = match self.shape {
            Shape::Sphere { offset, .. } | Shape::Capsule { offset, .. } => offset,
        };
        let e = m.to_cols_array();
        let p = Vec3::new(
            e[0] * offset.x + e[4] * offset.y + e[8] * offset.z + e[12],
            e[1] * offset.x + e[5] * offset.y + e[9] * offset.z + e[13],
            e[2] * offset.x + e[6] * offset.y + e[10] * offset.z + e[14],
        );
        m.w_axis = p.extend(1.0);
        m
    }

    /// The distance of the sphere (`object`, `radius`) to the collider: negative when they overlap, and then `dir` is the way out.
    fn collide(&self, tree: &Tree, object: Vec3, radius: f32, dir: &mut Vec3) -> f32 {
        let m = self.matrix(tree);
        let origin = m.w_axis.truncate();
        match self.shape {
            Shape::Sphere { radius: r, inside, .. } => {
                *dir = object - origin;
                let length = dir.length();
                let distance = if inside { r - radius - length } else { length - radius - r };
                if distance < 0.0 {
                    *dir *= 1.0 / length;
                    if inside {
                        *dir = -*dir;
                    }
                }
                distance
            }
            Shape::Capsule { offset, tail, radius: r, inside } => {
                let mut axis = m.transform_vector3(tail - offset);
                let length_sq = axis.length_squared();
                *dir = object - origin;
                let dot = axis.dot(*dir);
                if dot <= 0.0 {
                } else if length_sq <= dot {
                    *dir -= axis;
                } else {
                    axis *= dot / length_sq;
                    *dir -= axis;
                }
                let length = dir.length();
                let distance = if inside { r - radius - length } else { length - radius - r };
                if distance < 0.0 {
                    *dir *= 1.0 / length;
                    if inside {
                        *dir = -*dir;
                    }
                }
                distance
            }
        }
    }
}

pub struct Joint {
    pub bone: usize,
    pub child: Option<usize>,
    pub settings: Settings,
    pub groups: Vec<Vec<usize>>,
    center: Option<usize>,
    current_tail: Vec3,
    prev_tail: Vec3,
    bone_axis: Vec3,
    initial_local: Mat4,
    initial_rot: Quat,
    initial_child_pos: Vec3,
}

pub struct Springs {
    pub joints: Vec<Joint>,
    pub colliders: Vec<Collider>,
    order: Vec<usize>,
    /// The world matrices up to the springs' common ancestor are brought up to date first.
    ancestors: Vec<usize>,
    is_joint_bone: HashSet<usize>,
}

impl Springs {
    pub fn new(tree: &mut Tree, colliders: Vec<Collider>, joints: Vec<(usize, Option<usize>, Settings, Vec<Vec<usize>>)>) -> Springs {
        let joints: Vec<Joint> = joints
            .into_iter()
            .map(|(bone, child, settings, groups)| Joint {
                bone,
                child,
                settings,
                groups,
                center: None,
                current_tail: Vec3::ZERO,
                prev_tail: Vec3::ZERO,
                bone_axis: Vec3::ZERO,
                initial_local: Mat4::IDENTITY,
                initial_rot: Quat::IDENTITY,
                initial_child_pos: Vec3::ZERO,
            })
            .collect();
        let is_joint_bone = joints.iter().map(|j| j.bone).collect();
        let mut s = Springs { joints, colliders, order: Vec::new(), ancestors: Vec::new(), is_joint_bone };
        s.sort(tree);
        s.set_init_state(tree);
        s
    }

    fn dependencies(&self, tree: &Tree, j: usize) -> Vec<usize> {
        let joint = &self.joints[j];
        let mut set = Vec::new();
        if let Some(p) = tree.nodes[joint.bone].parent {
            set.push(p);
        }
        for g in &joint.groups {
            for c in g {
                let n = self.colliders[*c].node;
                if !set.contains(&n) {
                    set.push(n);
                }
            }
        }
        set
    }

    fn sort(&mut self, tree: &Tree) {
        let mut order = Vec::new();
        let mut tried = HashSet::new();
        let mut done = HashSet::new();
        let mut ancestors: Vec<usize> = Vec::new();
        for j in 0..self.joints.len() {
            self.insert(tree, j, &mut tried, &mut done, &mut order, &mut ancestors);
        }
        self.order = order;
        // The lowest common ancestor of the nodes the joints depend on, then every node below it that is not (above) a joint bone.
        self.ancestors.clear();
        if let Some(lca) = lowest_common_ancestor(tree, &ancestors) {
            self.ancestors.push(lca);
            let mut stack: Vec<usize> = tree.nodes[lca].children.iter().rev().copied().collect();
            while let Some(n) = stack.pop() {
                if self.is_joint_bone.contains(&n) {
                    continue;
                }
                self.ancestors.push(n);
                stack.extend(tree.nodes[n].children.iter().rev().copied());
            }
        }
    }

    fn insert(&self, tree: &Tree, j: usize, tried: &mut HashSet<usize>, done: &mut HashSet<usize>, order: &mut Vec<usize>, ancestors: &mut Vec<usize>) {
        if done.contains(&j) || !tried.insert(j) {
            return;
        }
        for dep in self.dependencies(tree, j) {
            let mut chain = vec![dep];
            while let Some(p) = tree.nodes[*chain.last().unwrap()].parent {
                chain.push(p);
            }
            chain.reverse();
            let mut encountered = false;
            let mut ancestor = None;
            for n in chain {
                let here: Vec<usize> = (0..self.joints.len()).filter(|k| self.joints[*k].bone == n).collect();
                if !here.is_empty() {
                    for k in here {
                        encountered = true;
                        self.insert(tree, k, tried, done, order, ancestors);
                    }
                } else if !encountered {
                    ancestor = Some(n);
                }
            }
            if let Some(a) = ancestor {
                if !ancestors.contains(&a) {
                    ancestors.push(a);
                }
            }
        }
        order.push(j);
        done.insert(j);
    }

    fn to_center(&self, tree: &Tree, j: usize) -> Mat4 {
        self.joints[j].center.map_or(Mat4::IDENTITY, |c| tree.nodes[c].world.inverse())
    }

    fn from_center(&self, tree: &Tree, j: usize) -> Mat4 {
        self.joints[j].center.map_or(Mat4::IDENTITY, |c| tree.nodes[c].world)
    }

    fn set_init_state(&mut self, tree: &mut Tree) {
        for k in 0..self.order.len() {
            let j = self.order[k];
            let bone = self.joints[j].bone;
            tree.update_node(bone);
            let child_pos = match self.joints[j].child {
                Some(c) => tree.nodes[c].pos,
                None => tree.nodes[bone].pos.normalize_or_zero() * 0.07,
            };
            let local = tree.nodes[bone].local();
            let rot = tree.nodes[bone].rot;
            let to_center = self.to_center(tree, j);
            let tail = to_center.transform_point3(tree.nodes[bone].world.transform_point3(child_pos));
            let joint = &mut self.joints[j];
            joint.initial_local = local;
            joint.initial_rot = rot;
            joint.initial_child_pos = child_pos;
            joint.current_tail = tail;
            joint.prev_tail = tail;
            joint.bone_axis = child_pos.normalize_or_zero();
        }
    }

    /// Back to the rest pose, standing still (`vrm.springBoneManager.reset()`); the world matrices must be current.
    pub fn reset(&mut self, tree: &mut Tree) {
        for k in 0..self.order.len() {
            let j = self.order[k];
            let bone = self.joints[j].bone;
            tree.nodes[bone].rot = self.joints[j].initial_rot;
            tree.update_node(bone);
            let to_center = self.to_center(tree, j);
            let tail = to_center.transform_point3(tree.nodes[bone].world.transform_point3(self.joints[j].initial_child_pos));
            self.joints[j].current_tail = tail;
            self.joints[j].prev_tail = tail;
        }
    }

    pub fn update(&mut self, tree: &mut Tree, delta: f32) {
        for k in 0..self.ancestors.len() {
            let n = self.ancestors[k];
            tree.update_node(n);
        }
        for k in 0..self.order.len() {
            let j = self.order[k];
            let bone = self.joints[j].bone;
            tree.update_node(bone);
            self.step(tree, j, delta);
            // The nodes below the bone (until the next joint bone) follow it.
            let mut stack: Vec<usize> = tree.nodes[bone].children.clone();
            while let Some(n) = stack.pop() {
                if self.is_joint_bone.contains(&n) {
                    continue;
                }
                tree.update_node(n);
                stack.extend(tree.nodes[n].children.iter().copied());
            }
        }
    }

    fn step(&mut self, tree: &mut Tree, j: usize, delta: f32) {
        if delta <= 0.0 {
            return;
        }
        let bone = self.joints[j].bone;
        let parent_world = tree.nodes[bone].parent.map_or(Mat4::IDENTITY, |p| tree.nodes[p].world);
        let bone_world = tree.nodes[bone].world;
        let bone_pos = bone_world.w_axis.truncate();
        let length = {
            let a = bone_pos;
            let b = match self.joints[j].child {
                Some(c) => tree.nodes[c].world.w_axis.truncate(),
                None => bone_world.transform_point3(self.joints[j].initial_child_pos),
            };
            (a - b).length()
        };
        let s = self.joints[j].settings;
        let jt = &self.joints[j];
        let axis = parent_world.transform_vector3(jt.initial_local.transform_vector3(jt.bone_axis).normalize_or_zero()).normalize_or_zero();
        let from_center = self.from_center(tree, j);
        let mut next = from_center.transform_point3(jt.current_tail + (jt.current_tail - jt.prev_tail) * (1.0 - s.drag_force));
        next += axis * (s.stiffness * delta);
        next += s.gravity_dir * (s.gravity_power * delta);
        next = bone_pos + (next - bone_pos).normalize_or_zero() * length;
        // Collisions.
        for g in 0..self.joints[j].groups.len() {
            for ci in 0..self.joints[j].groups[g].len() {
                let c = self.joints[j].groups[g][ci];
                let mut dir = Vec3::ZERO;
                let dist = self.colliders[c].collide(tree, next, s.hit_radius, &mut dir);
                if dist < 0.0 {
                    next += dir * -dist;
                    let mut t = next - bone_pos;
                    let l = t.length();
                    t *= length / l;
                    next = t + bone_pos;
                }
            }
        }
        let to_center = self.to_center(tree, j);
        let jt = &mut self.joints[j];
        jt.prev_tail = jt.current_tail;
        jt.current_tail = to_center.transform_point3(next);
        let inv = (parent_world * jt.initial_local).inverse();
        let to = inv.transform_point3(next).normalize_or_zero();
        let q = Quat::from_rotation_arc(jt.bone_axis, to);
        tree.nodes[bone].rot = jt.initial_rot * q;
        tree.update_node(bone);
    }
}

fn lowest_common_ancestor(tree: &Tree, nodes: &[usize]) -> Option<usize> {
    let mut common: Option<Vec<usize>> = None;
    for &n in nodes {
        let mut chain = vec![n];
        while let Some(p) = tree.nodes[*chain.last().unwrap()].parent {
            chain.push(p);
        }
        chain.reverse();
        common = Some(match common {
            None => chain,
            Some(c) => c.iter().zip(chain.iter()).take_while(|(a, b)| a == b).map(|(a, _)| *a).collect(),
        });
    }
    common.and_then(|c| c.last().copied())
}
