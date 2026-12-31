//! The bridge between a chat and the chat it gave work to, after the look of Bjørn Staal's "Entangled": round each planet a
//! hollow shell of fine particles in its own colour, dark inside, bright only along its limb and its folds; inside it, round the
//! planet's icon, a small ball of the other one's colour; and between the two a thin waist where each colour's sheet leaves its
//! own shell and opens onto its ball in the other one.
//!
//! It is dim on purpose. The particles are laid over each other (not added up), so however many pile up a spot never gets brighter
//! than their own colour, which stays under the map's bloom; and they are drawn under the icons. Added up, they flared and washed
//! the planets' names out.
//!
//! Every particle's place is worked out in the vertex shader from a few fixed attributes; a frame sets a handful of numbers per
//! bridge. The geometry is shared, built with the first bridge and freed with the last, so a map with no helper holds nothing.
use super::theme::MapTheme;
use super::util::{Rng, from_hsl, get_hsl, luminance, rng};
use crate::sim::base::{TAU, clamp};
use crate::sim::bridge::{Bridge, Bridges};
use crate::sim::cam::Cam;
use crate::sim::family::SHELL;
use bytemuck::{Pod, Zeroable};
use orbiterm_gpu::Vec3;
use orbiterm_gpu::scene::{BlendFactor, Blending, Color, CustomShader, Drawable, Geometry, Material, Node, NodeId, Scene, Topology};
use std::collections::HashMap;
use std::sync::Arc;

/// Particles of each shell, ball and sheet; with fewer of them in the map's low-quality modes.
const COUNT: [usize; 3] = [26000, 8000, 12000];
const FEWER: f32 = 0.4;
/// The particles' own luminance (linear); the bloom starts at 0.6.
const GLOW: f32 = 0.34;
/// The map's own "needs you".
const WAIT: u32 = 0xff2e63;

const WGSL: &str = "
struct Uni {
    a: vec4<f32>,   // the giver, the radius of its shell
    b: vec4<f32>,   // the helper, the same
    fwd: vec4<f32>, // the way the camera looks, how bright the helper's shell is
    ca: vec4<f32>, cb: vec4<f32>, cw: vec4<f32>, // the colours; w: time, phase, birth
    s: vec4<f32>,   // wait, pulse, dissolve, swell
    q: vec4<f32>,   // appear, calm, focal length, gain
    hot: vec4<f32>,
}
@group(1) @binding(0) var<uniform> U: Uni;
struct VOut { @builtin(position) pos: vec4<f32>, @location(0) c: vec3<f32>, @location(1) uv: vec2<f32>, @location(2) a: f32 }

