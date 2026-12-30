//! The glass layer: fog, rime, haze, vapour wisps, seal front, heat bloom and plasma flash over the cracks (glass.js), drawn by
//! `glass.wgsl` into a layer of its own at the original's 3/4 resolution.

use super::crack_fx::CrackFx;
use super::glass::{self, HitInfo};
use super::passes::{self, Quad};
use bytemuck::{Pod, Zeroable};
use orbiterm_gpu::Gpu;
use orbiterm_gpu::scene::*;
use std::sync::Arc;

const WGSL: &str = include_str!("shaders/glass.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct U {
    a: [f32; 4],
    seal: [f32; 4],
    at: [f32; 4],
    prop: [f32; 4],
    s: [f32; 4],
    max_r: [f32; 4],
    core: [[f32; 4]; 2],
}

pub struct GlassFx {
    quad: Quad,
    target: RenderTarget,
    wisp: Texture,
    hits: Vec<HitInfo>,
    u: U,
    /// Its picture is empty.
    clear: bool,
}

/// A field with nothing in it: every point is far from a crack.
fn no_field() -> Texture {
    Texture::from_rgba16f(1, 1, vec![9.0, 0.0, 0.0, 0.0])
}

impl GlassFx {
    /// `cracks` supplies the geometry; `size` is the show's picture size.
    pub fn new(gpu: &Arc<Gpu>, cracks: &CrackFx, size: (u32, u32)) -> GlassFx {
        let k = (1920.0 / size.0 as f64).min(1.0) * 0.75;
        let gsize = (((size.0 as f64 * k).round() as u32).max(2), ((size.1 as f64 * k).round() as u32).max(2));
        let (wc, hc) = (size.0 as f64, size.1 as f64);
        let u = wc / 1920.0;
        let hits: Vec<HitInfo> = (0..3).map(|i| glass::hit_info(super::flight::HITS[i], super::flight::HIT_DEFS[i].2, cracks.geometry(i), hc)).collect();
        let mut tex: Vec<Texture> = std::thread::scope(|s| {
            let fields = [0, 1, 2].map(|i| s.spawn(move || glass::build_field(cracks.geometry(i), i, wc, hc, u)));
            // A field that could not be reckoned is the empty one: that hit's glass stays still.
            fields.into_iter().map(|f| f.join().map_or_else(|_| no_field(), |f| Texture::from_rgba16f(f.w as u32, f.h as u32, f.data))).collect()
        });
        tex.push(no_field());
        let wisp = Texture::from_rgba32f(9, 40, vec![0.0; 9 * 40 * 4]);
        tex.push(wisp.clone());
        let quad = Quad::new(WGSL, &tex, Blending::None);
        let mut un = U { a: [0.0, (gsize.0 as f64 / gsize.1 as f64) as f32, 3.0, 0.0], seal: [11400.0, 13800.0, 0.0, 0.0], at: [0.0; 4], prop: [0.0; 4], s: [0.0; 4], max_r: [0.0; 4], core: [[0.0; 4]; 2] };
        for (i, h) in hits.iter().enumerate() {
            un.at[i] = h.at as f32;
            un.prop[i] = h.prop as f32;
            un.s[i] = h.strength as f32;
            un.max_r[i] = h.max_r as f32;
            un.core[i / 2][(i % 2) * 2] = h.core[0] as f32;
            un.core[i / 2][(i % 2) * 2 + 1] = h.core[1] as f32;
        }
        let target = RenderTarget::new(gpu, gsize.0, gsize.1, false, 1);
        GlassFx { quad, target, wisp, hits, u: un, clear: false }
    }

    pub fn texture(&self) -> Texture {
        self.target.texture()
    }

    pub fn draw(&mut self, enc: &mut wgpu::CommandEncoder, r: &mut Renderer, t: f64) {
        // Nothing is on the glass before the first hit and once it is sealed.
        let nothing = t < self.hits[0].at || t > self.u.seal[1] as f64;
        if nothing && self.clear {
            return;
        }
        self.clear = nothing;
        self.wisp.update_floats(9, 40, glass::wisps(t, &self.hits));
        self.u.a[0] = t as f32;
        self.quad.material.set_uniforms(&self.u);
        self.quad.to_target(r, enc, &self.target, &passes::linear());
    }
}
