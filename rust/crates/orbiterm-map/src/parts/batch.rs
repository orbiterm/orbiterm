//! Batches of glowing points and lines, and rings drawn analytically.
//!
//! Everything that glows is drawn additively with premultiplied colour, so overlaps brighten and the bloom pass picks
//! them up.
use crate::sim::base::TAU;
use bytemuck::{Pod, Zeroable};
use orbiterm_gpu::scene::{
    BlendFactor, Blending, Color, CustomShader, Drawable, Geometry, Material, Node, NodeId, Scene, Side, Texture, Topology,
};
use orbiterm_gpu::Vec3;
use std::sync::Arc;

/// three's AdditiveBlending with premultipliedAlpha.
pub const ADD: Blending = Blending::Custom(BlendFactor::One, BlendFactor::One, BlendFactor::One, BlendFactor::One);

/// A material of the kit's custom kind, additive and without depth writes, as `ADD` of batch.js.
pub fn additive_material(wgsl: &str, attributes: &[(&str, u32)], topology: Topology) -> Material {
    let m = Material::custom(CustomShader {
        wgsl: Arc::from(wgsl),
        attributes: attributes.iter().map(|(n, c)| (n.to_string(), *c)).collect(),
        topology,
    });
    {
        let mut d = m.write();
        d.transparent = true;
        d.depth_write = false;
        d.blending = ADD;
    }
    m
}

fn dynamic(g: &Geometry, name: &str, comps: u32, cap: usize) {
    g.set_attribute(name, comps, vec![0.0; cap * comps as usize], true);
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct GlowU {
    focal: f32,
    _pad: [f32; 3],
}

const GLOW_WGSL: &str = "
struct Uni { focal: f32, p0: f32, p1: f32, p2: f32 }
@group(1) @binding(0) var<uniform> U: Uni;
@group(1) @binding(1) var map_tex: texture_2d<f32>;
@group(1) @binding(2) var map_samp: sampler;
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) c: vec3<f32>, @location(1) uv: vec2<f32> }
@vertex fn vs_main(@builtin(vertex_index) vi: u32, @location(0) position: vec3<f32>, @location(1) rgb: vec3<f32>, @location(2) size: f32) -> VOut {
    let mv = G.view * O.model * vec4<f32>(position, 1.0);
    let ps = clamp(size * U.focal / max(1.0, -mv.z), 0.0, 220.0);
    let corner = point_corner(vi);
    var o: VOut;
    o.pos = point_clip(G.proj * mv, corner, ps);
    o.c = rgb;
    o.uv = point_coord(corner);
    return o;
}
@fragment fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    let a = textureSample(map_tex, map_samp, i.uv).a;
    return vec4<f32>(i.c * a, a);
}
";

/// Soft round points whose size is given in world units (shrinks with distance).
/// Rebuilt every frame: `begin()`, `add()`..., `end()`.
pub struct GlowPoints {
    pub node: NodeId,
    cap: usize,
    n: usize,
    pos: Vec<f32>,
    col: Vec<f32>,
    size: Vec<f32>,
    geometry: Geometry,
    material: Material,
}

