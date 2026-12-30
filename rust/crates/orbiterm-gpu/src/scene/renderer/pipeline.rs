//! Pipelines: one per way of drawing, compiled on other threads.
use super::*;

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) enum ShaderKind {
    Mesh,
    Sprite,
    Points,
    Custom(u64, u64),
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct PipeKey {
    pub(super) shader: ShaderKind,
    pub(super) topology: Topology,
    pub(super) side: Side,
    /// Mirrored object (negative determinant): front faces are clockwise, as in three.
    pub(super) cw: bool,
    pub(super) blend: Blending,
    pub(super) depth_test: bool,
    pub(super) depth_write: bool,
    pub(super) color_write: bool,
    pub(super) format: wgpu::TextureFormat,
    pub(super) samples: u32,
    pub(super) vmask: u8,
}

pub(super) fn bgl_entry(binding: u32, ty: wgpu::BindingType, vis: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry { binding, visibility: vis, ty, count: None }
}

pub(super) fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    bgl_entry(
        binding,
        wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        wgpu::ShaderStages::VERTEX_FRAGMENT,
    )
}

pub(super) fn samp_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    bgl_entry(binding, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), wgpu::ShaderStages::VERTEX_FRAGMENT)
}

pub(super) fn buf_entry(binding: u32, ty: wgpu::BufferBindingType, dynamic: bool) -> wgpu::BindGroupLayoutEntry {
    bgl_entry(
        binding,
        wgpu::BindingType::Buffer { ty, has_dynamic_offset: dynamic, min_binding_size: None },
        wgpu::ShaderStages::VERTEX_FRAGMENT,
    )
}

pub(super) fn factor(f: BlendFactor) -> wgpu::BlendFactor {
    match f {
        BlendFactor::Zero => wgpu::BlendFactor::Zero,
        BlendFactor::One => wgpu::BlendFactor::One,
        BlendFactor::SrcAlpha => wgpu::BlendFactor::SrcAlpha,
        BlendFactor::OneMinusSrcAlpha => wgpu::BlendFactor::OneMinusSrcAlpha,
        BlendFactor::SrcColor => wgpu::BlendFactor::Src,
        BlendFactor::OneMinusSrcColor => wgpu::BlendFactor::OneMinusSrc,
        BlendFactor::DstColor => wgpu::BlendFactor::Dst,
        BlendFactor::DstAlpha => wgpu::BlendFactor::DstAlpha,
        BlendFactor::OneMinusDstAlpha => wgpu::BlendFactor::OneMinusDstAlpha,
    }
}

pub(super) fn blend_state(b: Blending) -> Option<wgpu::BlendState> {
    use BlendFactor::*;
    let (sc, dc, sa, da) = match b {
        Blending::None => return None,
        Blending::Normal => (SrcAlpha, OneMinusSrcAlpha, One, OneMinusSrcAlpha),
        Blending::Additive => (SrcAlpha, One, One, One),
        Blending::Multiply => (Zero, SrcColor, Zero, SrcAlpha),
        Blending::Custom(a, b, c, d) => (a, b, c, d),
    };
    Some(wgpu::BlendState {
        color: wgpu::BlendComponent { src_factor: factor(sc), dst_factor: factor(dc), operation: wgpu::BlendOperation::Add },
        alpha: wgpu::BlendComponent { src_factor: factor(sa), dst_factor: factor(da), operation: wgpu::BlendOperation::Add },
    })
}

impl Renderer {
    pub(super) fn custom_module(&mut self, cs: &CustomShader) -> (u64, wgpu::ShaderModule) {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        cs.wgsl.hash(&mut h);
        let key = h.finish();
        let m = self
            .custom_mods
            .entry(key)
            .or_insert_with(|| {
                self.gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("custom"),
                    source: wgpu::ShaderSource::Wgsl([PRELUDE_WGSL, ENV_WGSL, &cs.wgsl].concat().into()),
                })
            })
            .clone();
        (key, m)
    }

    /// Layout key: bits 0..8 texture count, bits 8.. one bit per texture that cannot be filtered.
    pub(super) fn g1_custom_layout(&mut self, key: u64) -> wgpu::BindGroupLayout {
        let d = &self.gpu.device;
        self.g1_custom
            .entry(key)
            .or_insert_with(|| {
                let n = (key & 0xff) as u32;
                let mut e = vec![buf_entry(0, wgpu::BufferBindingType::Uniform, false)];
                for i in 0..n {
                    let unf = (key >> (8 + i)) & 1 == 1;
                    e.push(bgl_entry(
                        1 + 2 * i,
                        wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: !unf },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ));
                    e.push(bgl_entry(
                        2 + 2 * i,
                        wgpu::BindingType::Sampler(if unf { wgpu::SamplerBindingType::NonFiltering } else { wgpu::SamplerBindingType::Filtering }),
                        wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ));
                }
                e.push(samp_entry(21));
                e.push(tex_entry(22));
                d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("g1 custom"), entries: &e })
            })
            .clone()
    }

    /// The pipeline for `key`, or `None` while it is being compiled on another thread (leave the draw out for now).
    pub(super) fn pipeline(&mut self, key: &PipeKey, custom: Option<&CustomShader>, lkey: u64) -> Option<wgpu::RenderPipeline> {
        if let Some(p) = self.pipelines.get(key) {
            return Some(p.clone());
        }
        if self.pending.contains(key) && !self.block {
            return None;
        }
        let (module, g1) = match (&key.shader, custom) {
            (ShaderKind::Mesh, _) => (self.mesh_mod.clone(), self.g1.clone()),
            (ShaderKind::Sprite, _) => (self.sprite_mod.clone(), self.g1.clone()),
            (ShaderKind::Points, _) => (self.points_mod.clone(), self.g1.clone()),
            (ShaderKind::Custom(..), Some(cs)) => (self.custom_module(cs).1, self.g1_custom_layout(lkey)),
            _ => unreachable!(),
        };
        let layout = self.gpu.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline"),
            bind_group_layouts: &[Some(&self.g0), Some(&g1), Some(&self.g2)],
            immediate_size: 0,
        });
        let (attrs, spec) = vertices(key, custom);
        let device = self.gpu.device.clone();
        let key2 = key.clone();
        let build = move || make(&device, &layout, &module, &key2, &attrs, &spec);
        if self.block {
            let p = build();
            self.pipelines.insert(key.clone(), p.clone());
            return Some(p);
        }
        self.pending.insert(key.clone());
        let (tx, k) = (self.ready_tx.clone(), key.clone());
        self.gpu.compile(build, move |p| {
            let _ = tx.send((k, p));
        });
        None
    }

    /// Take in the pipelines that finished compiling.
    pub(super) fn collect_pipelines(&mut self) {
        while let Ok((k, p)) = self.ready_rx.try_recv() {
            self.pending.remove(&k);
            self.pipelines.insert(k, p);
        }
    }
}

