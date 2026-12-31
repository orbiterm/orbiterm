//! What one `render` gives its shaders (`prelude.wgsl`): camera, lights, objects and matrices, all in one buffer.
use super::ToneMapping;
use crate::Gpu;
use bytemuck::{Pod, Zeroable};
use glam::Mat4;
use std::sync::Arc;

/// Objects are bound with a dynamic offset, which has to be a multiple of this.
pub(super) const ALIGN: usize = 256;
/// So many renders' buffers are kept.
const KEPT: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct GlobalsU {
    pub view: [f32; 16],
    pub proj: [f32; 16],
    pub view_proj: [f32; 16],
    pub inv_view: [f32; 16],
    pub camera_pos: [f32; 4],
    pub viewport: [f32; 2],
    pub time: f32,
    pub exposure: f32,
    pub fog_color: [f32; 4],
    pub fog_range: [f32; 4],
    pub tone: u32,
    pub srgb_out: u32,
    pub ortho: u32,
    pub pixel_ratio: f32,
}

impl GlobalsU {
    /// Only the output colour fields set (for the post chain).
    pub fn output(tone: ToneMapping, exposure: f32, srgb: bool) -> GlobalsU {
        GlobalsU { tone: tone_id(tone), exposure, srgb_out: srgb as u32, ..Zeroable::zeroed() }
    }
}

pub(super) fn tone_id(t: ToneMapping) -> u32 {
    match t {
        ToneMapping::None => 0,
        ToneMapping::Linear => 1,
        ToneMapping::Reinhard => 2,
        ToneMapping::Neutral => 3,
        ToneMapping::Aces => 4,
        ToneMapping::AgX => 5,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct LightsU {
    pub ambient: [f32; 4],
    pub counts: [u32; 4],
    pub dirs: [[f32; 8]; 8],
    pub points: [[f32; 8]; 16],
    pub spots: [[f32; 16]; 8],
    pub hemis: [[f32; 12]; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(super) struct ObjectU {
    pub model: [f32; 16],
    pub normal: [f32; 16],
    pub color: [f32; 4],
    pub flags: u32,
    pub inst_base: u32,
    pub joint_base: u32,
    pub col_base: u32,
}

pub(super) fn pad(v: &mut Vec<u8>) {
    v.resize(v.len().next_multiple_of(ALIGN), 0);
}

const LIGHTS_AT: usize = size_of::<GlobalsU>().next_multiple_of(ALIGN);
const MATRICES_AT: usize = (LIGHTS_AT + size_of::<LightsU>()).next_multiple_of(ALIGN);

struct Slot {
    buffer: wgpu::Buffer,
    /// How many matrices, and how many bytes of objects behind them, there is room for.
    room: (usize, usize),
    g0: wgpu::BindGroup,
    g2: wgpu::BindGroup,
    /// Shared with the encoder until the GPU is done (or the encoder is dropped).
    used: Arc<()>,
}

/// The buffers of the last renders, used again when the GPU is done with them.
pub(super) struct FrameData {
    gpu: Arc<Gpu>,
    g0: wgpu::BindGroupLayout,
    g2: wgpu::BindGroupLayout,
    dfg: (wgpu::TextureView, wgpu::Sampler),
    slots: Vec<Slot>,
    bytes: Vec<u8>,
}

impl FrameData {
    pub fn new(gpu: Arc<Gpu>, g0: wgpu::BindGroupLayout, g2: wgpu::BindGroupLayout, dfg: (wgpu::TextureView, wgpu::Sampler)) -> FrameData {
        FrameData { gpu, g0, g2, dfg, slots: Vec::new(), bytes: Vec::new() }
    }

    fn slot(&self, room: (usize, usize)) -> Slot {
        let objects_at = MATRICES_AT + room.0 * size_of::<Mat4>();
        let d = &self.gpu.device;
        let buffer = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("frame"),
            size: (objects_at + room.1) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let part = |binding, at: usize, size: usize| wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &buffer, offset: at as u64, size: wgpu::BufferSize::new(size as u64) }),
        };
        let g0 = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("g0"),
            layout: &self.g0,
            entries: &[
                part(0, 0, size_of::<GlobalsU>()),
                part(1, LIGHTS_AT, size_of::<LightsU>()),
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.dfg.0) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.dfg.1) },
            ],
        });
        let g2 = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("g2"),
            layout: &self.g2,
            entries: &[part(0, objects_at, size_of::<ObjectU>()), part(1, MATRICES_AT, room.0 * size_of::<Mat4>())],
        });
        Slot { buffer, room, g0, g2, used: Arc::new(()) }
    }

    /// Hands one render's data to the GPU; the bind groups 0 and 2 `encoder` draws with. One buffer for each: an encoder
    /// may draw several scenes, and all that is written arrives before any of them is drawn.
    pub fn put(&mut self, encoder: &wgpu::CommandEncoder, globals: &GlobalsU, lights: &LightsU, matrices: &[Mat4], objects: &[u8]) -> (wgpu::BindGroup, wgpu::BindGroup) {
        let need = (matrices.len().max(16), objects.len().max(16 * ALIGN));
        let i = self.slots.iter().position(|s| Arc::strong_count(&s.used) == 1).unwrap_or_else(|| {
            if self.slots.len() == KEPT {
                self.slots.remove(0);
            }
            self.slots.push(self.slot((need.0.next_power_of_two(), need.1.next_power_of_two())));
            self.slots.len() - 1
        });
        let room = self.slots[i].room;
        if room.0 < need.0 || room.1 < need.1 {
            self.slots[i] = self.slot((room.0.max(need.0.next_power_of_two()), room.1.max(need.1.next_power_of_two())));
        }
        let slot = &self.slots[i];
        let bytes = &mut self.bytes;
        bytes.clear();
        bytes.extend_from_slice(bytemuck::bytes_of(globals));
        bytes.resize(LIGHTS_AT, 0);
        bytes.extend_from_slice(bytemuck::bytes_of(lights));
        bytes.resize(MATRICES_AT, 0);
        bytes.extend_from_slice(bytemuck::cast_slice(matrices));
        bytes.resize(MATRICES_AT + slot.room.0 * size_of::<Mat4>(), 0);
        bytes.extend_from_slice(objects);
        self.gpu.queue.write_buffer(&slot.buffer, 0, bytes);
        let used = slot.used.clone();
        encoder.on_submitted_work_done(move || drop(used));
        (slot.g0.clone(), slot.g2.clone())
    }
}