impl GlowPoints {
    pub fn new(scene: &mut Scene, parent: NodeId, capacity: usize, map: Texture) -> GlowPoints {
        let geometry = Geometry::new(Topology::Points);
        dynamic(&geometry, "position", 3, capacity);
        dynamic(&geometry, "rgb", 3, capacity);
        dynamic(&geometry, "size", 1, capacity);
        geometry.set_draw_range(Some((0, 0)));
        let material = additive_material(GLOW_WGSL, &[("position", 3), ("rgb", 3), ("size", 1)], Topology::Points);
        {
            let mut d = material.write();
            d.textures = vec![map.into()];
            d.uniforms = bytemuck::bytes_of(&GlowU { focal: 600.0, _pad: [0.0; 3] }).to_vec();
        }
        let mut dr = Drawable::new(geometry.clone(), material.clone());
        dr.frustum_culled = false;
        let node = scene.add_child(parent, Node::drawable(dr));
        GlowPoints {
            node,
            cap: capacity,
            n: 0,
            pos: vec![0.0; capacity * 3],
            col: vec![0.0; capacity * 3],
            size: vec![0.0; capacity],
            geometry,
            material,
        }
    }
    pub fn begin(&mut self) {
        self.n = 0;
    }
    /// `color` is linear, times `bright`.
    pub fn add(&mut self, p: Vec3, color: Color, bright: f32, size: f32) {
        if self.n >= self.cap || bright <= 0.002 || size <= 0.0 {
            return;
        }
        let i = self.n;
        self.n += 1;
        self.pos[i * 3..i * 3 + 3].copy_from_slice(&p.to_array());
        self.col[i * 3..i * 3 + 3].copy_from_slice(&[color.r * bright, color.g * bright, color.b * bright]);
        self.size[i] = size;
    }
    pub fn end(&mut self) {
        let n = self.n;
        self.geometry.set_draw_range(Some((0, n as u32)));
        if n == 0 {
            return;
        }
        self.geometry.update_attribute("position", &self.pos[..n * 3]);
        self.geometry.update_attribute("rgb", &self.col[..n * 3]);
        self.geometry.update_attribute("size", &self.size[..n]);
    }
    /// The focal length in device px the frame is drawn with (index.js: `CAM.focal * dpr`).
    pub fn set_focal(&mut self, focal: f32) {
        self.material.set_uniforms(&GlowU { focal, _pad: [0.0; 3] });
    }
    /// Points drawn this frame.
    pub fn count(&self) -> usize {
        self.n
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LineU {
    time: f32,
    _pad: [f32; 3],
}

const LINE_WGSL: &str = "
struct Uni { time: f32, p0: f32, p1: f32, p2: f32 }
@group(1) @binding(0) var<uniform> U: Uni;
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) c: vec4<f32>, @location(1) d: f32 }
@vertex fn vs_main(@location(0) position: vec3<f32>, @location(1) rgba: vec4<f32>, @location(2) dist: f32) -> VOut {
    var o: VOut;
    o.pos = G.proj * G.view * O.model * vec4<f32>(position, 1.0);
    o.c = rgba;
    o.d = dist;
    return o;
}
@fragment fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    if (i.d >= 0.0 && fract((i.d - U.time * 34.0) / 15.0) > 0.5) { discard; }
    return vec4<f32>(i.c.rgb * i.c.a, i.c.a);
}
";

/// Thin additive line segments with per-vertex alpha and optional flowing dashes.
pub struct LineBatch {
    pub node: NodeId,
    cap: usize,
    n: usize,
    pos: Vec<f32>,
    col: Vec<f32>,
    dist: Vec<f32>,
    geometry: Geometry,
    material: Material,
}

impl LineBatch {
    pub fn new(scene: &mut Scene, parent: NodeId, capacity: usize) -> LineBatch {
        let geometry = Geometry::new(Topology::Lines);
        dynamic(&geometry, "position", 3, capacity);
        dynamic(&geometry, "rgba", 4, capacity);
        dynamic(&geometry, "dist", 1, capacity);
        geometry.set_draw_range(Some((0, 0)));
        let material = additive_material(LINE_WGSL, &[("position", 3), ("rgba", 4), ("dist", 1)], Topology::Lines);
        material.write().uniforms = bytemuck::bytes_of(&LineU { time: 0.0, _pad: [0.0; 3] }).to_vec();
        let mut dr = Drawable::new(geometry.clone(), material.clone());
        dr.frustum_culled = false;
        let node = scene.add_child(parent, Node::drawable(dr));
        LineBatch {
            node,
            cap: capacity,
            n: 0,
            pos: vec![0.0; capacity * 3],
            col: vec![0.0; capacity * 4],
            dist: vec![0.0; capacity],
            geometry,
            material,
        }
    }
    pub fn begin(&mut self) {
        self.n = 0;
    }
    pub fn vert(&mut self, p: Vec3, c: Color, a: f32, d: f32) {
        let i = self.n;
        self.n += 1;
        self.pos[i * 3..i * 3 + 3].copy_from_slice(&p.to_array());
        self.col[i * 4..i * 4 + 4].copy_from_slice(&[c.r, c.g, c.b, a]);
        self.dist[i] = d;
    }
    /// Polyline through `pts`; `alpha(t)` gives the alpha at fraction t; dashed lines flow from start to end.
    pub fn path(&mut self, pts: &[Vec3], color: Color, alpha: &dyn Fn(f32) -> f32, dashed: bool) {
        if pts.len() < 2 || self.n + (pts.len() - 1) * 2 > self.cap {
            return;
        }
        let mut d = 0.0;
        let last = (pts.len() - 1) as f32;
        for i in 0..pts.len() - 1 {
            let (a, b) = (pts[i], pts[i + 1]);
            let len = a.distance(b);
            self.vert(a, color, alpha(i as f32 / last), if dashed { d } else { -1.0 });
            self.vert(b, color, alpha((i + 1) as f32 / last), if dashed { d + len } else { -1.0 });
            d += len;
        }
    }
    /// Circle around `c` in the plane spanned by the unit vectors `u`, `v`.
    pub fn circle(&mut self, c: Vec3, radius: f32, u: Vec3, v: Vec3, color: Color, alpha: f32, segments: usize) {
        if self.n + segments * 2 > self.cap || alpha <= 0.002 {
            return;
        }
        for i in 0..segments {
            let a0 = i as f32 / segments as f32 * TAU;
            let a1 = (i + 1) as f32 / segments as f32 * TAU;
            self.vert(c + u * (a0.cos() * radius) + v * (a0.sin() * radius), color, alpha, -1.0);
            self.vert(c + u * (a1.cos() * radius) + v * (a1.sin() * radius), color, alpha, -1.0);
        }
    }
    pub fn end(&mut self) {
        let n = self.n;
        self.geometry.set_draw_range(Some((0, n as u32)));
        if n == 0 {
            return;
        }
        self.geometry.update_attribute("position", &self.pos[..n * 3]);
        self.geometry.update_attribute("rgba", &self.col[..n * 4]);
        self.geometry.update_attribute("dist", &self.dist[..n]);
    }
    pub fn set_time(&mut self, time: f32) {
        self.material.set_uniforms(&LineU { time, _pad: [0.0; 3] });
    }
    pub fn count(&self) -> usize {
        self.n
    }
}

