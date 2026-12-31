//! ORBITERM: borders that are not one line round the box: `Styled::rim`.

use crate::{Bounds, Hsla, Pixels, Window, fill, point, px, size};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How a box with [`crate::Styled::rim`] is framed. It takes no room, as a border does, and is a pixel wide whatever the border's
/// own width is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub enum Rim {
    /// `[ ]` in the box's own text colour: its two sides, with arms this long.
    Brackets(Pixels),
    /// A line round it in its own text colour, this strong.
    Own(f32),
    /// A line over it and one under it, in the border's colour.
    OverUnder,
    /// Two lines round it with a gap of their width, in the border's colour (css `double`).
    Double,
}

impl Rim {
    /// `ink`: the box's text colour, `line`: its border's.
    pub(crate) fn paint(self, b: Bounds<Pixels>, ink: Hsla, line: Option<Hsla>, window: &mut Window) {
        let one = px((window.scale_factor()).round().max(1.0) / window.scale_factor());
        let line = line.unwrap_or(ink);
        let mut put = |x: Pixels, y: Pixels, w: Pixels, h: Pixels, color: Hsla| {
            if w > px(0.0) && h > px(0.0) && !color.is_transparent() {
                window.paint_quad(fill(Bounds::new(point(b.left() + x, b.top() + y), size(w, h)), color));
            }
        };
        let (w, h) = (b.size.width, b.size.height);
        let mut frame = |at: Pixels, color: Hsla| {
            let (w, h) = (w - at * 2.0, h - at * 2.0);
            put(at, at, w, one, color);
            put(at, at + h - one, w, one, color);
            put(at, at + one, one, h - one * 2.0, color);
            put(at + w - one, at + one, one, h - one * 2.0, color);
        };
        match self {
            Rim::Own(strength) => frame(px(0.0), ink.opacity(strength)),
            Rim::Double => {
                frame(px(0.0), line);
                frame(one * 2.0, line);
            }
            Rim::OverUnder => {
                put(px(0.0), px(0.0), w, one, line);
                put(px(0.0), h - one, w, one, line);
            }
            Rim::Brackets(arm) => {
                let arm = arm.min(w / 2.0);
                for x in [px(0.0), w - one] {
                    put(x, px(0.0), one, h, ink);
                }
                for x in [one, w - arm] {
                    put(x, px(0.0), arm - one, one, ink);
                    put(x, h - one, arm - one, one, ink);
                }
            }
        }
    }
}
