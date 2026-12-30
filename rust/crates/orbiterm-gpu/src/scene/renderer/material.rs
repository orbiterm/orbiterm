//! A material's uniforms and bind group.
use super::*;

pub(super) const MAX_TEX_CUSTOM: usize = 8;

pub(crate) struct GpuMaterial {
    pub(super) gpu_id: u64,
    pub(super) ubuf: wgpu::Buffer,
    /// What is in `ubuf`.
    pub(super) written: Vec<u8>,
    pub(super) bg: Option<wgpu::BindGroup>,
    pub(super) key: Vec<u64>,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct MatU {
    pub(super) color: [f32; 4],
    pub(super) emissive: [f32; 4],
    pub(super) params: [f32; 4],
    pub(super) params2: [f32; 4],
    pub(super) spec: [f32; 4],
    pub(super) env: [f32; 4],
    pub(super) nscale: [f32; 4],
    pub(super) flags: [u32; 4],
    pub(super) xf: [[f32; 4]; 7],
}

pub(super) const F_MAP: u32 = 1;

pub(super) const F_EMIS: u32 = 4;

pub(super) const F_ROUGH: u32 = 8;

pub(super) const F_METAL: u32 = 16;

pub(super) const F_NORMAL: u32 = 32;

pub(super) const F_AO: u32 = 64;

pub(super) const F_ALPHAMAP: u32 = 128;

pub(super) const F_ENV: u32 = 256;

pub(super) const F_FLAT: u32 = 512;

pub(super) const F_DOUBLE: u32 = 1024;

pub(super) const F_BACK: u32 = 2048;

pub(super) const F_TONE: u32 = 4096;

pub(super) const F_FOG: u32 = 8192;

pub(super) const F_ALPHA_TEST: u32 = 16384;

pub(super) const F_FLIP_SHIFT: u32 = 16;

/// The surroundings a material mirrors, its own or the scene's, and how strongly. What it is goes into `key`.
fn environment(d: &MaterialData, scene_env: Option<&Environment>, scene_env_intensity: f32, gid: u64, key: &mut Vec<u64>) -> (Option<wgpu::TextureView>, f32) {
    let (env, intensity) = match (&d.env_map, if d.kind == MaterialKind::Custom { None } else { scene_env }) {
        (Some(e), _) => (Some(e.clone()), d.env_map_intensity),
        (None, Some(e)) if d.kind != MaterialKind::Basic => (Some(e.clone()), scene_env_intensity),
        _ => (None, 1.0),
    };
    match env {
        Some(e) => {
            let e = e.0.lock();
            match e.gpu.as_ref().filter(|g| g.gpu_id == gid) {
                Some(g) => {
                    key.push(g.uid);
                    (Some(g.view.clone()), intensity)
                }
                None => (None, 1.0),
            }
        }
        None => (None, 1.0),
    }
}

impl Renderer {
    /// The material's bind group (made or refreshed), its uniform written.
    pub(super) fn prepare_material(
        &mut self,
        m: &Material,
        scene_env: Option<&Environment>,
        scene_env_intensity: f32,
    ) -> Option<(wgpu::BindGroup, u64)> {
        let gid = self.gpu.id;
        let mut d = m.0.write();
        if d.gpu.as_ref().is_some_and(|g| g.gpu_id != gid) {
            d.gpu = None;
        }
        let custom = d.kind == MaterialKind::Custom;
        let size = if custom { d.uniforms.len().next_multiple_of(16).max(256) } else { std::mem::size_of::<MatU>() };
        if d.gpu.as_ref().map(|g| g.ubuf.size() as usize != size).unwrap_or(true) {
            let ubuf = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("material"),
                size: size as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            d.gpu = Some(GpuMaterial { gpu_id: gid, ubuf, written: vec![], bg: None, key: vec![] });
        }
        // Textures in binding order.
        let slots: Vec<Option<TextureSlot>> = if custom {
            d.textures.iter().cloned().map(Some).collect()
        } else {
            vec![
                d.map.clone(),
                d.emissive_map.clone(),
                d.roughness_map.clone(),
                d.metalness_map.clone(),
                d.normal_map.clone(),
                d.ao_map.clone(),
                d.alpha_map.clone(),
            ]
        };
        let mut views = Vec::new();
        let mut lkey = slots.len().min(MAX_TEX_CUSTOM) as u64;
        let mut key = vec![d.version];
        for s in &slots {
            match s {
                Some(s) => {
                    let (v, sm, k, unf) = self.upload_texture(&s.texture);
                    if unf && views.len() < MAX_TEX_CUSTOM {
                        lkey |= 1 << (8 + views.len());
                    }
                    key.push(k);
                    views.push(Some((v, sm)));
                }
                None => {
                    key.push(0);
                    views.push(None);
                }
            }
        }
        // Environment.
        let (env_view, env_intensity) = environment(&d, scene_env, scene_env_intensity, gid, &mut key);
        // Uniform bytes.
        let bytes = if custom {
            let mut bytes = d.uniforms.clone();
            bytes.resize(size, 0);
            bytes
        } else {
            bytemuck::bytes_of(&Self::material_uniform(&d, &slots, env_view.is_some(), env_intensity)).to_vec()
        };
        let up = d.gpu.as_mut().unwrap();
        // Each write makes a buffer of its own to copy from, and most materials stay as they are.
        if up.written != bytes {
            self.gpu.queue.write_buffer(&up.ubuf, 0, &bytes);
            up.written = bytes;
        }
        if up.bg.is_some() && up.key == key {
            return up.bg.clone().map(|b| (b, lkey));
        }
        let ubuf = up.ubuf.clone();
        let bg = self.bind_material(custom.then_some(lkey), &ubuf, &views, env_view.as_ref());
        let up = d.gpu.as_mut().unwrap();
        up.bg = Some(bg.clone());
        up.key = key;
        Some((bg, lkey))
    }

