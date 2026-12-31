//! Flames for cards, drawn as the pages' `fire.js` draws them: one fragment shader of flame tongues rising from the foot of a
//! box, a darker layer behind and a brighter one in front, with embers. The graphics card runs it (`shader.wgsl`) into a texture
//! GPUI shows without a copy; where there is no card the processor draws one still picture with the same maths ([`maths`]).
//!
//! A [`flame`] stands behind a card's text: add it to the card first, as an absolute child.

mod burn;
mod gpu;
pub mod maths;

pub use burn::{Flame, flame};

type Rgb = [f32; 3];

/// fire.js `LOOKS`: the colours of the back tongues' edge and inside, the front ones', the hot line along the foot and the
/// embers; how much taller than the reach asked the tongues rise; the share of cells with an ember.
pub struct Look {
    pub pal: [Rgb; 6],
    pub tall: f32,
    pub embers: f32,
}

/// The day's top fifth: red-orange behind, yellow-white in front.
pub const ORANGE: Look = Look { pal: [[0.92, 0.14, 0.0], [1.0, 0.47, 0.02], [1.0, 0.64, 0.06], [1.0, 0.96, 0.74], [1.0, 0.82, 0.4], [1.0, 0.85, 0.45]], tall: 1.0, embers: 0.12 };
/// The hottest flame (five fire days in a week): blue behind, white-blue in front, taller, with more embers.
pub const BLUE: Look = Look { pal: [[0.16, 0.48, 1.0], [0.42, 0.72, 1.0], [0.66, 0.86, 1.0], [0.95, 0.98, 1.0], [0.78, 0.9, 1.0], [0.82, 0.93, 1.0]], tall: 1.45, embers: 0.22 };

pub fn look(hot: bool) -> &'static Look {
    if hot { &BLUE } else { &ORANGE }
}

/// How the page lays a flame's canvas out: its opacity, a mask that fades its top (`linear-gradient(180deg, transparent 0, #000
/// at the given share of the height)`, 0 for none), its rounded corners in canvas pixels and the gap between the character cells
/// it burns in (0: it is whole), a sixth of a cell's width and an eighth of its height.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Dress {
    pub opacity: f32,
    pub mask: f32,
    pub radius: f32,
    pub gap: f32,
}
