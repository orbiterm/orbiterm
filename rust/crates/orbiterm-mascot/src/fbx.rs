//! Binary FBX (7.x) reader for Mixamo animation exports: the node hierarchy with local rest transforms and the animation
//! clips, with the same numbers three.js's FBXLoader gives. No meshes are built.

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

enum Prop {
    Num(f64),
    Bool,
    Str(String),
    Arr(Vec<f64>),
    Other,
}

impl Prop {
    fn num(&self) -> Option<f64> {
        match self {
            Prop::Num(n) => Some(*n),
            _ => None,
        }
    }
    fn str(&self) -> Option<&str> {
        match self {
            Prop::Str(s) => Some(s),
            _ => None,
        }
    }
}

struct RawNode {
    name: String,
    props: Vec<Prop>,
    children: Vec<RawNode>,
}

struct Reader<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.p.checked_add(n).filter(|&e| e <= self.b.len()).ok_or_else(|| anyhow!("fbx: file ends early"))?;
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }
    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    /// Text up to the first zero byte (names look like `mixamorig:Hips\0\x01Model`).
    fn string(&mut self, n: usize) -> Result<String> {
        let s = self.take(n)?;
        let s = s.iter().position(|&c| c == 0).map_or(s, |z| &s[..z]);
        Ok(String::from_utf8_lossy(s).into_owned())
    }
}

fn decode_array(kind: u8, data: &[u8], n: usize) -> Result<Vec<f64>> {
    let size = match kind {
        b'b' | b'c' => 1,
        b'f' | b'i' => 4,
        _ => 8,
    };
    let need = n.checked_mul(size).ok_or_else(|| anyhow!("fbx: array too long"))?;
    if data.len() < need {
        bail!("fbx: array data too short");
    }
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let c = &data[k * size..(k + 1) * size];
        out.push(match kind {
            b'b' | b'c' => (c[0] & 1) as f64,
            b'f' => f32::from_le_bytes(c.try_into().unwrap()) as f64,
            b'i' => i32::from_le_bytes(c.try_into().unwrap()) as f64,
            b'd' => f64::from_le_bytes(c.try_into().unwrap()),
            _ => i64::from_le_bytes(c.try_into().unwrap()) as f64,
        });
    }
    Ok(out)
}

/// `keep` is false for arrays nobody reads (meshes), they are skipped without decoding.
fn parse_prop(r: &mut Reader, keep: bool) -> Result<Prop> {
    let t = r.u8()?;
    Ok(match t {
        b'C' => { r.u8()?; Prop::Bool },
        b'D' => Prop::Num(f64::from_le_bytes(r.take(8)?.try_into().unwrap())),
        b'F' => Prop::Num(f32::from_le_bytes(r.take(4)?.try_into().unwrap()) as f64),
        b'I' => Prop::Num(i32::from_le_bytes(r.take(4)?.try_into().unwrap()) as f64),
        b'L' => Prop::Num(i64::from_le_bytes(r.take(8)?.try_into().unwrap()) as f64),
        b'Y' => Prop::Num(i16::from_le_bytes(r.take(2)?.try_into().unwrap()) as f64),
        b'R' => {
            let n = r.u32()? as usize;
            r.take(n)?;
            Prop::Other
        }
        b'S' => {
            let n = r.u32()? as usize;
            Prop::Str(r.string(n)?)
        }
        b'b' | b'c' | b'd' | b'f' | b'i' | b'l' => {
            let n = r.u32()? as usize;
            let encoding = r.u32()?;
            let clen = r.u32()? as usize;
            let size = match t {
                b'b' | b'c' => 1,
                b'f' | b'i' => 4,
                _ => 8,
            };
            if encoding == 0 {
                let raw = r.take(n.checked_mul(size).ok_or_else(|| anyhow!("fbx: array too long"))?)?;
                if keep { Prop::Arr(decode_array(t, raw, n)?) } else { Prop::Other }
            } else {
                let raw = r.take(clen)?;
                if keep {
                    let data = miniz_oxide::inflate::decompress_to_vec_zlib(raw).map_err(|e| anyhow!("fbx: inflate failed: {e:?}"))?;
                    Prop::Arr(decode_array(t, &data, n)?)
                } else {
                    Prop::Other
                }
            }
        }
        _ => bail!("fbx: unknown property type {}", t as char),
    })
}

