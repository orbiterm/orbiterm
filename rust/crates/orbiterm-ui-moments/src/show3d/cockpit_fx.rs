//! The cockpit frame layer: the swept mesh of the porthole frame lit by `cockpit.wgsl`, in its own antialiased layer over the glass
//! (cockpit.js). Its camera is the viewer's head: shaken 2.5 times as much as the scene's, so the frame moves against the desktop.

use super::cockpit::{self, build_mesh, layout};
use super::flight::FOV;
use super::math::{clamp, clamp01, smooth};
use super::scene::{self, Frame};
use bytemuck::{Pod, Zeroable};
use orbiterm_gpu::Gpu;
use orbiterm_gpu::camera::Camera;
use orbiterm_gpu::scene::*;
use orbiterm_gpu::{Mat4, Quat, Vec2, Vec3};
use std::sync::Arc;

const WGSL: &str = include_str!("shaders/cockpit.wgsl");
const ZG: f32 = 1.0;
/// Light levels of the original (K).
const K_WIN: f32 = 30.0;
const K_KEY: f32 = 6.0;
const K_ALERT: f32 = 28.0;
const K_SPILL: f32 = 8.0;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct U {
    res: [f32; 4],
    vig: [f32; 4],
    side: [f32; 4],
    win_col: [f32; 4],
    alert_pos: [f32; 4],
    alert_col: [f32; 4],
    spill_pos: [f32; 4],
    spill_col: [f32; 4],
}

fn look_roll(pos: Vec3) -> Quat {
    // three's Object3D.lookAt for a mesh: z = origin - position, x = up x z, y = z x x
    let z = (-pos).normalize();
    let x = Vec3::Y.cross(z).normalize();
    let y = z.cross(x);
    Quat::from_mat3(&orbiterm_gpu::Mat3::from_cols(x, y, z))
}

/// The procedural cabin the frame reflects: a dim room and a few soft boxes.
fn cabin(renderer: &mut Renderer) -> Environment {
    let mut s = Scene::new();
    let room = box_geometry(16.0, 9.0, 16.0, 8, 8, 8);
    let p = room.attribute("position").unwrap().data;
    let mut cols = Vec::with_capacity(p.len());
    for v in p.chunks(3) {
        let (y, z) = (v[1] as f64 / 4.5, v[2] as f64 / 8.0);
        let k = (0.05 + 0.16 * smooth(-1.0, 1.0, y) + 0.08 * smooth(0.0, 1.0, z)) as f32;
        cols.extend([k * 0.85, k * 0.93, k * 1.08, 1.0]);
    }
    room.set_attribute("color", 4, cols, false);
    let m = Material::basic(Color::WHITE);
    {
        let mut d = m.write();
        d.vertex_colors = true;
        d.side = Side::Back;
    }
    s.add(Node::mesh(room, m));
    let mut panel = |w: f32, h: f32, c: [f32; 3], x: f32, y: f32, z: f32| {
        let m = Material::basic(Color::linear(c[0], c[1], c[2]));
        m.write().side = Side::Double;
        let mut n = Node::mesh(plane(w, h, 1, 1), m).at(Vec3::new(x, y, z));
        n.rotation = look_roll(Vec3::new(x, y, z));
        s.add(n);
    };
    panel(9.0, 0.55, [34.0, 35.0, 38.0], -1.9, 1.75, 6.4);
    panel(12.0, 5.0, [3.2, 3.5, 4.0], 0.3, -4.2, 2.6);
    panel(2.2, 5.0, [2.2, 2.4, 2.8], 6.0, 0.3, 3.0);
    panel(9.0, 5.0, [0.9, 1.0, 1.25], 0.0, 0.0, -6.5);
    renderer.environment_from_scene(&mut s, 0.0, 0.1, 50.0)
}

pub struct CockpitFx {
    scene: Scene,
    root: NodeId,
    camera: Camera,
    material: Material,
    target: RenderTarget,
    size: (u32, u32),
    stow: (f64, f64),
    hw: f64,
    hh: f64,
}

