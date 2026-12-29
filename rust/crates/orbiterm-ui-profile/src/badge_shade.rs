//! What lies behind a badge on a page: css `drop-shadow`s of its shape, made once out of its picture.

use crate::badge_reveal::{Field, Made, layer, over};
use gpui::*;
use orbiterm_ui_moments::words::Pose;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// css `drop-shadow(0 down soft color)`, in css pixels.
#[derive(Clone, Copy)]
pub(crate) struct Shade {
    pub down: f32,
    pub soft: f32,
    pub color: Hsla,
}

type Kept = HashMap<(ImageId, Vec<u32>), Option<Made>>;

thread_local!(static KEPT: RefCell<Kept> = RefCell::default());

/// The `shades` of `picture`, which stands `side` css pixels wide; as css does it, each one is also that of those before it.
/// It takes the badge's room and stands out of it.
pub(crate) fn behind(picture: &Arc<RenderImage>, side: f32, shades: &[Shade]) -> Option<Div> {
    let first = shades.first()?;
    let key = [side].into_iter().chain(shades.iter().flat_map(|s| [s.down, s.soft, s.color.h, s.color.s, s.color.l, s.color.a])).map(f32::to_bits).collect();
    let finest = shades.iter().fold(first.soft, |a, s| a.min(s.soft));
    let reach = 3.0 * shades.iter().map(|s| s.soft * s.soft).sum::<f32>().sqrt() + shades.iter().map(|s| s.down).sum::<f32>();
    let made = KEPT.with_borrow_mut(|kept| {
        if kept.len() > 200 {
            kept.clear();
        }
        kept.entry((picture.id, key)).or_insert_with(|| make(Field::new(picture, picture.size(0).width.0 as f32 / side, finest, reach)?, picture, shades)).clone()
    });
    layer(made, Pose::default(), 1.0, true)
}

fn make(field: Field, picture: &RenderImage, shades: &[Shade]) -> Option<Made> {
    // Blue, green and red as strong as they are seen, and how much is there.
    let mut under = vec![[0f32; 4]; field.shape.len()];
    for shade in shades {
        let c = Rgba::from(shade.color);
        let there: Vec<f32> = under.iter().map(|u| u[3]).collect();
        let shadow = field.shadow(&over(&field.shape, &there), shade.down, shade.soft, c.a);
        for (u, s) in under.iter_mut().zip(shadow) {
            let s = s * (1.0 - u[3]);
            *u = [u[0] + c.b * s, u[1] + c.g * s, u[2] + c.r * s, u[3] + s];
        }
    }
    let pixels = under.iter().flat_map(|[b, g, r, a]| [b / a.max(0.0001), g / a.max(0.0001), r / a.max(0.0001), *a].map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)).collect();
    field.picture(picture, pixels)
}
