//! The shader's pipeline, made once for all the flames on a page, and one small uniform buffer for each flame.

use crate::{Dress, Look};
use orbiterm_gpu::{Gpu, Screen};
use parking_lot::Mutex;
use std::sync::{Arc, Weak};

/// What `shader.wgsl` reads, in its order.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniform {
    res: [f32; 2],
    t: f32,
    k: f32,
    reach: [f32; 4],
    scale: f32,
    embers: f32,
    opacity: f32,
    mask: f32,
    radius: f32,
    gap: f32,
    pad: [f32; 2],
    pal: [[f32; 4]; 6],
}

/// One flame's frame: where it burns and how far.
pub struct Draw<'a> {
    pub look: &'a Look,
    pub reach: [f32; 3],
    pub mound: bool,
    pub scale: f32,
    pub t: f32,
    pub k: f32,
    pub dress: Dress,
}

pub struct Painter {
    gpu: Arc<Gpu>,
    pipe: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
}

/// One flame's uniform buffer.
pub struct Card {
    buf: wgpu::Buffer,
    bind: wgpu::BindGroup,
}

static SHARED: Mutex<Weak<Painter>> = Mutex::new(Weak::new());

impl Painter {
    /// The shared pipeline, made on first use (on DX12 that blocks for a while: call it from `orbiterm_gpu::background`).
    pub fn get(gpu: &Arc<Gpu>) -> Arc<Painter> {
        let mut slot = SHARED.lock();
        if let Some(p) = slot.upgrade().filter(|p| p.gpu.id == gpu.id) {
            return p;
        }
        let p = Arc::new(Painter::new(gpu));
        *slot = Arc::downgrade(&p);
        p
    }

    fn new(gpu: &Arc<Gpu>) -> Painter {
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("flame"), source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()) });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("flame"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let pipe_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: Some("flame"), bind_group_layouts: &[Some(&layout)], immediate_size: 0 });
        let pipe = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("flame"),
            layout: Some(&pipe_layout),
            vertex: wgpu::VertexState { module: &module, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some("fs"), compilation_options: Default::default(), targets: &[Some(wgpu::TextureFormat::Bgra8Unorm.into())] }),
            multiview_mask: None,
            cache: None,
        });
        Painter { gpu: gpu.clone(), pipe, layout }
    }

    pub fn card(&self) -> Card {
        let buf = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("flame"),
            size: std::mem::size_of::<Uniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind = self.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("flame"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: buf.as_entire_binding() }],
        });
        Card { buf, bind }
    }

    /// Draws one frame into `screen`; false when it had none free (try again next tick).
    pub fn draw(&self, screen: &Screen, card: &Card, it: &Draw) -> bool {
        let Some(frame) = screen.begin() else { return false };
        let mut pal = [[0.0; 4]; 6];
        for (to, from) in pal.iter_mut().zip(it.look.pal) {
            *to = [from[0], from[1], from[2], 0.0];
        }
        let u = Uniform {
            res: [frame.width as f32, frame.height as f32],
            t: it.t,
            k: it.k,
            reach: [it.reach[0], it.reach[1], it.reach[2], if it.mound { 1.0 } else { 0.0 }],
            scale: it.scale,
            embers: it.look.embers,
            opacity: it.dress.opacity,
            mask: it.dress.mask,
            radius: it.dress.radius,
            gap: it.dress.gap,
            pad: [0.0; 2],
            pal,
        };
        self.gpu.queue.write_buffer(&card.buf, 0, bytemuck::bytes_of(&u));
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("flame"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &frame.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipe);
            pass.set_bind_group(0, &card.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        screen.finish(frame, encoder);
        true
    }
}
