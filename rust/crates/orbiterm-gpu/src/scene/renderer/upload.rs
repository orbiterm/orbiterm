//! Textures and geometry on the graphics card: made when first drawn, again when their version moves.
use super::*;

pub(crate) struct GpuTexture {
    pub(super) gpu_id: u64,
    pub(super) version: u64,
    pub uid: u64,
    pub(super) size: (u32, u32),
    pub(super) mips: bool,
    pub(super) srgb: bool,
    pub(super) unfilterable: bool,
    pub(super) tex: Option<wgpu::Texture>,
    pub(super) view: wgpu::TextureView,
    pub(super) sampler: wgpu::Sampler,
}

pub(crate) struct GpuBuf {
    pub(super) buf: wgpu::Buffer,
    pub(super) cap: u64,
    pub(super) version: u64,
    pub(super) len: u32,
}

pub(crate) struct GpuGeometry {
    pub(super) gpu_id: u64,
    pub(crate) version: u64,
    pub(super) attrs: HashMap<String, GpuBuf>,
    pub(super) index: Option<(wgpu::Buffer, u32)>,
}

pub(crate) struct GpuEnv {
    pub gpu_id: u64,
    pub uid: u64,
    pub view: wgpu::TextureView,
}

pub(super) fn wrap(w: Wrap) -> wgpu::AddressMode {
    match w {
        Wrap::Clamp => wgpu::AddressMode::ClampToEdge,
        Wrap::Repeat => wgpu::AddressMode::Repeat,
        Wrap::Mirror => wgpu::AddressMode::MirrorRepeat,
    }
}

pub(super) fn filter(f: Filter) -> wgpu::FilterMode {
    match f {
        Filter::Nearest => wgpu::FilterMode::Nearest,
        Filter::Linear => wgpu::FilterMode::Linear,
    }
}

