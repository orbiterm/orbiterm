//! glTF / GLB loading: meshes, node tree, materials with textures, skins, morph targets, extensions as raw JSON.
use crate::scene::*;
use anyhow::{anyhow, bail, ensure, Context, Result};
use glam::{Mat4, Quat, Vec2, Vec3};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

mod meshopt;

/// What a file added to a scene.
pub struct Loaded {
    /// The node holding the file's scene.
    pub root: NodeId,
    /// Node of each glTF node index.
    pub nodes: Vec<NodeId>,
    pub names: HashMap<String, NodeId>,
    pub materials: Vec<Material>,
    pub animations: Vec<Clip>,
    /// The file's top-level `extensions` as JSON (VRM lives here).
    pub extensions: serde_json::Value,
    /// The file's JSON text, whole.
    pub json: serde_json::Value,
}

pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub tracks: Vec<Track>,
}

pub struct Track {
    pub node: NodeId,
    pub path: TrackPath,
    pub times: Vec<f32>,
    pub values: Vec<f32>,
    pub interpolation: Interpolation,
}
#[derive(Clone, Copy, Debug)]
pub enum TrackPath {
    Translation,
    Rotation,
    Scale,
    Weights,
}
#[derive(Clone, Copy, Debug)]
pub enum Interpolation {
    Linear,
    Step,
    CubicSpline,
}

/// Parse `.glb` or `.gltf` (embedded buffers) bytes and add the default scene under `parent`.
pub fn load(scene: &mut Scene, parent: NodeId, bytes: &[u8]) -> Result<Loaded> {
    let (json, bin) = split(bytes)?;
    let mut f = File::new(json, bin)?;
    f.check_required()?;
    f.decode_images()?;
    let materials = f.build_materials()?;
    // The last one: for a mesh that names none.
    let default_material = {
        let m = Material::standard(Color::WHITE, 1.0, 0.0);
        m.write().side = Side::Double;
        m
    };
    let mut all_materials = materials;
    all_materials.push(default_material);

    // the node tree
    let n_nodes = f.json["nodes"].as_array().map(|a| a.len()).unwrap_or(0);
    let scene_index = f.json["scene"].as_u64().unwrap_or(0) as usize;
    let roots: Vec<usize> = match f.json["scenes"].get(scene_index) {
        Some(s) => s["nodes"].as_array().map(|a| a.iter().filter_map(|n| n.as_u64().map(|x| x as usize)).collect()).unwrap_or_default(),
        None => (0..n_nodes).collect(),
    };
    let mut root_node = Node::group();
    root_node.name = f.json["scenes"].get(scene_index).and_then(|s| s["name"].as_str()).unwrap_or("scene").to_string();
    let root = scene.add_child(parent, root_node);
    let mut ids: Vec<Option<NodeId>> = vec![None; n_nodes];
    let mut skinned: Vec<(NodeId, usize)> = vec![];
    let mut mesh_cache: HashMap<(usize, usize), (Geometry, usize)> = HashMap::new();
    for r in roots {
        let mut stack = vec![(r, root)];
        while let Some((ni, par)) = stack.pop() {
            ensure!(ni < n_nodes, "gltf: node index {ni}");
            ensure!(ids[ni].is_none(), "gltf: node {ni} used twice");
            let jn = f.json["nodes"][ni].clone();
            let mut node = Node::group();
            node.name = jn["name"].as_str().unwrap_or("").to_string();
            place(&mut node, &jn)?;
            let (mut children_prims, prim_names) = drawables(&mut f, &jn, &mut mesh_cache, &all_materials)?;
            let single = if children_prims.len() == 1 { children_prims.pop() } else { None };
            let id;
            if let Some(d) = single {
                let mut n = Node::drawable(d);
                (n.name, n.position, n.rotation, n.scale) = (node.name, node.position, node.rotation, node.scale);
                id = scene.add_child(par, n);
            } else {
                id = scene.add_child(par, node);
                for (d, name) in children_prims.into_iter().zip(prim_names) {
                    let mut n = Node::drawable(d);
                    n.name = name;
                    scene.add_child(id, n);
                }
            }
            if let (Some(si), true) = (jn["skin"].as_u64(), jn["mesh"].is_u64()) {
                skinned.push((id, si as usize));
            }
            ids[ni] = Some(id);
            if let Some(ch) = jn["children"].as_array() {
                for c in ch.iter().rev() {
                    if let Some(c) = c.as_u64() {
                        stack.push((c as usize, id));
                    }
                }
            }
        }
    }
    scene.update_world();

    bind_skins(scene, &mut f, &ids, skinned)?;
    let animations = clips(&mut f, &ids)?;
    let mut names = HashMap::new();
    for (i, id) in ids.iter().enumerate() {
        if let (Some(id), Some(n)) = (id, f.json["nodes"][i]["name"].as_str()) {
            names.entry(n.to_string()).or_insert(*id);
        }
    }
    let nodes: Vec<NodeId> = ids.into_iter().map(|i| i.unwrap_or(root)).collect();
    Ok(Loaded {
        root,
        nodes,
        names,
        materials: all_materials,
        animations,
        extensions: f.json["extensions"].clone(),
        json: f.json,
    })
}

