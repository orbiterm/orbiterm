//! What the Ring is drawn with: the usual look, or that of the two themes with a hand of their own, a line drawing on the plain ground.

use gpui::*;
use orbiterm_ui::gradient::{Far, radial};
use orbiterm_ui::hand::{self, own};
use orbiterm_ui::{c, ca, line};

/// A slice's ground and its edge.
#[derive(Clone, Copy)]
pub(crate) struct Slice {
    pub(crate) fill: Hsla,
    pub(crate) edge: Hsla,
    pub(crate) dashed: bool,
}

impl Slice {
    pub(crate) fn of(empty: bool, hot: bool) -> Slice {
        let (fill, edge) = match (own(), hot) {
            (true, true) => (hand::pick(0.24), hand::on()),
            (true, false) => (c("bg"), line()),
            (_, true) => (ca("accent", if empty { 0.16 } else { 0.24 }), c("accent-soft")),
            _ if empty => (ca("panel", 0.72), ca("accent", 0.45)),
            _ => (ca("panel", 0.94), ca("accent", 0.55)),
        };
        Slice { fill, edge, dashed: empty && !hot && !own() }
    }

    /// The one that was pressed.
    pub(crate) fn picked(&mut self) {
        self.fill = hand::marked(ca("accent", 0.75));
    }

    /// One whose folder has just been set, `k` of its light left.
    pub(crate) fn lit(&mut self, k: f32) {
        if !own() {
            self.fill = self.fill.blend(ca("accent", 0.9 * k));
            self.edge = self.edge.blend(c("hi").opacity(k));
        }
    }
}

/// The rest of it: colours, and sizes in the wheel's own units.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    /// The dotted ring round the wheel.
    pub(crate) round: Hsla,
    pub(crate) edge: f32,
    pub(crate) folder: Hsla,
    pub(crate) folder_hot: Hsla,
    /// How much shows of a folder that isn't there any more.
    pub(crate) missing: f32,
    pub(crate) name: f32,
    pub(crate) name_hot: Hsla,
    pub(crate) add: Hsla,
    pub(crate) add_hot: Hsla,
    pub(crate) number: f32,
    pub(crate) number_ink: Hsla,
    pub(crate) hub: Hsla,
    pub(crate) hub_edge: Hsla,
    pub(crate) hub_line: f32,
    pub(crate) title: Hsla,
    pub(crate) sub: Hsla,
    pub(crate) brand: f32,
    /// Shadows, a beating hub, an icon with a ground and `>_` on it, a circle round the plus.
    pub(crate) rich: bool,
}

pub(crate) fn look() -> Look {
    if own() {
        let on = hand::on();
        return Look {
            round: line(),
            edge: 1.0,
            folder: c("sky"),
            folder_hot: on,
            missing: 0.65,
            name: 11.0,
            name_hot: on,
            add: c("txt"),
            add_hot: on,
            number: 10.0,
            number_ink: c("amber"),
            hub: c("bg"),
            hub_edge: c("amber"),
            hub_line: 1.0,
            title: c("amber"),
            sub: c("txt2"),
            brand: 0.1,
            rich: false,
        };
    }
    Look {
        round: ca("accent", 0.25),
        edge: 1.2,
        folder: c("accent"),
        folder_hot: c("hi"),
        missing: 0.4,
        name: 10.5,
        name_hot: c("txt"),
        add: c("dim"),
        add_hot: c("hi"),
        number: 8.5,
        number_ink: c("dim"),
        hub: ca("bg", 0.96),
        hub_edge: c("accent"),
        hub_line: 1.5,
        title: c("hi"),
        sub: c("accent-soft"),
        brand: 0.32,
        rich: true,
    }
}

/// Over the page behind it: darker away from the wheel, which has its middle at `at` of a page so large.
pub(crate) fn veil(at: (f32, f32), wide: f32, tall: f32) -> AnyElement {
    if own() {
        return div().size_full().bg(ca("ink", 0.4)).into_any_element();
    }
    radial(at, Far::Parts(420.0 / wide, 420.0 / tall), vec![(0.0, black().opacity(0.12)), (1.0, black().opacity(0.32))], 0.0).into_any_element()
}
