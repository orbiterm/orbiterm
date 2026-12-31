//! An environment made from a scene, as three's PMREMGenerator does it.
use super::*;

impl Renderer {
    /// three's `PMREMGenerator.fromScene(scene, sigma, near, far)`: the light that comes from `scene`, seen from its middle.
    /// Always compiles on the calling thread (it needs the pictures right away): call it from `background(..)`.
    pub fn environment_from_scene(&mut self, scene: &mut Scene, sigma: f32, near: f32, far: f32) -> Environment {
        let was = std::mem::replace(&mut self.block, true);
        let e = self.environment_blocking(scene, sigma, near, far);
        self.block = was;
        e
    }

    pub(super) fn environment_blocking(&mut self, scene: &mut Scene, sigma: f32, near: f32, far: f32) -> Environment {
        let src = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("env source"),
            size: wgpu::Extent3d { width: FACE, height: FACE, depth_or_array_layers: 6 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: HDR,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        let (depth, _) = self.scratch((FACE, FACE), HDR, 1);
        let settings = Settings {
            tone_mapping: ToneMapping::None,
            exposure: 1.0,
            srgb_output: false,
            clear: Some(([0.0; 3], 1.0)),
            pixel_ratio: 1.0,
            msaa: 1,
            layer: None,
        };
        // Each face's way and its up.
        let faces = [(Vec3::X, Vec3::Y), (Vec3::Y, Vec3::NEG_Z), (Vec3::Z, Vec3::Y), (Vec3::NEG_X, Vec3::Y), (Vec3::NEG_Y, Vec3::Z), (Vec3::NEG_Z, Vec3::Y)];
        for (i, (fwd, up)) in faces.into_iter().enumerate() {
            let view = src.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: i as u32,
                array_layer_count: Some(1),
                ..Default::default()
            });
            let mut cam = Camera::perspective(90.0, 1.0, near, far);
            cam.look_at(Vec3::ZERO, fwd, up);
            let dest = Dest { view: &view, msaa: None, depth: &depth, size: (FACE, FACE), format: HDR, samples: 1 };
            self.render_dest(&mut enc, scene, &cam, &dest, &settings, 0.0);
        }
        let env = super::super::env::pmrem(&self.gpu, &mut enc, &src.create_view(&Default::default()), sigma);
        self.gpu.queue.submit([enc.finish()]);
        Environment(Arc::new(parking_lot::Mutex::new(super::super::env::EnvData {
            gpu: Some(GpuEnv { gpu_id: self.gpu.id, uid: uid(), view: env.create_view(&Default::default()) }),
        })))
    }
}
