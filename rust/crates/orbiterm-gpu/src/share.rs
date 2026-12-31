//! Sharing a texture between wgpu and GPUI's own renderer (per platform). Internal.
use crate::Gpu;
use anyhow::Result;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use anyhow::{Context, anyhow};
    use objc2::{rc::Retained, runtime::{AnyObject, ProtocolObject}};
    use objc2_core_foundation::{CFDictionary, CFRetained};
    use objc2_core_video::{
        CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
        CVPixelBufferGetIOSurface, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
        CVPixelBufferUnlockBaseAddress, kCVPixelFormatType_32BGRA, kCVReturnSuccess,
    };
    use objc2_foundation::{NSDictionary, NSNumber, NSString};
    use objc2_metal::{MTLDevice, MTLPixelFormat, MTLTexture, MTLTextureDescriptor, MTLTextureType, MTLTextureUsage};
    use std::ptr::NonNull;

    /// A BGRA IOSurface-backed pixel buffer GPUI can paint.
    #[derive(Clone)]
    pub struct Native(pub CFRetained<CVPixelBuffer>);
    // CoreVideo buffers are thread safe.
    unsafe impl Send for Native {}
    unsafe impl Sync for Native {}

    fn new_buffer(w: u32, h: u32) -> Result<CFRetained<CVPixelBuffer>> {
        let empty: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
        let yes = NSNumber::new_bool(true);
        let keys = [&*NSString::from_str("IOSurfaceProperties"), &*NSString::from_str("MetalCompatibility")];
        let vals: [&AnyObject; 2] = [&empty, &yes];
        let attrs = NSDictionary::from_slices(&keys, &vals);
        // NSDictionary is toll-free bridged to CFDictionary.
        let cf: &CFDictionary = unsafe { &*(&*attrs as *const NSDictionary<NSString, AnyObject> as *const CFDictionary) };
        let mut out = std::ptr::null_mut();
        let status = unsafe {
            CVPixelBufferCreate(None, w as usize, h as usize, kCVPixelFormatType_32BGRA, Some(cf), NonNull::from(&mut out))
        };
        anyhow::ensure!(status == kCVReturnSuccess, "CVPixelBufferCreate: {status}");
        let p = NonNull::new(out).context("no pixel buffer")?;
        Ok(unsafe { CFRetained::from_raw(p) })
    }

    pub fn create_plain(w: u32, h: u32) -> Result<Native> {
        Ok(Native(new_buffer(w, h)?))
    }

    /// A buffer and the wgpu texture that renders straight into it.
    pub fn create_shared(gpu: &Gpu, w: u32, h: u32) -> Result<(wgpu::Texture, Native)> {
        let buf = new_buffer(w, h)?;
        let surface = CVPixelBufferGetIOSurface(Some(&buf)).context("pixel buffer has no IOSurface")?;
        let raw_device = unsafe {
            let hal = gpu.device.as_hal::<wgpu::hal::api::Metal>().context("not a Metal device")?;
            hal.raw_device().clone()
        };
        let desc = unsafe {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::BGRA8Unorm,
                w as usize,
                h as usize,
                false,
            )
        };
        desc.setUsage(MTLTextureUsage::RenderTarget | MTLTextureUsage::ShaderRead);
        let raw: Retained<ProtocolObject<dyn MTLTexture>> = raw_device
            .newTextureWithDescriptor_iosurface_plane(&desc, &surface, 0)
            .ok_or_else(|| anyhow!("Metal refused the IOSurface texture"))?;
        let extent = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
        let hal_tex = unsafe {
            wgpu::hal::metal::Device::texture_from_raw(
                raw,
                wgpu::TextureFormat::Bgra8Unorm,
                MTLTextureType::Type2D,
                1,
                1,
                wgpu::hal::CopyExtent { width: w, height: h, depth: 1 },
                None,
            )
        };
        let tex = unsafe {
            gpu.device.create_texture_from_hal::<wgpu::hal::api::Metal>(
                hal_tex,
                &wgpu::TextureDescriptor {
                    label: Some("orbiterm-gpu shared frame"),
                    size: extent,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Bgra8Unorm,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                },
                wgpu::TextureUses::UNINITIALIZED,
            )
        };
        Ok((tex, Native(buf)))
    }

    /// Copy `rows` (bgra, `stride` bytes per row) into the buffer.
    pub fn write(native: &Native, rows: &[u8], stride: usize, w: u32, h: u32) {
        let b = &native.0;
        unsafe {
            if CVPixelBufferLockBaseAddress(b, CVPixelBufferLockFlags(0)) != kCVReturnSuccess {
                return;
            }
            let base = CVPixelBufferGetBaseAddress(b) as *mut u8;
            let dst_stride = CVPixelBufferGetBytesPerRow(b);
            if !base.is_null() {
                for y in 0..h as usize {
                    let n = w as usize * 4;
                    std::ptr::copy_nonoverlapping(rows.as_ptr().add(y * stride), base.add(y * dst_stride), n);
                }
            }
            CVPixelBufferUnlockBaseAddress(b, CVPixelBufferLockFlags(0));
        }
    }
}

