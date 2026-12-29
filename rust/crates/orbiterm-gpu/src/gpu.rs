use anyhow::{Context, Result, anyhow};
use parking_lot::Mutex;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

/// The one wgpu device and queue of the process. Hold it as `Arc<Gpu>`; it is dropped with its last user.
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub adapter: wgpu::AdapterInfo,
    /// The processor draws: there is no graphics card (a virtual machine, a remote desktop), or none that works.
    pub software: bool,
    /// GPUI can open textures of this device.
    pub(crate) shares: bool,
    pub(crate) lost: Arc<AtomicBool>,
    /// Unique per device: resources remember which device made their GPU side.
    pub id: u64,
    /// Wakes the thread that waits for the GPU so that `on_submitted_work_done` callbacks run.
    kick: mpsc::Sender<bool>,
    jobs: Arc<Jobs>,
}

/// Shader and pipeline compilations running on other threads (on DX12 a compile blocks for seconds).
struct Jobs {
    pending: std::sync::atomic::AtomicUsize,
    wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// Debug builds only: `ORBITERM_GPU_SLOW_COMPILE_MS` makes every background job wait that long first, to see that
/// nothing on the UI thread depends on them.
fn debug_delay() {
    if cfg!(debug_assertions) {
        if let Some(ms) = std::env::var("ORBITERM_GPU_SLOW_COMPILE_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    }
}

/// Run `f` on another thread and wait for it without blocking this one (for making a `Renderer`, an environment, ...).
pub async fn background<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = async_channel::bounded(1);
    let spawned = std::thread::Builder::new().name("orbiterm-gpu-work".into()).spawn(move || {
        debug_delay();
        let _ = tx.send_blocking(f());
    });
    if spawned.is_err() {
        panic!("cannot start a thread");
    }
    rx.recv().await.expect("background work ended without a result")
}

static SHARED: Mutex<Weak<Gpu>> = Mutex::new(Weak::new());

impl Gpu {
    /// The shared device, made on first use. Without a graphics card the processor draws ([`Gpu::software`]); an error to
    /// show only when that fails too.
    pub fn get() -> Result<Arc<Gpu>> {
        let mut slot = SHARED.lock();
        if let Some(gpu) = slot.upgrade() {
            if !gpu.is_lost() {
                return Ok(gpu);
            }
        }
        let gpu = Arc::new(Self::create()?);
        *slot = Arc::downgrade(&gpu);
        Ok(gpu)
    }

    /// Same as `get()`, made on another thread: finding the adapter takes 100 to 500 ms on Windows.
    pub async fn get_async() -> Result<Arc<Gpu>> {
        background(Gpu::get).await
    }

    /// How many shaders/pipelines are being compiled on other threads.
    pub fn pending_compiles(&self) -> usize {
        self.jobs.pending.load(Ordering::Relaxed)
    }

    /// `f` runs (on a compile thread) each time one compilation ended: ask for a redraw from it. There is one `f`: a second
    /// takes the first one's place.
    pub fn on_compiled(&self, f: impl Fn() + Send + Sync + 'static) {
        *self.jobs.wake.lock() = Some(Arc::new(f));
    }

    /// Run `work` on its own thread, then `done` with its result there.
    pub(crate) fn compile<T: Send + 'static>(&self, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(T) + Send + 'static) {
        let jobs = self.jobs.clone();
        jobs.pending.fetch_add(1, Ordering::Relaxed);
        let j2 = jobs.clone();
        let spawned = std::thread::Builder::new().name("orbiterm-gpu-compile".into()).spawn(move || {
            debug_delay();
            let v = work();
            done(v);
            j2.pending.fetch_sub(1, Ordering::Relaxed);
            let wake = j2.wake.lock().clone();
            if let Some(w) = wake {
                w();
            }
        });
        if spawned.is_err() {
            jobs.pending.fetch_sub(1, Ordering::Relaxed);
            tracing::error!("orbiterm-gpu: cannot start a compile thread");
        }
    }

    /// True once the device was lost: make the scene again with a new `Gpu::get()`.
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// Have callbacks of finished work run (a thread waits for the GPU; nothing runs while it is idle).
    pub(crate) fn kick(&self) {
        let _ = self.kick.send(false);
    }

    /// Have the device free what was dropped lately (textures, targets): wgpu only does that when it is polled. Runs a
    /// moment later, on the waiting thread, so that what the caller is dropping right now is gone by then.
    pub fn cleanup_soon(&self) {
        let _ = self.kick.send(true);
    }

    fn create() -> Result<Gpu> {
        #[allow(unused_mut)]
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        // Frames are shared with GPUI as D3D resources, which only the D3D12 backend can make.
        #[cfg(windows)]
        {
            desc.backends = wgpu::Backends::DX12;
        }
        // WGPU_BACKEND (as wgpu reads it) can limit the backends, which also lets a "no graphics" computer be tried.
        desc.backends = wgpu::Backends::from_env().unwrap_or(desc.backends);
        let instance = wgpu::Instance::new(desc);
        #[cfg(windows)]
        let like_gpui = win::adapter_like_gpui(&instance);
        #[cfg(not(windows))]
        let like_gpui: Option<wgpu::Adapter> = None;
        // GPUI opens textures of its own adapter only. Of the software one it may not: those are copied, as they are in
        // ordinary memory anyway.
        let same = cfg!(not(windows)) || like_gpui.is_some();
        let ask = |software| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: software,
                ..Default::default()
            }))
            .map_err(|e| anyhow!("no usable graphics adapter: {e}"))
        };
        let card = like_gpui.map_or_else(|| ask(false), Ok).and_then(open);
        let (info, device, queue) = card.or_else(|e| {
            tracing::warn!("orbiterm-gpu: {e:#}; trying the software adapter");
            ask(true).and_then(open).map_err(|_| e)
        })?;
        let software = info.device_type == wgpu::DeviceType::Cpu;
        let lost = Arc::new(AtomicBool::new(false));
        {
            let lost = lost.clone();
            device.set_device_lost_callback(move |reason, msg| {
                if !matches!(reason, wgpu::DeviceLostReason::Destroyed) {
                    tracing::warn!("graphics device lost: {reason:?} {msg}");
                }
                lost.store(true, Ordering::Relaxed);
            });
        }
        device.on_uncaptured_error(Arc::new(|e| tracing::error!("wgpu: {e}")));
        let (kick, rx) = mpsc::channel::<bool>();
        {
            let device = device.clone();
            std::thread::Builder::new()
                .name("orbiterm-gpu-wait".into())
                .spawn(move || {
                    while let Ok(mut cleanup) = rx.recv() {
                        while let Ok(c) = rx.try_recv() {
                            cleanup |= c;
                        }
                        let _ = device.poll(wgpu::PollType::wait_indefinitely());
                        if cleanup {
                            std::thread::sleep(std::time::Duration::from_millis(150));
                            let _ = device.poll(wgpu::PollType::wait_indefinitely());
                        }
                    }
                })
                .ok();
        }
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Ok(Gpu {
            device,
            queue,
            adapter: info,
            software,
            shares: same && !software,
            lost,
            kick,
            jobs: Arc::new(Jobs { pending: Default::default(), wake: Mutex::new(None) }),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
        })
    }
}

