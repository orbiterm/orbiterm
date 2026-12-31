use super::cells::{CellPipes, CellSteps, Cells, FRAME, OVER_CELLS};
use super::frame::GlobalsU;
use super::util::Later;
use super::{RenderTarget, Renderer, Scene, Settings, ToneMapping};
use crate::{Gpu, camera::Camera};
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;
use wgpu::util::DeviceExt;

pub(super) const POST_WGSL: &str = include_str!("post.wgsl");
const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// UnrealBloomPass parameters (three's: strength, radius, threshold; 5 mips).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bloom {
    pub strength: f32,
    pub radius: f32,
    pub threshold: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct PostP {
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c: [f32; 4],
    pub k: [[f32; 4]; 12],
}

/// What the targets were made for: with anything else they are made again.
#[derive(Clone, PartialEq)]
struct Made {
    /// The frame's, and the one the scene is drawn at.
    frame: (u32, u32),
    size: (u32, u32),
    msaa: u32,
    bloom: Option<Bloom>,
    tone: ToneMapping,
    exposure: f32,
    srgb: bool,
    cells: Option<Cells>,
}

struct Chain {
    made: Made,
    hdr: RenderTarget,
    /// Made when the pipelines are there.
    post: Option<Post>,
}

/// Everything the passes after the scene bind. None of it changes from frame to frame.
struct Post {
    globals: wgpu::BindGroup,
    bloom: Vec<Step>,
    out: wgpu::BindGroup,
    cells: Option<CellSteps>,
}

struct Step {
    pipe: wgpu::RenderPipeline,
    input: wgpu::BindGroup,
    target: wgpu::TextureView,
    /// Adds to what is there, else it is a picture of its own.
    add: bool,
}

pub(super) struct Pipes {
    layout: wgpu::BindGroupLayout,
    pipe_layout: wgpu::PipelineLayout,
    g0: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    dummy: wgpu::TextureView,
    high: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    comp: wgpu::RenderPipeline,
    add: wgpu::RenderPipeline,
    out: wgpu::RenderPipeline,
}

/// three's EffectComposer with RenderPass, optional UnrealBloomPass and OutputPass: scene to an HDR target, bloom, then
/// tone mapping and sRGB into the frame, which can then be cut into cells ([`Cells`]).
pub struct Composer {
    pub bloom: Option<Bloom>,
    /// The finished picture is cut into cells.
    pub cells: Option<Cells>,
    pub settings: Settings,
    /// Seconds, given to custom shaders as `G.time`.
    pub time: f32,
    gpu: Arc<Gpu>,
    chain: Option<Chain>,
    pipes: Later<Pipes>,
    /// Made the first time a picture of cells is asked for.
    cell_pipes: Later<CellPipes>,
}

fn blur_kernel(radius: usize) -> (f32, Vec<(f32, f32)>) {
    let sigma = radius as f32 / 3.0;
    let coef: Vec<f32> = (0..radius).map(|i| 0.39894 * (-0.5 * (i * i) as f32 / (sigma * sigma)).exp() / sigma).collect();
    let mut pairs = vec![];
    let mut i = 1;
    while i < radius {
        let wa = coef[i];
        let wb = if i + 1 < radius { coef[i + 1] } else { 0.0 };
        let w = wa + wb;
        pairs.push(((i as f32 * wa + (i + 1) as f32 * wb) / w, w));
        i += 2;
    }
    (coef[0], pairs)
}

impl Pipes {
    fn new(gpu: &Gpu) -> Pipes {
        let d = &gpu.device;
        let module = d.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("post"),
            source: wgpu::ShaderSource::Wgsl([super::renderer::PRELUDE_WGSL, POST_WGSL].concat().into()),
        });
        let tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let mut entries = vec![wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        }];
        entries.extend((1..=5).map(tex));
        entries.push(wgpu::BindGroupLayoutEntry {
            binding: 6,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        });
        let layout = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("post"), entries: &entries });
        let g0 = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("post g0"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let pipe_layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("post"),
            bind_group_layouts: &[Some(&g0), Some(&layout)],
            immediate_size: 0,
        });
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let one = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        let mk = |entry, format, blend| make_pipeline(gpu, &module, &pipe_layout, entry, format, blend);
        Pipes {
            high: mk("fs_high", HDR, None),
            blur: mk("fs_blur", HDR, None),
            comp: mk("fs_comp", HDR, None),
            add: mk("fs_copy", HDR, Some(wgpu::BlendState { color: one, alpha: one })),
            out: mk("fs_out", FRAME, None),
            layout,
            pipe_layout,
            g0,
            sampler,
            dummy: target(gpu, 1, 1, HDR),
        }
    }

    /// A pass's parameters and the pictures it reads.
    pub(super) fn input(&self, gpu: &Gpu, params: &PostP, pictures: &[&wgpu::TextureView]) -> wgpu::BindGroup {
        let params = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("post params"),
            contents: bytemuck::bytes_of(params),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() }];
        for i in 0..5 {
            let view = pictures.get(i).copied().unwrap_or(&self.dummy);
            entries.push(wgpu::BindGroupEntry { binding: 1 + i as u32, resource: wgpu::BindingResource::TextureView(view) });
        }
        entries.push(wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(&self.sampler) });
        gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("post g1"), layout: &self.layout, entries: &entries })
    }
}

