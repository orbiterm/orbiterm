//! A dialog going on and off as an old screen does (`.pk.crt-on`, `.pk.crt-off`): a dot, a line, the picture. The picture keeps its
//! size; what is seen of it opens from the middle.

use crate::ease::bezier;
use crate::{c, mix};
use gpui::prelude::*;
use gpui::*;
use std::time::{Duration, Instant};

pub const ON: Duration = Duration::from_millis(620);
pub const OFF: Duration = Duration::from_millis(450);

/// `panel` since it was opened; closed, it goes off, and what it stands in is to be taken away after `OFF`.
pub fn crt(panel: impl IntoElement, opened: Instant, closed: Option<Instant>) -> Crt {
    Crt { panel: panel.into_any_element(), opened, closed }
}

pub struct Crt {
    panel: AnyElement,
    opened: Instant,
    closed: Option<Instant>,
}

/// Width, height, how white, how seen, all of 1.
type Stand = [f32; 4];

fn stand(k: f32, off: bool) -> Stand {
    const ON_KEYS: [(f32, Stand); 6] = [
        (0.0, [0.003, 0.003, 1.0, 0.4]),
        (0.1, [0.03, 0.003, 1.0, 1.0]),
        (0.36, [1.0, 0.006, 0.85, 1.0]),
        (0.62, [1.0, 1.0, 0.3, 1.0]),
        (0.78, [1.0, 0.988, 0.08, 1.0]),
        (1.0, [1.0, 1.0, 0.0, 1.0]),
    ];
    const OFF_KEYS: [(f32, Stand); 4] = [(0.0, [1.0, 1.0, 0.0, 1.0]), (0.38, [1.0, 0.006, 0.8, 1.0]), (0.7, [0.004, 0.004, 1.0, 1.0]), (1.0, [0.0, 0.002, 1.0, 0.0])];
    let keys: &[(f32, Stand)] = if off { &OFF_KEYS } else { &ON_KEYS };
    let i = keys.windows(2).position(|pair| k <= pair[1].0).unwrap_or(keys.len() - 2);
    let ((from, a), (to, b)) = (keys[i], keys[i + 1]);
    let part = (k - from) / (to - from);
    let part = if off { bezier(0.55, 0.0, 0.85, 0.4, part) } else { bezier(0.2, 0.75, 0.25, 1.0, part) };
    std::array::from_fn(|n| a[n] + (b[n] - a[n]) * part)
}

impl Crt {
    /// How it stands now; None once the picture is there.
    fn now(&self, cx: &App) -> Option<Stand> {
        if cx.reduce_motion() {
            return None;
        }
        let part = |since: Instant, all: Duration| since.elapsed().as_secs_f32() / all.as_secs_f32();
        match self.closed {
            Some(at) => Some(stand(part(at, OFF).min(1.0), true)),
            None => Some(part(self.opened, ON)).filter(|k| *k < 1.0).map(|k| stand(k, false)),
        }
    }
}

impl Element for Crt {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.panel.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.panel.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let Some([wide, tall, white, seen]) = self.now(cx) else { return self.panel.paint(window, cx) };
        window.request_animation_frame();
        let cut = Bounds::centered_at(bounds.center(), size(bounds.size.width * wide, bounds.size.height * tall));
        let round = Corners::all(px(12.0));
        let light = mix(c("accent"), c("accent-soft"), white).alpha((0.3 + 0.55 * white) * seen);
        let shadow = |down: f32, blur: f32, color: Hsla| BoxShadow::new(px(0.0), px(down), color).blur_radius(px(blur));
        window.paint_drop_shadows(cut, round, &[shadow(30.0, 90.0, black().opacity(0.6 * seen)), shadow(0.0, 40.0, light)]);
        window.with_content_mask(Some(ContentMask { bounds: cut }), |window| {
            self.panel.paint(window, cx);
            window.paint_quad(fill(cut, gpui::white().opacity(white * seen)).corner_radii(round));
        });
    }
}
