use super::{Geometry, Light, Material};
use glam::{Mat4, Quat, Vec3};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(pub(crate) u32);

/// Per-instance transforms (and colours) of an InstancedMesh.
#[derive(Clone, Default)]
pub struct Instances {
    pub matrices: Vec<Mat4>,
    /// Linear colours, if any (multiplied with the material colour).
    pub colors: Option<Vec<Vec3>>,
    pub version: u64,
}

/// A skeleton: joint nodes and their inverse bind matrices; the renderer reads the nodes' world matrices.
#[derive(Clone)]
pub struct Skeleton {
    pub joints: Vec<NodeId>,
    pub inverse_bind: Vec<Mat4>,
    /// The mesh's world matrix when it was bound (glTF loads: identity unless the mesh node moved at load).
    pub bind_matrix: Mat4,
}

/// What is drawn: geometry with a material, optionally instanced, skinned, morphed.
#[derive(Clone)]
pub struct Drawable {
    pub geometry: Geometry,
    pub material: Material,
    pub instances: Option<Instances>,
    pub skin: Option<Skeleton>,
    pub morph_weights: Vec<f32>,
    pub frustum_culled: bool,
}

impl Drawable {
    pub fn new(geometry: Geometry, material: Material) -> Self {
        Self { geometry, material, instances: None, skin: None, morph_weights: vec![], frustum_culled: true }
    }
}

#[derive(Clone)]
pub struct SpriteData {
    pub material: Material,
}

pub enum NodeKind {
    Group,
    /// Triangles, lines or points by its geometry's topology.
    Mesh(Drawable),
    Sprite(SpriteData),
    Light(Light),
}

pub struct Node {
    pub name: String,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
    pub visible: bool,
    /// Sorting key as in three: groups first, then this, then depth.
    pub render_order: i32,
    pub kind: NodeKind,
    pub(crate) parent: Option<NodeId>,
    pub(crate) children: Vec<NodeId>,
    pub(crate) world: Mat4,
}

impl Node {
    fn base(kind: NodeKind) -> Node {
        Node {
            name: String::new(),
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
            visible: true,
            render_order: 0,
            kind,
            parent: None,
            children: vec![],
            world: Mat4::IDENTITY,
        }
    }
    pub fn group() -> Node {
        Self::base(NodeKind::Group)
    }
    pub fn mesh(geometry: Geometry, material: Material) -> Node {
        Self::base(NodeKind::Mesh(Drawable::new(geometry, material)))
    }
    pub fn drawable(d: Drawable) -> Node {
        Self::base(NodeKind::Mesh(d))
    }
    pub fn sprite(material: Material) -> Node {
        Self::base(NodeKind::Sprite(SpriteData { material }))
    }
    pub fn light(light: Light) -> Node {
        Self::base(NodeKind::Light(light))
    }
    pub fn at(mut self, p: Vec3) -> Self {
        self.position = p;
        self
    }
    pub fn local_matrix(&self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.position)
    }
    pub fn world_matrix(&self) -> Mat4 {
        self.world
    }
    pub fn children(&self) -> &[NodeId] {
        &self.children
    }
    pub fn parent(&self) -> Option<NodeId> {
        self.parent
    }
}

/// A node tree in an arena. `ROOT` is the scene itself.
pub struct Scene {
    pub(crate) nodes: Vec<Option<Node>>,
    pub background: Option<super::Color>,
    pub fog: Option<Fog>,
    pub environment: Option<super::Environment>,
    pub environment_intensity: f32,
    pub(crate) free: Vec<u32>,
}

#[derive(Clone, Copy, Debug)]
pub struct Fog {
    pub color: super::Color,
    pub near: f32,
    pub far: f32,
}

impl Scene {
    pub const ROOT: NodeId = NodeId(0);
    pub fn new() -> Scene {
        Scene {
            nodes: vec![Some(Node::group())],
            background: None,
            fog: None,
            environment: None,
            environment_intensity: 1.0,
            free: vec![],
        }
    }
    /// Add under the root.
    pub fn add(&mut self, node: Node) -> NodeId {
        self.add_child(Self::ROOT, node)
    }
    pub fn add_child(&mut self, parent: NodeId, mut node: Node) -> NodeId {
        node.parent = Some(parent);
        let id = match self.free.pop() {
            Some(i) => {
                self.nodes[i as usize] = Some(node);
                NodeId(i)
            }
            None => {
                self.nodes.push(Some(node));
                NodeId(self.nodes.len() as u32 - 1)
            }
        };
        if let Some(p) = self.nodes[parent.0 as usize].as_mut() {
            p.children.push(id);
        }
        id
    }
    /// Remove a node and everything under it.
    pub fn remove(&mut self, id: NodeId) {
        if id == Self::ROOT {
            return;
        }
        let Some(node) = self.nodes[id.0 as usize].take() else { return };
        if let Some(p) = node.parent.and_then(|p| self.nodes[p.0 as usize].as_mut()) {
            p.children.retain(|c| *c != id);
        }
        self.free.push(id.0);
        for c in node.children {
            self.remove(c);
        }
    }
    /// Move `id` under `parent`, keeping its local transform.
    pub fn reparent(&mut self, id: NodeId, parent: NodeId) {
        let old = self.nodes[id.0 as usize].as_ref().and_then(|n| n.parent);
        if let Some(p) = old.and_then(|p| self.nodes[p.0 as usize].as_mut()) {
            p.children.retain(|c| *c != id);
        }
        if let Some(n) = self.nodes[id.0 as usize].as_mut() {
            n.parent = Some(parent);
        }
        if let Some(p) = self.nodes[parent.0 as usize].as_mut() {
            p.children.push(id);
        }
    }
    pub fn node(&self, id: NodeId) -> &Node {
        self.nodes[id.0 as usize].as_ref().expect("node was removed")
    }
    pub fn node_mut(&mut self, id: NodeId) -> &mut Node {
        self.nodes[id.0 as usize].as_mut().expect("node was removed")
    }
    pub fn get(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(id.0 as usize).and_then(|n| n.as_ref())
    }
    /// Recompute world matrices (the renderer does this itself; call it to read `world_matrix()` earlier).
    pub fn update_world(&mut self) {
        let mut stack = vec![(Self::ROOT, Mat4::IDENTITY)];
        while let Some((id, parent)) = stack.pop() {
            let Some(n) = self.nodes[id.0 as usize].as_mut() else { continue };
            n.world = parent * n.local_matrix();
            let w = n.world;
            for c in n.children.clone() {
                stack.push((c, w));
            }
        }
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