impl Post {
    fn new(gpu: &Gpu, pipes: &Pipes, made: &Made, hdr: &wgpu::TextureView) -> Post {
        let globals = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("post globals"),
            contents: bytemuck::bytes_of(&GlobalsU::output(made.tone, made.exposure, made.srgb)),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let globals = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("post g0"),
            layout: &pipes.g0,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals.as_entire_binding() }],
        });
        Post {
            globals,
            bloom: made.bloom.map_or_else(Vec::new, |b| Self::bloom(gpu, pipes, b, made.size, hdr)),
            out: pipes.input(gpu, &Zeroable::zeroed(), &[hdr]),
            cells: None,
        }
    }

    /// What is bright, blurred at five sizes, put together and added to the picture.
    fn bloom(gpu: &Gpu, pipes: &Pipes, b: Bloom, size: (u32, u32), hdr: &wgpu::TextureView) -> Vec<Step> {
        let half = |v: u32| ((v as f32 / 2.0).round() as u32).max(1);
        let mut size = (half(size.0), half(size.1));
        let all = PostP { a: [b.threshold, 0.01, b.strength, b.radius], ..Zeroable::zeroed() };
        let bright = target(gpu, size.0, size.1, HDR);
        let mut steps = vec![Step { pipe: pipes.high.clone(), input: pipes.input(gpu, &all, &[hdr]), target: bright.clone(), add: false }];
        let mut input = bright;
        let (mut across, mut done) = (None, vec![]);
        for radius in [6usize, 10, 14, 18, 22] {
            let (h, v) = (target(gpu, size.0, size.1, HDR), target(gpu, size.0, size.1, HDR));
            let (center, pairs) = blur_kernel(radius);
            let mut p = PostP { c: [center, pairs.len() as f32, 0.0, 0.0], ..Zeroable::zeroed() };
            for (k, (o, w)) in p.k.iter_mut().zip(pairs) {
                *k = [o, w, 0.0, 0.0];
            }
            let inv = [1.0 / size.0 as f32, 1.0 / size.1 as f32];
            p.b = [inv[0], inv[1], 1.0, 0.0];
            steps.push(Step { pipe: pipes.blur.clone(), input: pipes.input(gpu, &p, &[&input]), target: h.clone(), add: false });
            p.b = [inv[0], inv[1], 0.0, 1.0];
            steps.push(Step { pipe: pipes.blur.clone(), input: pipes.input(gpu, &p, &[&h]), target: v.clone(), add: false });
            across.get_or_insert(h);
            input = v.clone();
            done.push(v);
            size = (half(size.0), half(size.1));
        }
        // The largest blur's first picture is free again by now.
        if let Some(sum) = across {
            let done: Vec<&wgpu::TextureView> = done.iter().collect();
            steps.push(Step { pipe: pipes.comp.clone(), input: pipes.input(gpu, &all, &done), target: sum.clone(), add: false });
            steps.push(Step { pipe: pipes.add.clone(), input: pipes.input(gpu, &all, &[&sum]), target: hdr.clone(), add: true });
        }
        steps
    }
}