fn open(adapter: wgpu::Adapter) -> Result<(wgpu::AdapterInfo, wgpu::Device, wgpu::Queue)> {
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("orbiterm-gpu"),
        required_features: adapter.features() & wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES,
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .context("creating the graphics device")?;
    Ok((adapter.get_info(), device, queue))
}

#[cfg(windows)]
mod win {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};

    /// The adapter GPUI's own D3D11 device runs on (a laptop with two graphics cards must use one for both, or the
    /// shared textures cannot be opened). GPUI says which it took; before its first window, ask DXGI the way GPUI does.
    pub fn adapter_like_gpui(instance: &wgpu::Instance) -> Option<wgpu::Adapter> {
        let mut luid = gpui::RENDERER_ADAPTER_LUID.load(std::sync::atomic::Ordering::Relaxed);
        if luid == 0 {
            let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1() }.ok()?;
            let first = unsafe { factory.EnumAdapters1(0) }.ok()?;
            let d = unsafe { first.GetDesc1() }.ok()?;
            luid = ((d.AdapterLuid.HighPart as u32 as u64) << 32) | d.AdapterLuid.LowPart as u64;
        }
        let list = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12));
        let found = list.into_iter().find(|a| {
            let Some(hal) = (unsafe { a.as_hal::<wgpu::hal::api::Dx12>() }) else { return false };
            let Ok(d) = (unsafe { hal.raw_adapter().GetDesc() }) else { return false };
            (((d.AdapterLuid.HighPart as u32 as u64) << 32) | d.AdapterLuid.LowPart as u64) == luid
        });
        if found.is_none() {
            tracing::warn!("orbiterm-gpu: the adapter of the window renderer was not found, using the default one");
        }
        found
    }
}
