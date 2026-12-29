use glam::{Vec2, Vec3};
use parking_lot::{Mutex, MutexGuard};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topology {
    Triangles,
    /// Pairs of vertices (index pairs): 1 px lines like three's LineSegments.
    Lines,
    /// One camera-facing square per vertex; the material's size is in pixels (or world units with attenuation).
    /// Custom shaders get the 4 corners from `point_corner(vertex_index)` and the point's attributes per instance.
    Points,
}

/// A named vertex attribute of f32 values. Standard names: `position`(3) `normal`(3) `uv`(2) `color`(3 or 4)
/// `skin_index`(4, as f32) `skin_weight`(4). Custom shaders list their own.
#[derive(Clone, Debug)]
pub struct Attribute {
    pub name: String,
    pub components: u32,
    pub data: Vec<f32>,
    /// Rewritten often: keeps its buffer and only writes into it (`update_attribute`).
    pub dynamic: bool,
    pub(crate) version: u64,
}

#[derive(Clone, Debug, Default)]
pub struct MorphTarget {
    pub name: String,
    pub position: Vec<f32>,
    pub normal: Vec<f32>,
}

pub(crate) struct GeometryData {
    pub attributes: Vec<Attribute>,
    pub indices: Option<Vec<u32>>,
    pub topology: Topology,
    /// First/count of vertices (or indices) to draw; `None` draws all.
    pub draw_range: Option<(u32, u32)>,
    pub morph_targets: Vec<MorphTarget>,
    pub version: u64,
    pub bounds: Option<(Vec3, f32)>,
    /// `release_cpu` was called: the buffers on the GPU are the only copy of what was released.
    pub released: bool,
    pub gpu: Option<super::renderer::GpuGeometry>,
}

/// Vertices and triangles/lines/points. Cheap to clone (a handle).
#[derive(Clone)]
pub struct Geometry(pub(crate) Arc<Mutex<GeometryData>>);

