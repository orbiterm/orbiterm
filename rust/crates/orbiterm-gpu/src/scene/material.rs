use super::{Color, Environment, Texture, Topology};
use glam::Vec2;
use parking_lot::{RwLock, RwLockReadGuard, RwLockWriteGuard};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Front,
    Back,
    Double,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BlendFactor {
    Zero,
    One,
    SrcAlpha,
    OneMinusSrcAlpha,
    SrcColor,
    OneMinusSrcColor,
    DstColor,
    DstAlpha,
    OneMinusDstAlpha,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Blending {
    None,
    /// three's NormalBlending (src alpha, one minus src alpha; alpha: one, one minus src alpha).
    Normal,
    /// three's AdditiveBlending (src alpha, one).
    Additive,
    Multiply,
    /// CustomBlending with AddEquation: (src rgb, dst rgb, src alpha, dst alpha).
    Custom(BlendFactor, BlendFactor, BlendFactor, BlendFactor),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ToneMapping {
    #[default]
    None,
    Linear,
    Reinhard,
    Neutral,
    Aces,
    AgX,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialKind {
    /// Unlit colour * map.
    Basic,
    Standard,
    /// Standard + clearcoat, sheen, specular, ior.
    Physical,
    Sprite,
    /// Points drawn as squares of `size`, round or from `map`.
    Points,
    /// 1 px lines.
    Line,
    /// Writes depth only (an occluder).
    DepthOnly,
    /// A WGSL material of the scene's own.
    Custom,
}

/// A colour/data map and the uv transform of three (`offset`, `repeat`, `rotation`), per slot.
#[derive(Clone)]
pub struct TextureSlot {
    pub texture: Texture,
    /// Which uv set (0 or 1).
    pub uv_set: u8,
    pub offset: Vec2,
    pub repeat: Vec2,
}

impl From<Texture> for TextureSlot {
    fn from(texture: Texture) -> Self {
        TextureSlot { texture, uv_set: 0, offset: Vec2::ZERO, repeat: Vec2::ONE }
    }
}

/// WGSL of a custom material. The kit prepends (see `scene/prelude.wgsl`, `scene/env.wgsl` and the README) group 0 `G` (camera, time,
/// viewport, tone mapping) and group 2 `O` (model matrices, instance data); your source declares group 1: binding 0 is a
/// uniform block `U` with the bytes from `MaterialData::uniforms`, then for each texture i: binding `1 + 2i` a
/// `texture_2d<f32>` and `2 + 2i` its sampler. Entry points `vs_main` and `fs_main`; vertex inputs at the locations
/// of `attributes` in order.
#[derive(Clone)]
pub struct CustomShader {
    pub wgsl: Arc<str>,
    /// (attribute name, components) in location order.
    pub attributes: Vec<(String, u32)>,
    /// Target topology; `Points` draws squares through `point_corner()`.
    pub topology: Topology,
}

pub struct MaterialData {
    pub kind: MaterialKind,
    pub color: Color,
    pub opacity: f32,
    pub transparent: bool,
    pub map: Option<TextureSlot>,
    pub alpha_map: Option<TextureSlot>,
    pub vertex_colors: bool,
    pub emissive: Color,
    pub emissive_intensity: f32,
    pub emissive_map: Option<TextureSlot>,
    pub roughness: f32,
    pub metalness: f32,
    pub roughness_map: Option<TextureSlot>,
    pub metalness_map: Option<TextureSlot>,
    pub normal_map: Option<TextureSlot>,
    pub normal_scale: Vec2,
    pub ao_map: Option<TextureSlot>,
    pub ao_intensity: f32,
    pub env_map: Option<Environment>,
    pub env_map_intensity: f32,
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub ior: f32,
    pub specular_intensity: f32,
    pub specular_color: Color,
    pub sheen: f32,
    pub sheen_color: Color,
    pub sheen_roughness: f32,
    pub side: Side,
    pub blending: Blending,
    pub depth_test: bool,
    pub depth_write: bool,
    /// false: draws nothing visible, only depth (three's `colorWrite`).
    pub color_write: bool,
    pub alpha_test: f32,
    pub flat_shading: bool,
    pub fog: bool,
    pub tone_mapped: bool,
    /// Points: pixel size (world size with `size_attenuation`). Sprite: world size is the node scale.
    pub size: f32,
    pub size_attenuation: bool,
    /// Sprite: roll in radians.
    pub rotation: f32,
    /// Sprite: anchor, (0.5, 0.5) is the middle.
    pub center: Vec2,
    pub custom: Option<CustomShader>,
    /// Bytes of the custom uniform block `U`.
    pub uniforms: Vec<u8>,
    /// Textures of a custom material, in binding order.
    pub textures: Vec<TextureSlot>,
    pub version: u64,
    pub(crate) gpu: Option<super::renderer::GpuMaterial>,
}

impl MaterialData {
    pub fn new(kind: MaterialKind) -> Self {
        Self {
            kind,
            color: Color::WHITE,
            opacity: 1.0,
            transparent: false,
            map: None,
            alpha_map: None,
            vertex_colors: false,
            emissive: Color::BLACK,
            emissive_intensity: 1.0,
            emissive_map: None,
            roughness: 1.0,
            metalness: 0.0,
            roughness_map: None,
            metalness_map: None,
            normal_map: None,
            normal_scale: Vec2::ONE,
            ao_map: None,
            ao_intensity: 1.0,
            env_map: None,
            env_map_intensity: 1.0,
            clearcoat: 0.0,
            clearcoat_roughness: 0.0,
            ior: 1.5,
            specular_intensity: 1.0,
            specular_color: Color::WHITE,
            sheen: 0.0,
            sheen_color: Color::BLACK,
            sheen_roughness: 1.0,
            side: Side::Front,
            blending: Blending::Normal,
            depth_test: true,
            depth_write: true,
            color_write: true,
            alpha_test: 0.0,
            flat_shading: false,
            fog: true,
            tone_mapped: true,
            size: 1.0,
            size_attenuation: true,
            rotation: 0.0,
            center: Vec2::splat(0.5),
            custom: None,
            uniforms: Vec::new(),
            textures: Vec::new(),
            version: 1,
            gpu: None,
        }
    }
}

/// A material handle: clone to share, `write()` to change (bumps the version when the guard drops is NOT automatic: call
/// `touch()` after changing a map, a texture slot or the shader; plain numbers and colours are read every draw).
#[derive(Clone)]
pub struct Material(pub(crate) Arc<RwLock<MaterialData>>);

impl Material {
    pub fn new(data: MaterialData) -> Material {
        Material(Arc::new(RwLock::new(data)))
    }
    pub fn basic(color: Color) -> Material {
        let mut d = MaterialData::new(MaterialKind::Basic);
        d.color = color;
        Self::new(d)
    }
    pub fn standard(color: Color, roughness: f32, metalness: f32) -> Material {
        let mut d = MaterialData::new(MaterialKind::Standard);
        d.color = color;
        d.roughness = roughness;
        d.metalness = metalness;
        Self::new(d)
    }
    pub fn physical(color: Color, roughness: f32, metalness: f32) -> Material {
        let mut d = MaterialData::new(MaterialKind::Physical);
        d.color = color;
        d.roughness = roughness;
        d.metalness = metalness;
        Self::new(d)
    }
    pub fn sprite(map: Texture) -> Material {
        let mut d = MaterialData::new(MaterialKind::Sprite);
        d.map = Some(map.into());
        Self::new(d)
    }
    pub fn points(color: Color, size: f32) -> Material {
        let mut d = MaterialData::new(MaterialKind::Points);
        d.color = color;
        d.size = size;
        Self::new(d)
    }
    pub fn line(color: Color) -> Material {
        let mut d = MaterialData::new(MaterialKind::Line);
        d.color = color;
        Self::new(d)
    }
    pub fn depth_only() -> Material {
        let mut d = MaterialData::new(MaterialKind::DepthOnly);
        d.blending = Blending::None;
        d.color_write = false;
        Self::new(d)
    }
    pub fn custom(shader: CustomShader) -> Material {
        let mut d = MaterialData::new(MaterialKind::Custom);
        d.custom = Some(shader);
        Self::new(d)
    }
    pub fn read(&self) -> RwLockReadGuard<'_, MaterialData> {
        self.0.read()
    }
    pub fn write(&self) -> RwLockWriteGuard<'_, MaterialData> {
        self.0.write()
    }
    /// Tell the renderer that maps, the shader or flags that change the pipeline changed.
    pub fn touch(&self) {
        self.0.write().version += 1;
    }
    /// Set the bytes of a custom material's uniform block.
    pub fn set_uniforms<T: bytemuck::Pod>(&self, value: &T) {
        let mut d = self.0.write();
        d.uniforms.clear();
        d.uniforms.extend_from_slice(bytemuck::bytes_of(value));
    }
}
