use crate::{Gpu, share};
use anyhow::Result;
use parking_lot::Mutex;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

// One more on Windows: GPUI's D3D11 side may still be reading the previous frame when the next one is chosen.
const SLOTS: usize = if cfg!(windows) { 4 } else { 3 };

/// A swapchain of `SLOTS` shared BGRA8 premultiplied textures. Clone it freely; clones share the frames.
#[derive(Clone)]
pub struct Screen(pub(crate) Arc<ScreenInner>);

pub(crate) struct ScreenInner {
    pub gpu: Arc<Gpu>,
    state: Mutex<State>,
    wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// Size GPUI painted the picture at (device pixels), packed as w << 32 | h.
    wanted: AtomicU64,
}

struct Slot {
    tex: wgpu::Texture,
    native: share::Native,
    busy: bool,
    readback: Option<wgpu::Buffer>,
}

struct State {
    w: u32,
    h: u32,
    epoch: u64,
    slots: Vec<Slot>,
    newest: Option<usize>,
    painted: Option<usize>,
    stale: Option<share::Native>,
    copy: bool,
    warned: bool,
}

/// One frame to draw into: `view` is the render attachment (BGRA8Unorm, not sRGB, premultiplied alpha).
pub struct Frame {
    pub view: wgpu::TextureView,
    pub texture: wgpu::Texture,
    pub width: u32,
    pub height: u32,
    pub(crate) slot: usize,
    pub(crate) epoch: u64,
}

/// Pixels read back from a frame: `rgba` is straight RGBA8, rows top to bottom.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn aligned_row(w: u32) -> u32 {
    (w * 4).div_ceil(256) * 256
}

impl Screen {
    /// `width`/`height` are device pixels.
    pub fn new(gpu: &Arc<Gpu>, width: u32, height: u32) -> Result<Screen> {
        let copy = !gpu.shares || std::env::var("ORBITERM_GPU_COPY").is_ok_and(|v| v == "1");
        Ok(Screen(Arc::new(ScreenInner {
            gpu: gpu.clone(),
            state: Mutex::new(State {
                w: width.max(1),
                h: height.max(1),
                epoch: 0,
                slots: vec![],
                newest: None,
                painted: None,
                stale: None,
                copy,
                warned: false,
            }),
            wake: Mutex::new(None),
            wanted: AtomicU64::new(0),
        })))
    }
    pub fn gpu(&self) -> &Arc<Gpu> {
        &self.0.gpu
    }
    /// Resize (no-op when the size is the same). Takes effect for the next `begin()`.
    pub fn resize(&self, width: u32, height: u32) -> Result<()> {
        let (width, height) = (width.max(1), height.max(1));
        let mut s = self.0.state.lock();
        if s.w == width && s.h == height {
            return Ok(());
        }
        s.w = width;
        s.h = height;
        s.epoch += 1;
        s.drop_slots();
        Ok(())
    }
    pub fn size(&self) -> (u32, u32) {
        let s = self.0.state.lock();
        (s.w, s.h)
    }
    /// The size (device pixels) the picture was last painted at, if it was painted: resize to this.
    pub fn wanted_size(&self) -> Option<(u32, u32)> {
        let v = self.0.wanted.load(Ordering::Relaxed);
        (v != 0).then(|| ((v >> 32) as u32, v as u32))
    }
    pub(crate) fn set_wanted_size(&self, w: u32, h: u32) {
        self.0.wanted.store(((w as u64) << 32) | h as u64, Ordering::Relaxed);
    }
    /// A frame to draw into, or `None` when all are still in use by the GPU or by GPUI (skip this tick).
    pub fn begin(&self) -> Option<Frame> {
        if self.0.gpu.is_lost() {
            return None;
        }
        let mut s = self.0.state.lock();
        if s.slots.is_empty() {
            self.0.make_slots(&mut s);
            if s.slots.is_empty() {
                return None;
            }
        }
        let (newest, painted) = (s.newest, s.painted);
        let i = (0..s.slots.len()).find(|&i| !s.slots[i].busy && Some(i) != newest && Some(i) != painted)?;
        s.slots[i].busy = true;
        let tex = s.slots[i].tex.clone();
        Some(Frame {
            view: tex.create_view(&wgpu::TextureViewDescriptor::default()),
            texture: tex,
            width: s.w,
            height: s.h,
            slot: i,
            epoch: s.epoch,
        })
    }
    /// Give a frame back without drawing it (the picture was not whole).
    pub fn cancel(&self, frame: Frame) {
        let mut s = self.0.state.lock();
        if s.epoch == frame.epoch {
            if let Some(slot) = s.slots.get_mut(frame.slot) {
                slot.busy = false;
            }
        }
    }
    /// Submit `encoder`; when the GPU is done this frame is the newest one and the wake callback fires.
    pub fn finish(&self, frame: Frame, mut encoder: wgpu::CommandEncoder) {
        let inner = self.0.clone();
        let (slot, epoch) = (frame.slot, frame.epoch);
        let readback = {
            let s = inner.state.lock();
            if s.epoch != epoch {
                return;
            }
            if s.copy { s.slots[slot].readback.clone() } else { None }
        };
        if let Some(buf) = &readback {
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &frame.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: buf,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(aligned_row(frame.width)),
                        rows_per_image: Some(frame.height),
                    },
                },
                wgpu::Extent3d { width: frame.width, height: frame.height, depth_or_array_layers: 1 },
            );
        }
        inner.gpu.queue.submit([encoder.finish()]);
        let done = inner.clone();
        inner.gpu.queue.on_submitted_work_done(move || done.complete(slot, epoch));
        inner.gpu.kick();
    }
    /// Called (from any thread) each time a new frame becomes the newest one.
    pub fn on_frame(&self, wake: impl Fn() + Send + Sync + 'static) {
        *self.0.wake.lock() = Some(Arc::new(wake));
    }
    /// Re-render the GPUI view `cx` is for each time a new frame arrives. Call once.
    pub fn notify_view<V: 'static>(&self, cx: &mut gpui::Context<V>) {
        let (tx, rx) = async_channel::bounded::<()>(1);
        self.on_frame(move || {
            let _ = tx.try_send(());
        });
        cx.spawn(async move |this, cx| {
            while rx.recv().await.is_ok() {
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        })
        .detach();
    }
    /// The newest frame's pixels (slow: waits for the GPU; for looking at it).
    pub fn read(&self) -> Option<Pixels> {
        let (tex, w, h) = {
            let s = self.0.state.lock();
            (s.slots.get(s.newest?)?.tex.clone(), s.w, s.h)
        };
        let gpu = &self.0.gpu;
        let stride = aligned_row(w);
        let buf = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("orbiterm-gpu read"),
            size: stride as u64 * h as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(stride), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        gpu.queue.submit([enc.finish()]);
        buf.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = buf.slice(..).get_mapped_range().ok()?;
        let mut rgba = Vec::with_capacity(w as usize * h as usize * 4);
        for y in 0..h as usize {
            let row = &data[y * stride as usize..y * stride as usize + w as usize * 4];
            for p in row.chunks_exact(4) {
                rgba.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
            }
        }
        drop(data);
        buf.unmap();
        Some(Pixels { width: w, height: h, rgba })
    }
    /// Gives the frames' memory back while nobody sees them; `begin()` makes them again. The newest one stays, to be
    /// painted until then.
    pub fn release(&self) {
        let mut s = self.0.state.lock();
        if !s.slots.is_empty() {
            s.epoch += 1;
            s.drop_slots();
            self.0.gpu.cleanup_soon();
        }
    }
    /// What GPUI should paint now: the newest frame (kept from being rewritten until a newer one was painted).
    pub(crate) fn acquire_for_paint(&self) -> Option<share::Native> {
        let mut s = self.0.state.lock();
        if let Some(n) = s.newest {
            s.painted = Some(n);
            return Some(s.slots[n].native.clone());
        }
        s.stale.clone()
    }
}