fn ss(lo: f32, hi: f32, x: f32) -> f32 {
    let t = clamp((x - lo) / (hi - lo), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}
fn wob(p: vec3<f32>) -> f32 {
    return sin(p.x * 2.1 + sin(p.y * 1.7 + p.z)) * sin(p.y * 2.3 + sin(p.z * 1.3 + p.x)) * sin(p.z * 1.9 + sin(p.x * 1.1));
}
// Pushes evenly spread directions along the sphere until the sheet folds over itself: where it folds the particles crowd into
// the bright creases, and what they left goes dark.
fn crease(d: vec3<f32>, s: f32, t: f32) -> vec3<f32> {
    var q = d * 1.7 + s + t * 0.05;
    let e = normalize(d + 0.5 * vec3<f32>(sin(q.y * 1.9 + 1.4 * sin(q.z * 1.3)), sin(q.z * 1.7 + 1.5 * sin(q.x * 1.5)), sin(q.x * 2.1 + 1.3 * sin(q.y * 1.2))));
    q = e * 3.1 + s * 1.7 - t * 0.06;
    return normalize(e + 0.24 * vec3<f32>(sin(q.z * 2.0 + 1.2 * sin(q.y * 1.6)), sin(q.x * 1.8 + 1.4 * sin(q.z * 1.4)), sin(q.y * 2.2 + 1.1 * sin(q.x * 1.7))));
}

@vertex fn vs_main(@builtin(vertex_index) vi: u32, @location(0) position: vec3<f32>, @location(1) aR: vec4<f32>, @location(2) aQ: vec4<f32>) -> VOut {
    const BALL: f32 = 0.72;
    let kind = aR.x; let r1 = aR.y; let r2 = aR.z; let r3 = aR.w;
    let r4 = aQ.x; let r5 = aQ.y; let r6 = aQ.z; let r7 = aQ.w;
    let uA = U.a.xyz; let uB = U.b.xyz; let uFwd = U.fwd.xyz;
    let uCA = U.ca.rgb; let uCB = U.cb.rgb; let hot = vec3<f32>(U.hot.x);
    let t = U.ca.w; let phase = U.cb.w; let birth = U.cw.w;
    let wait = U.s.x; let pulse = U.s.y; let dissolve = U.s.z;
    let ab = uB - uA;
    let L = max(length(ab), 1.0);
    let ax = ab / L;
    let p1 = normalize(cross(ax, uFwd) + vec3<f32>(0.0001));
    let p2 = cross(ax, p1);
    let rA = U.a.w * (1.0 + 0.06 * U.s.w);
    let rB = U.b.w;

    var pos = uA;
    var col = uCA;
    // Most are wide and faint and melt into silk; the rest are fine and draw the creases.
    let fine = r6 > 0.66;
    var alpha = select(0.017, 0.15, fine);
    var size = select(6.0, 1.1, fine);
    var travel = false;
    var tube = false;

    if (kind < 3.5) {
        // A shell, or the other planet's ball inside one.
        let ball = kind > 1.5;
        let isA = kind < 0.5 || (kind > 1.5 && kind < 2.5);
        let R = select(rB, rA, isA) * select(1.0, BALL, ball);
        let seed = kind * 7.3;
        var d = position;
        if (r2 >= 0.42) { d = crease(position, seed, t); }
        var rr = R * (0.975 + 0.04 * wob(d * 1.5 + vec3<f32>(seed + t * 0.09)) + 0.012 * (r1 - 0.5));
        // a little dust drifts off the shell
        if (r3 > 0.93 && !ball) {
            rr *= 1.0 + 0.34 * r4 * r4;
            alpha *= select(0.4, 0.6, fine);
        }
        pos = select(uB, uA, isA) + d * rr;
        col = select(uCB, uCA, isA != ball);
        // Light runs along the limb, stronger in some places than in others, and is paler there.
        let limb = 1.0 - abs(dot(d, uFwd));
        let lit = ss(-0.25, 0.55, wob(d * 1.1 + vec3<f32>(seed * 2.0 - t * 0.08)));
        alpha *= (0.4 + 0.6 * lit) * (0.45 + 0.55 * limb * limb) + 0.9 * lit * ss(0.7, 1.0, limb);
        col = mix(col, hot, 0.3 * lit * ss(0.8, 1.0, limb) * select(0.3, 1.0, fine));
        travel = !isA;
    } else {
        // The sheets of the bridge: each leaves its own shell, narrows to the waist and opens onto its ball in the other one.
        tube = true;
        let fwd = kind < 4.5;
        let u = fract(r1 + phase * (0.7 + 0.6 * r2)); // along the sheet, from its own shell
        let R0 = select(rB, rA, fwd);
        let R1 = select(rA, rB, fwd) * BALL;
        let x = mix(R0 * 0.8, L - R1 * 0.42, u);
        let waist = 0.17 * min(rA, rB);
        let left = 1.0 - u;
        var rad = waist + (R0 * 0.58 - waist) * left * left * left * left + (R1 * 0.9 - waist) * pow(u, 2.6);
        rad *= 1.0 + dissolve * 2.2;
        let near = (select(left, u, fwd) - (1.0 - pulse)) / 0.09;
        let boost = select(exp(-near * near), 0.0, pulse < 0.0);
        rad *= 1.0 - 0.3 * boost;
        // round the axis: the same crowding as the shell's, into long streaks that slowly wind
        var phi = r3 * 6.2832;
        phi += 0.42 * sin(phi * 3.0 + u * 2.4 + kind * 2.0) + 0.16 * sin(phi * 7.0 - u * 3.0 + t * 0.1) + t * 0.12 + u * 1.1;
        let mid = 2.0 * u - 1.0;
        let side = (p1 * cos(t * 0.1) + p2 * sin(t * 0.1)) * waist * 0.55 * select(-1.0, 1.0, fwd) * (1.0 - mid * mid);
        pos = select(uB, uA, fwd) + select(-ax, ax, fwd) * x + side + (p1 * cos(phi) + p2 * sin(phi)) * rad * (0.97 + 0.05 * r4);
        col = select(uCB, uCA, fwd);
        col = mix(col, U.cw.rgb, wait * 0.92);
        col = mix(col, mix(uCB, hot, 0.3), boost);
        // the waist is narrow, so the same particles would crowd there: thinner by as much
        alpha *= 0.75 * clamp(rad / (R0 * 0.42), 0.26, 1.0) * (1.0 + 3.0 * boost);
        alpha *= ss(0.0, 0.1, u) * (1.0 - ss(0.9, 1.0, u));
        if (r6 > 1.0 - 0.45 * wait) { alpha = 0.0; }
        let front = ss(0.5, 0.92, birth) * 1.12;
        alpha *= 1.0 - ss(front - 0.12, front, select(left, u, fwd));
    }

    // A few grains of each sheet catch the light.
    if (r5 > 0.988) {
        col = mix(col, hot, 0.5);
        if (alpha >= 0.002) { alpha = max(alpha, 0.42); }
        size = 1.1;
    }

    // Birth: what is at the helper comes out of the giver on an arc, a particle at a time.
    if (travel) {
        var st = uA + (vec3<f32>(r4, r5, r6) * 2.0 - 1.0) * rA * 0.5;
        let e = clamp((birth - 0.22 - 0.3 * r7) / 0.46, 0.0, 1.0);
        let es = e * e * (3.0 - 2.0 * e);
        let ctrl = (uA + uB) * 0.5 + p1 * L * 0.4 * (0.6 + 0.8 * r2) + p2 * (r3 - 0.5) * L * 0.25;
        st += vec3<f32>(sin(t * 3.0 + r1 * 40.0), cos(t * 2.3 + r2 * 40.0), sin(t * 2.7 + r3 * 40.0)) * rA * 0.05 * (1.0 - es);
        pos = mix(mix(st, ctrl, es), mix(ctrl, pos, es), es);
        // A helper going back into its giver dims as it shrinks, or its shell would thicken as it gets denser.
        alpha *= ss(0.02, 0.2, birth) * mix(0.5, 1.0, es) * U.fwd.w;
    } else if (kind > 1.5 && kind < 2.5) {
        alpha *= ss(0.05, 0.25, birth);
    }

    // The end: the whole thing loosens and drifts apart, a particle at a time.
    let sd = clamp(dissolve * select(1.05, 1.45, tube) - r7 * 0.45, 0.0, 1.0);
    if (U.q.y < 0.5) {
        let away = normalize(pos - (uA + uB) * 0.5 + vec3<f32>(0.0001));
        let rv = normalize(vec3<f32>(r4, r5, r6) - 0.5 + vec3<f32>(0.0001));
        pos += (away * 0.5 + rv * 0.8 + vec3<f32>(sin(t * 0.7 + r1 * 30.0), cos(t * 0.6 + r2 * 30.0), 0.0) * 0.3) * sd * sd * (26.0 + 46.0 * r1);
        alpha *= 1.0 - ss(0.3, 1.0, sd);
    } else {
        alpha *= 1.0 - dissolve;
    }

    let mv = G.view * O.model * vec4<f32>(pos, 1.0);
    // Never finer than the screen shows: a particle that would be is drawn at that size, thinner by as much.
    let px = size * (1.0 - 0.35 * sd) * U.q.z / max(1.0, -mv.z);
    let shown = clamp(px, 1.6, 24.0);
    let corner = point_corner(vi);
    var o: VOut;
    o.pos = point_clip(G.proj * mv, corner, shown);
    o.uv = corner;
    o.c = col;
    o.a = min(0.9, alpha * U.q.x * U.q.w * min(1.0, (px * px) / (shown * shown)));
    return o;
}
@fragment fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    let a = (1.0 - ss(0.0, 1.0, length(i.uv))) * i.a;
    if (a < 0.002) { discard; }
    return vec4<f32>(i.c * a, a);
}
";

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uni {
    a: [f32; 4],
    b: [f32; 4],
    fwd: [f32; 4],
    ca: [f32; 4],
    cb: [f32; 4],
    cw: [f32; 4],
    s: [f32; 4],
    q: [f32; 4],
    hot: [f32; 4],
}