/// Where a node of the file stands.
fn place(node: &mut Node, jn: &Value) -> Result<()> {
    if let Some(m) = jn["matrix"].as_array() {
        let v: Vec<f32> = m.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
        ensure!(v.len() == 16, "gltf: node matrix");
        let (s, r, t) = Mat4::from_cols_slice(&v).to_scale_rotation_translation();
        (node.scale, node.rotation, node.position) = (s, r, t);
    } else {
        if let Some(t) = vec3_of(&jn["translation"]) {
            node.position = t;
        }
        if let Some(a) = jn["rotation"].as_array() {
            if a.len() == 4 {
                let q: Vec<f32> = a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
                node.rotation = Quat::from_xyzw(q[0], q[1], q[2], q[3]).normalize();
            }
        }
        if let Some(s) = vec3_of(&jn["scale"]) {
            node.scale = s;
        }
    }
    Ok(())
}

/// What a node draws: one for each primitive of its mesh, and the mesh's name. The last of `all_materials` is for those that name none.
fn drawables(f: &mut File, jn: &Value, mesh_cache: &mut HashMap<(usize, usize), (Geometry, usize)>, all_materials: &[Material]) -> Result<(Vec<Drawable>, Vec<String>)> {
    let def_index = all_materials.len() - 1;
    let mut children_prims: Vec<Drawable> = vec![];
    let mut prim_names: Vec<String> = vec![];
    if let Some(mi) = jn["mesh"].as_u64() {
        let mi = mi as usize;
        let mesh = f.json["meshes"].get(mi).ok_or_else(|| anyhow!("gltf: mesh {mi}"))?.clone();
        let prims = mesh["primitives"].as_array().cloned().unwrap_or_default();
        let node_w: Vec<f32> = f.floats(&jn["weights"]).or_else(|| f.floats(&mesh["weights"])).unwrap_or_default();
        for (pi, p) in prims.iter().enumerate() {
            let (geo, mat_i) = match mesh_cache.get(&(mi, pi)) {
                Some(c) => c.clone(),
                None => {
                    let c = f.build_primitive(&mesh, p)?;
                    mesh_cache.insert((mi, pi), c.clone());
                    c
                }
            };
            let material = all_materials.get(if p["material"].is_u64() { mat_i } else { def_index }).cloned().unwrap_or_else(|| all_materials[def_index].clone());
            let mut d = Drawable::new(geo, material);
            d.morph_weights = node_w.clone();
            let n_targets = p["targets"].as_array().map(|a| a.len()).unwrap_or(0);
            if d.morph_weights.len() < n_targets {
                d.morph_weights.resize(n_targets, 0.0);
            }
            children_prims.push(d);
            prim_names.push(mesh["name"].as_str().unwrap_or("").to_string());
        }
    }
    Ok((children_prims, prim_names))
}

/// Hangs the meshes that have a skin on its joints.
fn bind_skins(scene: &mut Scene, f: &mut File, ids: &[Option<NodeId>], skinned: Vec<(NodeId, usize)>) -> Result<()> {
    let skins = f.json["skins"].as_array().cloned().unwrap_or_default();
    for (id, si) in skinned {
        let Some(sk) = skins.get(si) else { continue };
        let joints: Vec<NodeId> = sk["joints"].as_array().map(|a| a.iter().filter_map(|j| j.as_u64().and_then(|j| ids.get(j as usize).copied().flatten())).collect()).unwrap_or_default();
        let mut ibm: Vec<Mat4> = match sk["inverseBindMatrices"].as_u64() {
            Some(a) => f.accessor_f32(a as usize)?.0.chunks_exact(16).map(Mat4::from_cols_slice).collect(),
            None => vec![],
        };
        ibm.resize(joints.len(), Mat4::IDENTITY);
        let kids: Vec<NodeId> = scene.node(id).children().to_vec();
        let set = |d: &mut Drawable| d.skin = Some(Skeleton { joints: joints.clone(), inverse_bind: ibm.clone(), bind_matrix: Mat4::IDENTITY });
        match &mut scene.node_mut(id).kind {
            NodeKind::Mesh(d) => set(d),
            _ => {
                for k in kids {
                    if let NodeKind::Mesh(d) = &mut scene.node_mut(k).kind {
                        set(d);
                    }
                }
            }
        }
    }
    Ok(())
}