/// Options of a ring (`ringMaterial`'s).
#[derive(Clone, Copy)]
pub struct RingOpts {
    pub color: u32,
    pub opacity: f32,
    pub glow: f32,
    pub floor: f32,
    pub dashes: f32,
    pub dash_speed: f32,
}

impl Default for RingOpts {
    fn default() -> Self {
        RingOpts { color: 0xffffff, opacity: 1.0, glow: 0.0, floor: 0.14, dashes: 0.0, dash_speed: 0.0 }
    }
}

/// A ring drawn analytically on a thin band around it: crisp at any zoom, with an optional bright "head" that fades
/// behind it (the ship's position on its orbit) and optional moving dashes. The band reaches as far past the ring
/// outward as inward (`set_ring`'s pad), where the glow has already faded out. Vertex `edge` 0 lies on its inner edge,
/// 1 on its outer edge; the outer vertices sit on a polygon around the circle and the inner ones on a polygon inside
/// it, so the band's straight sides never cut into the ring. `node` is a mesh of the shared band, scaled by the band's
/// outer radius.
pub struct Ring {
    pub node: NodeId,
    pub material: Material,
    pub color: Color,
    pub opacity: f32,
    pub glow: f32,
    /// Angle of the bright head, or below -50 for none.
    pub head: f32,
    pub tail: f32,
    pub tail_floor: f32,
    pub dashes: f32,
    pub dash_speed: f32,
    pub time: f32,
    scale: f32,
    r_in: f32,
    r_out: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct RingU {
    color: [f32; 4],
    opacity: f32,
    scale: f32,
    r_in: f32,
    r_out: f32,
    glow: f32,
    head: f32,
    tail: f32,
    tail_floor: f32,
    dashes: f32,
    dash_speed: f32,
    time: f32,
    _pad: f32,
}

const RING_WGSL: &str = "
struct Uni {
    color: vec4<f32>,
    opacity: f32, scale: f32, r_in: f32, r_out: f32,
    glow: f32, head: f32, tail: f32, tail_floor: f32,
    dashes: f32, dash_speed: f32, time: f32, p0: f32,
}
@group(1) @binding(0) var<uniform> U: Uni;
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) p: vec2<f32> }
@vertex fn vs_main(@location(0) position: vec3<f32>, @location(1) edge: f32) -> VOut {
    // p in world units on the ring's plane; the mesh is scaled by U.scale, the band's outer radius.
    let inner = max(U.r_in - (U.scale - U.r_out), 0.0);
    var o: VOut;
    o.p = position.xy * mix(inner, U.scale, edge);
    o.pos = G.proj * G.view * O.model * vec4<f32>(o.p / U.scale, 0.0, 1.0);
    return o;
}
fn glsl_mod(x: f32, y: f32) -> f32 { return x - y * floor(x / y); }
@fragment fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    let r = length(i.p);
    let aa = fwidth(r) * 1.25;
    var m = smoothstep(U.r_in - aa, U.r_in + aa, r) * (1.0 - smoothstep(U.r_out - aa, U.r_out + aa, r));
    if (U.glow > 0.0) {
        let mid = 0.5 * (U.r_in + U.r_out);
        let hw = 0.5 * (U.r_out - U.r_in);
        m = max(m, exp(-max(abs(r - mid) - hw, 0.0) / U.glow) * 0.32);
    }
    let ang = atan2(i.p.y, i.p.x);
    var k = 1.0;
    if (U.head > -50.0) {
        let d = glsl_mod(U.head - ang, 6.2831853);
        k = mix(U.tail_floor, 1.0, exp(-d / U.tail));
    }
    if (U.dashes > 0.0) { k = k * step(fract(ang / 6.2831853 * U.dashes - U.time * U.dash_speed), 0.5); }
    let a = m * k * U.opacity;
    if (a < 0.002) { discard; }
    return vec4<f32>(U.color.rgb * a, a);
}
";