fn with(p: Vec3, w: f32) -> [f32; 4] {
    [p.x, p.y, p.z, w]
}
fn lit(c: Color, w: f32) -> [f32; 4] {
    [c.r, c.g, c.b, w]
}

fn build(share: f32) -> Geometry {
    let mut r = rng(46);
    let (mut position, mut a_r, mut a_q) = (Vec::new(), Vec::new(), Vec::new());
    let unit = |r: &mut Rng| {
        let (z, a) = (r.next() * 2.0 - 1.0, r.next() * TAU);
        let s = (1.0 - z * z).sqrt();
        [a.cos() * s, z, a.sin() * s]
    };
    // Kinds 0 and 1: the giver's and the helper's shell; 2 and 3: the ball in each; 4 and 5: the sheet from each.
    for kind in 0..6 {
        for _ in 0..(COUNT[kind / 2] as f32 * share) as usize {
            position.extend(if kind < 4 { unit(&mut r) } else { [0.0; 3] });
            a_r.push(kind as f32);
            a_r.extend((0..3).map(|_| r.next()));
            a_q.extend((0..4).map(|_| r.next()));
        }
    }
    let g = Geometry::new(Topology::Points);
    g.set_attribute("position", 3, position, false);
    g.set_attribute("aR", 4, a_r, false);
    g.set_attribute("aQ", 4, a_q, false);
    g
}