#[cfg(target_os = "macos")]
pub(crate) use mac::{Native, create_plain, create_shared, write};

#[cfg(not(target_os = "macos"))]
mod other {
    use super::*;
    use gpui::{Bounds, Pixels, RenderImage, Window};
    use parking_lot::Mutex;
    use std::sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    };

    /// Either a texture shared with GPUI's renderer (Windows) or plain BGRA pixels that GPUI paints as an image.
    #[derive(Clone)]
    pub struct Native(Arc<Inner>);

    struct Inner {
        w: u32,
        h: u32,
        shared: Option<Shared>,
        /// Tight BGRA rows, premultiplied.
        pixels: Mutex<Vec<u8>>,
        version: AtomicU64,
        image: Mutex<Option<(u64, Arc<RenderImage>)>>,
    }

    #[cfg(windows)]
    struct Shared {
        handle: win::Handle,
        key: u64,
    }
    #[cfg(not(windows))]
    struct Shared;

    pub fn create_plain(w: u32, h: u32) -> Result<Native> {
        Ok(Native(Arc::new(Inner {
            w,
            h,
            shared: None,
            pixels: Mutex::new(vec![0; w as usize * h as usize * 4]),
            version: AtomicU64::new(1),
            image: Mutex::new(None),
        })))
    }

    #[cfg(not(windows))]
    pub fn create_shared(_: &Gpu, _: u32, _: u32) -> Result<(wgpu::Texture, Native)> {
        anyhow::bail!("no shared textures on this system")
    }

    #[cfg(windows)]
    pub fn create_shared(gpu: &Gpu, w: u32, h: u32) -> Result<(wgpu::Texture, Native)> {
        let (tex, handle, key) = win::create(gpu, w, h)?;
        let native = Native(Arc::new(Inner {
            w,
            h,
            shared: Some(Shared { handle, key }),
            pixels: Mutex::new(Vec::new()),
            version: AtomicU64::new(1),
            image: Mutex::new(None),
        }));
        Ok((tex, native))
    }

    /// Copy `rows` (bgra, `stride` bytes per row) into a plain frame.
    pub fn write(native: &Native, rows: &[u8], stride: usize, w: u32, h: u32) {
        let mut p = native.0.pixels.lock();
        let row = w as usize * 4;
        for y in 0..h as usize {
            p[y * row..(y + 1) * row].copy_from_slice(&rows[y * stride..y * stride + row]);
        }
        drop(p);
        native.0.version.fetch_add(1, Ordering::Relaxed);
    }

    impl Native {
        /// Paint into `bounds` (see-through, premultiplied).
        pub fn paint(&self, window: &mut Window, bounds: Bounds<Pixels>) {
            let inner = &*self.0;
            #[cfg(windows)]
            if let Some(sh) = &inner.shared {
                window.paint_shared_surface(
                    bounds,
                    gpui::SharedSurface { handle: sh.handle.0, keep: self.0.clone(), key: sh.key, width: inner.w, height: inner.h },
                );
                return;
            }
            let version = inner.version.load(Ordering::Relaxed);
            let mut cache = inner.image.lock();
            if cache.as_ref().is_none_or(|(v, _)| *v != version) {
                let mut pixels = inner.pixels.lock().clone();
                // GPUI's images are not premultiplied.
                for p in pixels.chunks_exact_mut(4).filter(|p| p[3] != 0 && p[3] != 255) {
                    let a = p[3] as u32;
                    for c in &mut p[..3] {
                        *c = (*c as u32 * 255 / a).min(255) as u8;
                    }
                }
                let Some(img) = image::RgbaImage::from_raw(inner.w, inner.h, pixels) else { return };
                let render = Arc::new(RenderImage::new(smallvec::smallvec![image::Frame::new(img)]));
                if let Some((_, old)) = cache.replace((version, render)) {
                    let _ = window.drop_image(old);
                }
            }
            if let Some((_, img)) = cache.as_ref() {
                let _ = window.paint_image(bounds, bounds, Default::default(), img.clone(), 0, false);
            }
        }
    }

    #[cfg(windows)]
    mod win {
        use super::*;
        use anyhow::Context;
        use windows::Win32::Foundation::{CloseHandle, GENERIC_ALL, HANDLE};
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::*;
        use windows::core::PCWSTR;

        /// An NT handle of a shared texture, closed when dropped.
        pub struct Handle(pub isize);
        impl Drop for Handle {
            fn drop(&mut self) {
                unsafe {
                    let _ = CloseHandle(HANDLE(self.0 as *mut _));
                }
            }
        }
        // A handle value is just a number any thread may use.
        unsafe impl Send for Handle {}
        unsafe impl Sync for Handle {}

        static KEY: AtomicU64 = AtomicU64::new(1);

        /// A D3D12 texture wgpu draws into and GPUI's D3D11 device can open (simultaneous access: no barriers needed
        /// between the two, and the frame is only painted after the GPU has finished it).
        pub fn create(gpu: &Gpu, w: u32, h: u32) -> Result<(wgpu::Texture, Handle, u64)> {
            let dev = {
                let hal = unsafe { gpu.device.as_hal::<wgpu::hal::api::Dx12>() }.context("not a D3D12 device")?;
                hal.raw_device().clone()
            };
            let heap = D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                CPUPageProperty: D3D12_CPU_PAGE_PROPERTY_UNKNOWN,
                MemoryPoolPreference: D3D12_MEMORY_POOL_UNKNOWN,
                CreationNodeMask: 1,
                VisibleNodeMask: 1,
            };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Alignment: 0,
                Width: w as u64,
                Height: h,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_SIMULTANEOUS_ACCESS,
            };
            let mut resource: Option<ID3D12Resource> = None;
            unsafe {
                dev.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_SHARED, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut resource)
            }
            .context("creating the shared texture")?;
            let resource = resource.context("no shared texture")?;
            let handle = unsafe { dev.CreateSharedHandle(&resource, None, GENERIC_ALL.0, PCWSTR::null()) }
                .context("sharing the texture")?;
            let extent = wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 };
            let hal_tex = unsafe {
                wgpu::hal::dx12::Device::texture_from_raw(
                    resource,
                    wgpu::TextureFormat::Bgra8Unorm,
                    wgpu::TextureDimension::D2,
                    extent,
                    1,
                    1,
                )
            };
            let tex = unsafe {
                gpu.device.create_texture_from_hal::<wgpu::hal::api::Dx12>(
                    hal_tex,
                    &wgpu::TextureDescriptor {
                        label: Some("orbiterm-gpu shared frame"),
                        size: extent,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu::TextureFormat::Bgra8Unorm,
                        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                            | wgpu::TextureUsages::TEXTURE_BINDING
                            | wgpu::TextureUsages::COPY_SRC,
                        view_formats: &[],
                    },
                    wgpu::TextureUses::UNINITIALIZED,
                )
            };
            Ok((tex, Handle(handle.0 as isize), KEY.fetch_add(1, Ordering::Relaxed)))
        }
    }
}
#[cfg(not(target_os = "macos"))]
pub(crate) use other::{Native, create_plain, create_shared, write};