/// The file's animations.
fn clips(f: &mut File, ids: &[Option<NodeId>]) -> Result<Vec<Clip>> {
    let mut animations = vec![];
    for a in f.json["animations"].as_array().cloned().unwrap_or_default() {
        let samplers = a["samplers"].as_array().cloned().unwrap_or_default();
        let mut tracks = vec![];
        let mut duration = 0.0f32;
        for ch in a["channels"].as_array().cloned().unwrap_or_default() {
            let (Some(si), Some(ni)) = (ch["sampler"].as_u64(), ch["target"]["node"].as_u64()) else { continue };
            let Some(node) = ids.get(ni as usize).copied().flatten() else { continue };
            let path = match ch["target"]["path"].as_str() {
                Some("translation") => TrackPath::Translation,
                Some("rotation") => TrackPath::Rotation,
                Some("scale") => TrackPath::Scale,
                Some("weights") => TrackPath::Weights,
                _ => continue,
            };
            let Some(s) = samplers.get(si as usize) else { continue };
            let times = f.accessor_f32(s["input"].as_u64().ok_or_else(|| anyhow!("gltf: sampler input"))? as usize)?.0;
            let values = f.accessor_f32(s["output"].as_u64().ok_or_else(|| anyhow!("gltf: sampler output"))? as usize)?.0;
            let interpolation = match s["interpolation"].as_str() {
                Some("STEP") => Interpolation::Step,
                Some("CUBICSPLINE") => Interpolation::CubicSpline,
                _ => Interpolation::Linear,
            };
            if let Some(t) = times.last() {
                duration = duration.max(*t);
            }
            tracks.push(Track { node, path, times, values, interpolation });
        }
        animations.push(Clip { name: a["name"].as_str().unwrap_or("").to_string(), duration, tracks });
    }
    Ok(animations)
}

fn vec3_of(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    Some(Vec3::new(a[0].as_f64()? as f32, a[1].as_f64()? as f32, a[2].as_f64()? as f32))
}

fn split(bytes: &[u8]) -> Result<(Value, Option<Vec<u8>>)> {
    if bytes.len() >= 12 && &bytes[0..4] == b"glTF" {
        let total = (u32::from_le_bytes(bytes[8..12].try_into()?) as usize).min(bytes.len());
        let (mut json, mut bin) = (None, None);
        let mut p = 12;
        while p + 8 <= total {
            let len = u32::from_le_bytes(bytes[p..p + 4].try_into()?) as usize;
            let kind = &bytes[p + 4..p + 8];
            ensure!(p + 8 + len <= bytes.len(), "glb: chunk past the end");
            let data = &bytes[p + 8..p + 8 + len];
            if kind == b"JSON" {
                json = Some(serde_json::from_slice(data).context("glb: JSON chunk")?);
            } else if kind == b"BIN\0" && bin.is_none() {
                bin = Some(data.to_vec());
            }
            p += 8 + len;
        }
        Ok((json.ok_or_else(|| anyhow!("glb: no JSON chunk"))?, bin))
    } else {
        Ok((serde_json::from_slice(bytes).context("gltf: JSON")?, None))
    }
}

fn base64(s: &str) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' | b' ' => continue,
            _ => bail!("gltf: bad base64"),
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Ok(out)
}

/// The image a texture shows.
fn image_of(texture: &Value) -> Option<usize> {
    texture["source"].as_u64().or_else(|| texture["extensions"]["EXT_texture_webp"]["source"].as_u64()).map(|i| i as usize)
}

fn data_uri(uri: &str) -> Result<Vec<u8>> {
    let rest = uri.strip_prefix("data:").ok_or_else(|| anyhow!("gltf: external file {uri} is not supported"))?;
    let (head, data) = rest.split_once(',').ok_or_else(|| anyhow!("gltf: data uri"))?;
    ensure!(head.ends_with(";base64"), "gltf: data uri");
    base64(data)
}