/// Where each of the shader's inputs comes from: a buffer of its own each, and how far to go for the next one (0: a value it hasn't).
type Vertices = (Vec<[wgpu::VertexAttribute; 1]>, Vec<(u64, wgpu::VertexStepMode)>);

fn vertices(key: &PipeKey, custom: Option<&CustomShader>) -> Vertices {
    let mut attrs: Vec<[wgpu::VertexAttribute; 1]> = Vec::new();
    let mut spec: Vec<(u64, wgpu::VertexStepMode)> = Vec::new();
    let fmt = |c: u32| match c {
        1 => wgpu::VertexFormat::Float32,
        2 => wgpu::VertexFormat::Float32x2,
        3 => wgpu::VertexFormat::Float32x3,
        _ => wgpu::VertexFormat::Float32x4,
    };
    match &key.shader {
        ShaderKind::Mesh => {
            for (i, c) in [3u32, 3, 2, 4, 4, 4].into_iter().enumerate() {
                attrs.push([wgpu::VertexAttribute { format: fmt(c), offset: 0, shader_location: i as u32 }]);
                let real = key.vmask & (1 << i) != 0;
                spec.push((if real { c as u64 * 4 } else { 0 }, wgpu::VertexStepMode::Vertex));
            }
        }
        ShaderKind::Points => {
            for (i, c) in [3u32, 4].into_iter().enumerate() {
                attrs.push([wgpu::VertexAttribute { format: fmt(c), offset: 0, shader_location: i as u32 }]);
                let real = key.vmask & (1 << i) != 0;
                spec.push((if real { c as u64 * 4 } else { 0 }, wgpu::VertexStepMode::Instance));
            }
        }
        ShaderKind::Custom(..) => {
            let cs = custom.unwrap();
            let step = if cs.topology == Topology::Points { wgpu::VertexStepMode::Instance } else { wgpu::VertexStepMode::Vertex };
            for (i, (_, c)) in cs.attributes.iter().enumerate() {
                attrs.push([wgpu::VertexAttribute { format: fmt(*c), offset: 0, shader_location: i as u32 }]);
                let real = key.vmask & (1 << i) != 0;
                spec.push((if real { *c as u64 * 4 } else { 0 }, step));
            }
        }
        ShaderKind::Sprite => {}
    }
    (attrs, spec)
}

fn make(device: &wgpu::Device, layout: &wgpu::PipelineLayout, module: &wgpu::ShaderModule, key: &PipeKey, attrs: &[[wgpu::VertexAttribute; 1]], spec: &[(u64, wgpu::VertexStepMode)]) -> wgpu::RenderPipeline {
    let layouts: Vec<Option<wgpu::VertexBufferLayout>> = attrs
        .iter()
        .zip(spec)
        .map(|(a, (stride, step))| {
            Some(wgpu::VertexBufferLayout { array_stride: *stride, step_mode: *step, attributes: a })
        })
        .collect();
    let topology = match key.topology {
        Topology::Lines => wgpu::PrimitiveTopology::LineList,
        _ => wgpu::PrimitiveTopology::TriangleList,
    };
    let cull = match key.side {
        Side::Front => Some(wgpu::Face::Back),
        Side::Back => Some(wgpu::Face::Front),
        Side::Double => None,
    };
    let is_quads = matches!(key.shader, ShaderKind::Sprite | ShaderKind::Points) || key.topology == Topology::Points;
    let write = key.depth_write && key.depth_test;
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("scene"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &layouts,
        },
        primitive: wgpu::PrimitiveState {
            topology,
            cull_mode: if is_quads { None } else { cull },
            front_face: if key.cw { wgpu::FrontFace::Cw } else { wgpu::FrontFace::Ccw },
            ..Default::default()
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(write),
            depth_compare: Some(if key.depth_test { wgpu::CompareFunction::LessEqual } else { wgpu::CompareFunction::Always }),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: wgpu::MultisampleState { count: key.samples, mask: !0, alpha_to_coverage_enabled: false },
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: key.format,
                blend: blend_state(key.blend),
                write_mask: if key.color_write { wgpu::ColorWrites::ALL } else { wgpu::ColorWrites::empty() },
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