/// Every colour as bright as the next: green would shine where violet stays dim.
fn level(c: Color) -> Color {
    c.scale(clamp(GLOW / (luminance(c) + 0.01), 0.2, 2.0))
}

/// The two planets' colours made apart: if they are alike in hue and lightness, one goes lighter and the other darker. On a light
/// page the particles are drawn dark (they can't glow there) and kept in a band that shows on it.
fn colours([a, b]: [Color; 2], light: bool) -> [Color; 2] {
    let ((ha, sa, mut la), (hb, sb, mut lb)) = (get_hsl(a), get_hsl(b));
    let apart = (ha - hb).abs();
    if (apart.min(1.0 - apart) < 0.07 || (sa < 0.2 && sb < 0.2)) && (la - lb).abs() < 0.16 {
        la = clamp(la - 0.1, 0.2, 0.9);
        lb = clamp(lb + 0.14, 0.2, 0.92);
    }
    if light {
        la = clamp(la * 0.62, 0.16, 0.42);
        lb = clamp(lb * 0.62 + if lb > la { 0.04 } else { 0.0 }, 0.16, 0.46);
        return [from_hsl(ha, sa.max(0.55), la), from_hsl(hb, sb.max(0.55), lb)];
    }
    // Deep rather than pastel: how bright they get is `level`'s.
    la = la.min(0.58);
    lb = lb.min(if lb > la { 0.66 } else { 0.58 });
    [level(from_hsl(ha, sa.max(0.4), la)), level(from_hsl(hb, sb.max(0.4), lb))]
}

