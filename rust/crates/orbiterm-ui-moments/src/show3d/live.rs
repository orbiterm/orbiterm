//! The 3D layer of the show drawn live on the kit: the ship with its lights and environment, the flipbook sprites and
//! streaks, bloom, and the alpha-aware composite. One frame is a pure function of the show's clock (`scene::frame`).

use super::flight;
use super::passes::{self, Quad};
use super::procedural;
use super::rig::Rig;
use super::scene::{self, Sprite};
use anyhow::{Result, anyhow};
use bytemuck::{Pod, Zeroable};
use glam::{DQuat, DVec3};
use orbiterm_gpu::camera::Camera;
use orbiterm_gpu::scene::*;
use orbiterm_gpu::{Gpu, Quat, Vec3};
use std::sync::Arc;

const SHIP: &[u8] = include_bytes!("../../assets/attack3d/ship.glb");
const EXHAUST: &[u8] = include_bytes!("../../assets/attack3d/exhaust.webp");
const EXHAUST_BACK: &[u8] = include_bytes!("../../assets/attack3d/exhaust_back.webp");

const SPRITE_WGSL: &str = include_str!("shaders/sprite.wgsl");
const RIBBON_WGSL: &str = include_str!("shaders/ribbon.wgsl");
const BLOOM_WGSL: &str = include_str!("shaders/bloom.wgsl");
const LEVELS: usize = 5;
const STRANDS: usize = 44;
const STRAND_N: usize = 24;

