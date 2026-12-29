use super::renderer::ENV_WGSL;
use crate::Gpu;
use parking_lot::Mutex;
use std::sync::Arc;
use wgpu::util::DeviceExt;

pub(crate) struct EnvData {
    pub gpu: Option<super::renderer::GpuEnv>,
}

/// An image-based light: three's PMREM picture. Make it with `Renderer::environment_from_scene`.
#[derive(Clone)]
pub struct Environment(pub(crate) Arc<Mutex<EnvData>>);

pub(crate) const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The width of a face of the scene's pictures and of the sharpest level.
pub(crate) const FACE: u32 = 256;
/// Levels: 256, 128, 64, 32 and 16 wide, then six more of 16.
const LEVELS: u32 = 11;

/// An empty picture for all levels.
fn atlas(d: &wgpu::Device, label: &str) -> wgpu::Texture {
    d.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: 3 * FACE, height: 4 * FACE, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: HDR,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

fn pipeline(d: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("pmrem"),
        source: wgpu::ShaderSource::Wgsl([ENV_WGSL, include_str!("pmrem.wgsl")].concat().into()),
    });
    d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("pmrem"),
        layout: None,
        vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(HDR.into())],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The levels of an environment, each made from the one before it (`env.wgsl` reads them). `faces`: the scene from its
/// middle, +x, +y, +z, -x, -y, -z. `sigma` blurs it first, in radians.
pub(crate) fn pmrem(gpu: &Gpu, enc: &mut wgpu::CommandEncoder, faces: &wgpu::TextureView, sigma: f32) -> wgpu::Texture {
    let d = &gpu.device;
    let (out, other) = (atlas(d, "environment"), atlas(d, "environment, in the making"));
    let views = [out.create_view(&Default::default()), other.create_view(&Default::default())];
    let pipe = pipeline(d);
    let layout = pipe.get_bind_group_layout(0);
    let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    let size = |level: u32| (FACE >> level).max(16);
    // One pass: draws `level` into the one picture from `source` in the other.
    let mut pass = |to: usize, level: u32, step: f32, source: u32, amount: f32| {
        let w = size(level);
        let (x, y) = (3 * w * level.saturating_sub(4), 4 * (FACE - w));
        let params = [x as f32, y as f32, w as f32, step, 8.0 - source as f32, amount, 0.0, 0.0];
        let params = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("pmrem"),
            contents: bytemuck::cast_slice(&params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let bind = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("pmrem"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(faces) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&views[1 - to]) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("pmrem"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &views[to],
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(x as f32, y as f32, 3.0 * w as f32, 2.0 * w as f32, 0.0, 1.0);
        pass.set_scissor_rect(x, y, 3 * w, 2 * w);
        pass.set_pipeline(&pipe);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    };
    const SCENE: f32 = 0.0;
    const BLUR: f32 = 1.0;
    const ROUGHER: f32 = 2.0;
    const COPY: f32 = 3.0;
    pass(0, 0, SCENE, 0, 0.0);
    if sigma > 0.0 {
        // Two blurs of sigma / sqrt(2) are one of sigma.
        let sigma = sigma.min(std::f32::consts::PI) / std::f32::consts::SQRT_2;
        pass(1, 0, BLUR, 0, sigma);
        pass(0, 0, BLUR, 0, sigma);
    }
    for level in 1..LEVELS {
        let (rough, before) = (level as f32 / 10.0, (level - 1) as f32 / 10.0);
        pass(1, level, ROUGHER, level - 1, (rough * rough - before * before).sqrt() * rough * 1.25);
        pass(0, level, COPY, level, 0.0);
    }
    out
}
