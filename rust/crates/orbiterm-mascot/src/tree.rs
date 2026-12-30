//! The nodes of a model: names, parents, local transforms and the world matrices worked out from them (three's Object3D tree).

use orbiterm_gpu::{Mat4, Quat, Vec3};
use std::collections::HashMap;

pub struct TNode {
    pub name: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub pos: Vec3,
    pub rot: Quat,
    pub scale: Vec3,
    pub world: Mat4,
}

impl TNode {
    pub fn local(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rot, self.pos)
    }
}

#[derive(Default)]
pub struct Tree {
    pub nodes: Vec<TNode>,
    names: HashMap<String, usize>,
}

impl Tree {
    pub fn add(&mut self, name: &str, parent: Option<usize>, pos: Vec3, rot: Quat, scale: Vec3) -> usize {
        let i = self.nodes.len();
        self.nodes.push(TNode { name: name.to_owned(), parent, children: Vec::new(), pos, rot, scale, world: Mat4::IDENTITY });
        if let Some(p) = parent {
            self.nodes[p].children.push(i);
        }
        self.names.entry(name.to_owned()).or_insert(i);
        i
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.names.get(name).copied()
    }

    /// Moves `i` under `parent` (it keeps its local transform).
    pub fn attach(&mut self, i: usize, parent: usize) {
        if let Some(old) = self.nodes[i].parent {
            self.nodes[old].children.retain(|c| *c != i);
        }
        self.nodes[i].parent = Some(parent);
        self.nodes[parent].children.push(i);
    }

    pub fn update_node(&mut self, i: usize) {
        let local = self.nodes[i].local();
        let world = match self.nodes[i].parent {
            Some(p) => self.nodes[p].world * local,
            None => local,
        };
        self.nodes[i].world = world;
    }

    /// `updateMatrixWorld(true)` from the node `from` down.
    pub fn update_subtree(&mut self, from: usize) {
        let mut stack = vec![from];
        while let Some(i) = stack.pop() {
            self.update_node(i);
            stack.extend(self.nodes[i].children.iter().copied());
        }
    }

    pub fn update_all(&mut self) {
        self.update_subtree(0);
    }

    /// `updateWorldMatrix(true, false)`: the node and its ancestors, not what is below.
    pub fn update_chain(&mut self, i: usize) {
        let mut chain = vec![i];
        while let Some(p) = self.nodes[*chain.last().unwrap()].parent {
            chain.push(p);
        }
        for n in chain.into_iter().rev() {
            self.update_node(n);
        }
    }

    pub fn world_position(&self, i: usize) -> Vec3 {
        self.nodes[i].world.w_axis.truncate()
    }

    pub fn world_quat(&self, i: usize) -> Quat {
        let (_, r, _) = self.nodes[i].world.to_scale_rotation_translation();
        r
    }
}