fn v3(v: DVec3) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}
fn qf(q: DQuat) -> Quat {
    Quat::from_xyzw(q.x as f32, q.y as f32, q.z as f32, q.w as f32)
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SpriteU {
    tint: [f32; 4],
    grid: [f32; 4],
    quad: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct BloomU {
    a: [f32; 4],
    mode: [u32; 4],
}

struct SpriteNode {
    node: NodeId,
    material: Material,
    grid: [f32; 2],
    premult: f32,
}

/// A material of the ship, with what the model gave it.
struct ShipMat {
    material: Material,
    emissive: f32,
    transparent: bool,
    opacity: f32,
}

struct Targets {
    hdr: RenderTarget,
    rt: Vec<RenderTarget>,
    up: Vec<RenderTarget>,
    layer: RenderTarget,
    pre: Quad,
    down: Vec<Quad>,
    ups: Vec<Quad>,
    comp: Quad,
}

impl Targets {
    fn new(gpu: &Arc<Gpu>, size: (u32, u32)) -> Targets {
        let hdr = RenderTarget::new(gpu, size.0, size.1, true, 4);
        let (mut rt, mut up) = (Vec::new(), Vec::new());
        let (mut w, mut h) = ((size.0 >> 1).max(2), (size.1 >> 1).max(2));
        for i in 0..LEVELS {
            rt.push(RenderTarget::new(gpu, w, h, true, 1));
            if i < LEVELS - 1 {
                up.push(RenderTarget::new(gpu, w, h, true, 1));
            }
            w = (w >> 1).max(2);
            h = (h >> 1).max(2);
        }
        let quad = |a: &RenderTarget, b: &RenderTarget| Quad::new(BLOOM_WGSL, &[a.texture(), b.texture()], Blending::None);
        let pre = quad(&hdr, &hdr);
        let down = (1..LEVELS).map(|i| quad(&rt[i - 1], &rt[i - 1])).collect();
        let ups = (0..LEVELS - 1).rev().map(|i| quad(if i == LEVELS - 2 { &rt[LEVELS - 1] } else { &up[i + 1] }, &rt[i])).collect();
        let comp = quad(&hdr, &up[0]);
        let layer = RenderTarget::new(gpu, size.0, size.1, false, 1);
        Targets { hdr, rt, up, layer, pre, down, ups, comp }
    }
}

pub struct Live {
    renderer: Renderer,
    scene: Scene,
    camera: Camera,
    rig: Rig,
    ship_root: NodeId,
    ship_mats: Vec<ShipMat>,
    key: NodeId,
    front: NodeId,
    engine_lights: Vec<NodeId>,
    muzzle_light: NodeId,
    pools: Vec<Vec<SpriteNode>>,
    ribbon: Geometry,
    ribbon_node: NodeId,
    size: (u32, u32),
    targets: Targets,
    /// Its layer is empty.
    clear: bool,
}

/// How many sprites each pool has.
const POOL_SIZE: [usize; 12] = [4, 4, 4, 4, 4, 4, 4, 16, 16, 2, 2, 2];

/// three's RoomEnvironment (examples/jsm/environments), as a scene for the kit's prefilter.
fn room() -> Scene {
    let mut s = Scene::new();
    let g = s.add(Node::group().at(Vec3::new(0.0, -3.5, 0.0)));
    let unit = box_geometry(1.0, 1.0, 1.0, 1, 1, 1);
    s.add_child(g, Node::light(Light::point(Color::WHITE, 900.0, 28.0, 2.0)).at(Vec3::new(0.418, 16.199, 0.300)));
    let wall = Material::standard(Color::WHITE, 1.0, 0.0);
    wall.write().side = Side::Back;
    let mut n = Node::mesh(unit.clone(), wall).at(Vec3::new(-0.757, 13.219, 0.717));
    n.scale = Vec3::new(31.713, 28.305, 28.591);
    s.add_child(g, n);
    let boxes: [([f32; 3], f32, [f32; 3]); 6] = [
        ([-10.906, 2.009, 1.846], -0.195, [2.328, 7.905, 4.651]),
        ([-5.607, -0.754, -0.758], 0.994, [1.970, 1.534, 3.955]),
        ([6.167, 0.857, 7.803], 0.561, [3.927, 6.285, 3.687]),
        ([-2.017, 0.018, 6.124], 0.333, [2.002, 4.566, 2.064]),
        ([2.291, -0.756, -2.621], -0.286, [1.546, 1.552, 1.496]),
        ([-2.193, -0.369, -5.547], 0.516, [3.875, 3.487, 2.986]),
    ];
    let white = Material::standard(Color::WHITE, 1.0, 0.0);
    for (p, ry, sc) in boxes {
        let mut n = Node::mesh(unit.clone(), white.clone()).at(Vec3::from(p));
        n.rotation = Quat::from_rotation_y(ry);
        n.scale = Vec3::from(sc);
        s.add_child(g, n);
    }
    let area: [([f32; 3], [f32; 3], f32); 6] = [
        ([-16.116, 14.37, 8.208], [0.1, 2.428, 2.739], 50.0),
        ([-16.109, 18.021, -8.207], [0.1, 2.425, 2.751], 50.0),
        ([14.904, 12.198, -1.832], [0.15, 4.265, 6.331], 17.0),
        ([-0.462, 8.89, 14.520], [4.38, 5.441, 0.088], 43.0),
        ([3.235, 11.486, -12.541], [2.5, 2.0, 0.1], 20.0),
        ([0.0, 20.0, 0.0], [1.0, 0.1, 1.0], 100.0),
    ];
    for (p, sc, k) in area {
        let mut n = Node::mesh(unit.clone(), Material::basic(Color::WHITE.scale(k))).at(Vec3::from(p));
        n.scale = Vec3::from(sc);
        s.add_child(g, n);
    }
    s
}

fn atlas(bytes: &[u8]) -> Result<Texture> {
    Texture::decode(bytes, TextureOptions { srgb: true, mips: false, ..Default::default() })
}

fn proc_texture(rgba: Vec<u8>, size: u32) -> Texture {
    Texture::from_rgba8(size, size, rgba, TextureOptions { srgb: true, mips: true, ..Default::default() })
}

/// The scene's fixed lights; gives back the two whose strength follows the show: the key light and the one from the front.
fn lights(scene: &mut Scene) -> (NodeId, NodeId) {
    let key = scene.add(Node::light(Light::directional(Color::hex(0xffb677), 2.4)).at(Vec3::new(8.0, 9.0, 12.0)));
    let mut rim = Light::directional(Color::hex(0x5a78a8), 1.1);
    if let LightKind::Directional { target } = &mut rim.kind {
        *target = Vec3::ZERO;
    }
    scene.add(Node::light(rim).at(Vec3::new(-9.0, 5.0, -16.0)));
    let mut hemi = Light::ambient(Color::hex(0x4a3a30), 0.45);
    hemi.kind = LightKind::Hemisphere { ground: Color::hex(0x0a0a0c) };
    scene.add(Node::light(hemi).at(Vec3::new(0.0, 1.0, 0.0)));
    let front = scene.add(Node::light(Light::directional(Color::hex(0xffd9b0), 0.9)).at(Vec3::new(-2.0, 1.0, 10.0)));
    (key, front)
}

/// The sprites of every pool, hidden until a moment asks for them.
fn sprites(scene: &mut Scene, exhaust: Texture, exhaust_back: Texture) -> Vec<Vec<SpriteNode>> {
    let glow = proc_texture(procedural::glow(), 256);
    let core = proc_texture(procedural::core(), 256);
    let jet = proc_texture(procedural::jet(), 128);
    let quad = plane(1.0, 1.0, 1, 1);
    let mut pools = Vec::new();
    for (pi, count) in POOL_SIZE.iter().enumerate() {
        let (tex, grid, premult) = match pi {
            0 | 11 => (exhaust.clone(), [4.0, 4.0], 1.0),
            1 => (exhaust_back.clone(), [4.0, 4.0], 1.0),
            4 => (core.clone(), [1.0, 1.0], 0.0),
            7 => (jet.clone(), [1.0, 1.0], 0.0),
            _ => (glow.clone(), [1.0, 1.0], 0.0),
        };
        let mut list = Vec::new();
        for _ in 0..*count {
            let shader = CustomShader { wgsl: Arc::from(SPRITE_WGSL), attributes: vec![("position".into(), 3), ("uv".into(), 2)], topology: Topology::Triangles };
            let m = Material::custom(shader);
            {
                let mut d = m.write();
                d.textures = vec![TextureSlot::from(tex.clone())];
                d.blending = Blending::Custom(BlendFactor::One, BlendFactor::One, BlendFactor::One, BlendFactor::One);
                d.transparent = true;
                d.depth_write = false;
                d.depth_test = true;
                d.side = Side::Front;
                d.fog = false;
            }
            m.touch();
            let mut d = Drawable::new(quad.clone(), m.clone());
            d.frustum_culled = false;
            let mut n = Node::drawable(d);
            n.visible = false;
            n.render_order = 10;
            let node = scene.add(n);
            list.push(SpriteNode { node, material: m, grid, premult });
        }
        pools.push(list);
    }
    pools
}

/// The streaks: one mesh for all strands, filled in for each frame.
fn streaks(scene: &mut Scene) -> (Geometry, NodeId) {
    let ribbon = Geometry::new(Topology::Triangles);
    let verts = STRANDS * STRAND_N * 2;
    ribbon.set_attribute("position", 3, vec![0.0; verts * 3], true);
    ribbon.set_attribute("aUv", 2, vec![0.0; verts * 2], true);
    ribbon.set_attribute("aCol", 4, vec![0.0; verts * 4], true);
    ribbon.set_attribute("aPar", 2, vec![0.0; verts * 2], true);
    let mut idx = Vec::with_capacity(STRANDS * (STRAND_N - 1) * 6);
    for s in 0..STRANDS {
        for i in 0..STRAND_N - 1 {
            let a = ((s * STRAND_N + i) * 2) as u32;
            idx.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
    }
    ribbon.set_indices(Some(idx));
    let shader = CustomShader {
        wgsl: Arc::from(RIBBON_WGSL),
        attributes: vec![("position".into(), 3), ("aUv".into(), 2), ("aCol".into(), 4), ("aPar".into(), 2)],
        topology: Topology::Triangles,
    };
    let rm = Material::custom(shader);
    {
        let mut d = rm.write();
        d.blending = Blending::Custom(BlendFactor::One, BlendFactor::One, BlendFactor::One, BlendFactor::One);
        d.transparent = true;
        d.depth_write = false;
        d.side = Side::Double;
        d.fog = false;
    }
    rm.touch();
    let mut d = Drawable::new(ribbon.clone(), rm);
    d.frustum_culled = false;
    let mut n = Node::drawable(d);
    n.render_order = 9;
    (ribbon, scene.add(n))
}

/// What a helping thread made; a thread that fell over is an error, not the end of this one.
fn joined<T>(helper: std::thread::ScopedJoinHandle<Result<T>>) -> Result<T> {
    helper.join().unwrap_or_else(|_| Err(anyhow!("a picture of the ship could not be unpacked")))
}

impl Live {
    pub fn new(gpu: &Arc<Gpu>, size: (u32, u32)) -> Result<Live> {
        let mut renderer = Renderer::new(gpu)?;
        let mut scene = Scene::new();
        scene.environment = Some(renderer.environment_from_scene(&mut room(), 0.04, 0.1, 100.0));
        scene.environment_intensity = 0.3;
        let camera = Camera::perspective(flight::FOV as f32, size.0 as f32 / size.1 as f32, 0.02, 500.0);
        let (key, front) = lights(&mut scene);
        let ship_root = scene.add(Node::group());
        let rig = Rig::from_glb(SHIP, flight::L_SHIP).ok_or_else(|| anyhow!("ship.glb has no readable json"))?;
        let wrap = scene.add_child(ship_root, { let mut n = Node::group(); n.scale = Vec3::splat(rig.scale as f32); n });
        let holder = scene.add_child(wrap, Node::group().at(-v3(rig.center)));
        // The two exhausts' pictures are unpacked while the ship is read.
        let (loaded, exhaust, exhaust_back) = std::thread::scope(|s| {
            let (side, back) = (s.spawn(|| atlas(EXHAUST)), s.spawn(|| atlas(EXHAUST_BACK)));
            (orbiterm_gpu::glb::load(&mut scene, holder, SHIP), joined(side), joined(back))
        });
        let mut ship_mats = Vec::new();
        for m in &loaded?.materials {
            let mut d = m.write();
            d.side = Side::Double;
            ship_mats.push(ShipMat { material: m.clone(), emissive: d.emissive_intensity, transparent: d.transparent, opacity: d.opacity });
        }
        let engine_lights = (0..4).map(|_| scene.add_child(ship_root, Node::light(Light::point(Color::hex(0xff7a1a), 0.0, 0.0, 2.0)))).collect();
        let muzzle_light = scene.add(Node::light(Light::point(Color::hex(0xffa860), 0.0, 0.0, 2.0)));
        let pools = sprites(&mut scene, exhaust?, exhaust_back?);
        let (ribbon, ribbon_node) = streaks(&mut scene);

        Ok(Live { renderer, scene, camera, rig, ship_root, ship_mats, key, front, engine_lights, muzzle_light, pools, ribbon, ribbon_node, size, targets: Targets::new(gpu, size), clear: false })
    }

    /// Compile shaders on this thread and wait (for the warm-up), or let them build in the background (the frames).
    pub fn set_blocking(&mut self, on: bool) {
        self.renderer.set_blocking(on);
    }

    /// The scene's texture, as the finished layer: premultiplied, sRGB encoded.
    pub fn layer(&self) -> Texture {
        self.targets.layer.texture()
    }

    fn place_sprite(&mut self, s: &Sprite) {
        let list = &self.pools[s.pool as usize];
        let Some(sp) = list.get(s.index) else { return };
        let u = SpriteU {
            tint: [s.tint[0] as f32, s.tint[1] as f32, s.tint[2] as f32, s.intensity as f32],
            grid: [sp.grid[0], sp.grid[1], s.frame as f32, sp.premult],
            quad: [s.scale[0] as f32, s.scale[1] as f32, s.rot as f32, 0.0],
        };
        sp.material.set_uniforms(&u);
        let node = sp.node;
        let n = self.scene.node_mut(node);
        n.position = v3(s.pos);
        n.visible = true;
    }

    /// Draws the 3D layer (scene, bloom, composite) for time `t` into its layer texture.
    pub fn draw(&mut self, enc: &mut wgpu::CommandEncoder, t: f64) -> scene::Frame {
        let (w, h) = self.size;
        let aspect = w as f64 / h as f64;
        let fr = scene::frame(t, aspect, &self.rig);
        // Before the ship comes and once it is gone nothing is out there.
        let nothing = fr.ship.is_none() && fr.sprites.is_empty();
        if nothing && self.clear {
            return fr;
        }
        self.clear = nothing;
        // camera: the glass, shaken by the hits
        let cam = scene::Cam::new(aspect, fr.cam_shake);
        self.camera.position = v3(cam.pos);
        self.camera.rotation = qf(cam.rot);

        for list in &self.pools {
            for sp in list {
                self.scene.node_mut(sp.node).visible = false;
            }
        }
        for s in &fr.sprites {
            self.place_sprite(s);
        }
        self.set_ship(&fr);
        self.set_lights(&fr);
        self.fill_ribbons(&fr);

        let mut s = passes::linear();
        s.msaa = 4;
        self.renderer.render(enc, &mut self.scene, &self.camera, &self.targets.hdr, &s, (t / 1000.0) as f32);
        self.bloom(enc, &fr);
        fr
    }

    /// The ship as this frame has it: seen or not, where, how far faded and how bright.
    fn set_ship(&mut self, fr: &scene::Frame) {
        let n = self.scene.node_mut(self.ship_root);
        match &fr.ship {
            Some(sh) => {
                n.visible = sh.visible;
                n.position = v3(sh.pose.pos);
                n.rotation = qf(sh.pose.quat);
                n.scale = Vec3::splat(sh.scale as f32);
            }
            None => n.visible = false,
        }
        if let Some(sh) = &fr.ship {
            for m in &self.ship_mats {
                let mut d = m.material.write();
                d.emissive_intensity = m.emissive * sh.emissive as f32;
                let tr = sh.fade < 0.999 || m.transparent;
                let flip = d.transparent != tr;
                d.transparent = tr;
                d.opacity = m.opacity * sh.fade as f32;
                drop(d);
                if flip {
                    m.material.touch();
                }
            }
        }
    }

    /// The engines' lights, the ones on the ship and the flash of a shot.
    fn set_lights(&mut self, fr: &scene::Frame) {
        for (i, id) in self.engine_lights.iter().enumerate() {
            let n = self.scene.node_mut(*id);
            match fr.engine_lights.get(i) {
                Some((p, k)) => {
                    n.position = v3(*p);
                    if let NodeKind::Light(l) = &mut n.kind {
                        l.intensity = *k as f32;
                    }
                }
                None => {
                    if let NodeKind::Light(l) = &mut n.kind {
                        l.intensity = 0.0;
                    }
                }
            }
        }
        let n = self.scene.node_mut(self.key);
        n.position = Vec3::new(8.0, 9.0, 12.0);
        if let NodeKind::Light(l) = &mut n.kind {
            l.intensity = fr.key_intensity as f32;
            l.kind = LightKind::Directional { target: fr.ship.as_ref().map_or(Vec3::ZERO, |s| v3(s.pose.pos)) };
        }
        if let NodeKind::Light(l) = &mut self.scene.node_mut(self.front).kind {
            l.intensity = fr.front_intensity as f32;
        }
        let n = self.scene.node_mut(self.muzzle_light);
        if let NodeKind::Light(l) = &mut n.kind {
            l.intensity = fr.muzzle_light.map_or(0.0, |m| m.1 as f32);
        }
        if let Some((p, _)) = fr.muzzle_light {
            n.position = v3(p);
        }
    }

    /// The light round what is bright, and the picture that comes out: a prefilter, 4 steps down, 4 up.
    fn bloom(&mut self, enc: &mut wgpu::CommandEncoder, fr: &scene::Frame) {
        let (w, h) = self.size;
        let tg = &mut self.targets;
        let lin = passes::linear();
        let bu = |a: [f32; 4], mode: u32| BloomU { a, mode: [mode, 0, 0, 0] };
        tg.pre.material.set_uniforms(&bu([1.0 / w as f32, 1.0 / h as f32, 1.0, 0.6], 0));
        tg.pre.to_target(&mut self.renderer, enc, &tg.rt[0], &lin);
        for i in 1..LEVELS {
            let (sw, sh) = (tg.rt[i - 1].width as f32, tg.rt[i - 1].height as f32);
            tg.down[i - 1].material.set_uniforms(&bu([0.5 / sw, 0.5 / sh, 0.0, 0.0], 1));
            tg.down[i - 1].to_target(&mut self.renderer, enc, &tg.rt[i], &lin);
        }
        for (k, i) in (0..LEVELS - 1).rev().enumerate() {
            let low = if i == LEVELS - 2 { &tg.rt[LEVELS - 1] } else { &tg.up[i + 1] };
            tg.ups[k].material.set_uniforms(&bu([0.5 / low.width as f32, 0.5 / low.height as f32, 1.0, 0.0], 2));
            tg.ups[k].to_target(&mut self.renderer, enc, &tg.up[i], &lin);
        }
        tg.comp.material.set_uniforms(&bu([fr.bloom as f32, fr.gain as f32, 0.0, 0.0], 3));
        let out = Settings { tone_mapping: ToneMapping::Aces, exposure: 1.0, srgb_output: true, clear: Some(([0.0; 3], 0.0)), pixel_ratio: 1.0, msaa: 1, layer: None };
        tg.comp.to_target(&mut self.renderer, enc, &tg.layer, &out);
    }

    fn fill_ribbons(&mut self, fr: &scene::Frame) {
        self.scene.node_mut(self.ribbon_node).visible = !fr.ribbons.is_empty();
        if fr.ribbons.is_empty() {
            return;
        }
        let verts = STRANDS * STRAND_N * 2;
        let (mut pos, mut uv, mut col, mut par) = (vec![0f32; verts * 3], vec![0f32; verts * 2], vec![0f32; verts * 4], vec![0f32; verts * 2]);
        let cam = self.camera.position;
        for (s, r) in fr.ribbons.iter().take(STRANDS).enumerate() {
            let m = r.pts.len();
            if m < 2 {
                continue;
            }
            for i in 0..STRAND_N {
                let k = i.min(m - 1);
                let p = v3(r.pts[k]);
                let w = if i < m { r.widths[k] as f32 } else { 0.0 };
                let (a, b) = (v3(r.pts[k.saturating_sub(1)]), v3(r.pts[(k + 1).min(m - 1)]));
                let mut x = (p - cam).cross(b - a);
                if x.length_squared() < 1e-12 {
                    x = Vec3::Y;
                }
                x = x.normalize() * (w * 0.5);
                let u = (i as f32 / (m - 1) as f32).min(1.0);
                for side in 0..2 {
                    let vi = (s * STRAND_N + i) * 2 + side;
                    let sg = if side == 1 { 1.0 } else { -1.0 };
                    let q = p + x * sg;
                    pos[vi * 3..vi * 3 + 3].copy_from_slice(&q.to_array());
                    uv[vi * 2] = u;
                    uv[vi * 2 + 1] = sg;
                    col[vi * 4..vi * 4 + 4].copy_from_slice(&[r.color[0] as f32, r.color[1] as f32, r.color[2] as f32, r.intensity as f32]);
                    par[vi * 2] = r.along as f32;
                    par[vi * 2 + 1] = r.across as f32;
                }
            }
        }
        self.ribbon.update_attribute("position", &pos);
        self.ribbon.update_attribute("aUv", &uv);
        self.ribbon.update_attribute("aCol", &col);
        self.ribbon.update_attribute("aPar", &par);
    }
}