struct File {
    json: Value,
    buffers: Vec<Vec<u8>>,
    /// Decoded buffer views by index (meshopt ones are decoded on first use).
    views: HashMap<usize, Vec<u8>>,
    /// By the image's index.
    decoded: HashMap<usize, image::RgbaImage>,
    images: HashMap<(usize, bool, usize), Texture>,
}

impl File {
    fn new(json: Value, bin: Option<Vec<u8>>) -> Result<File> {
        let mut buffers = vec![];
        let mut bin = bin;
        for b in json["buffers"].as_array().cloned().unwrap_or_default() {
            match b["uri"].as_str() {
                Some(u) => buffers.push(data_uri(u)?),
                None => buffers.push(bin.take().unwrap_or_default()),
            }
        }
        Ok(File { json, buffers, views: HashMap::new(), decoded: HashMap::new(), images: HashMap::new() })
    }

    fn check_required(&self) -> Result<()> {
        const OK: &[&str] = &[
            "EXT_meshopt_compression",
            "KHR_mesh_quantization",
            "EXT_texture_webp",
            "KHR_texture_transform",
            "KHR_materials_emissive_strength",
            "KHR_materials_unlit",
            "KHR_materials_clearcoat",
            "KHR_materials_ior",
            "KHR_materials_specular",
            "KHR_materials_sheen",
            "KHR_materials_pbrSpecularGlossiness",
        ];
        for e in self.json["extensionsRequired"].as_array().cloned().unwrap_or_default() {
            let name = e.as_str().unwrap_or("");
            ensure!(OK.contains(&name), "gltf: required extension {name} is not supported");
        }
        Ok(())
    }

