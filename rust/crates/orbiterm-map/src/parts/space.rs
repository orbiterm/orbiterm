//! The backdrop: far stars and the dust close to the system.
use super::batch::{GlowPoints, additive_material};
use super::theme::MapTheme;
use super::util::{TAU, rng};
use crate::sim::base::turned;
use bytemuck::{Pod, Zeroable};
use orbiterm_gpu::scene::{Color, Drawable, Geometry, Material, Node, NodeId, Scene, Texture, Topology};
use orbiterm_gpu::Vec3;

// Distant twinkling stars on a sphere around everything: warm ones, white ones and a few blue ones. The warm and the
// white take the theme's hue (paint()); the blue stay blue.
const STAR_WARM: [f32; 3] = [1.0, 0.72, 0.45];
const STAR_BLUE: [f32; 3] = [0.62, 0.78, 1.0];
const STAR_WHITE: [f32; 3] = [1.0, 0.95, 0.88];
const STARS: usize = 3200;
const GRAINS: usize = 700;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct StarU {
    time: f32,
    dpr: f32,
    _pad: [f32; 2],
}

const STAR_WGSL: &str = "
struct Uni { time: f32, dpr: f32, p0: f32, p1: f32 }
@group(1) @binding(0) var<uniform> U: Uni;
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) c: vec3<f32>, @location(1) uv: vec2<f32> }
@vertex fn vs_main(@builtin(vertex_index) vi: u32, @location(0) position: vec3<f32>, @location(1) rgb: vec3<f32>, @location(2) size: f32, @location(3) phase: f32) -> VOut {
    let corner = point_corner(vi);
    var o: VOut;
    o.c = rgb * (0.72 + 0.28 * sin(U.time + phase * 9.0));
    o.pos = point_clip(G.proj * G.view * O.model * vec4<f32>(position, 1.0), corner, size * U.dpr);
    o.uv = point_coord(corner);
    return o;
}
@fragment fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    // smoothstep(0.5, 0.0, d), written out: its edges run backwards
    let t = clamp((length(i.uv - vec2<f32>(0.5)) - 0.5) / -0.5, 0.0, 1.0);
    let a = t * t * (3.0 - 2.0 * t);
    return vec4<f32>(i.c * a, a);
}
";

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Warm,
    Blue,
    White,
}

struct Stars {
    geometry: Geometry,
    material: Material,
    kind: Vec<Kind>,
    bright: Vec<f32>,
}

impl Stars {
    fn build(scene: &mut Scene, parent: NodeId, count: usize, r_min: f32, r_max: f32, seed: i32) -> Stars {
        let mut r = rng(seed);
        let mut pos = vec![0.0f32; count * 3];
        let mut size = vec![0.0f32; count];
        let mut phase = vec![0.0f32; count];
        let mut bright = vec![0.0f32; count];
        let mut kind = Vec::with_capacity(count);
        for i in 0..count {
            let th = r.next() * TAU;
            let u = r.next() * 2.0 - 1.0;
            let s = (1.0 - u * u).sqrt();
            let d = r_min + r.next() * (r_max - r_min);
            pos[i * 3..i * 3 + 3].copy_from_slice(&[th.cos() * s * d, u * d, th.sin() * s * d]);
            let t = r.next();
            kind.push(if t < 0.14 { Kind::Warm } else if t < 0.28 { Kind::Blue } else { Kind::White });
            bright[i] = 0.3 + r.next().powi(3) * 1.4;
            size[i] = 0.8 + r.next().powi(5) * 2.2;
            phase[i] = r.next() * TAU;
        }
        let geometry = Geometry::new(Topology::Points);
        geometry.set_attribute("position", 3, pos, false);
        geometry.set_attribute("rgb", 3, vec![0.0; count * 3], false);
        geometry.set_attribute("size", 1, size, false);
        geometry.set_attribute("phase", 1, phase, false);
        let material = additive_material(STAR_WGSL, &[("position", 3), ("rgb", 3), ("size", 1), ("phase", 1)], Topology::Points);
        material.set_uniforms(&StarU { time: 0.0, dpr: 1.0, _pad: [0.0; 2] });
        let mut d = Drawable::new(geometry.clone(), material.clone());
        d.frustum_culled = false;
        scene.add_child(parent, Node::drawable(d));
        Stars { geometry, material, kind, bright }
    }

    fn paint(&mut self, theme: &MapTheme) {
        let tint = |c: [f32; 3]| {
            let t = theme.tint(Color::linear(c[0], c[1], c[2]));
            [t.r, t.g, t.b]
        };
        let (warm, white) = (tint(STAR_WARM), tint(STAR_WHITE));
        let mut col = Vec::with_capacity(self.kind.len() * 3);
        for (k, b) in self.kind.iter().zip(&self.bright) {
            let o = match k {
                Kind::Warm => warm,
                Kind::Blue => STAR_BLUE,
                Kind::White => white,
            };
            col.extend_from_slice(&[o[0] * b, o[1] * b, o[2] * b]);
        }
        self.geometry.set_attribute("rgb", 3, col, false);
    }
}

struct Grain {
    v: Vec3,
    c: Color,
    bright: f32,
    size: f32,
}

pub struct Backdrop {
    pub group: NodeId,
    far: Stars,
    dust: GlowPoints,
    grains: Vec<Grain>,
    dust_turn: f32,
}

impl Backdrop {
    /// `glow`: the soft disc (textures.rs).
    pub fn build(scene: &mut Scene, parent: NodeId, glow: Texture, theme: &MapTheme) -> Backdrop {
        let group = scene.add_child(parent, Node::group());
        let far = Stars::build(scene, group, STARS, 3000.0, 4600.0, 7);
        // Fine dust close to the system: strong parallax when the view rotates. Warm, in the theme's hue (paint()).
        let dust = GlowPoints::new(scene, group, GRAINS, glow);
        let mut r = rng(29);
        let mut grains = Vec::with_capacity(GRAINS);
        for _ in 0..GRAINS {
            let rad = 80.0 + r.next().powf(0.7) * 900.0;
            let a = r.next() * TAU;
            let v = Vec3::new(a.cos() * rad, (r.next() - 0.5) * (60.0 + rad * 0.6), a.sin() * rad);
            let c = super::util::from_hsl_linear(0.08 + r.next() * 0.05, 0.5, 0.7 + r.next() * 0.25);
            grains.push(Grain { v, c, bright: 0.12 + r.next() * 0.3, size: 1.0 + r.next() * 1.8 });
        }
        let mut b = Backdrop { group, far, dust, grains, dust_turn: 0.0 };
        b.paint(theme);
        b
    }

    /// Draw the theme's colours again.
    pub fn paint(&mut self, theme: &MapTheme) {
        self.far.paint(theme);
        self.dust.begin();
        for g in &self.grains {
            self.dust.add(g.v, theme.tint(g.c), g.bright, g.size);
        }
        self.dust.end();
    }

    /// `now` in ms, `dt` in s, `dpr` the pixel ratio the frame is drawn at, `focal` the camera's focal length in
    /// device px (the dust's points shrink with distance).
    pub fn update(&mut self, scene: &mut Scene, now: f64, dt: f32, dpr: f32, focal: f32) {
        self.far.material.set_uniforms(&StarU { time: turned(now, 1000.0 / 1.6), dpr, _pad: [0.0; 2] });
        self.dust.set_focal(focal);
        self.dust_turn += dt * 0.006;
        scene.node_mut(self.dust.node).rotation = orbiterm_gpu::Quat::from_rotation_y(self.dust_turn);
    }
}
