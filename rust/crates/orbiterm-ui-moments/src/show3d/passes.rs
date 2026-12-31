//! Full-screen passes on the kit: a clip-space quad with a WGSL material of its own, drawn into a target or a frame.

use orbiterm_gpu::camera::Camera;
use orbiterm_gpu::scene::*;
use orbiterm_gpu::{Vec2, Vec3};
use std::sync::Arc;

/// One full-screen pass: the material (its uniforms and textures) and the quad. Each pass owns its material, because a
/// material's uniform bytes are read when the frame is submitted.
pub struct Quad {
    scene: Scene,
    camera: Camera,
    pub material: Material,
}

impl Quad {
    pub fn new(wgsl: &str, textures: &[Texture], blending: Blending) -> Quad {
        let shader = CustomShader { wgsl: Arc::from(wgsl), attributes: vec![("position".into(), 3)], topology: Topology::Triangles };
        let material = Material::custom(shader);
        {
            let mut m = material.write();
            m.textures = textures.iter().cloned().map(TextureSlot::from).collect();
            m.blending = blending;
            m.depth_test = false;
            m.depth_write = false;
            m.side = Side::Double;
            m.fog = false;
        }
        material.touch();
        let pos = [Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(1.0, 1.0, 0.0), Vec3::new(-1.0, 1.0, 0.0)];
        let geometry = Geometry::from_mesh(&pos, &[], &[Vec2::ZERO; 4], vec![0, 1, 2, 0, 2, 3]);
        let mut scene = Scene::new();
        let mut d = Drawable::new(geometry, material.clone());
        d.frustum_culled = false;
        scene.add(Node::drawable(d));
        Quad { scene, camera: Camera::perspective(50.0, 1.0, 0.1, 10.0), material }
    }

    pub fn to_target(&mut self, r: &mut Renderer, enc: &mut wgpu::CommandEncoder, target: &RenderTarget, settings: &Settings) {
        r.render(enc, &mut self.scene, &self.camera, target, settings, 0.0);
    }

    pub fn to_view(&mut self, r: &mut Renderer, enc: &mut wgpu::CommandEncoder, view: &wgpu::TextureView, size: (u32, u32), format: wgpu::TextureFormat, settings: &Settings) {
        r.render_to_view(enc, &mut self.scene, &self.camera, view, size, format, settings, 0.0);
    }
}

/// Settings for a pass into a linear HDR target that overwrites everything.
pub fn linear() -> Settings {
    Settings { tone_mapping: ToneMapping::None, exposure: 1.0, srgb_output: false, clear: Some(([0.0; 3], 0.0)), pixel_ratio: 1.0, msaa: 1, layer: None }
}
