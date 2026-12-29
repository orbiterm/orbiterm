//! Binary FBX (7.x) reader for Mixamo animation exports: the node hierarchy with local rest transforms and the animation
//! clips, with the same numbers three.js's FBXLoader gives. No meshes are built.

mod maths;
mod tracks;
mod tree;

use maths::*;
use tracks::*;
use tree::*;
use anyhow::{Result, anyhow, bail};
use orbiterm_gpu::{Quat, Vec3};
use std::collections::{HashMap, HashSet};

/// One scene node (a FBX model) with its local transform, as left on the Object3D.
pub struct FbxNode {
    pub name: String,
    pub parent: Option<usize>,
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrackKind {
    Quaternion,
    Position,
    Scale,
}

#[derive(Clone)]
/// Keyframes for one node. `values` has 4 floats per key (x, y, z, w) for quaternions, else 3.
pub struct Track {
    pub node: String,
    pub kind: TrackKind,
    pub times: Vec<f32>,
    pub values: Vec<f32>,
}

pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub tracks: Vec<Track>,
}

pub struct FbxAsset {
    /// Parents come before their children.
    pub nodes: Vec<FbxNode>,
    pub clips: Vec<Clip>,
}

impl FbxAsset {
    /// The first node with this (sanitised) name.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.nodes.iter().position(|n| n.name == name)
    }

    /// The rest rotation in world space: the product of the local rotations from the root down.
    pub fn world_quat(&self, i: usize) -> Quat {
        let mut chain = vec![i];
        let mut cur = i;
        while let Some(p) = self.nodes[cur].parent {
            chain.push(p);
            cur = p;
        }
        let mut q = Quat::IDENTITY;
        for &n in chain.iter().rev() {
            q *= self.nodes[n].rotation;
        }
        q
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Binary reader

// ---------------------------------------------------------------------------------------------------------------------
// FBX tree as the loader reads it

/// Object ids are kept as the numbers the loader sees (64-bit ints turned into doubles).
type Id = u64;
fn id_key(n: f64) -> Id {
    (if n == 0.0 { 0.0 } else { n }).to_bits()
}

/// The order a JS object lists numeric keys: array-index-like ids ascending first, all others in file order.
fn js_key_order<T>(items: Vec<(f64, T)>) -> Vec<(f64, T)> {
    let mut seen = HashSet::new();
    let mut idx: Vec<(f64, T)> = Vec::new();
    let mut rest: Vec<(f64, T)> = Vec::new();
    for (id, v) in items {
        if !seen.insert(id_key(id)) {
            continue;
        }
        if id.fract() == 0.0 && (0.0..=4294967294.0).contains(&id) {
            idx.push((id, v));
        } else {
            rest.push((id, v));
        }
    }
    idx.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    idx.extend(rest);
    idx
}

/// Name cleanup for Object3D names: whitespace becomes `_`, and `[ ] . : /` are dropped.
fn sanitize(name: &str) -> String {
    name.chars().map(|c| if c.is_whitespace() { '_' } else { c }).filter(|c| !"[].:/".contains(*c)).collect()
}

struct Conn {
    id: f64,
    rel: Option<String>,
}

#[derive(Default)]
struct Links {
    parents: Vec<Conn>,
    children: Vec<Conn>,
}

/// A Properties70 entry: the vector (for Vector/Color/Lcl types) or the single value.
#[derive(Clone, Copy, Default)]
struct PVal {
    vec: Option<[f64; 3]>,
    num: Option<f64>,
}

fn properties70(node: &RawNode) -> HashMap<String, PVal> {
    let mut out = HashMap::new();
    for p70 in node.children.iter().filter(|c| c.name == "Properties70") {
        for p in p70.children.iter().filter(|c| c.name == "P") {
            let (Some(name), Some(t1)) = (p.props.first().and_then(Prop::str), p.props.get(1).and_then(Prop::str)) else { continue };
            let name = name.strip_prefix("Lcl ").map_or(name.to_string(), |r| format!("Lcl_{r}"));
            let t1 = t1.strip_prefix("Lcl ").map_or(t1.to_string(), |r| format!("Lcl_{r}"));
            let mut v = PVal::default();
            if matches!(t1.as_str(), "Color" | "ColorRGB" | "Vector" | "Vector3D") || t1.starts_with("Lcl_") {
                let g = |i: usize| p.props.get(i).and_then(Prop::num);
                if let (Some(x), Some(y), Some(z)) = (g(4), g(5), g(6)) {
                    v.vec = Some([x, y, z]);
                }
            } else {
                v.num = p.props.get(4).and_then(Prop::num);
            }
            out.insert(name, v);
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------------
// Matrices and quaternions in double precision (column-major, like three.js)

type Q = [f64; 4]; // x, y, z, w

// ---------------------------------------------------------------------------------------------------------------------
// Scene graph

struct Obj {
    id: f64,
    name: String,
    td: TransformData,
    parent: Option<usize>,
    children: Vec<usize>,
    pos: [f64; 3],
    quat: Q,
    scale: [f64; 3],
    matrix: M,
    world: M,
    reached: bool,
}

struct RawModel {
    name: String,
    props: HashMap<String, PVal>,
}

struct Curve {
    times: Vec<f64>,
    values: Vec<f64>,
}

#[derive(Default)]
struct CurveNode {
    x: Option<Curve>,
    y: Option<Curve>,
    z: Option<Curve>,
}

fn node_id(n: &RawNode) -> Option<f64> {
    n.props.first().and_then(Prop::num)
}

fn node_name(n: &RawNode) -> String {
    n.props.get(1).and_then(Prop::str).unwrap_or("").to_string()
}

fn array_child<'a>(n: &'a RawNode, name: &str) -> Option<&'a Vec<f64>> {
    n.children.iter().rev().find(|c| c.name == name).and_then(|c| match c.props.first() {
        Some(Prop::Arr(a)) => Some(a),
        _ => None,
    })
}

/// Reads a binary FBX file: scene nodes with rest transforms plus its animation clips.
pub fn parse(bytes: &[u8]) -> Result<FbxAsset> {
    const MAGIC: &[u8] = b"Kaydara FBX Binary  \0";
    if !bytes.starts_with(MAGIC) {
        bail!("fbx: not a binary FBX file");
    }
    let mut r = Reader { b: bytes, p: 23 };
    let version = r.u32()?;
    if version < 6400 {
        bail!("fbx: version {version} is not supported");
    }
    let mut top: Vec<RawNode> = Vec::new();
    while !end_of_content(&r) {
        if let Some(n) = parse_node(&mut r, version)? {
            top.push(n);
        }
    }
    let last = |name: &str| top.iter().rev().find(|n| n.name == name);

    let links = read_links(last("Connections"));
    let objects = last("Objects");
    let keyed = |kind: &str| -> Vec<(f64, &RawNode)> {
        let items = objects
            .map(|o| o.children.iter().filter(|c| c.name == kind).filter_map(|c| node_id(c).map(|id| (id, c))).collect())
            .unwrap_or_default();
        js_key_order(items)
    };

    // Models become scene nodes.
    let models: Vec<(f64, RawModel)> = keyed("Model")
        .into_iter()
        .map(|(id, node)| {
            let an = node_name(node);
            let name = if an.is_empty() { String::new() } else { sanitize(&an) };
            (id, RawModel { name, props: properties70(node) })
        })
        .collect();
    let mut objs: Vec<Obj> = models
        .iter()
        .map(|(id, m)| Obj {
            id: *id,
            name: m.name.clone(),
            td: transform_data(&m.props),
            parent: None,
            children: Vec::new(),
            pos: [0.0; 3],
            quat: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            matrix: IDENT,
            world: IDENT,
            reached: false,
        })
        .collect();
    let by_id: HashMap<Id, usize> = objs.iter().enumerate().map(|(i, o)| (id_key(o.id), i)).collect();

    let top_level = hang(&mut objs, &by_id, &links);

    let order = place(&mut objs, &top_level);

    let mut out_index: HashMap<usize, usize> = HashMap::new();
    let mut nodes = Vec::with_capacity(order.len());
    for (k, &i) in order.iter().enumerate() {
        out_index.insert(i, k);
        let o = &objs[i];
        nodes.push(FbxNode {
            name: o.name.clone(),
            parent: o.parent.and_then(|p| out_index.get(&p).copied()),
            position: Vec3::new(o.pos[0] as f32, o.pos[1] as f32, o.pos[2] as f32),
            rotation: Quat::from_xyzw(o.quat[0] as f32, o.quat[1] as f32, o.quat[2] as f32, o.quat[3] as f32),
            scale: Vec3::new(o.scale[0] as f32, o.scale[1] as f32, o.scale[2] as f32),
        });
    }

    let clips = read_clips(&keyed, &links, &models, &objs, &by_id);

    Ok(FbxAsset { nodes, clips })
}

/// The animation clips: each stack's first layer, whose curves move the models.
fn read_clips<'a>(keyed: &dyn Fn(&str) -> Vec<(f64, &'a RawNode)>, links: &HashMap<Id, Links>, models: &[(f64, RawModel)], objs: &[Obj], by_id: &HashMap<Id, usize>) -> Vec<Clip> {
    let mut clips = Vec::new();
    let no_links = Links::default();
    let links_of = |id: f64| links.get(&id_key(id)).unwrap_or(&no_links);
    let raw_curves = keyed("AnimationCurve");
    if !raw_curves.is_empty() {
        // curve nodes whose attribute name contains S, R, T (or is DeformPercent)
        let mut curve_nodes: HashMap<Id, (String, CurveNode)> = HashMap::new();
        for (id, n) in keyed("AnimationCurveNode") {
            let attr = node_name(n);
            if attr.contains(['S', 'R', 'T']) || attr.contains("DeformPercent") {
                curve_nodes.insert(id_key(id), (attr, CurveNode::default()));
            }
        }
        for (id, n) in &raw_curves {
            let (Some(times), Some(values)) = (array_child(n, "KeyTime"), array_child(n, "KeyValueFloat")) else { continue };
            let curve = Curve { times: times.iter().map(|t| t / 46186158000.0).collect(), values: values.clone() };
            let Some(parent) = links.get(&id_key(*id)).and_then(|l| l.parents.first()) else { continue };
            let Some(cn) = curve_nodes.get_mut(&id_key(parent.id)) else { continue };
            let rel = parent.rel.as_deref().unwrap_or("");
            if rel.contains('X') {
                cn.1.x = Some(curve);
            } else if rel.contains('Y') {
                cn.1.y = Some(curve);
            } else if rel.contains('Z') {
                cn.1.z = Some(curve);
            }
        }

        let raw_models: HashMap<Id, usize> = models.iter().enumerate().map(|(i, (id, _))| (id_key(*id), i)).collect();

        // layers: for each child curve node one entry of tracks
        let mut layers: HashMap<Id, Vec<Option<Vec<Track>>>> = HashMap::new();
        for (lid, _) in keyed("AnimationLayer") {
            let Some(conn) = links.get(&id_key(lid)) else { continue };
            let mut entries: Vec<Option<Vec<Track>>> = Vec::new();
            for child in &conn.children {
                let mut entry = None;
                if let Some((attr, cn)) = curve_nodes.get(&id_key(child.id)) {
                    if cn.x.is_some() || cn.y.is_some() || cn.z.is_some() {
                        let model_id = links_of(child.id).parents.iter().find(|p| p.rel.is_some()).map(|p| p.id);
                        if let Some(mi) = model_id.and_then(|m| raw_models.get(&id_key(m))) {
                            let (id, rm) = &models[*mi];
                            entry = Some(generate_tracks(rm, *id, attr, cn, objs, by_id));
                        }
                    }
                }
                entries.push(entry);
            }
            layers.insert(id_key(lid), entries);
        }

        for (sid, n) in keyed("AnimationStack") {
            let Some(first) = links_of(sid).children.first() else { continue };
            let Some(layer) = layers.get(&id_key(first.id)) else { continue };
            let tracks: Vec<Track> = layer.iter().flatten().flatten().cloned().collect();
            let duration = tracks.iter().filter_map(|t| t.times.last().copied()).fold(0.0f32, f32::max);
            clips.push(Clip { name: node_name(n), duration, tracks });
        }
    }
    clips
}

