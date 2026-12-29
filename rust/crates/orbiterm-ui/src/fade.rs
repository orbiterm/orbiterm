//! css's `mask-image: linear-gradient(…)`: what an element draws grows faint towards an edge, whatever lies under it.

use gpui::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

/// Where a fade ends and begins, both from its edge inwards, for a box so long.
type Reach = Box<dyn Fn(Pixels) -> (Pixels, Pixels)>;

/// `child` with fading edges: `faded(row).edge(Edge::Right, |_| px(32.0))`. It takes the child's place in the layout.
pub fn faded(child: impl IntoElement) -> Faded {
    Faded { child: child.into_any_element(), edges: Vec::new() }
}

pub struct Faded {
    child: AnyElement,
    edges: Vec<(Edge, f32, Reach)>,
}

impl Faded {
    /// From nothing at the edge to all of it `reach` further in; `reach` is told how long the box is.
    pub fn edge(self, edge: Edge, reach: impl Fn(Pixels) -> Pixels + 'static) -> Faded {
        self.down_to(edge, 0.0, move |long| (px(0.0), reach(long)))
    }

    /// As strong as `low` from the edge up to the first place, all of it from the second on.
    pub fn down_to(mut self, edge: Edge, low: f32, reach: impl Fn(Pixels) -> (Pixels, Pixels) + 'static) -> Faded {
        self.edges.push((edge, low, Box::new(reach)));
        self
    }
}

fn over(edge: Edge, low: f32, reach: &Reach, bounds: Bounds<Pixels>) -> EdgeFade {
    let horizontal = matches!(edge, Edge::Left | Edge::Right);
    let (start, end) = if horizontal { (bounds.left(), bounds.right()) } else { (bounds.top(), bounds.bottom()) };
    let (outer, inner) = reach(end - start);
    if matches!(edge, Edge::Left | Edge::Top) {
        EdgeFade { horizontal, from: (start + outer, low), to: (start + inner, 1.0) }
    } else {
        EdgeFade { horizontal, from: (end - inner, 1.0), to: (end - outer, low) }
    }
}

impl Element for Faded {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let fades: Vec<EdgeFade> = self.edges.iter().map(|(edge, low, reach)| over(*edge, *low, reach, bounds)).collect();
        window.with_edge_fades(&fades, |window| self.child.paint(window, cx));
    }
}
