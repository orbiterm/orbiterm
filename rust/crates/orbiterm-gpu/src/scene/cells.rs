//! A picture made of cells, for a map in characters or in dots: the last step of a frame. The finished picture is cut into
//! cells; each takes its light's colour and a character (one that lies along the light where it is a line, else one as dense
//! as the light is) or a small square as large as the light is strong. The scene needs no more than one pixel for one of the
//! page's under it, so this costs less than the picture without it.
use super::post::{Pipes, PostP, make_pipeline, pass, target};
use super::Color;
use crate::Gpu;
use crate::canvas::{Align, Baseline, Canvas, Font, Paint};
use bytemuck::Zeroable;
use wgpu::util::DeviceExt;

const CELLS_WGSL: &str = include_str!("cells.wgsl");
/// The characters by how dense they are, the first none at all (fourteen, `RAMP` in cells.wgsl), then the lines.
const LETTERS: &str = " .,:;~=+*ox%#@-/|\\_";
/// A cell in the page's pixels: a character's, and a dot's side (up to two of dot, one of air).
const LETTER: (f32, f32) = (6.0, 11.0);
const DOT: f32 = 3.0;
const CELL: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub(super) const FRAME: wgpu::TextureFormat = wgpu::TextureFormat::Bgra8Unorm;

/// Things on this layer (`Node::layer`) are not cut into cells: they are drawn over them afterwards, sharp. For what has
/// words on it, which would be lost.
pub const OVER_CELLS: u8 = 1;

#[derive(Clone, PartialEq)]
pub enum CellKind {
    /// Written in this font.
    Letters(Font),
    Dots,
}

#[derive(Clone, PartialEq)]
pub struct Cells {
    pub kind: CellKind,
    /// The frame's pixels for one of the page's.
    pub sharp: f32,
    /// The empty picture's colour.
    pub back: Color,
}

impl Cells {
    /// A cell on the frame, in whole pixels.
    fn px(&self) -> (u32, u32) {
        let whole = |css: f32| (css * self.sharp).round().max(1.0) as u32;
        match self.kind {
            CellKind::Letters(_) => (whole(LETTER.0), whole(LETTER.1)),
            CellKind::Dots => {
                let side = whole(DOT).max(DOT as u32);
                (side, side)
            }
        }
    }
    /// How large the scene is drawn for a frame of `size`.
    pub(super) fn under(&self, size: (u32, u32)) -> (u32, u32) {
        let page = |px: u32| ((px as f32 / self.sharp).round() as u32).max(1);
        (page(size.0), page(size.1))
    }
}

/// The characters beside each other, each cut to its cell.
fn letters(gpu: &Gpu, font: &Font, (w, h): (u32, u32), sharp: f32) -> wgpu::TextureView {
    let n = LETTERS.chars().count() as u32;
    let mut all = vec![0u8; (w * n * h * 4) as usize];
    for (i, letter) in LETTERS.chars().enumerate() {
        let mut x = Canvas::new(w, h);
        x.set_fill(Paint::Color([255; 3], 1.0));
        x.set_text_align(Align::Center);
        x.set_text_baseline(Baseline::Middle);
        x.set_font(font, LETTER.1 * sharp * 0.94);
        x.fill_text(letter.encode_utf8(&mut [0; 4]), w as f32 / 2.0, h as f32 * 0.54);
        for (row, line) in x.rgba().chunks((w * 4) as usize).enumerate() {
            let at = (row * (w * n) as usize + i * w as usize) * 4;
            all[at..at + line.len()].copy_from_slice(line);
        }
    }
    let size = wgpu::Extent3d { width: w * n, height: h, depth_or_array_layers: 1 };
    let about = wgpu::TextureDescriptor {
        label: Some("letters"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: CELL,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    };
    gpu.device.create_texture_with_data(&gpu.queue, &about, wgpu::util::TextureDataOrder::LayerMajor, &all).create_view(&Default::default())
}

/// The two draws' pipelines, for each kind of cell.
pub(super) struct CellPipes {
    letters: [wgpu::RenderPipeline; 2],
    dots: [wgpu::RenderPipeline; 2],
}

impl CellPipes {
    pub fn new(gpu: &Gpu, layout: &wgpu::PipelineLayout) -> CellPipes {
        let module = gpu.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cells"),
            source: wgpu::ShaderSource::Wgsl([super::renderer::PRELUDE_WGSL, super::post::POST_WGSL, CELLS_WGSL].concat().into()),
        });
        let mk = |entry, format| make_pipeline(gpu, &module, layout, entry, format, None);
        CellPipes { letters: [mk("fs_pick_letters", CELL), mk("fs_letters", FRAME)], dots: [mk("fs_pick_dots", CELL), mk("fs_dots", FRAME)] }
    }
}

/// What the draws of one size bind.
pub(super) struct CellSteps {
    /// The finished picture, before it is cut.
    pub flat: wgpu::TextureView,
    cells: wgpu::TextureView,
    pipes: [wgpu::RenderPipeline; 2],
    pick: wgpu::BindGroup,
    show: wgpu::BindGroup,
}

impl CellSteps {
    /// `size`: the frame's.
    pub fn new(gpu: &Gpu, pipes: &Pipes, own: &CellPipes, c: &Cells, size: (u32, u32)) -> CellSteps {
        let under = c.under(size);
        let px = c.px();
        let grid = (size.0 as f32 / px.0 as f32, size.1 as f32 / px.1 as f32);
        let back = c.back.to_srgb();
        let p = PostP { a: [px.0 as f32, px.1 as f32, 0.0, 0.0], b: [grid.0, grid.1, 0.0, 0.0], c: [back[0], back[1], back[2], 1.0], ..Zeroable::zeroed() };
        let flat = target(gpu, under.0, under.1, FRAME);
        let cells = target(gpu, grid.0.ceil() as u32, grid.1.ceil() as u32, CELL);
        let pick = pipes.input(gpu, &p, &[&flat]);
        let (made, show) = match &c.kind {
            CellKind::Letters(font) => (&own.letters, pipes.input(gpu, &p, &[&cells, &letters(gpu, font, px, c.sharp)])),
            CellKind::Dots => (&own.dots, pipes.input(gpu, &p, &[&cells])),
        };
        CellSteps { flat, cells, pipes: made.clone(), pick, show }
    }

    /// Cuts what is in `flat` into the frame.
    pub fn draw(&self, encoder: &mut wgpu::CommandEncoder, globals: &wgpu::BindGroup, out: &wgpu::TextureView) {
        pass(encoder, &self.pipes[0], globals, &self.pick, &self.cells, false);
        pass(encoder, &self.pipes[1], globals, &self.show, out, false);
    }
}
