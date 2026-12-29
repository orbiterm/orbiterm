//! ORBITERM: css's `mask-image: linear-gradient(…)`. What is painted while a fade is set is cut into strips along the fade,
//! each clipped to its own few pixels and painted with the strength the mask has there. The shaders know nothing of it.

use super::*;

/// How strong what is painted shows along one axis: `from` a place with its strength (0 to 1) `to` the next, evenly in between.
/// Before the first and behind the second it stays as it is there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeFade {
    /// From left to right, else from top to bottom.
    pub horizontal: bool,
    /// The place in the window, and the strength up to there.
    pub from: (Pixels, f32),
    /// The place in the window, and the strength from there on.
    pub to: (Pixels, f32),
}

/// An [`EdgeFade`] in device pixels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Fade {
    horizontal: bool,
    from: (f32, f32),
    to: (f32, f32),
}

/// So many strips at most: more can't be told apart.
const STRIPS: f32 = 48.0;

impl EdgeFade {
    pub(crate) fn scale(&self, factor: f32) -> Fade {
        let place = |at: (Pixels, f32)| ((f32::from(at.0) * factor).round(), at.1.clamp(0.0, 1.0));
        Fade {
            horizontal: self.horizontal,
            from: place(self.from),
            to: place(self.to),
        }
    }
}

impl Fade {
    pub(super) fn strength_at(&self, place: Point<ScaledPixels>) -> f32 {
        self.strength(if self.horizontal { place.x.0 } else { place.y.0 })
    }

    fn strength(&self, at: f32) -> f32 {
        let ((a, low), (b, high)) = (self.from, self.to);
        if at <= a {
            low
        } else if at >= b {
            high
        } else {
            low + (high - low) * (at - a) / (b - a)
        }
    }

    fn cut(&self, primitive: Primitive, out: &mut Vec<Primitive>) {
        let bounds = primitive.clipped_bounds();
        if bounds.is_empty() {
            return;
        }
        let (low, high) = if self.horizontal {
            (bounds.left().0, bounds.right().0)
        } else {
            (bounds.top().0, bounds.bottom().0)
        };
        let whole = matches!(
            primitive,
            Primitive::Surface(_)
                | Primitive::NativeView(_)
                | Primitive::Backdrop(_)
                | Primitive::MovingGlyphs(_)
        );
        let (from, to) = (self.from.0, self.to.0);
        if whole || high <= from || low >= to {
            out.extend(primitive.dimmed(self.strength((low + high) / 2.0)));
            return;
        }
        let step = ((to - from) / STRIPS).ceil().max(1.0);
        let mut start = low.floor();
        while start < high {
            let end = if start < from {
                from
            } else if start >= to {
                high.ceil()
            } else {
                (from + (((start - from) / step).floor() + 1.0) * step).min(to)
            };
            let mut piece = primitive.clone();
            piece.clip(self.horizontal, start, end);
            out.extend(piece.dimmed(self.strength((start.max(low) + end.min(high)) / 2.0)));
            start = end;
        }
    }
}

/// What is left of `primitive` under all the fades that are set.
pub(super) fn faded(fades: &[Fade], primitive: Primitive) -> Vec<Primitive> {
    let mut pieces = vec![primitive];
    for fade in fades {
        let mut next = Vec::with_capacity(pieces.len());
        for piece in pieces {
            fade.cut(piece, &mut next);
        }
        pieces = next;
    }
    pieces
}

impl Primitive {
    fn clip(&mut self, horizontal: bool, start: f32, end: f32) {
        let mask = match self {
            Primitive::Shadow(shadow) | Primitive::AnimatedShadow(shadow, _) => {
                &mut shadow.content_mask
            }
            Primitive::Quad(quad) | Primitive::AnimatedFill(quad, _) => &mut quad.content_mask,
            Primitive::Path(path) => &mut path.paint.content_mask,
            Primitive::Underline(underline) => &mut underline.content_mask,
            Primitive::MonochromeSprite(sprite) => &mut sprite.content_mask,
            Primitive::SubpixelSprite(sprite) => &mut sprite.content_mask,
            Primitive::PolychromeSprite(sprite) => &mut sprite.content_mask,
            Primitive::Surface(surface) => &mut surface.content_mask,
            Primitive::NativeView(native_view) => &mut native_view.content_mask,
            Primitive::Backdrop(backdrop) => &mut backdrop.content_mask,
            Primitive::Ring(ring) => &mut ring.content_mask,
            Primitive::MovingGlyphs(_) => return,
        };
        let (mut a, mut b) = (mask.bounds.origin, mask.bounds.bottom_right());
        if horizontal {
            a.x = a.x.max(ScaledPixels(start));
            b.x = b.x.min(ScaledPixels(end));
        } else {
            a.y = a.y.max(ScaledPixels(start));
            b.y = b.y.min(ScaledPixels(end));
        }
        mask.bounds = Bounds::from_corners(a, b);
    }

    /// Nothing when it can't be seen any more.
    fn dimmed(mut self, by: f32) -> Option<Primitive> {
        if by <= 0.0 {
            return None;
        }
        if by >= 1.0 {
            return Some(self);
        }
        match &mut self {
            Primitive::Shadow(shadow) | Primitive::AnimatedShadow(shadow, _) => {
                shadow.color = shadow.color.opacity(by)
            }
            Primitive::Quad(quad) | Primitive::AnimatedFill(quad, _) => {
                quad.background = quad.background.opacity(by);
                quad.border_color = quad.border_color.opacity(by);
            }
            Primitive::Path(path) => path.paint.color = path.paint.color.opacity(by),
            Primitive::Underline(underline) => underline.color = underline.color.opacity(by),
            Primitive::MonochromeSprite(sprite) => sprite.color = sprite.color.opacity(by),
            Primitive::SubpixelSprite(sprite) => sprite.color = sprite.color.opacity(by),
            Primitive::PolychromeSprite(sprite) => sprite.opacity *= by,
            Primitive::Backdrop(backdrop) => backdrop.opacity *= by,
            Primitive::Ring(ring) => ring.colors.iter_mut().flatten().for_each(|part| *part *= by),
            Primitive::Surface(_) | Primitive::NativeView(_) | Primitive::MovingGlyphs(_) => {}
        }
        Some(self)
    }
}
