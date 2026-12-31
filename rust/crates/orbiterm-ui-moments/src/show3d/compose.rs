//! The whole show: the layers the original lays one over the other (the 3D scene, the cracks, the glass, the cockpit frame)
//! drawn on the kit and put together over what is under the window.

use super::crack_fx::{CrackFx, Tail};
use super::cockpit_fx::CockpitFx;
use super::glass_fx::GlassFx;
use super::live::Live;
use super::passes::Quad;
use anyhow::{Result, anyhow};
use bytemuck::{Pod, Zeroable};
use orbiterm_gpu::Gpu;
use orbiterm_gpu::scene::*;
use parking_lot::Mutex;
use std::sync::Arc;

/// From here on the sealant retreats along the cracks.
const TAIL_FROM: f64 = 11_400.0;
const LAYERS_WGSL: &str = include_str!("shaders/layers.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct LayersU {
    opacity: [f32; 4],
    size: [f32; 4],
    over: [[f32; 12]; 3],
}

/// What is worked out on the processor for the picture's size: the cracks, and the glass over them.
struct Baked {
    cracks: CrackFx,
    pictures: Vec<Texture>,
    glass: GlassFx,
}

impl Baked {
    fn new(gpu: &Arc<Gpu>, size: (u32, u32)) -> Baked {
        let cracks = CrackFx::new(size.0, size.1);
        let glass = GlassFx::new(gpu, &cracks, size);
        let pictures = cracks.pictures().into_iter().map(|(w, h, rgba)| plain(w, h, rgba)).collect();
        Baked { cracks, pictures, glass }
    }
}

/// A picture taken as it is, without smaller copies.
fn plain(w: u32, h: u32, rgba: Vec<u8>) -> Texture {
    Texture::from_rgba8(w, h, rgba, TextureOptions { srgb: false, mips: false, ..Default::default() })
}

pub struct Show3d {
    gpu: Arc<Gpu>,
    size: (u32, u32),
    live: Live,
    renderer: Renderer,
    cracks: Arc<Mutex<CrackFx>>,
    cracks_tex: Texture,
    tail: Option<Tail>,
    /// The sealant's retreat is on the cracks' canvas: the card no longer draws the grown cracks.
    sealing: bool,
    over: [[f32; 12]; 3],
    glass: GlassFx,
    cockpit: CockpitFx,
    layers: Quad,
}

impl Show3d {
    /// Everything made ready for pictures of `size`, the shaders too: it takes about a second, so not on the drawing thread.
    /// `threaded`: the cracks' retreat is drawn on a thread of its own (the app); without, every picture is exact.
    pub fn new(gpu: &Arc<Gpu>, size: (u32, u32), threaded: bool) -> Result<Show3d> {
        // The cracks are worked out while the ship is read.
        let (live, baked) = std::thread::scope(|s| {
            let baked = s.spawn(|| Baked::new(gpu, size));
            (Live::new(gpu, size), baked.join())
        });
        let (live, Baked { cracks, pictures, glass }) = (live?, baked.map_err(|_| anyhow!("the cracks could not be worked out"))?);
        let mut renderer = Renderer::new(gpu)?;
        let cockpit = CockpitFx::new(gpu, &mut renderer, size);
        let cracks_tex = plain(size.0, size.1, vec![0; (size.0 * size.1 * 4) as usize]);
        let mut tex = vec![live.layer(), cracks_tex.clone(), glass.texture(), cockpit.texture()];
        tex.extend(pictures);
        let layers = Quad::new(LAYERS_WGSL, &tex, Blending::None);
        let cracks = Arc::new(Mutex::new(cracks));
        let mut show = Show3d { gpu: gpu.clone(), size, live, renderer, cracks, cracks_tex, tail: None, sealing: false, over: [[0.0; 12]; 3], glass, cockpit, layers };
        show.warm();
        show.tail = threaded.then(|| Tail::start(show.cracks.clone()));
        Ok(show)
    }

    /// Draws a few throwaway frames with the shaders compiled on this thread, so that the first real frame has everything ready:
    /// the ship close, then as it fades out (see-through materials are other shaders), then the show's first frame.
    fn warm(&mut self) {
        let tex = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("warm-up"),
            size: wgpu::Extent3d { width: self.size.0, height: self.size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = tex.create_view(&Default::default());
        self.live.set_blocking(true);
        self.renderer.set_blocking(true);
        for t in [6800.0, 11000.0, -1600.0] {
            let mut enc = self.gpu.device.create_command_encoder(&Default::default());
            self.draw(&mut enc, t, &view);
            self.gpu.queue.submit([enc.finish()]);
        }
        self.live.set_blocking(false);
        self.renderer.set_blocking(false);
        // The show's own frames shall not wait behind these.
        let _ = self.gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// Draws the show at `t` (ms on its clock) into `view`, a BGRA frame of its size.
    pub fn draw(&mut self, enc: &mut wgpu::CommandEncoder, t: f64, view: &wgpu::TextureView) {
        let fr = self.live.draw(enc, t);
        // The card grows the cracks (`over`); from the seal on their retreat is drawn on its own thread, which then holds them.
        self.over = match self.tail.as_ref().filter(|_| t >= TAIL_FROM) {
            Some(tail) => {
                tail.want(t);
                if let Some(rgba) = tail.take() {
                    self.cracks_tex.update_rgba(self.size.0, self.size.1, rgba);
                    self.sealing = true;
                }
                if self.sealing { [[0.0; 12]; 3] } else { self.over }
            }
            None => {
                let mut c = self.cracks.lock();
                if c.render(t) {
                    c.out.update_texture(&self.cracks_tex);
                }
                self.sealing = t >= TAIL_FROM;
                c.overlay(t, self.sealing)
            }
        };
        self.glass.draw(enc, &mut self.renderer, t);
        let vis = self.cockpit.draw(enc, &mut self.renderer, t, &fr);
        self.layers.material.set_uniforms(&LayersU { opacity: [1.0, 1.0, 1.0, vis as f32], size: [self.size.0 as f32, self.size.1 as f32, 0.0, 0.0], over: self.over });
        let s = Settings { tone_mapping: ToneMapping::None, exposure: 1.0, srgb_output: false, clear: Some(([0.0; 3], 0.0)), pixel_ratio: 1.0, msaa: 1, layer: None };
        self.layers.to_view(&mut self.renderer, enc, view, self.size, wgpu::TextureFormat::Bgra8Unorm, &s);
    }
}
