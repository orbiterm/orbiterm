use crate::Screen;
use gpui::{
    App, Refineable, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    Style, StyleRefinement, Styled, Window,
};

/// An element that paints the newest frame of a [`Screen`]. Size it with the usual style calls (`.size_full()`).
pub struct Picture {
    screen: Screen,
    style: StyleRefinement,
}

/// Paint `screen`'s newest frame, see-through where it is.
pub fn picture(screen: &Screen) -> Picture {
    Picture { screen: screen.clone(), style: Default::default() }
}

impl Styled for Picture {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl Element for Picture {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.refine(&self.style);
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App) {}
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let scale = window.scale_factor();
        let w = (f32::from(bounds.size.width) * scale).round().max(1.0) as u32;
        let h = (f32::from(bounds.size.height) * scale).round().max(1.0) as u32;
        self.screen.set_wanted_size(w, h);
        let Some(native) = self.screen.acquire_for_paint() else { return };
        #[cfg(target_os = "macos")]
        window.paint_surface(bounds, native.0.clone());
        #[cfg(not(target_os = "macos"))]
        native.paint(window, bounds);
    }
}
