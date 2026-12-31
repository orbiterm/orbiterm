//! The pages' `backdrop-filter: blur(N) saturate(S)`: what lies behind an element is blurred and saturated before the
//! element itself is drawn over it.

use gpui::*;

/// Blur in css pixels (the standard deviation, as in css) and saturation of the pages' menus and popovers.
pub const MENU: (f32, f32) = (16.0, 1.4);
/// The same for dialogs (`.pk`).
pub const DIALOG: (f32, f32) = (24.0, 1.5);
/// The same for sheets.
pub const SHEET: (f32, f32) = (20.0, 1.6);

pub trait BackdropExt: IntoElement + Sized {
    /// Blurs what is behind this element, through its rounded corners of `radius`; the element's own background goes over it.
    /// `.backdrop(blur_px, saturate, radius)`; with `(blur, saturate)` one of `MENU`, `SHEET` and the like.
    fn backdrop(self, blur: f32, saturate: f32, radius: impl Into<AbsoluteLength>) -> Backdrop<Self::Element> {
        Backdrop { inner: self.into_element(), blur, saturate, radius: radius.into() }
    }
}

impl<T: IntoElement> BackdropExt for T {}

pub struct Backdrop<E> {
    inner: E,
    blur: f32,
    saturate: f32,
    radius: AbsoluteLength,
}

impl<E: Element> Element for Backdrop<E> {
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        self.inner.id()
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.inner.source_location()
    }

    fn request_layout(&mut self, id: Option<&GlobalElementId>, inspector_id: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, Self::RequestLayoutState) {
        self.inner.request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(&mut self, id: Option<&GlobalElementId>, inspector_id: Option<&InspectorElementId>, bounds: Bounds<Pixels>, request_layout: &mut Self::RequestLayoutState, window: &mut Window, cx: &mut App) -> Self::PrepaintState {
        self.inner.prepaint(id, inspector_id, bounds, request_layout, window, cx)
    }

    fn paint(&mut self, id: Option<&GlobalElementId>, inspector_id: Option<&InspectorElementId>, bounds: Bounds<Pixels>, request_layout: &mut Self::RequestLayoutState, prepaint: &mut Self::PrepaintState, window: &mut Window, cx: &mut App) {
        // Nothing shines through in the themes with a hand of their own.
        if !crate::hand::own() {
            let radius = self.radius.to_pixels(window.rem_size());
            window.paint_backdrop(bounds, Corners::all(radius), px(self.blur), self.saturate);
        }
        self.inner.paint(id, inspector_id, bounds, request_layout, prepaint, window, cx)
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        self.inner.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        self.inner.write_a11y_info(node)
    }

    fn a11y_synthetic_children(&mut self, prepaint: &mut Self::PrepaintState, builder: &mut A11ySubtreeBuilder) {
        self.inner.a11y_synthetic_children(prepaint, builder)
    }
}