    fn floats(&self, v: &Value) -> Option<Vec<f32>> {
        v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect())
    }

    fn view(&mut self, i: usize) -> Result<&Vec<u8>> {
        if !self.views.contains_key(&i) {
            let v = self.json["bufferViews"].get(i).ok_or_else(|| anyhow!("gltf: bufferView {i}"))?.clone();
            let data = if let Some(mo) = v["extensions"].get("EXT_meshopt_compression") {
                let buf = self.buffers.get(mo["buffer"].as_u64().unwrap_or(0) as usize).ok_or_else(|| anyhow!("gltf: meshopt buffer"))?;
                let off = mo["byteOffset"].as_u64().unwrap_or(0) as usize;
                let len = mo["byteLength"].as_u64().unwrap_or(0) as usize;
                ensure!(off + len <= buf.len(), "gltf: meshopt range");
                let src = &buf[off..off + len];
                let stride = mo["byteStride"].as_u64().unwrap_or(0) as usize;
                let count = mo["count"].as_u64().unwrap_or(0) as usize;
                match mo["mode"].as_str().unwrap_or("ATTRIBUTES") {
                    "ATTRIBUTES" => {
                        let mut d = meshopt::decode_vertices(src, count, stride)?;
                        meshopt::filter(mo["filter"].as_str().unwrap_or("NONE"), &mut d, count, stride)?;
                        d
                    }
                    "TRIANGLES" => {
                        let idx = meshopt::decode_triangles(src, count)?;
                        pack_indices(&idx, stride)
                    }
                    "INDICES" => bail!("gltf: meshopt INDICES mode is not supported"),
                    m => bail!("gltf: meshopt mode {m}"),
                }
            } else {
                let buf = self.buffers.get(v["buffer"].as_u64().unwrap_or(0) as usize).ok_or_else(|| anyhow!("gltf: buffer of view {i}"))?;
                let off = v["byteOffset"].as_u64().unwrap_or(0) as usize;
                let len = v["byteLength"].as_u64().unwrap_or(0) as usize;
                ensure!(off + len <= buf.len(), "gltf: bufferView {i} past its buffer");
                buf[off..off + len].to_vec()
            };
            self.views.insert(i, data);
        }
        Ok(&self.views[&i])
    }

    /// (values as f32, components per element), normalised integers converted, sparse applied.
    fn accessor_f32(&mut self, ai: usize) -> Result<(Vec<f32>, usize)> {
        let a = self.json["accessors"].get(ai).ok_or_else(|| anyhow!("gltf: accessor {ai}"))?.clone();
        let comps = match a["type"].as_str().unwrap_or("SCALAR") {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" | "MAT2" => 4,
            "MAT3" => 9,
            "MAT4" => 16,
            t => bail!("gltf: accessor type {t}"),
        };
        let count = a["count"].as_u64().unwrap_or(0) as usize;
        let ct = a["componentType"].as_u64().unwrap_or(5126);
        let size = match ct {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => bail!("gltf: component type {ct}"),
        };
        let norm = a["normalized"].as_bool().unwrap_or(false);
        let mut out = vec![0f32; count * comps];
        let read = |b: &[u8]| -> f32 {
            match ct {
                5120 => {
                    let v = b[0] as i8 as f32;
                    if norm { (v / 127.0).max(-1.0) } else { v }
                }
                5121 => {
                    let v = b[0] as f32;
                    if norm { v / 255.0 } else { v }
                }
                5122 => {
                    let v = i16::from_le_bytes([b[0], b[1]]) as f32;
                    if norm { (v / 32767.0).max(-1.0) } else { v }
                }
                5123 => {
                    let v = u16::from_le_bytes([b[0], b[1]]) as f32;
                    if norm { v / 65535.0 } else { v }
                }
                5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32,
                _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            }
        };
        if let Some(bv) = a["bufferView"].as_u64() {
            let bvj = self.json["bufferViews"][bv as usize].clone();
            let stride = bvj["byteStride"].as_u64().map(|s| s as usize).unwrap_or(0);
            let off = a["byteOffset"].as_u64().unwrap_or(0) as usize;
            let elem = size * comps;
            let stride = if stride == 0 { elem } else { stride };
            let data = self.view(bv as usize)?;
            ensure!(count == 0 || off + (count - 1) * stride + elem <= data.len(), "gltf: accessor {ai} past its view");
            for i in 0..count {
                for c in 0..comps {
                    // matrices are padded per column to 4 bytes; only the 1 and 2 byte cases differ
                    let o = off + i * stride + c * size;
                    out[i * comps + c] = read(&data[o..o + size]);
                }
            }
        }
        if let Some(sp) = a.get("sparse") {
            let n = sp["count"].as_u64().unwrap_or(0) as usize;
            let (iv, ioff, ict) = (sp["indices"]["bufferView"].as_u64().unwrap_or(0) as usize, sp["indices"]["byteOffset"].as_u64().unwrap_or(0) as usize, sp["indices"]["componentType"].as_u64().unwrap_or(5125));
            let (vv, voff) = (sp["values"]["bufferView"].as_u64().unwrap_or(0) as usize, sp["values"]["byteOffset"].as_u64().unwrap_or(0) as usize);
            let idx: Vec<usize> = {
                let d = self.view(iv)?;
                let w = match ict { 5121 => 1, 5123 => 2, _ => 4 };
                ensure!(ioff + n * w <= d.len(), "gltf: sparse indices");
                (0..n).map(|k| match w { 1 => d[ioff + k] as usize, 2 => u16::from_le_bytes([d[ioff + 2 * k], d[ioff + 2 * k + 1]]) as usize, _ => u32::from_le_bytes(d[ioff + 4 * k..ioff + 4 * k + 4].try_into().unwrap()) as usize }).collect()
            };
            let d = self.view(vv)?;
            ensure!(voff + n * size * comps <= d.len(), "gltf: sparse values");
            for (k, i) in idx.into_iter().enumerate() {
                ensure!(i < count, "gltf: sparse index");
                for c in 0..comps {
                    let o = voff + (k * comps + c) * size;
                    out[i * comps + c] = read(&d[o..o + size]);
                }
            }
        }
        Ok((out, comps))
    }

    fn accessor_u32(&mut self, ai: usize) -> Result<Vec<u32>> {
        let a = self.json["accessors"].get(ai).ok_or_else(|| anyhow!("gltf: accessor {ai}"))?.clone();
        let ct = a["componentType"].as_u64().unwrap_or(5125);
        let count = a["count"].as_u64().unwrap_or(0) as usize;
        let bv = a["bufferView"].as_u64().ok_or_else(|| anyhow!("gltf: indices without a view"))? as usize;
        let off = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = self.json["bufferViews"][bv]["byteStride"].as_u64().map(|s| s as usize);
        let w = match ct { 5121 => 1, 5123 => 2, 5125 => 4, _ => bail!("gltf: index type {ct}") };
        let stride = stride.filter(|s| *s > 0).unwrap_or(w);
        let d = self.view(bv)?;
        ensure!(count == 0 || off + (count - 1) * stride + w <= d.len(), "gltf: indices past their view");
        Ok((0..count)
            .map(|i| {
                let o = off + i * stride;
                match w {
                    1 => d[o] as u32,
                    2 => u16::from_le_bytes([d[o], d[o + 1]]) as u32,
                    _ => u32::from_le_bytes(d[o..o + 4].try_into().unwrap()),
                }
            })
            .collect())
    }

    fn build_primitive(&mut self, mesh: &Value, p: &Value) -> Result<(Geometry, usize)> {
        let mode = p["mode"].as_u64().unwrap_or(4);
        let topology = match mode {
            0 => Topology::Points,
            1 | 2 | 3 => Topology::Lines,
            4 | 5 | 6 => Topology::Triangles,
            m => bail!("gltf: primitive mode {m}"),
        };
        let geo = Geometry::new(topology);
        let attrs = p["attributes"].as_object().ok_or_else(|| anyhow!("gltf: primitive without attributes"))?;
        let names = [("POSITION", "position"), ("NORMAL", "normal"), ("TANGENT", "tangent"), ("TEXCOORD_0", "uv"), ("TEXCOORD_1", "uv1"), ("COLOR_0", "color"), ("JOINTS_0", "skin_index"), ("WEIGHTS_0", "skin_weight")];
        let mut vcount = 0;
        for (g, n) in names {
            if let Some(ai) = attrs.get(g).and_then(|a| a.as_u64()) {
                let (data, comps) = self.accessor_f32(ai as usize)?;
                if g == "POSITION" {
                    vcount = data.len() / 3;
                }
                geo.set_attribute(n, comps as u32, data, false);
            }
        }
        ensure!(vcount > 0, "gltf: primitive without positions");
        let mut idx = match p["indices"].as_u64() {
            Some(ai) => self.accessor_u32(ai as usize)?,
            None => (0..vcount as u32).collect(),
        };
        ensure!(idx.iter().all(|i| (*i as usize) < vcount), "gltf: an index is past the vertices");
        idx = match mode {
            5 => (2..idx.len()).flat_map(|i| if i % 2 == 0 { [idx[i - 2], idx[i - 1], idx[i]] } else { [idx[i - 1], idx[i - 2], idx[i]] }).collect(),
            6 => (2..idx.len()).flat_map(|i| [idx[0], idx[i - 1], idx[i]]).collect(),
            2 => (0..idx.len()).flat_map(|i| [idx[i], idx[(i + 1) % idx.len()]]).collect(),
            3 => (1..idx.len()).flat_map(|i| [idx[i - 1], idx[i]]).collect(),
            _ => {
                if topology == Topology::Triangles {
                    idx.truncate(idx.len() / 3 * 3);
                }
                idx
            }
        };
        if topology == Topology::Triangles && geo.attribute("normal").is_none() {
            let pos = geo.attribute("position").unwrap().data;
            let mut n = vec![Vec3::ZERO; vcount];
            for t in idx.chunks_exact(3) {
                let v = |i: u32| Vec3::new(pos[i as usize * 3], pos[i as usize * 3 + 1], pos[i as usize * 3 + 2]);
                let fn_ = (v(t[1]) - v(t[0])).cross(v(t[2]) - v(t[0]));
                for i in t {
                    n[*i as usize] += fn_;
                }
            }
            geo.set_attribute("normal", 3, n.iter().flat_map(|v| v.normalize_or_zero().to_array()).collect(), false);
        }
        geo.set_indices(Some(idx));
        // morph targets
        if let Some(ts) = p["targets"].as_array() {
            let tn: Vec<String> = mesh["extras"]["targetNames"].as_array().map(|a| a.iter().map(|s| s.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
            let mut out = vec![];
            for (i, t) in ts.iter().enumerate() {
                let position = match t["POSITION"].as_u64() {
                    Some(a) => self.accessor_f32(a as usize)?.0,
                    None => vec![0.0; vcount * 3],
                };
                let normal = match t["NORMAL"].as_u64() {
                    Some(a) => self.accessor_f32(a as usize)?.0,
                    None => vec![],
                };
                out.push(MorphTarget { name: tn.get(i).cloned().unwrap_or_else(|| format!("target{i}")), position, normal });
            }
            geo.set_morph_targets(out);
        }
        Ok((geo, p["material"].as_u64().unwrap_or(0) as usize))
    }

    /// The pictures the textures use, all at the same time: they are nearly all of the time a model takes.
    fn decode_images(&mut self) -> Result<()> {
        let used: BTreeSet<usize> = self.json["textures"].as_array().into_iter().flatten().filter_map(image_of).collect();
        let mut files = vec![];
        for src in used {
            let img = self.json["images"].get(src).ok_or_else(|| anyhow!("gltf: image {src}"))?.clone();
            files.push((src, match (img["bufferView"].as_u64(), img["uri"].as_str()) {
                (Some(bv), _) => self.view(bv as usize)?.clone(),
                (None, Some(u)) => data_uri(u)?,
                _ => bail!("gltf: image {src} has no data"),
            }));
        }
        self.decoded = std::thread::scope(|s| {
            let jobs: Vec<_> = files.iter().map(|(src, bytes)| (*src, s.spawn(|| image::load_from_memory(bytes).map(|i| i.to_rgba8())))).collect();
            jobs.into_iter()
                .map(|(src, job)| {
                    let rgba = job.join().map_err(|_| anyhow!("gltf: decoding image {src} panicked"))?;
                    Ok((src, rgba.with_context(|| format!("gltf: decoding image {src}"))?))
                })
                .collect::<Result<_>>()
        })?;
        Ok(())
    }

    fn texture(&mut self, ti: usize, srgb: bool) -> Result<Texture> {
        let t = self.json["textures"].get(ti).ok_or_else(|| anyhow!("gltf: texture {ti}"))?.clone();
        let src = image_of(&t).ok_or_else(|| anyhow!("gltf: texture {ti} has no image"))?;
        let samp = t["sampler"].as_u64().map(|s| s as usize).unwrap_or(usize::MAX);
        if let Some(c) = self.images.get(&(src, srgb, samp)) {
            return Ok(c.clone());
        }
        let rgba = self.decoded.get(&src).ok_or_else(|| anyhow!("gltf: image {src}"))?;
        let (w, h) = rgba.dimensions();
        let mut o = TextureOptions { srgb, ..TextureOptions::default() };
        if let Some(s) = self.json["samplers"].get(samp) {
            let wrap = |v: Option<u64>| match v {
                Some(33071) => Wrap::Clamp,
                Some(33648) => Wrap::Mirror,
                _ => Wrap::Repeat,
            };
            o.wrap_s = wrap(s["wrapS"].as_u64());
            o.wrap_t = wrap(s["wrapT"].as_u64());
            o.mag = if s["magFilter"].as_u64() == Some(9728) { Filter::Nearest } else { Filter::Linear };
            let min = s["minFilter"].as_u64();
            o.mips = !matches!(min, Some(9728) | Some(9729));
            o.min = if matches!(min, Some(9728) | Some(9984) | Some(9986)) { Filter::Nearest } else { Filter::Linear };
        } else {
            o.wrap_s = Wrap::Repeat;
            o.wrap_t = Wrap::Repeat;
        }
        let tex = Texture::from_rgba8(w, h, rgba.as_raw().clone(), o);
        self.images.insert((src, srgb, samp), tex.clone());
        Ok(tex)
    }

    fn slot(&mut self, info: &Value, srgb: bool) -> Result<Option<TextureSlot>> {
        let Some(ti) = info["index"].as_u64() else { return Ok(None) };
        let tex = self.texture(ti as usize, srgb)?;
        let mut s = TextureSlot::from(tex);
        s.uv_set = info["texCoord"].as_u64().unwrap_or(0).min(1) as u8;
        if let Some(tt) = info["extensions"].get("KHR_texture_transform") {
            if let Some(o) = tt["offset"].as_array() {
                s.offset = Vec2::new(o[0].as_f64().unwrap_or(0.0) as f32, o[1].as_f64().unwrap_or(0.0) as f32);
            }
            if let Some(o) = tt["scale"].as_array() {
                s.repeat = Vec2::new(o[0].as_f64().unwrap_or(1.0) as f32, o[1].as_f64().unwrap_or(1.0) as f32);
            }
            if let Some(c) = tt["texCoord"].as_u64() {
                s.uv_set = c.min(1) as u8;
            }
        }
        Ok(Some(s))
    }

    fn build_materials(&mut self) -> Result<Vec<Material>> {
        let list = self.json["materials"].as_array().cloned().unwrap_or_default();
        let mut out = vec![];
        for m in list {
            let ext = &m["extensions"];
            let unlit = ext.get("KHR_materials_unlit").is_some();
            let pbr = &m["pbrMetallicRoughness"];
            let mut d = MaterialData::new(if ext.get("KHR_materials_clearcoat").is_some() || ext.get("KHR_materials_sheen").is_some() || ext.get("KHR_materials_specular").is_some() || ext.get("KHR_materials_ior").is_some() { MaterialKind::Physical } else if unlit { MaterialKind::Basic } else { MaterialKind::Standard });
            let bc = self.floats(&pbr["baseColorFactor"]).unwrap_or_else(|| vec![1.0; 4]);
            d.color = Color::linear(bc[0], bc[1], bc[2]);
            d.opacity = *bc.get(3).unwrap_or(&1.0);
            d.roughness = pbr["roughnessFactor"].as_f64().unwrap_or(1.0) as f32;
            d.metalness = pbr["metallicFactor"].as_f64().unwrap_or(1.0) as f32;
            d.map = self.slot(&pbr["baseColorTexture"], true)?;
            if let Some(s) = self.slot(&pbr["metallicRoughnessTexture"], false)? {
                d.roughness_map = Some(s.clone());
                d.metalness_map = Some(s);
            }
            if let Some(s) = self.slot(&m["normalTexture"], false)? {
                d.normal_map = Some(s);
                let k = m["normalTexture"]["scale"].as_f64().unwrap_or(1.0) as f32;
                // As GLTFLoader: the tangents are worked out from the uv, whose v goes down in a glTF.
                d.normal_scale = Vec2::new(k, -k);
            }
            if let Some(s) = self.slot(&m["occlusionTexture"], false)? {
                d.ao_map = Some(s);
                d.ao_intensity = m["occlusionTexture"]["strength"].as_f64().unwrap_or(1.0) as f32;
            }
            if let Some(e) = self.floats(&m["emissiveFactor"]) {
                d.emissive = Color::linear(e[0], e[1], e[2]);
            }
            d.emissive_map = self.slot(&m["emissiveTexture"], true)?;
            if let Some(k) = ext["KHR_materials_emissive_strength"]["emissiveStrength"].as_f64() {
                d.emissive_intensity = k as f32;
            }
            if let Some(cc) = ext.get("KHR_materials_clearcoat") {
                d.clearcoat = cc["clearcoatFactor"].as_f64().unwrap_or(0.0) as f32;
                d.clearcoat_roughness = cc["clearcoatRoughnessFactor"].as_f64().unwrap_or(0.0) as f32;
            }
            if let Some(i) = ext["KHR_materials_ior"]["ior"].as_f64() {
                d.ior = i as f32;
            }
            if let Some(sp) = ext.get("KHR_materials_specular") {
                d.specular_intensity = sp["specularFactor"].as_f64().unwrap_or(1.0) as f32;
                if let Some(c) = self.floats(&sp["specularColorFactor"]) {
                    d.specular_color = Color::linear(c[0], c[1], c[2]);
                }
            }
            if let Some(sh) = ext.get("KHR_materials_sheen") {
                if let Some(c) = self.floats(&sh["sheenColorFactor"]) {
                    d.sheen_color = Color::linear(c[0], c[1], c[2]);
                    d.sheen = 1.0;
                }
                d.sheen_roughness = sh["sheenRoughnessFactor"].as_f64().unwrap_or(0.0) as f32;
            }
            d.side = if m["doubleSided"].as_bool().unwrap_or(false) { Side::Double } else { Side::Front };
            match m["alphaMode"].as_str() {
                Some("BLEND") => d.transparent = true,
                Some("MASK") => d.alpha_test = m["alphaCutoff"].as_f64().unwrap_or(0.5) as f32,
                _ => d.opacity = 1.0,
            }
            if self.json["meshes"].as_array().map(|ms| ms.iter().any(|me| me["primitives"].as_array().map(|ps| ps.iter().any(|p| p["attributes"].get("COLOR_0").is_some() && p["material"].as_u64() == Some(out.len() as u64))).unwrap_or(false))).unwrap_or(false) {
                d.vertex_colors = true;
            }
            out.push(Material::new(d));
        }
        Ok(out)
    }
}

fn pack_indices(idx: &[u32], stride: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(idx.len() * stride);
    for i in idx {
        if stride == 2 {
            out.extend_from_slice(&(*i as u16).to_le_bytes());
        } else {
            out.extend_from_slice(&i.to_le_bytes());
        }
    }
    out
}