fn parse_node(r: &mut Reader, version: u32) -> Result<Option<RawNode>> {
    let (end, nprops) = if version >= 7500 {
        let e = r.u64()?;
        let n = r.u64()?;
        r.u64()?;
        (e, n)
    } else {
        let e = r.u32()? as u64;
        let n = r.u32()? as u64;
        r.u32()?;
        (e, n)
    };
    let nlen = r.u8()? as usize;
    let name = r.string(nlen)?;
    if end == 0 {
        return Ok(None);
    }
    if end > r.b.len() as u64 {
        bail!("fbx: node ends past the file");
    }
    let keep = name == "KeyTime" || name == "KeyValueFloat";
    let mut props = Vec::new();
    for _ in 0..nprops {
        props.push(parse_prop(r, keep)?);
    }
    let mut children = Vec::new();
    while end > r.p as u64 {
        if let Some(c) = parse_node(r, version)? {
            children.push(c);
        }
    }
    Ok(Some(RawNode { name, props, children }))
}

fn end_of_content(r: &Reader) -> bool {
    let (off, size) = (r.p, r.b.len());
    if size % 16 == 0 { ((off + 160 + 16) & !0xf) >= size } else { off + 160 + 16 >= size }
}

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

#[derive(Clone, Copy, PartialEq)]
enum Order {
    Xyz,
    Yxz,
    Zxy,
    Zyx,
    Yzx,
    Xzy,
}

fn euler_order(v: Option<f64>) -> Order {
    let n = v.unwrap_or(0.0);
    let n = if n == 0.0 || n.is_nan() { 0 } else { n as i64 };
    match n {
        0 | 6 => Order::Zyx,
        1 => Order::Yzx,
        2 => Order::Xzy,
        3 => Order::Zxy,
        4 => Order::Yxz,
        5 => Order::Xyz,
        _ => Order::Xyz,
    }
}

#[derive(Clone, Default)]
struct TransformData {
    inherit: i64,
    order: Option<Order>,
    translation: Option<[f64; 3]>,
    pre: Option<[f64; 3]>,
    rot: Option<[f64; 3]>,
    post: Option<[f64; 3]>,
    scale: Option<[f64; 3]>,
    scaling_offset: Option<[f64; 3]>,
    scaling_pivot: Option<[f64; 3]>,
    rotation_offset: Option<[f64; 3]>,
    rotation_pivot: Option<[f64; 3]>,
}

