mod draw;
mod environment;
mod material;
mod pipeline;
mod upload;

pub(crate) use material::{GpuMaterial};
pub(crate) use upload::{GpuTexture, GpuGeometry, GpuEnv};
use draw::*;
use pipeline::*;

use super::{
    BlendFactor, Blending, Color, Environment, Geometry, Light, LightKind, Material, MaterialKind, NodeId, NodeKind, RenderTarget,
    Scene, Side, Texture, ToneMapping, Topology,
    dfg::DFG_LUT,
    env::{FACE, HDR},
    frame::{FrameData, GlobalsU, LightsU, ObjectU, pad, tone_id},
    geometry::GeometryData,
    material::{CustomShader, MaterialData, TextureSlot},
    texture::{Filter, TextureData, TextureOptions, Wrap},
    util::{Blit, mip_levels},
};
use crate::{Gpu, camera::Camera};
use anyhow::Result;
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use wgpu::util::DeviceExt;

static UID: AtomicU64 = AtomicU64::new(1);
fn uid() -> u64 {
    UID.fetch_add(1, Ordering::Relaxed)
}

const MESH_WGSL: &str = include_str!("mesh.wgsl");
const SPRITE_WGSL: &str = include_str!("sprite.wgsl");
const POINTS_WGSL: &str = include_str!("points.wgsl");
pub(crate) const PRELUDE_WGSL: &str = include_str!("prelude.wgsl");
pub(crate) const ENV_WGSL: &str = include_str!("env.wgsl");
const MATU_WGSL: &str = include_str!("matu.wgsl");

pub(crate) const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

/// How to draw: output colour handling and the background.
#[derive(Clone, Debug)]
pub struct Settings {
    pub tone_mapping: ToneMapping,
    pub exposure: f32,
    /// Encode to sRGB in the shader (true when drawing into a BGRA8 frame; false for a linear HDR target).
    pub srgb_output: bool,
    /// Clear colour (linear rgb) and alpha; `None` keeps what is there. `scene.background` overrides the colour.
    pub clear: Option<([f32; 3], f32)>,
    /// Pixel ratio for point sizes (three's `setPixelRatio`).
    pub pixel_ratio: f32,
    /// 1 or 4; used by `render_to_view` (a `RenderTarget` has its own).
    pub msaa: u32,
    /// Only the nodes on this layer (`Node::layer`), without what is under them; None: all of them.
    pub layer: Option<u8>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            tone_mapping: ToneMapping::None,
            exposure: 1.0,
            srgb_output: true,
            clear: Some(([0.0; 3], 0.0)),
            pixel_ratio: 1.0,
            msaa: 4,
            layer: None,
        }
    }
}

struct Defaults {
    white_view: wgpu::TextureView,
    black_view: wgpu::TextureView,
    white_sampler: wgpu::Sampler,
    env_sampler: wgpu::Sampler,
    dfg_view: wgpu::TextureView,
    dfg_sampler: wgpu::Sampler,
    zeros: wgpu::Buffer,
    ones: wgpu::Buffer,
    _white: wgpu::Texture,
    _dfg: wgpu::Texture,
}

struct Scratch {
    key: (u32, u32, wgpu::TextureFormat, u32),
    depth: wgpu::TextureView,
    msaa: Option<wgpu::TextureView>,
}

/// Draws scenes. One per window/scene; holds pipelines and the per-frame uniform data.
pub struct Renderer {
    pub(crate) gpu: Arc<Gpu>,
    mesh_mod: wgpu::ShaderModule,
    sprite_mod: wgpu::ShaderModule,
    points_mod: wgpu::ShaderModule,
    custom_mods: HashMap<u64, wgpu::ShaderModule>,
    g0: wgpu::BindGroupLayout,
    g1: wgpu::BindGroupLayout,
    g1_custom: HashMap<u64, wgpu::BindGroupLayout>,
    g2: wgpu::BindGroupLayout,
    pipelines: HashMap<PipeKey, wgpu::RenderPipeline>,
    /// Pipelines being compiled on other threads, and where they arrive.
    pending: std::collections::HashSet<PipeKey>,
    ready_tx: std::sync::mpsc::Sender<(PipeKey, wgpu::RenderPipeline)>,
    ready_rx: std::sync::mpsc::Receiver<(PipeKey, wgpu::RenderPipeline)>,
    /// Compile on this thread and wait (a one-shot picture, the environment).
    block: bool,
    /// Draws left out of the last render because their pipeline was not ready.
    skipped: u32,
    def: Defaults,
    scratch: Option<Scratch>,
    morph: HashMap<NodeId, MorphCache>,
    frame: u64,
    data: FrameData,
    pub(crate) blit: Blit,
    warned_lights: bool,
}

pub(crate) struct Dest<'a> {
    pub view: &'a wgpu::TextureView,
    pub msaa: Option<&'a wgpu::TextureView>,
    pub depth: &'a wgpu::TextureView,
    pub size: (u32, u32),
    pub format: wgpu::TextureFormat,
    pub samples: u32,
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.gpu.cleanup_soon();
    }
}