    /// `custom`: a shader of its own, and which of its pictures can't be filtered.
    fn bind_material(&mut self, custom: Option<u64>, ubuf: &wgpu::Buffer, views: &[Option<(wgpu::TextureView, wgpu::Sampler)>], env: Option<&wgpu::TextureView>) -> wgpu::BindGroup {
        let white_pair = (self.def.white_view.clone(), self.def.white_sampler.clone());
        let white = (&white_pair.0, &white_pair.1);
        if let Some(lkey) = custom {
            let layout = self.g1_custom_layout(lkey);
            let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() }];
            for (i, v) in views.iter().enumerate() {
                let (view, samp) = v.as_ref().map(|(a, b)| (a, b)).unwrap_or(white);
                entries.push(wgpu::BindGroupEntry { binding: 1 + 2 * i as u32, resource: wgpu::BindingResource::TextureView(view) });
                entries.push(wgpu::BindGroupEntry { binding: 2 + 2 * i as u32, resource: wgpu::BindingResource::Sampler(samp) });
            }
            entries.push(wgpu::BindGroupEntry { binding: 21, resource: wgpu::BindingResource::Sampler(&self.def.env_sampler) });
            entries.push(wgpu::BindGroupEntry { binding: 22, resource: wgpu::BindingResource::TextureView(env.unwrap_or(&self.def.black_view)) });
            self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("material"), layout: &layout, entries: &entries })
        } else {
            let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: ubuf.as_entire_binding() }];
            for (i, v) in views.iter().enumerate() {
                let (view, samp) = v.as_ref().map(|(a, b)| (a, b)).unwrap_or(white);
                entries.push(wgpu::BindGroupEntry { binding: 1 + 2 * i as u32, resource: wgpu::BindingResource::TextureView(view) });
                entries.push(wgpu::BindGroupEntry { binding: 2 + 2 * i as u32, resource: wgpu::BindingResource::Sampler(samp) });
            }
            entries.push(wgpu::BindGroupEntry {
                binding: 15,
                resource: wgpu::BindingResource::TextureView(env.unwrap_or(&self.def.black_view)),
            });
            entries.push(wgpu::BindGroupEntry { binding: 16, resource: wgpu::BindingResource::Sampler(&self.def.env_sampler) });
            self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("material"), layout: &self.g1, entries: &entries })
        }
    }

    pub(super) fn material_uniform(d: &MaterialData, slots: &[Option<TextureSlot>], env: bool, env_intensity: f32) -> MatU {
        let mut flags = 0u32;
        let mut xf = [[0.0, 0.0, 1.0, 1.0]; 7];
        let bits = [F_MAP, F_EMIS, F_ROUGH, F_METAL, F_NORMAL, F_AO, F_ALPHAMAP];
        for (i, s) in slots.iter().enumerate().take(7) {
            if let Some(s) = s {
                flags |= bits[i];
                xf[i] = [s.offset.x, s.offset.y, s.repeat.x, s.repeat.y];
                if s.texture.0.lock().options.flip_y {
                    flags |= 1 << (F_FLIP_SHIFT + i as u32);
                }
            }
        }
        if env {
            flags |= F_ENV;
        }
        if d.flat_shading {
            flags |= F_FLAT;
        }
        match d.side {
            Side::Double => flags |= F_DOUBLE,
            Side::Back => flags |= F_BACK,
            Side::Front => {}
        }
        if d.tone_mapped {
            flags |= F_TONE;
        }
        if d.fog {
            flags |= F_FOG;
        }
        if d.alpha_test > 0.0 {
            flags |= F_ALPHA_TEST;
        }
        let kind = match d.kind {
            MaterialKind::Standard => 1,
            MaterialKind::Physical => 2,
            _ => 0,
        };
        let spec = match d.kind {
            MaterialKind::Sprite => [d.center.x, d.center.y, d.rotation, d.size_attenuation as u32 as f32],
            MaterialKind::Points => [d.size, d.size_attenuation as u32 as f32, 0.0, 0.0],
            _ => [d.specular_color.r, d.specular_color.g, d.specular_color.b, 0.0],
        };
        let e = d.emissive.scale(d.emissive_intensity);
        MatU {
            color: [d.color.r, d.color.g, d.color.b, d.opacity],
            emissive: [e.r, e.g, e.b, 0.0],
            params: [d.roughness, d.metalness, d.alpha_test, d.ao_intensity],
            params2: [d.clearcoat, d.clearcoat_roughness, d.ior, d.specular_intensity],
            spec,
            env: [env_intensity, 0.0, 0.0, 0.0],
            nscale: [d.normal_scale.x, d.normal_scale.y, 0.0, 0.0],
            flags: [flags, kind, 0, 0],
            xf,
        }
    }
}
