use parking_lot::Mutex;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Nearest,
    Linear,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrap {
    Clamp,
    Repeat,
    Mirror,
}

#[derive(Clone, Debug)]
pub struct TextureOptions {
    /// The bytes are sRGB colours (colour maps); false for data (normals, roughness, masks).
    pub srgb: bool,
    pub mips: bool,
    pub anisotropy: u16,
    pub wrap_s: Wrap,
    pub wrap_t: Wrap,
    pub mag: Filter,
    /// With `mips`, minification is trilinear; otherwise this filter.
    pub min: Filter,
    /// Rows are bottom to top in the data (three's `flipY` for CanvasTexture is true by default, which on the
    /// GPU means the first row is the TOP; leave false for canvas/png data in top-to-bottom order).
    pub flip_y: bool,
    /// Colours are premultiplied by alpha already.
    pub premultiplied: bool,
    /// Keep the CPU pixels after the upload (they are dropped by default: a static texture would cost twice). Needed only
    /// to upload again to a new device.
    pub keep_cpu: bool,
}

impl Default for TextureOptions {
    fn default() -> Self {
        Self {
            srgb: true,
            mips: true,
            anisotropy: 1,
            wrap_s: Wrap::Clamp,
            wrap_t: Wrap::Clamp,
            mag: Filter::Linear,
            min: Filter::Linear,
            flip_y: false,
            premultiplied: false,
            keep_cpu: false,
        }
    }
}

/// Pixel format of a texture's CPU data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TexFormat {
    Rgba8,
    /// Stored as half floats on the GPU, filterable.
    Rgba16F,
    /// Stored as 32 bit floats: NOT filterable, bind it in a custom material and read with `textureLoad`.
    Rgba32F,
}

pub struct TextureData {
    pub format: TexFormat,
    pub floats: Vec<f32>,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub options: TextureOptions,
    pub version: u64,
    /// A texture that is a render target's colour: no CPU data.
    pub target: Option<super::target::TargetColor>,
    pub gpu: Option<super::renderer::GpuTexture>,
}

/// A 2D texture. Data is uploaded lazily; `update_rgba` re-uploads it (canvas textures).
#[derive(Clone)]
pub struct Texture(pub(crate) Arc<Mutex<TextureData>>);

impl Texture {
    /// RGBA8 pixels, rows top to bottom (straight alpha unless `options.premultiplied`).
    pub fn from_rgba8(width: u32, height: u32, rgba: Vec<u8>, options: TextureOptions) -> Texture {
        Texture(Arc::new(Mutex::new(TextureData { format: TexFormat::Rgba8, floats: Vec::new(), width, height, rgba, options, version: 1, target: None, gpu: None })))
    }
    /// Decode png / jpeg / webp bytes.
    pub fn decode(bytes: &[u8], options: TextureOptions) -> anyhow::Result<Texture> {
        let img = image::load_from_memory(bytes)?.to_rgba8();
        let (w, h) = img.dimensions();
        Ok(Texture::from_rgba8(w, h, img.into_raw(), options))
    }
    /// `w*h*4` floats (rgba), rows top to bottom. No mips; clamp or repeat, linear filtering works.
    pub fn from_rgba16f(width: u32, height: u32, data: Vec<f32>) -> Texture {
        Self::float(TexFormat::Rgba16F, width, height, data)
    }
    /// Same as 32 bit floats; the GPU cannot filter these (nearest, read with `textureLoad`).
    pub fn from_rgba32f(width: u32, height: u32, data: Vec<f32>) -> Texture {
        Self::float(TexFormat::Rgba32F, width, height, data)
    }
    fn float(format: TexFormat, width: u32, height: u32, floats: Vec<f32>) -> Texture {
        let options = TextureOptions { srgb: false, mips: false, ..Default::default() };
        Texture(Arc::new(Mutex::new(TextureData { format, floats, width, height, rgba: Vec::new(), options, version: 1, target: None, gpu: None })))
    }
    /// Replace the floats of a float texture (same or new size).
    pub fn update_floats(&self, width: u32, height: u32, data: Vec<f32>) {
        let mut t = self.0.lock();
        t.width = width;
        t.height = height;
        t.floats = data;
        t.version += 1;
    }
    pub fn size(&self) -> (u32, u32) {
        let t = self.0.lock();
        (t.width, t.height)
    }
    /// Replace the pixels (same or new size); uploaded before the next draw.
    pub fn update_rgba(&self, width: u32, height: u32, rgba: Vec<u8>) {
        let mut t = self.0.lock();
        t.width = width;
        t.height = height;
        t.rgba = rgba;
        t.version += 1;
    }
    pub fn options(&self) -> TextureOptions {
        self.0.lock().options.clone()
    }
    pub fn set_options(&self, options: TextureOptions) {
        let mut t = self.0.lock();
        t.options = options;
        t.version += 1;
    }
}