impl Geometry {
    pub fn new(topology: Topology) -> Geometry {
        Geometry(Arc::new(Mutex::new(GeometryData {
            attributes: vec![],
            indices: None,
            topology,
            draw_range: None,
            morph_targets: vec![],
            version: 1,
            bounds: None,
            released: false,
            gpu: None,
        })))
    }
    /// Triangles from positions, normals, uvs (each may be empty except positions) and indices.
    pub fn from_mesh(positions: &[Vec3], normals: &[Vec3], uvs: &[Vec2], indices: Vec<u32>) -> Geometry {
        let g = Geometry::new(Topology::Triangles);
        g.set_attribute("position", 3, positions.iter().flat_map(|p| p.to_array()).collect(), false);
        if !normals.is_empty() {
            g.set_attribute("normal", 3, normals.iter().flat_map(|p| p.to_array()).collect(), false);
        }
        if !uvs.is_empty() {
            g.set_attribute("uv", 2, uvs.iter().flat_map(|p| p.to_array()).collect(), false);
        }
        g.set_indices(Some(indices));
        g
    }
    /// Triangles without an index (every 3 vertices one face).
    pub fn from_mesh_unindexed(positions: &[Vec3], normals: &[Vec3], uvs: &[Vec2]) -> Geometry {
        let g = Geometry::new(Topology::Triangles);
        g.set_attribute("position", 3, positions.iter().flat_map(|p| p.to_array()).collect(), false);
        if !normals.is_empty() {
            g.set_attribute("normal", 3, normals.iter().flat_map(|p| p.to_array()).collect(), false);
        }
        if !uvs.is_empty() {
            g.set_attribute("uv", 2, uvs.iter().flat_map(|p| p.to_array()).collect(), false);
        }
        g
    }
    /// The built-in materials read `position` and `normal` (3), `uv` (2), `color`, `skin_index` and `skin_weight` (4); with
    /// another count of components they draw as if it weren't there.
    pub fn set_attribute(&self, name: &str, components: u32, data: Vec<f32>, dynamic: bool) {
        let mut d = self.0.lock();
        let mut a = Attribute { name: name.to_string(), components, data, dynamic, version: 1 };
        match d.attributes.iter_mut().find(|x| x.name == name) {
            Some(x) => {
                a.version = x.version + 1;
                *x = a
            }
            None => d.attributes.push(a),
        }
        d.version += 1;
        if name == "position" {
            d.bounds = None;
        }
    }
    /// Rewrite an attribute in place (same or smaller length; a longer one grows the buffer).
    pub fn update_attribute(&self, name: &str, data: &[f32]) {
        let mut d = self.0.lock();
        if let Some(a) = d.attributes.iter_mut().find(|x| x.name == name) {
            a.data.clear();
            a.data.extend_from_slice(data);
            a.version += 1;
            d.version += 1;
        }
    }
    pub fn attribute(&self, name: &str) -> Option<Attribute> {
        self.0.lock().attributes.iter().find(|a| a.name == name).cloned()
    }
    pub fn set_indices(&self, indices: Option<Vec<u32>>) {
        let mut d = self.0.lock();
        d.indices = indices;
        d.version += 1;
    }
    pub fn indices(&self) -> Option<Vec<u32>> {
        self.0.lock().indices.clone()
    }
    pub fn set_draw_range(&self, range: Option<(u32, u32)>) {
        self.0.lock().draw_range = range;
    }
    pub fn topology(&self) -> Topology {
        self.0.lock().topology
    }
    pub fn set_morph_targets(&self, targets: Vec<MorphTarget>) {
        let mut d = self.0.lock();
        d.morph_targets = targets;
        d.version += 1;
    }
    /// Bounding sphere (centre, radius) of the `position` attribute, cached.
    pub fn bounding_sphere(&self) -> (Vec3, f32) {
        let mut d = self.0.lock();
        if let Some(b) = d.bounds {
            return b;
        }
        let Some(a) = d.attributes.iter().find(|a| a.name == "position") else { return (Vec3::ZERO, 0.0) };
        let pts: Vec<Vec3> = a.data.chunks_exact(3).map(|c| Vec3::new(c[0], c[1], c[2])).collect();
        let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for p in &pts {
            min = min.min(*p);
            max = max.max(*p);
        }
        let centre = (min + max) * 0.5;
        let r2 = pts.iter().map(|p| p.distance_squared(centre)).fold(0.0f32, f32::max);
        let b = (centre, r2.sqrt());
        d.bounds = Some(b);
        b
    }
    /// Triangle list `(a, b, c)` positions for picking.
    pub fn triangles(&self) -> Vec<[Vec3; 3]> {
        let d = self.0.lock();
        let Some(a) = d.attributes.iter().find(|a| a.name == "position") else { return vec![] };
        let pts: Vec<Vec3> = a.data.chunks_exact(3).map(|c| Vec3::new(c[0], c[1], c[2])).collect();
        match &d.indices {
            Some(i) => i.chunks_exact(3).map(|t| [pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]]).collect(),
            None => pts.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect(),
        }
    }
    /// A copy with its own buffers.
    pub fn deep_clone(&self) -> Geometry {
        let d = self.0.lock();
        Geometry(Arc::new(Mutex::new(GeometryData {
            attributes: d.attributes.clone(),
            indices: d.indices.clone(),
            topology: d.topology,
            draw_range: d.draw_range,
            morph_targets: d.morph_targets.clone(),
            version: 1,
            bounds: None,
            released: false,
            gpu: None,
        })))
    }
    /// Drop the CPU copy of the vertex data once it is on the GPU (call after the first render). Keeps the bounding
    /// sphere, the attribute list and the draw range. With morph targets the base `position`/`normal` and the targets
    /// stay (they are morphed on the CPU each time the weights change). `triangles()` finds nothing afterwards, and
    /// an attribute changed later is uploaded alone. Does nothing (returns false) before the geometry was uploaded.
    pub fn release_cpu(&self) -> bool {
        let _ = self.bounding_sphere();
        let mut d = self.0.lock();
        if d.gpu.as_ref().is_none_or(|g| g.version != d.version) {
            return false;
        }
        let morphs = !d.morph_targets.is_empty();
        for a in d.attributes.iter_mut() {
            if morphs && (a.name == "position" || a.name == "normal") {
                continue;
            }
            a.data = Vec::new();
        }
        if let Some(i) = d.indices.as_mut() {
            *i = Vec::new();
        }
        d.released = true;
        true
    }
    pub(crate) fn lock(&self) -> MutexGuard<'_, GeometryData> {
        self.0.lock()
    }
}
