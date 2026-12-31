//! The scene kit. Resources (geometry, texture, material, environment) are cheap-to-clone handles that upload to the
//! GPU the first time the [`Renderer`] draws them and again when their `version` moves.

mod cells;
mod color;
mod frame;
mod geometry;
mod light;
mod material;
mod node;
mod post;
mod primitives;
mod renderer;
mod target;
mod texture;
mod env;
mod dfg;
mod util;

pub use cells::{CellKind, Cells, OVER_CELLS};
pub use color::Color;
pub use env::Environment;
pub use geometry::{Attribute, Geometry, MorphTarget, Topology};
pub use light::{Light, LightKind};
pub use material::{
    Blending, BlendFactor, CustomShader, Material, MaterialData, MaterialKind, Side, TextureSlot, ToneMapping,
};
pub use node::{Drawable, Fog, Instances, Node, NodeId, NodeKind, Scene, Skeleton, SpriteData};
pub use post::{Bloom, Composer};
pub use primitives::*;
pub use renderer::{Renderer, Settings};
pub use target::RenderTarget;
pub use texture::{Filter, TexFormat, Texture, TextureOptions, Wrap};
