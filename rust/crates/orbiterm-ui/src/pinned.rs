//! Something that stays at the top of what scrolls while its part goes by under it (css `position: sticky; top: 0`, Swift's pinned
//! section headers).

use gpui::*;

/// `head` over `body`, which starts under it; `room` keeps its place free.
pub fn pinned(room: Div, head: Div, body: Vec<AnyElement>) -> Div {
    div().relative().child(room).children(body).child(Pinned(head.into_any_element()))
}

/// Fills the part it stands in, its child at the top of it or of what shows of it.
struct Pinned(AnyElement);

impl Element for Pinned {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, LayoutId) {
        let head = self.0.request_layout(window, cx);
        let mut style = Style { position: Position::Absolute, display: Display::Flex, flex_direction: FlexDirection::Column, ..Style::default() };
        style.inset = Edges::all(px(0.0).into());
        (window.request_layout(style, [head], cx), head)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, part: Bounds<Pixels>, head: &mut LayoutId, window: &mut Window, cx: &mut App) {
        let room = part.size.height - window.layout_bounds(*head).size.height;
        let down = (window.content_mask().bounds.top() - part.top()).min(room).max(px(0.0));
        window.with_element_offset(point(px(0.0), down), |window| self.0.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut LayoutId, _: &mut (), window: &mut Window, cx: &mut App) {
        self.0.paint(window, cx);
    }
}
