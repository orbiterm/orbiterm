use super::{Texture, TextureOptions, texture::TextureData};
use crate::Gpu;
use parking_lot::Mutex;
use std::sync::Arc;

pub(crate) struct TargetColor {
    pub _texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

/// An off-screen colour (rgba16float or rgba8) with a depth buffer, optionally 4x multisampled. Its colour is sampled
/// by materials through [`RenderTarget::texture`]. Row 0 of the image is the TOP (see the README on uv).
pub struct RenderTarget {
    pub width: u32,
    pub height: u32,
    pub hdr: bool,
    pub msaa: u32,
    pub(crate) color: wgpu::Texture,
    pub(crate) color_view: wgpu::TextureView,
    pub(crate) msaa_view: Option<wgpu::TextureView>,
    pub(crate) depth_view: wgpu::TextureView,
    pub(crate) as_texture: Texture,
}

impl RenderTarget {
    /// `hdr` = Rgba16Float, else Rgba8Unorm. `msaa` is 1 or 4.
    pub fn new(gpu: &Arc<Gpu>, width: u32, height: u32, hdr: bool, msaa: u32) -> RenderTarget {
        let (width, height) = (width.max(1), height.max(1));
        let msaa = if msaa > 1 { 4 } else { 1 };
        let format = if hdr { wgpu::TextureFormat::Rgba16Float } else { wgpu::TextureFormat::Rgba8Unorm };
        let mk = |format, usage, samples| {
            gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("render target"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let color = mk(
            format,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            1,
        );
        let color_view = color.create_view(&Default::default());
        let msaa_view = (msaa > 1).then(|| {
            mk(format, wgpu::TextureUsages::RENDER_ATTACHMENT, msaa).create_view(&Default::default())
        });
        let depth_view = mk(super::renderer::DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT, msaa).create_view(&Default::default());
        let options = TextureOptions { srgb: false, mips: false, ..Default::default() };
        let as_texture = Texture(Arc::new(Mutex::new(TextureData {
            format: super::texture::TexFormat::Rgba8,
            floats: Vec::new(),
            width,
            height,
            rgba: Vec::new(),
            options,
            version: 1,
            target: Some(TargetColor { _texture: color.clone(), view: color_view.clone() }),
            gpu: None,
        })));
        RenderTarget { width, height, hdr, msaa, color, color_view, msaa_view, depth_view, as_texture }
    }
    pub fn resize(&mut self, gpu: &Arc<Gpu>, width: u32, height: u32) {
        if (width.max(1), height.max(1)) != (self.width, self.height) {
            *self = RenderTarget::new(gpu, width, height, self.hdr, self.msaa);
        }
    }
    /// The colour as a texture for materials (linear filtering, clamped). Valid until `resize`.
    pub fn texture(&self) -> Texture {
        self.as_texture.clone()
    }
    pub fn view(&self) -> &wgpu::TextureView {
        &self.color_view
    }
}