impl State {
    /// The newest one is still painted until there is another.
    fn drop_slots(&mut self) {
        if let Some(n) = self.newest.take() {
            self.stale = Some(self.slots[n].native.clone());
        }
        self.painted = None;
        self.slots.clear();
    }
}

impl Drop for ScreenInner {
    fn drop(&mut self) {
        self.gpu.cleanup_soon();
    }
}

impl ScreenInner {
    fn make_slots(&self, s: &mut State) {
        for _ in 0..SLOTS {
            match self.make_slot(s) {
                Ok(slot) => s.slots.push(slot),
                Err(e) => {
                    tracing::error!("orbiterm-gpu: cannot make a frame: {e:#}");
                    s.slots.clear();
                    return;
                }
            }
        }
    }

    fn make_slot(&self, s: &mut State) -> Result<Slot> {
        let (w, h) = (s.w, s.h);
        if !s.copy {
            match share::create_shared(&self.gpu, w, h) {
                Ok((tex, native)) => return Ok(Slot { tex, native, busy: false, readback: None }),
                Err(e) => {
                    s.copy = true;
                    if !s.warned {
                        s.warned = true;
                        tracing::warn!("orbiterm-gpu: sharing frames with GPUI failed ({e:#}); copying through the CPU");
                    }
                }
            }
        } else if !s.warned {
            s.warned = true;
            tracing::warn!("orbiterm-gpu: copying frames through the CPU");
        }
        let tex = self.gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("orbiterm-gpu frame"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bgra8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let readback = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("orbiterm-gpu frame readback"),
            size: aligned_row(w) as u64 * h as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(Slot { tex, native: share::create_plain(w, h)?, busy: false, readback: Some(readback) })
    }

    /// The GPU finished the slot's frame (runs on the thread that waits for the GPU).
    fn complete(self: &Arc<Self>, slot: usize, epoch: u64) {
        let readback = {
            let s = self.state.lock();
            if s.epoch != epoch {
                return;
            }
            if s.copy { s.slots[slot].readback.clone() } else { None }
        };
        match readback {
            None => self.publish(slot, epoch),
            Some(buf) => {
                let me = self.clone();
                let b2 = buf.clone();
                buf.slice(..).map_async(wgpu::MapMode::Read, move |res| {
                    if res.is_ok() {
                        let (native, w, h) = {
                            let s = me.state.lock();
                            if s.epoch != epoch {
                                return;
                            }
                            (s.slots[slot].native.clone(), s.w, s.h)
                        };
                        if let Ok(data) = b2.slice(..).get_mapped_range() {
                            share::write(&native, &data, aligned_row(w) as usize, w, h);
                        }
                        b2.unmap();
                    }
                    me.publish(slot, epoch);
                });
                self.gpu.kick();
            }
        }
    }

    fn publish(&self, slot: usize, epoch: u64) {
        {
            let mut s = self.state.lock();
            if s.epoch != epoch {
                return;
            }
            if let Some(old) = s.newest.replace(slot) {
                s.slots[old].busy = false;
            }
            s.stale = None;
        }
        let wake = self.wake.lock().clone();
        if let Some(w) = wake {
            w();
        }
    }
}
