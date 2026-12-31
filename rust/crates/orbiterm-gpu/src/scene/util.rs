//! Small GPU helpers: full screen passes and mip generation.
use crate::Gpu;
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) const BLIT_WGSL: &str = include_str!("blit.wgsl");

/// What takes a while to make (pipelines): made on another thread the first time it is asked for. That thread says so when
/// it is done (`Gpu::on_compiled`).
pub(crate) struct Later<T> {
    made: Option<T>,
    coming: Option<std::sync::mpsc::Receiver<T>>,
}

impl<T> Default for Later<T> {
    fn default() -> Self {
        Later { made: None, coming: None }
    }
}

impl<T: Send + 'static> Later<T> {
    pub fn get(&mut self, gpu: &Arc<Gpu>, work: impl FnOnce(&Gpu) -> T + Send + 'static) -> Option<&T> {
        if self.made.is_none() {
            let coming = self.coming.get_or_insert_with(|| {
                let (tx, rx) = std::sync::mpsc::channel();
                let own = gpu.clone();
                gpu.compile(
                    move || work(&own),
                    move |it| {
                        let _ = tx.send(it);
                    },
                );
                rx
            });
            self.made = coming.try_recv().ok();
        }
        self.made.as_ref()
    }
    pub fn made(&self) -> Option<&T> {
        self.made.as_ref()
    }
}

/// Blits one texture into another (used for mips and plain copies); pipelines per target format.
pub(crate) struct Blit {
    module: wgpu::ShaderModule,
    layout: wgpu::BindGroupLayout,
    pipe_layout: wgpu::PipelineLayout,
    pipelines: HashMap<wgpu::TextureFormat, wgpu::RenderPipeline>,
    sampler: wgpu::Sampler,
}

impl Blit {
    pub fn new(gpu: &Gpu) -> Blit {
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
        });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blit"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pipe_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blit"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let mut blit = Blit { module, layout, pipe_layout, pipelines: HashMap::new(), sampler };
        // The two formats pictures have, compiled here: a renderer is made on another thread, the first picture is uploaded on the window's.
        for format in [wgpu::TextureFormat::Rgba8UnormSrgb, wgpu::TextureFormat::Rgba8Unorm] {
            blit.pipeline(gpu, format);
        }
        blit
    }

    fn pipeline(&mut self, gpu: &Gpu, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        self.pipelines
            .entry(format)
            .or_insert_with(|| {
                gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("blit"),
                    layout: Some(&self.pipe_layout),
                    vertex: wgpu::VertexState {
                        module: &self.module,
                        entry_point: Some("vs_full"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState::default(),
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &self.module,
                        entry_point: Some("fs_blit"),
                        compilation_options: Default::default(),
                        targets: &[Some(format.into())],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
            .clone()
    }

    /// Fill mips 1.. of `tex` from mip 0.
    pub fn generate_mips(&mut self, gpu: &Arc<Gpu>, encoder: &mut wgpu::CommandEncoder, tex: &wgpu::Texture) {
        let pipe = self.pipeline(gpu, tex.format());
        for level in 1..tex.mip_level_count() {
            let src = tex.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level - 1,
                mip_level_count: Some(1),
                ..Default::default()
            });
            let dst = tex.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            });
            let bg = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("mip"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&src) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("mip"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &dst,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&pipe);
            pass.set_bind_group(0, &bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

pub(crate) fn mip_levels(w: u32, h: u32) -> u32 {
    32 - w.max(h).max(1).leading_zeros()
}