impl Renderer {
    /// Make sure `tex` is on the GPU; returns its view, sampler and a key that changes when it does.
    pub(crate) fn upload_texture(&mut self, tex: &Texture) -> (wgpu::TextureView, wgpu::Sampler, u64, bool) {
        let mut t = tex.0.lock();
        let gid = self.gpu.id;
        let up_to_date = t.gpu.as_ref().is_some_and(|g| g.gpu_id == gid && g.version == t.version);
        if !up_to_date {
            let opts = t.options.clone();
            let sampler = self.gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: wrap(opts.wrap_s),
                address_mode_v: wrap(opts.wrap_t),
                mag_filter: filter(opts.mag),
                min_filter: filter(opts.min),
                mipmap_filter: if opts.mips { wgpu::MipmapFilterMode::Linear } else { wgpu::MipmapFilterMode::Nearest },
                anisotropy_clamp: if opts.mips && opts.min == Filter::Linear && opts.mag == Filter::Linear {
                    opts.anisotropy.clamp(1, 16)
                } else {
                    1
                },
                ..Default::default()
            });
            if let Some(tc) = t.target.as_ref() {
                let view = tc.view.clone();
                t.gpu = Some(GpuTexture {
                    gpu_id: gid,
                    version: t.version,
                    uid: uid(),
                    size: (t.width, t.height),
                    mips: false,
                    srgb: false,
                    unfilterable: false,
                    tex: None,
                    view,
                    sampler,
                });
            } else if t.format != super::super::texture::TexFormat::Rgba8 {
                let (w, h) = (t.width.max(1), t.height.max(1));
                let f32s = t.format == super::super::texture::TexFormat::Rgba32F;
                let need = w as usize * h as usize * 4;
                let mut data = t.floats.clone();
                data.resize(need, 0.0);
                let bytes: Vec<u8> = if f32s {
                    bytemuck::cast_slice(&data).to_vec()
                } else {
                    data.iter().flat_map(|v| half::f16::from_f32(*v).to_le_bytes()).collect()
                };
                let bpp = if f32s { 16 } else { 8 };
                let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("float texture"),
                    size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: if f32s { wgpu::TextureFormat::Rgba32Float } else { wgpu::TextureFormat::Rgba16Float },
                    usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                });
                self.gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo { texture: &texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
                    &bytes,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * bpp), rows_per_image: Some(h) },
                    wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                );
                if !opts.keep_cpu {
                    t.floats = Vec::new();
                }
                let sampler = if f32s {
                    self.gpu.device.create_sampler(&wgpu::SamplerDescriptor {
                        address_mode_u: wrap(opts.wrap_s),
                        address_mode_v: wrap(opts.wrap_t),
                        ..Default::default()
                    })
                } else {
                    sampler
                };
                let view = texture.create_view(&Default::default());
                t.gpu = Some(GpuTexture {
                    gpu_id: gid,
                    version: t.version,
                    uid: uid(),
                    size: (w, h),
                    mips: false,
                    srgb: false,
                    unfilterable: f32s,
                    tex: Some(texture),
                    view,
                    sampler,
                });
            } else {
                let (w, h) = (t.width.max(1), t.height.max(1));
                let mips = opts.mips && w.max(h) > 1;
                let reuse = t.gpu.as_ref().is_some_and(|g| {
                    g.gpu_id == gid && g.size == (w, h) && g.mips == mips && g.srgb == opts.srgb && g.tex.is_some()
                });
                let format = if opts.srgb { wgpu::TextureFormat::Rgba8UnormSrgb } else { wgpu::TextureFormat::Rgba8Unorm };
                let (texture, view) = if reuse {
                    let g = t.gpu.as_ref().unwrap();
                    (g.tex.clone().unwrap(), g.view.clone())
                } else {
                    let levels = if mips { mip_levels(w, h) } else { 1 };
                    let texture = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
                        label: Some("texture"),
                        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                        mip_level_count: levels,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format,
                        usage: wgpu::TextureUsages::TEXTURE_BINDING
                            | wgpu::TextureUsages::COPY_DST
                            | wgpu::TextureUsages::RENDER_ATTACHMENT,
                        view_formats: &[],
                    });
                    let view = texture.create_view(&Default::default());
                    (texture, view)
                };
                let mut rgba = std::mem::take(&mut t.rgba);
                let need = w as usize * h as usize * 4;
                if rgba.len() < need {
                    rgba.resize(need, 0);
                }
                self.gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d::ZERO,
                        aspect: wgpu::TextureAspect::All,
                    },
                    &rgba[..need],
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(w * 4), rows_per_image: Some(h) },
                    wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                );
                t.rgba = if opts.keep_cpu { rgba } else { Vec::new() };
                if mips {
                    let mut enc = self.gpu.device.create_command_encoder(&Default::default());
                    self.blit.generate_mips(&self.gpu, &mut enc, &texture);
                    self.gpu.queue.submit([enc.finish()]);
                }
                let uid_ = t.gpu.as_ref().filter(|_| reuse).map(|g| g.uid).unwrap_or_else(uid);
                t.gpu = Some(GpuTexture {
                    gpu_id: gid,
                    version: t.version,
                    uid: uid_,
                    size: (w, h),
                    mips,
                    srgb: opts.srgb,
                    unfilterable: false,
                    tex: Some(texture),
                    view,
                    sampler,
                });
            }
        }
        let g = t.gpu.as_ref().unwrap();
        // Same uid with a new version must also change the key.
        (g.view.clone(), g.sampler.clone(), g.uid.wrapping_mul(1_000_003).wrapping_add(g.version), g.unfilterable)
    }

    pub(super) fn upload_geometry(&mut self, geom: &Geometry) {
        let mut g = geom.lock();
        let gid = self.gpu.id;
        if g.gpu.as_ref().is_some_and(|x| x.gpu_id != gid) {
            g.gpu = None;
        }
        if g.gpu.as_ref().is_some_and(|x| x.version == g.version) {
            return;
        }
        let version = g.version;
        let mut gg = g.gpu.take().unwrap_or(GpuGeometry { gpu_id: gid, version: 0, attrs: HashMap::new(), index: None });
        let d = &self.gpu.device;
        for a in &g.attributes {
            let bytes: &[u8] = bytemuck::cast_slice(&a.data);
            let need = bytes.len().max(16) as u64;
            match gg.attrs.get_mut(&a.name) {
                Some(b) if b.cap >= need => {
                    if b.version != a.version {
                        self.gpu.queue.write_buffer(&b.buf, 0, bytes);
                        b.version = a.version;
                        b.len = a.data.len() as u32;
                    }
                }
                _ => {
                    let cap = if a.dynamic { (need * 3 / 2).max(64) } else { need };
                    let buf = d.create_buffer(&wgpu::BufferDescriptor {
                        label: Some(&a.name),
                        size: cap.next_multiple_of(4),
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    if !bytes.is_empty() {
                        self.gpu.queue.write_buffer(&buf, 0, bytes);
                    }
                    gg.attrs.insert(a.name.clone(), GpuBuf { buf, cap, version: a.version, len: a.data.len() as u32 });
                }
            }
        }
        gg.attrs.retain(|k, _| g.attributes.iter().any(|a| &a.name == k));
        let keep_index = g.released && gg.index.is_some() && g.indices.as_ref().is_none_or(|i| i.is_empty());
        if !keep_index {
            gg.index = g.indices.as_ref().filter(|i| !i.is_empty()).map(|idx| {
            let buf = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("index"),
                contents: bytemuck::cast_slice(idx),
                usage: wgpu::BufferUsages::INDEX,
            });
            (buf, idx.len() as u32)
            });
        }
        gg.version = version;
        g.gpu = Some(gg);
    }
}