/// Applies the FBX transforms parents first: the objects in scene order.
fn place(objs: &mut [Obj], top_level: &[usize]) -> Vec<usize> {
    let mut order: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = top_level.iter().rev().copied().collect();
    while let Some(i) = stack.pop() {
        if objs[i].reached {
            continue;
        }
        objs[i].reached = true;
        order.push(i);
        let (pl, pw) = objs[i].parent.map_or((IDENT, IDENT), |p| (objs[p].matrix, objs[p].world));
        let transform = generate_transform(&objs[i].td, &pl, &pw);
        let (pos, quat, scale) = decompose(&transform);
        let matrix = compose(pos, quat, scale);
        let o = &mut objs[i];
        o.pos = pos;
        o.quat = quat;
        o.scale = scale;
        o.matrix = matrix;
        o.world = mul(&pw, &matrix);
        stack.extend(objs[i].children.iter().rev().copied());
    }
    order
}

/// Hangs every object under its parent: those that have none.
fn hang(objs: &mut [Obj], by_id: &HashMap<Id, usize>, links: &HashMap<Id, Links>) -> Vec<usize> {
    let mut top_level: Vec<usize> = Vec::new();
    for i in 0..objs.len() {
        for p in links.get(&id_key(objs[i].id)).map_or(&[][..], |l| l.parents.as_slice()) {
            let Some(&pi) = by_id.get(&id_key(p.id)) else { continue };
            if pi == i {
                continue;
            }
            if let Some(old) = objs[i].parent {
                objs[old].children.retain(|&c| c != i);
            }
            objs[i].parent = Some(pi);
            objs[pi].children.push(i);
        }
        if objs[i].parent.is_none() {
            top_level.push(i);
        }
    }
    top_level
}

/// The connections: who is whose parent, with the relationship text.
fn read_links(section: Option<&RawNode>) -> HashMap<Id, Links> {
    let mut links: HashMap<Id, Links> = HashMap::new();
    if let Some(c) = section {
        for conn in c.children.iter().filter(|n| n.name == "C") {
            let (Some(from), Some(to)) = (conn.props.get(1).and_then(Prop::num), conn.props.get(2).and_then(Prop::num)) else { continue };
            let rel = conn.props.get(3).and_then(Prop::str).map(str::to_string);
            links.entry(id_key(from)).or_default().parents.push(Conn { id: to, rel: rel.clone() });
            links.entry(id_key(to)).or_default().children.push(Conn { id: from, rel });
        }
    }
    links
}

// ---------------------------------------------------------------------------------------------------------------------
// Tracks