pub(super) fn target(gpu: &Gpu, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::TextureView {
    gpu.device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("post"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

/// One triangle over the whole of `target`.
pub(super) fn pass(encoder: &mut wgpu::CommandEncoder, pipe: &wgpu::RenderPipeline, globals: &wgpu::BindGroup, input: &wgpu::BindGroup, target: &wgpu::TextureView, add: bool) {
    let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("post"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: if add { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT) },
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    rp.set_pipeline(pipe);
    rp.set_bind_group(0, globals, &[]);
    rp.set_bind_group(1, input, &[]);
    rp.draw(0..3, 0..1);
}

pub(super) fn make_pipeline(
    gpu: &Gpu,
    module: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    entry: &str,
    format: wgpu::TextureFormat,
    blend: Option<wgpu::BlendState>,
) -> wgpu::RenderPipeline {
    gpu.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: Some(layout),
        vertex: wgpu::VertexState { module, entry_point: Some("vs_full"), compilation_options: Default::default(), buffers: &[] },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Composer {
    pub fn new(renderer: &Renderer, settings: Settings, bloom: Option<Bloom>) -> Composer {
        Composer { bloom, cells: None, settings, time: 0.0, gpu: renderer.gpu().clone(), chain: None, pipes: Later::default(), cell_pipes: Later::default() }
    }

    /// Gives the targets' memory back while nobody sees the picture; the next `render` makes them again.
    pub fn release(&mut self) {
        if self.chain.take().is_some() {
            self.gpu.cleanup_soon();
        }
    }

    /// The targets for this size, and what the passes bind as soon as their pipelines are there.
    fn ensure(&mut self, frame: (u32, u32)) {
        let s = &self.settings;
        let size = self.cells.as_ref().map_or(frame, |c| c.under(frame));
        let made = Made { frame, size, cells: self.cells.clone(), msaa: if s.msaa > 1 { 4 } else { 1 }, bloom: self.bloom, tone: s.tone_mapping, exposure: s.exposure, srgb: s.srgb_output };
        if self.chain.as_ref().is_none_or(|c| c.made != made) {
            let hdr = RenderTarget::new(&self.gpu, size.0, size.1, true, made.msaa);
            self.chain = Some(Chain { made, hdr, post: None });
        }
        let (Some(p), Some(c)) = (self.pipes.get(&self.gpu, Pipes::new), &mut self.chain) else { return };
        let post = c.post.get_or_insert_with(|| Post::new(&self.gpu, p, &c.made, &c.hdr.color_view));
        if let Some(cells) = c.made.cells.as_ref().filter(|_| post.cells.is_none()) {
            let layout = p.pipe_layout.clone();
            let own = self.cell_pipes.get(&self.gpu, move |gpu| CellPipes::new(gpu, &layout));
            post.cells = own.map(|own| CellSteps::new(&self.gpu, p, own, cells, frame));
        }
    }

    /// Render `scene` as seen by `camera` into `out` (a BGRA8 frame view of `size` pixels). Returns false when the picture
    /// is not whole: the post pipelines or some of the scene's pipelines are still being compiled on other threads (the
    /// caller then drops the frame with `Screen::cancel` and shows its placeholder; see `Gpu::on_compiled`).
    pub fn render(
        &mut self,
        renderer: &mut Renderer,
        encoder: &mut wgpu::CommandEncoder,
        scene: &mut Scene,
        camera: &Camera,
        out: &wgpu::TextureView,
        size: (u32, u32),
    ) -> bool {
        self.ensure((size.0.max(1), size.1.max(1)));
        let Some(chain) = &self.chain else { return false };
        // The scene into the HDR target, linear, without tone mapping.
        let mut s = self.settings.clone();
        s.tone_mapping = ToneMapping::None;
        s.srgb_output = false;
        s.exposure = 1.0;
        s.clear = s.clear.or(Some(([0.0; 3], 0.0)));
        s.layer = self.cells.as_ref().map(|_| 0);
        let complete = renderer.render(encoder, scene, camera, &chain.hdr, &s, self.time);
        // Without the post pipelines the scene has at least asked for its own: they compile beside each other.
        let (Some(post), Some(pipes)) = (&chain.post, self.pipes.made()) else { return false };
        for step in &post.bloom {
            pass(encoder, &step.pipe, &post.globals, &step.input, &step.target, step.add);
        }
        // Tone mapping and sRGB into the frame.
        if self.cells.is_none() {
            pass(encoder, &pipes.out, &post.globals, &post.out, out, false);
            return complete;
        }
        let Some(cells) = &post.cells else { return false };
        pass(encoder, &pipes.out, &post.globals, &post.out, &cells.flat, false);
        cells.draw(encoder, &post.globals, out);
        let over = Settings { clear: None, msaa: 1, layer: Some(OVER_CELLS), ..self.settings.clone() };
        renderer.render_to_view(encoder, scene, camera, out, size, FRAME, &over, self.time) && complete
    }
}