const RING_SEG: usize = 96;

/// The band's geometry, shared by every ring (one per map).
pub fn ring_band() -> Geometry {
    let out = 1.0 / (std::f32::consts::PI / RING_SEG as f32).cos();
    let mut pos = Vec::with_capacity((RING_SEG + 1) * 6);
    let mut edge = Vec::with_capacity((RING_SEG + 1) * 2);
    let mut index = Vec::new();
    for i in 0..=RING_SEG {
        let a = i as f32 / RING_SEG as f32 * TAU;
        let (c, s) = (a.cos(), a.sin());
        pos.extend_from_slice(&[c, s, 0.0, c * out, s * out, 0.0]);
        edge.extend_from_slice(&[0.0, 1.0]);
        if i < RING_SEG {
            let i = i as u32;
            index.extend_from_slice(&[i * 2, i * 2 + 1, i * 2 + 2, i * 2 + 1, i * 2 + 3, i * 2 + 2]);
        }
    }
    let g = Geometry::new(Topology::Triangles);
    g.set_attribute("position", 3, pos, false);
    g.set_attribute("edge", 1, edge, false);
    g.set_indices(Some(index));
    g
}

impl Ring {
    /// `band`: the shared geometry of `ring_band()`.
    pub fn new(scene: &mut Scene, parent: NodeId, band: &Geometry, opts: RingOpts) -> Ring {
        let material = additive_material(RING_WGSL, &[("position", 3), ("edge", 1)], Topology::Triangles);
        material.write().side = Side::Double;
        let node = scene.add_child(parent, Node::mesh(band.clone(), material.clone()));
        let mut r = Ring {
            node,
            material,
            color: Color::hex(opts.color),
            opacity: opts.opacity,
            glow: opts.glow,
            head: -100.0,
            tail: 1.4,
            tail_floor: opts.floor,
            dashes: opts.dashes,
            dash_speed: opts.dash_speed,
            time: 0.0,
            scale: 1.0,
            r_in: 0.9,
            r_out: 1.0,
        };
        r.flush();
        r
    }
    /// `setRing`: radius `r`, width `w`, on a band reaching `pad` past the ring on both sides.
    pub fn set_ring(&mut self, scene: &mut Scene, r: f32, w: f32, pad: f32) {
        let s = r + w + pad;
        scene.node_mut(self.node).scale = Vec3::splat(s);
        self.scale = s;
        self.r_in = r - w / 2.0;
        self.r_out = r + w / 2.0;
        self.flush();
    }
    /// Write the fields into the material (call after changing them).
    pub fn flush(&mut self) {
        self.material.set_uniforms(&RingU {
            color: [self.color.r, self.color.g, self.color.b, 1.0],
            opacity: self.opacity,
            scale: self.scale,
            r_in: self.r_in,
            r_out: self.r_out,
            glow: self.glow,
            head: self.head,
            tail: self.tail,
            tail_floor: self.tail_floor,
            dashes: self.dashes,
            dash_speed: self.dash_speed,
            // Only the dashes read it: a ring without them stays as it is from frame to frame.
            time: if self.dashes > 0.0 { self.time } else { 0.0 },
            _pad: 0.0,
        });
    }
}