struct Vis {
    node: NodeId,
    material: Material,
    colours: [Color; 2],
}

pub struct BridgeVis {
    /// With the share of the particles it was built with.
    geometry: Option<(Geometry, f32)>,
    list: HashMap<u64, Vis>,
    /// A light page can't take glowing particles.
    light: bool,
}

impl BridgeVis {
    pub fn new(theme: &MapTheme) -> BridgeVis {
        BridgeVis { geometry: None, list: HashMap::new(), light: is_light(theme) }
    }

    pub fn paint(&mut self, theme: &MapTheme, bridges: &Bridges) {
        self.light = is_light(theme);
        for b in &bridges.list {
            if let Some(v) = self.list.get_mut(&b.id) {
                v.colours = colours(b.hues, self.light);
            }
        }
    }

    /// `low`: the map is in one of its low-quality modes; the next bridges take fewer particles.
    pub fn apply(&mut self, scene: &mut Scene, bridges: &Bridges, cam: &Cam, low: bool) {
        self.list.retain(|id, v| {
            let there = bridges.list.iter().any(|b| b.id == *id);
            if !there {
                scene.remove(v.node);
            }
            there
        });
        if bridges.list.is_empty() {
            self.geometry = None;
        }
        let share = if low { FEWER } else { 1.0 };
        for b in &bridges.list {
            if !self.list.contains_key(&b.id) {
                if self.list.is_empty() && self.geometry.as_ref().is_some_and(|g| g.1 != share) {
                    self.geometry = None;
                }
                let geometry = self.geometry.get_or_insert_with(|| (build(share), share)).0.clone();
                self.list.insert(b.id, new_vis(scene, geometry, colours(b.hues, self.light)));
            }
            let v = &self.list[&b.id];
            v.material.set_uniforms(&numbers(b, v.colours, cam, self.light, bridges.reduced));
        }
    }
}

fn is_light(theme: &MapTheme) -> bool {
    luminance(theme.bg) > 0.18
}

fn new_vis(scene: &mut Scene, geometry: Geometry, colours: [Color; 2]) -> Vis {
    let attributes = [("position", 3), ("aR", 4), ("aQ", 4)].map(|(n, c)| (n.to_owned(), c)).to_vec();
    let material = Material::custom(CustomShader { wgsl: Arc::from(WGSL), attributes, topology: Topology::Points });
    {
        let mut d = material.write();
        d.transparent = true;
        d.depth_write = false;
        d.blending = Blending::Custom(BlendFactor::One, BlendFactor::OneMinusSrcAlpha, BlendFactor::One, BlendFactor::OneMinusSrcAlpha);
    }
    let mut drawable = Drawable::new(geometry, material.clone());
    drawable.frustum_culled = false;
    let mut node = Node::drawable(drawable);
    // Under the planets' icons and their glow (2 and 3), so their names stay clear.
    node.render_order = 1;
    Vis { node: scene.add(node), material, colours }
}

fn numbers(b: &Bridge, [ca, cb]: [Color; 2], cam: &Cam, light: bool, reduced: bool) -> Uni {
    let f = &b.flow;
    let wait = if light { Color::hex(WAIT).scale(0.62) } else { level(Color::hex(WAIT)) };
    Uni {
        a: with(f.a, SHELL * f.scale_a),
        b: with(f.b, SHELL * f.scale_b),
        fwd: with(cam.fwd, f.dim_b),
        ca: lit(ca, f.time),
        cb: lit(cb, f.phase),
        cw: lit(wait, f.birth),
        s: [f.wait, f.pulse, f.dissolve, f.swell],
        q: [f.appear, if reduced { 1.0 } else { 0.0 }, cam.focal * cam.dpr, f.gain * if light { 1.6 } else { 1.0 }],
        hot: [if light { 0.1 } else { 0.55 }, 0.0, 0.0, 0.0],
    }
}