impl Renderer {
    pub fn new(gpu: &Arc<Gpu>) -> Result<Renderer> {
        let d = &gpu.device;
        let module = |label: &str, parts: &[&str]| {
            d.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(parts.concat().into()),
            })
        };
        let mesh_mod = module("mesh", &[PRELUDE_WGSL, ENV_WGSL, MATU_WGSL, MESH_WGSL]);
        let sprite_mod = module("sprite", &[PRELUDE_WGSL, MATU_WGSL, SPRITE_WGSL]);
        let points_mod = module("points", &[PRELUDE_WGSL, MATU_WGSL, POINTS_WGSL]);
        let g0 = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("g0"),
            entries: &[
                buf_entry(0, wgpu::BufferBindingType::Uniform, false),
                buf_entry(1, wgpu::BufferBindingType::Uniform, false),
                tex_entry(2),
                samp_entry(3),
            ],
        });
        let mut e1 = vec![buf_entry(0, wgpu::BufferBindingType::Uniform, false)];
        for i in 0..7 {
            e1.push(tex_entry(1 + 2 * i));
            e1.push(samp_entry(2 + 2 * i));
        }
        e1.push(tex_entry(15));
        e1.push(samp_entry(16));
        let g1 = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("g1"), entries: &e1 });
        let g2 = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("g2"),
            entries: &[
                buf_entry(0, wgpu::BufferBindingType::Uniform, true),
                buf_entry(1, wgpu::BufferBindingType::Storage { read_only: true }, false),
            ],
        });
        let def = Self::make_defaults(gpu);
        let data = FrameData::new(gpu.clone(), g0.clone(), g2.clone(), (def.dfg_view.clone(), def.dfg_sampler.clone()));
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        Ok(Renderer {
            gpu: gpu.clone(),
            mesh_mod,
            sprite_mod,
            points_mod,
            custom_mods: HashMap::new(),
            g0,
            g1,
            g1_custom: HashMap::new(),
            g2,
            pipelines: HashMap::new(),
            pending: Default::default(),
            ready_tx,
            ready_rx,
            block: false,
            skipped: 0,
            def,
            scratch: None,
            morph: HashMap::new(),
            frame: 0,
            data,
            blit: Blit::new(gpu),
            warned_lights: false,
        })
    }

    fn make_defaults(gpu: &Gpu) -> Defaults {
        let d = &gpu.device;
        let black = d.create_texture(&wgpu::TextureDescriptor {
            label: Some("black"),
            size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let white = d.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("white"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255],
        );
        let dfg_data: Vec<u8> = DFG_LUT.iter().flat_map(|v| v.to_le_bytes()).collect();
        let dfg = d.create_texture_with_data(
            &gpu.queue,
            &wgpu::TextureDescriptor {
                label: Some("dfg lut"),
                size: wgpu::Extent3d { width: 16, height: 16, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rg16Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &dfg_data,
        );
        let lin = |addr| {
            d.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: addr,
                address_mode_v: addr,
                address_mode_w: addr,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            })
        };
        Defaults {
            white_view: white.create_view(&Default::default()),
            black_view: black.create_view(&Default::default()),
            white_sampler: lin(wgpu::AddressMode::ClampToEdge),
            env_sampler: lin(wgpu::AddressMode::ClampToEdge),
            dfg_view: dfg.create_view(&Default::default()),
            dfg_sampler: d.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: wgpu::AddressMode::ClampToEdge,
                address_mode_v: wgpu::AddressMode::ClampToEdge,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            zeros: d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("zeros"),
                contents: &[0u8; 64],
                usage: wgpu::BufferUsages::VERTEX,
            }),
            ones: d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("ones"),
                contents: bytemuck::cast_slice(&[1.0f32; 16]),
                usage: wgpu::BufferUsages::VERTEX,
            }),
            _white: white,
            _dfg: dfg,
        }
    }

    pub fn gpu(&self) -> &Arc<Gpu> {
        &self.gpu
    }

    // ------------------------------------------------------------ resource upload

    // ------------------------------------------------------------ materials

    // ------------------------------------------------------------ scratch targets

    fn scratch(&mut self, size: (u32, u32), format: wgpu::TextureFormat, samples: u32) -> (wgpu::TextureView, Option<wgpu::TextureView>) {
        let key = (size.0, size.1, format, samples);
        if self.scratch.as_ref().is_none_or(|s| s.key != key) {
            let mk = |format, usage| {
                self.gpu
                    .device
                    .create_texture(&wgpu::TextureDescriptor {
                        label: Some("scratch"),
                        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: samples,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage,
                        view_formats: &[],
                    })
                    .create_view(&Default::default())
            };
            let depth = mk(DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
            let msaa = (samples > 1).then(|| mk(format, wgpu::TextureUsages::RENDER_ATTACHMENT));
            self.scratch = Some(Scratch { key, depth, msaa });
        }
        let s = self.scratch.as_ref().unwrap();
        (s.depth.clone(), s.msaa.clone())
    }

    // ------------------------------------------------------------ public draws

    /// Draw `scene` into `target`. `time` in seconds is given to custom shaders as `G.time`.
    /// Returns false when some draws were left out because their pipelines are still being compiled on other threads
    /// (they come in over the next frames; see `Gpu::on_compiled`). A caller that wants only whole pictures drops such a
    /// frame (`Screen::cancel`).
    pub fn render(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &mut Scene,
        camera: &Camera,
        target: &RenderTarget,
        settings: &Settings,
        time: f32,
    ) -> bool {
        let dest = Dest {
            view: &target.color_view,
            msaa: target.msaa_view.as_ref(),
            depth: &target.depth_view,
            size: (target.width, target.height),
            format: target.color.format(),
            samples: target.msaa.max(1),
        };
        self.render_dest(encoder, scene, camera, &dest, settings, time)
    }

    /// Same, into a plain view (a [`crate::Frame`]'s `view`; BGRA8 or any format), with its own depth buffer.
    pub fn render_to_view(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &mut Scene,
        camera: &Camera,
        view: &wgpu::TextureView,
        size: (u32, u32),
        format: wgpu::TextureFormat,
        settings: &Settings,
        time: f32,
    ) -> bool {
        // Loading what is there needs a 1x pass (nothing to resolve from).
        let samples = if settings.clear.is_some() && settings.msaa > 1 { 4 } else { 1 };
        let (depth, msaa) = self.scratch(size, format, samples);
        let dest = Dest { view, msaa: msaa.as_ref(), depth: &depth, size, format, samples };
        self.render_dest(encoder, scene, camera, &dest, settings, time)
    }

    pub(crate) fn render_dest(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &mut Scene,
        camera: &Camera,
        dest: &Dest<'_>,
        settings: &Settings,
        time: f32,
    ) -> bool {
        self.frame += 1;
        self.skipped = 0;
        self.collect_pipelines();
        scene.update_world();
        let view = camera.view();
        let proj = camera.projection_matrix();
        let (scene_env, env_intensity) = (scene.environment.clone(), scene.environment_intensity);

        let lights = self.lights(scene);

        // Draw items.
        let mut objs: Vec<u8> = Vec::new();
        let mut mats: Vec<Mat4> = Vec::new();
        let mut items: Vec<DrawItem> = Vec::new();
        let ids: Vec<NodeId> = (0..scene.nodes.len() as u32).map(NodeId).collect();
        for id in ids {
            let Some(n) = scene.get(id) else { continue };
            if !n.visible || settings.layer.is_some_and(|l| l != n.layer) || !self.node_visible(scene, id) {
                continue;
            }
            let order = n.render_order;
            let world = n.world;
            match &n.kind {
                NodeKind::Group | NodeKind::Light(_) => {}
                NodeKind::Sprite(sp) => {
                    let m = sp.material.clone();
                    if let Some(item) = self.sprite_item(&m, &world, &view, order, &mut objs, dest, scene_env.as_ref(), env_intensity) {
                        items.push(item);
                    }
                }
                NodeKind::Mesh(dr) => {
                    let dr = dr.clone();
                    if let Some(item) = self.mesh_item(scene, id, &dr, &world, &view, order, &mut objs, &mut mats, dest, scene_env.as_ref(), env_intensity) {
                        items.push(item);
                    }
                }
            }
        }
        // Sort: opaque first (front to back), then transparent (back to front); render_order first in each.
        items.sort_by(|a, b| {
            a.sort
                .0
                .cmp(&b.sort.0)
                .then(a.sort.1.cmp(&b.sort.1))
                .then(if a.sort.0 { b.sort.2.total_cmp(&a.sort.2) } else { a.sort.2.total_cmp(&b.sort.2) })
        });
        let globals = globals(scene, camera, (&view, &proj), dest, settings, time);
        let (bg0, bg2) = self.data.put(encoder, &globals, &lights, &mats, &objs);

        // Clear colour: the background, converted like three does.
        let load = match settings.clear {
            Some((rgb, a)) => {
                let (c, a) = match scene.background {
                    Some(bg) => (bg, 1.0f32),
                    None => (Color::linear(rgb[0], rgb[1], rgb[2]), a),
                };
                let c4 = enc_color(c, settings);
                wgpu::LoadOp::Clear(wgpu::Color { r: (c4[0] * a) as f64, g: (c4[1] * a) as f64, b: (c4[2] * a) as f64, a: a as f64 })
            }
            None => wgpu::LoadOp::Load,
        };
        paint(encoder, dest, load, (&bg0, &bg2), &items);
        // Forget morph buffers of nodes that were not drawn.
        let frame = self.frame;
        self.morph.retain(|_, m| m.seen + 2 >= frame);
        self.skipped == 0
    }

    /// True when no pipeline of this renderer is being compiled.
    pub fn is_ready(&mut self) -> bool {
        self.collect_pipelines();
        self.pending.is_empty()
    }

    /// Compile on the calling thread and wait, instead of leaving draws out (for one picture, tools, tests).
    pub fn set_blocking(&mut self, on: bool) {
        self.block = on;
    }
}
