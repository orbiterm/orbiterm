//! Two boxes GPUI has no style for: everything in it drawn in another theme, and a card that stays in sight while its column
//! scrolls.

use gpui::prelude::*;
use gpui::*;
use orbiterm_base::themes;
use orbiterm_ui::shape::{Hand, hand, hand_of};
use std::panic::Location;

/// Runs `draw` in this theme (an unknown one: the first of the list, as the original does) and puts the shown one back. A theme
/// that draws all in its own hand gives and takes only the colours.
pub fn in_theme<R>(id: Option<&str>, draw: impl FnOnce() -> R) -> R {
    let kept = themes::current();
    let Some(id) = id.filter(|id| *id != kept.spec.id) else { return draw() };
    let mine = hand() != Hand::Usual;
    if mine || hand_of(id) != Hand::Usual {
        themes::show(themes::dressed(id, mine));
    } else if !themes::preview(id) {
        themes::preview(&themes::all()[0].spec.id);
    }
    let out = draw();
    themes::show(kept);
    out
}

/// Somebody's theme over all that is in it, the views too.
pub struct Themed {
    pub theme: Option<String>,
    pub child: AnyElement,
}

impl Element for Themed {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (in_theme(self.theme.as_deref(), || self.child.request_layout(window, cx)), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        in_theme(self.theme.as_deref(), || self.child.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        in_theme(self.theme.as_deref(), || self.child.paint(window, cx));
    }
}

/// `position: sticky; top: 0`: a column as high as its row, whose content moves down with the scrolling until the row ends.
pub struct Sticky {
    pub width: Length,
    pub child: AnyElement,
}

impl Element for Sticky {
    type RequestLayoutState = LayoutId;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, LayoutId) {
        let child = self.child.request_layout(window, cx);
        let style = Style { display: Display::Flex, flex_direction: FlexDirection::Column, flex_shrink: 0.0, size: Size { width: self.width, height: Length::Auto }, ..Default::default() };
        (window.request_layout(style, [child], cx), child)
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, bounds: Bounds<Pixels>, child: &mut LayoutId, window: &mut Window, cx: &mut App) {
        let room = (bounds.size.height - window.layout_bounds(*child).size.height).max(px(0.0));
        let down = (window.content_mask().bounds.top() - bounds.top()).clamp(px(0.0), room);
        window.with_element_offset(point(px(0.0), down), |window| self.child.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut LayoutId, _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.paint(window, cx);
    }
}