impl CockpitFx {
    pub fn new(gpu: &Arc<Gpu>, renderer: &mut Renderer, size: (u32, u32)) -> CockpitFx {
        let env = cabin(renderer);
        let l = layout(FOV, size.0 as f64, size.1 as f64);
        let mesh = build_mesh(&l);
        let v3s = |a: &[f32]| a.chunks(3).map(|c| Vec3::new(c[0], c[1], c[2])).collect::<Vec<_>>();
        let pos = v3s(&mesh.position);
        let geo = Geometry::from_mesh(&pos, &v3s(&mesh.normal), &vec![Vec2::ZERO; pos.len()], mesh.index.clone());
        geo.set_attribute("color", 3, mesh.color.clone(), false);
        geo.set_attribute("aPN", 2, mesh.pn.clone(), false);
        geo.set_attribute("aMat", 4, mesh.mat.clone(), false);
        geo.set_attribute("aH", 3, mesh.h.clone(), false);
        let shader = CustomShader {
            wgsl: Arc::from(WGSL),
            attributes: vec![("position".into(), 3), ("normal".into(), 3), ("color".into(), 3), ("aPN".into(), 2), ("aMat".into(), 4), ("aH".into(), 3)],
            topology: Topology::Triangles,
        };
        let material = Material::custom(shader);
        {
            let mut m = material.write();
            m.env_map = Some(env);
            m.env_map_intensity = 1.0;
        }
        material.touch();
        let mut scene = Scene::new();
        let root = scene.add(Node::group().at(Vec3::new(0.0, 0.0, -ZG)));
        let mut d = Drawable::new(geo, material.clone());
        d.frustum_culled = false;
        scene.add_child(root, Node::drawable(d));
        let aspect = (size.0 as f32 / size.1 as f32).max(0.5);
        let camera = Camera::perspective(FOV as f32, aspect, 0.05, 10.0);
        let target = RenderTarget::new(gpu, size.0, size.1, false, 4);
        CockpitFx { scene, root, camera, material, target, size, stow: l.stow, hw: l.hw, hh: l.hh }
    }

    pub fn texture(&self) -> Texture {
        self.target.texture()
    }

    /// Draws the frame for `t`; returns its opacity (0 when it is not to be seen: nothing was drawn).
    pub fn draw(&mut self, enc: &mut wgpu::CommandEncoder, r: &mut Renderer, t: f64, fr: &Frame) -> f64 {
        let Some((st, vis)) = scene::cockpit_state(t) else { return 0.0 };
        let shk = fr.cam_shake;
        let sc = Vec3::new((1.0 + (self.stow.0 - 1.0) * st.k) as f32, (1.0 + (self.stow.1 - 1.0) * st.k) as f32, 1.0);
        self.scene.node_mut(self.root).scale = sc;
        // the viewer's head
        let (rx, ry, rz) = ((shk[0] + st.jp) as f32, shk[1] as f32, shk[2] as f32);
        self.camera.position = Vec3::new((shk[3] * 2.5) as f32, (shk[4] * 2.5 + st.jy) as f32, 0.0);
        self.camera.rotation = Quat::from_euler(orbiterm_gpu::glam::EulerRot::XYZ, rx, ry, rz);
        let view = Mat4::from_rotation_translation(self.camera.rotation, self.camera.position).inverse();

        let flash = cockpit::hit_flash(t);
        let fc = clamp01(flash);
        let al = cockpit::alert_env(t);
        let apos = view.transform_point3(Vec3::new((0.12 * (t * 0.0021).sin()) as f32, 0.36, -0.5));
        let (mut spill, mut spos) = (0.0f64, Vec3::ZERO);
        if let Some((nx, ny, glow)) = fr.cockpit_ship.filter(|s| s.2 > 0.0) {
            let dep = t >= 8500.0;
            let g = clamp01(glow / if dep { 0.35 } else { 1.0 });
            let px = if g <= 0.0 {
                0.0
            } else {
                let sm = 1.0 - g;
                let x = 0.5 - ((clamp(1.0 - 2.0 * sm, -1.0, 1.0)).asin() / 3.0).sin();
                let dist = 10.0 + 130.0 * x;
                let sa = if dep { 1.0 } else { 0.05 + 0.95 * smooth(0.0, 900.0, t) };
                6.5 * sa / (2.0 * (17.0f64 * std::f64::consts::PI / 180.0).tan() * dist) * 1080.0
            };
            let size_k = if px < 60.0 { 0.1 * clamp01(px / 60.0) } else { 0.1 + 0.9 * smooth(60.0, 300.0, px) };
            spill = clamp01(glow) * size_k;
            let zs = ZG as f64 + 0.45;
            spos = view.transform_point3(Vec3::new((nx * self.hw * zs) as f32, (ny * self.hh * zs) as f32, -zs as f32));
        }
        let u = U {
            res: [self.size.0 as f32, self.size.1 as f32, 0.0, 0.0],
            vig: [1.0, 1.0, 0.9, 1.42],
            side: [-0.6, 0.8, 24.0f32.to_radians(), 0.0],
            win_col: [(0.8 + 0.12 * fc) as f32, (0.88 - 0.02 * fc) as f32, (1.0 - 0.14 * fc) as f32, K_WIN * (1.0 + 0.4 * flash as f32)],
            alert_pos: [apos.x, apos.y, apos.z, K_KEY * (1.0 + 0.5 * flash as f32)],
            alert_col: [1.0, 0.07, 0.04, al as f32 * K_ALERT],
            spill_pos: [spos.x, spos.y, spos.z, 0.0],
            spill_col: [1.0, 0.48, 0.16, spill as f32 * K_SPILL],
        };
        self.material.set_uniforms(&u);
        let s = Settings { tone_mapping: ToneMapping::Aces, exposure: 1.0, srgb_output: true, clear: Some(([0.0; 3], 0.0)), pixel_ratio: 1.0, msaa: 4, layer: None };
        r.render(enc, &mut self.scene, &self.camera, &self.target, &s, 0.0);
        vis
    }
}