fn transform_data(props: &HashMap<String, PVal>) -> TransformData {
    let vec = |k: &str| props.get(k).and_then(|p| p.vec);
    TransformData {
        inherit: props.get("InheritType").and_then(|p| p.num).map_or(0, |n| if n.is_nan() { 0 } else { n as i64 }),
        order: Some(props.get("RotationOrder").map_or(Order::Zyx, |p| euler_order(p.num))),
        translation: vec("Lcl_Translation"),
        pre: vec("PreRotation"),
        rot: vec("Lcl_Rotation"),
        post: vec("PostRotation"),
        scale: vec("Lcl_Scaling"),
        scaling_offset: vec("ScalingOffset"),
        scaling_pivot: vec("ScalingPivot"),
        rotation_offset: vec("RotationOffset"),
        rotation_pivot: vec("RotationPivot"),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Matrices and quaternions in double precision (column-major, like three.js)

type M = [f64; 16];
type Q = [f64; 4]; // x, y, z, w

const IDENT: M = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
const DEG: f64 = std::f64::consts::PI / 180.0;

fn mul(a: &M, b: &M) -> M {
    let mut o = [0.0; 16];
    for c in 0..4 {
        for r in 0..4 {
            o[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    o
}

/// All zeros when the matrix cannot be inverted.
fn invert(m: &M) -> M {
    let a = |r: usize, c: usize| m[c * 4 + r];
    let mut cof = [0.0; 16];
    for r in 0..4 {
        for c in 0..4 {
            let mut s = [[0.0; 3]; 3];
            let mut ri = 0;
            for rr in (0..4).filter(|&x| x != r) {
                let mut ci = 0;
                for cc in (0..4).filter(|&x| x != c) {
                    s[ri][ci] = a(rr, cc);
                    ci += 1;
                }
                ri += 1;
            }
            let d = s[0][0] * (s[1][1] * s[2][2] - s[1][2] * s[2][1]) - s[0][1] * (s[1][0] * s[2][2] - s[1][2] * s[2][0])
                + s[0][2] * (s[1][0] * s[2][1] - s[1][1] * s[2][0]);
            cof[r * 4 + c] = if (r + c) % 2 == 0 { d } else { -d };
        }
    }
    let det: f64 = (0..4).map(|c| a(0, c) * cof[c]).sum();
    if det == 0.0 {
        return [0.0; 16];
    }
    let mut o = [0.0; 16];
    for i in 0..16 {
        o[i] = cof[i] / det;
    }
    o
}

fn translation(v: [f64; 3]) -> M {
    let mut m = IDENT;
    m[12] = v[0];
    m[13] = v[1];
    m[14] = v[2];
    m
}

fn scaling(v: [f64; 3]) -> M {
    let mut m = IDENT;
    m[0] = v[0];
    m[5] = v[1];
    m[10] = v[2];
    m
}

fn col_len(m: &M, c: usize) -> f64 {
    (m[c * 4] * m[c * 4] + m[c * 4 + 1] * m[c * 4 + 1] + m[c * 4 + 2] * m[c * 4 + 2]).sqrt()
}

fn extract_rotation(m: &M) -> M {
    let mut o = IDENT;
    for c in 0..3 {
        let s = 1.0 / col_len(m, c);
        for r in 0..3 {
            o[c * 4 + r] = m[c * 4 + r] * s;
        }
    }
    o
}

fn rotation_from_euler(e: [f64; 3], order: Order) -> M {
    let (a, b) = (e[0].cos(), e[0].sin());
    let (c, d) = (e[1].cos(), e[1].sin());
    let (ee, f) = (e[2].cos(), e[2].sin());
    let mut t = IDENT;
    match order {
        Order::Xyz => {
            let (ae, af, be, bf) = (a * ee, a * f, b * ee, b * f);
            t[0] = c * ee;
            t[4] = -c * f;
            t[8] = d;
            t[1] = af + be * d;
            t[5] = ae - bf * d;
            t[9] = -b * c;
            t[2] = bf - ae * d;
            t[6] = be + af * d;
            t[10] = a * c;
        }
        Order::Yxz => {
            let (ce, cf, de, df) = (c * ee, c * f, d * ee, d * f);
            t[0] = ce + df * b;
            t[4] = de * b - cf;
            t[8] = a * d;
            t[1] = a * f;
            t[5] = a * ee;
            t[9] = -b;
            t[2] = cf * b - de;
            t[6] = df + ce * b;
            t[10] = a * c;
        }
        Order::Zxy => {
            let (ce, cf, de, df) = (c * ee, c * f, d * ee, d * f);
            t[0] = ce - df * b;
            t[4] = -a * f;
            t[8] = de + cf * b;
            t[1] = cf + de * b;
            t[5] = a * ee;
            t[9] = df - ce * b;
            t[2] = -a * d;
            t[6] = b;
            t[10] = a * c;
        }
        Order::Zyx => {
            let (ae, af, be, bf) = (a * ee, a * f, b * ee, b * f);
            t[0] = c * ee;
            t[4] = be * d - af;
            t[8] = ae * d + bf;
            t[1] = c * f;
            t[5] = bf * d + ae;
            t[9] = af * d - be;
            t[2] = -d;
            t[6] = b * c;
            t[10] = a * c;
        }
        Order::Yzx => {
            let (ac, ad, bc, bd) = (a * c, a * d, b * c, b * d);
            t[0] = c * ee;
            t[4] = bd - ac * f;
            t[8] = bc * f + ad;
            t[1] = f;
            t[5] = a * ee;
            t[9] = -b * ee;
            t[2] = -d * ee;
            t[6] = ad * f + bc;
            t[10] = ac - bd * f;
        }
        Order::Xzy => {
            let (ac, ad, bc, bd) = (a * c, a * d, b * c, b * d);
            t[0] = c * ee;
            t[4] = -f;
            t[8] = d * ee;
            t[1] = ac * f + bd;
            t[5] = a * ee;
            t[9] = ad * f - bc;
            t[2] = bc * f - ad;
            t[6] = b * ee;
            t[10] = bd * f + ac;
        }
    }
    t
}

fn euler_from_matrix(m: &M, order: Order) -> [f64; 3] {
    let (m11, m12, m13) = (m[0], m[4], m[8]);
    let (m21, m22, m23) = (m[1], m[5], m[9]);
    let (m31, m32, m33) = (m[2], m[6], m[10]);
    let cl = |v: f64| v.clamp(-1.0, 1.0);
    let lim = 0.9999999;
    let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
    match order {
        Order::Xyz => {
            y = cl(m13).asin();
            if m13.abs() < lim {
                x = (-m23).atan2(m33);
                z = (-m12).atan2(m11);
            } else {
                x = m32.atan2(m22);
            }
        }
        Order::Yxz => {
            x = (-cl(m23)).asin();
            if m23.abs() < lim {
                y = m13.atan2(m33);
                z = m21.atan2(m22);
            } else {
                y = (-m31).atan2(m11);
            }
        }
        Order::Zxy => {
            x = cl(m32).asin();
            if m32.abs() < lim {
                y = (-m31).atan2(m33);
                z = (-m12).atan2(m22);
            } else {
                z = m21.atan2(m11);
            }
        }
        Order::Zyx => {
            y = (-cl(m31)).asin();
            if m31.abs() < lim {
                x = m32.atan2(m33);
                z = m21.atan2(m11);
            } else {
                z = (-m12).atan2(m22);
            }
        }
        Order::Yzx => {
            z = cl(m21).asin();
            if m21.abs() < lim {
                x = (-m23).atan2(m22);
                y = (-m31).atan2(m11);
            } else {
                y = m13.atan2(m33);
            }
        }
        Order::Xzy => {
            z = (-cl(m12)).asin();
            if m12.abs() < lim {
                x = m32.atan2(m22);
                y = m13.atan2(m11);
            } else {
                x = (-m23).atan2(m33);
            }
        }
    }
    [x, y, z]
}

fn quat_from_euler(e: [f64; 3], order: Order) -> Q {
    let (c1, c2, c3) = ((e[0] / 2.0).cos(), (e[1] / 2.0).cos(), (e[2] / 2.0).cos());
    let (s1, s2, s3) = ((e[0] / 2.0).sin(), (e[1] / 2.0).sin(), (e[2] / 2.0).sin());
    match order {
        Order::Xyz => [s1 * c2 * c3 + c1 * s2 * s3, c1 * s2 * c3 - s1 * c2 * s3, c1 * c2 * s3 + s1 * s2 * c3, c1 * c2 * c3 - s1 * s2 * s3],
        Order::Yxz => [s1 * c2 * c3 + c1 * s2 * s3, c1 * s2 * c3 - s1 * c2 * s3, c1 * c2 * s3 - s1 * s2 * c3, c1 * c2 * c3 + s1 * s2 * s3],
        Order::Zxy => [s1 * c2 * c3 - c1 * s2 * s3, c1 * s2 * c3 + s1 * c2 * s3, c1 * c2 * s3 + s1 * s2 * c3, c1 * c2 * c3 - s1 * s2 * s3],
        Order::Zyx => [s1 * c2 * c3 - c1 * s2 * s3, c1 * s2 * c3 + s1 * c2 * s3, c1 * c2 * s3 - s1 * s2 * c3, c1 * c2 * c3 + s1 * s2 * s3],
        Order::Yzx => [s1 * c2 * c3 + c1 * s2 * s3, c1 * s2 * c3 + s1 * c2 * s3, c1 * c2 * s3 - s1 * s2 * c3, c1 * c2 * c3 - s1 * s2 * s3],
        Order::Xzy => [s1 * c2 * c3 - c1 * s2 * s3, c1 * s2 * c3 - s1 * c2 * s3, c1 * c2 * s3 + s1 * s2 * c3, c1 * c2 * c3 + s1 * s2 * s3],
    }
}

fn quat_mul(a: Q, b: Q) -> Q {
    let (ax, ay, az, aw) = (a[0], a[1], a[2], a[3]);
    let (bx, by, bz, bw) = (b[0], b[1], b[2], b[3]);
    [
        ax * bw + aw * bx + ay * bz - az * by,
        ay * bw + aw * by + az * bx - ax * bz,
        az * bw + aw * bz + ax * by - ay * bx,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn quat_dot(a: Q, b: Q) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

fn quat_slerp(a: Q, qb: Q, t: f64) -> Q {
    if t == 0.0 {
        return a;
    }
    if t == 1.0 {
        return qb;
    }
    let mut cos_half = quat_dot(a, qb);
    let mut r = qb;
    if cos_half < 0.0 {
        r = [-qb[0], -qb[1], -qb[2], -qb[3]];
        cos_half = -cos_half;
    }
    if cos_half >= 1.0 {
        return a;
    }
    let sqr_sin = 1.0 - cos_half * cos_half;
    if sqr_sin <= f64::EPSILON {
        let s = 1.0 - t;
        let mut o = [0.0; 4];
        for i in 0..4 {
            o[i] = s * a[i] + t * r[i];
        }
        let l = quat_dot(o, o).sqrt();
        return if l == 0.0 { [0.0, 0.0, 0.0, 1.0] } else { [o[0] / l, o[1] / l, o[2] / l, o[3] / l] };
    }
    let sin_half = sqr_sin.sqrt();
    let half = sin_half.atan2(cos_half);
    let ra = ((1.0 - t) * half).sin() / sin_half;
    let rb = (t * half).sin() / sin_half;
    let mut o = [0.0; 4];
    for i in 0..4 {
        o[i] = a[i] * ra + r[i] * rb;
    }
    o
}

fn compose(p: [f64; 3], q: Q, s: [f64; 3]) -> M {
    let [x, y, z, w] = q;
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let (xx, xy, xz) = (x * x2, x * y2, x * z2);
    let (yy, yz, zz) = (y * y2, y * z2, z * z2);
    let (wx, wy, wz) = (w * x2, w * y2, w * z2);
    [
        (1.0 - (yy + zz)) * s[0],
        (xy + wz) * s[0],
        (xz - wy) * s[0],
        0.0,
        (xy - wz) * s[1],
        (1.0 - (xx + zz)) * s[1],
        (yz + wx) * s[1],
        0.0,
        (xz + wy) * s[2],
        (yz - wx) * s[2],
        (1.0 - (xx + yy)) * s[2],
        0.0,
        p[0],
        p[1],
        p[2],
        1.0,
    ]
}

fn quat_from_matrix(m: &M) -> Q {
    let (m11, m12, m13) = (m[0], m[4], m[8]);
    let (m21, m22, m23) = (m[1], m[5], m[9]);
    let (m31, m32, m33) = (m[2], m[6], m[10]);
    let trace = m11 + m22 + m33;
    if trace > 0.0 {
        let s = 0.5 / (trace + 1.0).sqrt();
        [(m32 - m23) * s, (m13 - m31) * s, (m21 - m12) * s, 0.25 / s]
    } else if m11 > m22 && m11 > m33 {
        let s = 2.0 * (1.0 + m11 - m22 - m33).sqrt();
        [0.25 * s, (m12 + m21) / s, (m13 + m31) / s, (m32 - m23) / s]
    } else if m22 > m33 {
        let s = 2.0 * (1.0 + m22 - m11 - m33).sqrt();
        [(m12 + m21) / s, 0.25 * s, (m23 + m32) / s, (m13 - m31) / s]
    } else {
        let s = 2.0 * (1.0 + m33 - m11 - m22).sqrt();
        [(m13 + m31) / s, (m23 + m32) / s, 0.25 * s, (m21 - m12) / s]
    }
}

/// Position, rotation and scale of a matrix.
fn decompose(m: &M) -> ([f64; 3], Q, [f64; 3]) {
    let (mut sx, sy, sz) = (col_len(m, 0), col_len(m, 1), col_len(m, 2));
    let det = m[0] * (m[5] * m[10] - m[9] * m[6]) - m[4] * (m[1] * m[10] - m[9] * m[2]) + m[8] * (m[1] * m[6] - m[5] * m[2]);
    if det < 0.0 {
        sx = -sx;
    }
    let mut r = *m;
    for i in 0..3 {
        r[i] /= sx;
        r[4 + i] /= sy;
        r[8 + i] /= sz;
    }
    ([m[12], m[13], m[14]], quat_from_matrix(&r), [sx, sy, sz])
}

fn deg3(v: [f64; 3]) -> [f64; 3] {
    [v[0] * DEG, v[1] * DEG, v[2] * DEG]
}

/// The local matrix FBX asks for, given the parent's local and world matrices.
fn generate_transform(td: &TransformData, parent_local: &M, parent_world: &M) -> M {
    let order = td.order.unwrap_or(Order::Xyz);
    let t_m = td.translation.map_or(IDENT, translation);
    let pre_m = td.pre.map_or(IDENT, |v| rotation_from_euler(deg3(v), order));
    let rot_m = td.rot.map_or(IDENT, |v| rotation_from_euler(deg3(v), order));
    let post_m = td.post.map_or(IDENT, |v| invert(&rotation_from_euler(deg3(v), order)));
    let scale_m = td.scale.map_or(IDENT, scaling);
    let scaling_offset = td.scaling_offset.map_or(IDENT, translation);
    let scaling_pivot = td.scaling_pivot.map_or(IDENT, translation);
    let rotation_offset = td.rotation_offset.map_or(IDENT, translation);
    let rotation_pivot = td.rotation_pivot.map_or(IDENT, translation);

    let (parent_lx, parent_gx) = (*parent_local, *parent_world);

    let llrm = mul(&mul(&pre_m, &rot_m), &post_m);
    let parent_grm = extract_rotation(&parent_gx);
    let mut parent_tm = IDENT;
    parent_tm[12..15].copy_from_slice(&parent_gx[12..15]);
    let parent_grsm = mul(&invert(&parent_tm), &parent_gx);
    let parent_gsm = mul(&invert(&parent_grm), &parent_grsm);

    let global_rs = match td.inherit {
        0 => mul(&mul(&mul(&parent_grm, &llrm), &parent_gsm), &scale_m),
        1 => mul(&mul(&mul(&parent_grm, &parent_gsm), &llrm), &scale_m),
        _ => {
            let parent_lsm = scaling([col_len(&parent_lx, 0), col_len(&parent_lx, 1), col_len(&parent_lx, 2)]);
            let gsm_no_local = mul(&parent_gsm, &invert(&parent_lsm));
            mul(&mul(&mul(&parent_grm, &llrm), &gsm_no_local), &scale_m)
        }
    };

    let mut l = translation([0.0; 3]);
    for part in [&t_m, &rotation_offset, &rotation_pivot, &pre_m, &rot_m, &post_m, &invert(&rotation_pivot), &scaling_offset, &scaling_pivot, &scale_m, &invert(&scaling_pivot)] {
        l = mul(&l, part);
    }
    let mut local_t = IDENT;
    local_t[12..15].copy_from_slice(&l[12..15]);
    let global_translation = mul(&parent_gx, &local_t);
    let mut global_t = IDENT;
    global_t[12..15].copy_from_slice(&global_translation[12..15]);

    let transform = mul(&global_t, &global_rs);
    mul(&invert(&parent_gx), &transform)
}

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

    // Connections: who is whose parent, with the relationship text.
    let mut links: HashMap<Id, Links> = HashMap::new();
    if let Some(c) = last("Connections") {
        for conn in c.children.iter().filter(|n| n.name == "C") {
            let (Some(from), Some(to)) = (conn.props.get(1).and_then(Prop::num), conn.props.get(2).and_then(Prop::num)) else { continue };
            let rel = conn.props.get(3).and_then(Prop::str).map(str::to_string);
            links.entry(id_key(from)).or_default().parents.push(Conn { id: to, rel: rel.clone() });
            links.entry(id_key(to)).or_default().children.push(Conn { id: from, rel });
        }
    }
    let no_links = Links::default();
    let links_of = |id: f64| links.get(&id_key(id)).unwrap_or(&no_links);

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

    let mut top_level: Vec<usize> = Vec::new();
    for i in 0..objs.len() {
        for p in &links_of(objs[i].id).parents {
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

    // Apply the FBX transforms parents first, in scene order.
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

    // Animation
    let mut clips = Vec::new();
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
                            entry = Some(generate_tracks(rm, *id, attr, cn, &objs, &by_id));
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

    Ok(FbxAsset { nodes, clips })
}

// ---------------------------------------------------------------------------------------------------------------------
// Tracks

fn generate_tracks(model: &RawModel, id: f64, attr: &str, cn: &CurveNode, objs: &[Obj], by_id: &HashMap<Id, usize>) -> Vec<Track> {
    let obj = by_id.get(&id_key(id)).map(|&i| &objs[i]).filter(|o| o.reached);
    let matrix = obj.map_or(IDENT, |o| o.matrix);
    let order = obj.and_then(|o| o.td.order).unwrap_or(Order::Xyz);
    let (initial_pos, _, initial_scale) = decompose(&matrix);
    let name = &model.name;
    let vec = |k: &str| model.props.get(k).and_then(|p| p.vec);

    let mut tracks = Vec::new();
    match attr {
        "T" => tracks.extend(vector_track(name, cn, initial_pos, TrackKind::Position)),
        "R" => tracks.extend(rotation_track(name, cn, vec("PreRotation"), vec("PostRotation"), order)),
        "S" => tracks.extend(vector_track(name, cn, initial_scale, TrackKind::Scale)),
        _ => {}
    }
    tracks
}

/// All axes' times merged, sorted, without duplicates.
fn times_for_all_axes(cn: &CurveNode) -> Vec<f64> {
    let mut times: Vec<f64> = Vec::new();
    for c in [&cn.x, &cn.y, &cn.z].into_iter().flatten() {
        times.extend_from_slice(&c.times);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    times.dedup_by(|b, a| *a == *b);
    times
}

fn vector_track(name: &str, cn: &CurveNode, initial: [f64; 3], kind: TrackKind) -> Option<Track> {
    let times = times_for_all_axes(cn);
    let axes = [&cn.x, &cn.y, &cn.z];
    // first index of each time, per axis
    let lookups: Vec<Option<HashMap<u64, usize>>> = axes
        .iter()
        .map(|c| {
            c.as_ref().map(|c| {
                let mut m = HashMap::new();
                for (i, t) in c.times.iter().enumerate() {
                    m.entry(if *t == 0.0 { 0.0f64.to_bits() } else { t.to_bits() }).or_insert(i);
                }
                m
            })
        })
        .collect();
    let mut prev = initial;
    let mut idx = [None::<usize>; 3];
    let mut values = Vec::with_capacity(times.len() * 3);
    for &t in &times {
        let key = if t == 0.0 { 0.0f64.to_bits() } else { t.to_bits() };
        for a in 0..3 {
            if let Some(l) = &lookups[a] {
                idx[a] = l.get(&key).copied();
            }
            if let Some(i) = idx[a] {
                if let Some(v) = axes[a].as_ref().and_then(|c| c.values.get(i)) {
                    prev[a] = *v;
                }
            }
            values.push(prev[a] as f32);
        }
    }
    if times.is_empty() {
        return None;
    }
    Some(Track { node: name.to_string(), kind, times: times.iter().map(|&t| t as f32).collect(), values })
}

/// Euler curves with big jumps (180 degrees or more between keys) get extra keys so the quaternions follow the path.
fn interpolate_rotations(cx: &Curve, cy: &Curve, cz: &Curve, order: Order) -> (Vec<f64>, Vec<f64>) {
    let mut times = Vec::new();
    let mut values = Vec::new();
    let get = |v: &Vec<f64>, i: usize| v.get(i).copied().unwrap_or(f64::NAN);
    if cx.times.is_empty() {
        return (times, values);
    }
    times.push(cx.times[0]);
    values.push(get(&cx.values, 0) * DEG);
    values.push(get(&cy.values, 0) * DEG);
    values.push(get(&cz.values, 0) * DEG);

    for i in 1..cx.values.len() {
        let init = [get(&cx.values, i - 1), get(&cy.values, i - 1), get(&cz.values, i - 1)];
        if init.iter().any(|v| v.is_nan()) {
            continue;
        }
        let cur = [get(&cx.values, i), get(&cy.values, i), get(&cz.values, i)];
        if cur.iter().any(|v| v.is_nan()) {
            continue;
        }
        let span = [(cur[0] - init[0]).abs(), (cur[1] - init[1]).abs(), (cur[2] - init[2]).abs()];
        if span[0] >= 180.0 || span[1] >= 180.0 || span[2] >= 180.0 {
            let max_span = span[0].max(span[1]).max(span[2]);
            let n = max_span / 180.0;
            let q1 = quat_from_euler(deg3(init), order);
            let mut q2 = quat_from_euler(deg3(cur), order);
            if quat_dot(q1, q2) != 0.0 {
                q2 = [-q2[0], -q2[1], -q2[2], -q2[3]];
            }
            let t0 = get(&cx.times, i - 1);
            let span_t = get(&cx.times, i) - t0;
            let mut t = 0.0;
            while t < 1.0 {
                let q = quat_slerp(q1, q2, t);
                times.push(t0 + t * span_t);
                let e = euler_from_matrix(&compose([0.0; 3], q, [1.0; 3]), order);
                values.extend_from_slice(&e);
                t += 1.0 / n;
            }
        } else {
            times.push(get(&cx.times, i));
            values.push(cur[0] * DEG);
            values.push(cur[1] * DEG);
            values.push(cur[2] * DEG);
        }
    }
    (times, values)
}

fn rotation_track(name: &str, cn: &CurveNode, pre: Option<[f64; 3]>, post: Option<[f64; 3]>, order: Order) -> Option<Track> {
    let (Some(cx), Some(cy), Some(cz)) = (&cn.x, &cn.y, &cn.z) else { return None };
    let (times, values) = interpolate_rotations(cx, cy, cz, order);
    let pre_q = pre.map(|v| quat_from_euler(deg3(v), order));
    let post_q = post.map(|v| {
        let q = quat_from_euler(deg3(v), order);
        [-q[0], -q[1], -q[2], q[3]]
    });
    let mut out: Vec<f64> = Vec::with_capacity(values.len() / 3 * 4);
    for i in (0..values.len()).step_by(3) {
        let mut q = quat_from_euler([values[i], values[i + 1], values[i + 2]], order);
        if let Some(p) = pre_q {
            q = quat_mul(p, q);
        }
        if let Some(p) = post_q {
            q = quat_mul(q, p);
        }
        if i > 2 {
            let k = (i - 3) / 3 * 4;
            let prev = [out[k], out[k + 1], out[k + 2], out[k + 3]];
            if quat_dot(prev, q) < 0.0 {
                q = [-q[0], -q[1], -q[2], -q[3]];
            }
        }
        out.extend_from_slice(&q);
    }
    if times.is_empty() {
        return None;
    }
    Some(Track {
        node: name.to_string(),
        kind: TrackKind::Quaternion,
        times: times.iter().map(|&t| t as f32).collect(),
        values: out.iter().map(|&v| v as f32).collect(),
    })
}
