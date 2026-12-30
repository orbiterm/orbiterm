//! The dashboard's text size. style.css sets `--fs: clamp(10px, 0.68vw, 13px)` on the page, and the page is zoomed by the
//! text-size setting (`uiScale`), so in points a window `w` wide has one em of `clamp(10 * z, 0.0068 * w, 13 * z)`; WebKit
//! enlarges a letter's `vw` by the zoom once more, so on the Mac it is `clamp(10, 0.0068 * w, 13) * z`.
//! The window's own rem stays `TEXT * z` (what the other pages' CSS pixels are measured in); `fs(child)` draws what is
//! the dashboard's with the dashboard's em, live while the window is resized.

use gpui::*;
use std::sync::atomic::{AtomicU32, Ordering};

static ZOOM: AtomicU32 = AtomicU32::new(0x3f80_0000);

/// The text-size setting (`uiScale`), set by the main window each time it draws.
pub fn set_zoom(z: f32) {
    ZOOM.store(z.to_bits(), Ordering::Relaxed);
}

pub fn zoom() -> f32 {
    f32::from_bits(ZOOM.load(Ordering::Relaxed))
}

/// For the windows the setting leaves alone (the chats, the corner's cards, the shows): call it when one begins to draw, and put
/// what it gives in last: once all is drawn, that sets the main window's zoom again.
pub fn usual_size(window: &mut Window) -> impl IntoElement + use<> {
    let main = zoom();
    set_zoom(1.0);
    window.set_rem_size(px(crate::TEXT));
    deferred(canvas(|_, _, _| (), move |_, (), _, _| set_zoom(main)).absolute().size_0()).with_priority(usize::MAX)
}

/// One em of the dashboard in a window `width` points wide.
pub fn em_size(width: Pixels) -> Pixels {
    let z = zoom();
    let share = f32::from(width) * 0.0068 * if cfg!(target_os = "macos") { z } else { 1.0 };
    px(share.min(13.0 * z).max(10.0 * z))
}

/// A CSS length in px (it grows with the text-size setting, the dashboard's em does not follow it) as em of the dashboard.
pub fn css_em(window: &Window, css_px: f32) -> f32 {
    css_px * zoom() / f32::from(em_size(window.viewport_size().width))
}

/// A fixed CSS length in px of the dashboard's page: it grows with the text-size setting (page zoom), as `px()` does not.
pub fn cpx(css_px: f32) -> Pixels {
    px(css_px * zoom())
}

/// The page's `@media (max-width: 1250px)`.
pub fn narrow(width: Pixels) -> bool {
    width <= cpx(1250.0)
}

/// The page's `@media (max-width: 920px)`: its parts one under the other.
pub fn one_column(width: Pixels) -> bool {
    width <= cpx(920.0)
}

/// `child` drawn with the dashboard's em.
pub fn fs(child: impl IntoElement) -> Fs {
    Fs { child: child.into_any_element(), base: false }
}

/// `child` drawn with the window's own em again (`TEXT * z`: what the CSS pixels and rem of the other pages are measured
/// in), inside a part that is drawn with the dashboard's.
pub fn base(child: impl IntoElement) -> Fs {
    Fs { child: child.into_any_element(), base: true }
}

pub struct Fs {
    child: AnyElement,
    base: bool,
}

fn size(base: bool, window: &Window) -> Pixels {
    if base { px(crate::TEXT * zoom()) } else { em_size(window.viewport_size().width) }
}

fn style(rem: Pixels) -> TextStyleRefinement {
    TextStyleRefinement { font_size: Some(rem.into()), ..Default::default() }
}

impl Element for Fs {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let rem = size(self.base, window);
        let text = style(rem);
        let id = window.with_rem_size(Some(rem), |window| window.with_text_style(Some(text), |window| self.child.request_layout(window, cx)));
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let rem = size(self.base, window);
        let text = style(rem);
        window.with_rem_size(Some(rem), |window| window.with_text_style(Some(text), |window| self.child.prepaint(window, cx)));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let rem = size(self.base, window);
        let text = style(rem);
        window.with_rem_size(Some(rem), |window| window.with_text_style(Some(text), |window| self.child.paint(window, cx)));
    }
}

/// A part of a window drawn as at a text-size setting of `zoom`, whatever the setting is: the terminal windows keep their size, what
/// lies over a terminal may not. `child` is made while it is drawn, so that its `cpx` are at that size too.
pub fn at<E: IntoElement>(zoom: f32, child: impl FnOnce(&mut Window, &mut App) -> E + 'static) -> At {
    At { zoom, make: Some(Box::new(move |window, cx| child(window, cx).into_any_element())) }
}

type Make = Box<dyn FnOnce(&mut Window, &mut App) -> AnyElement>;

pub struct At {
    zoom: f32,
    make: Option<Make>,
}

impl At {
    fn with<R>(&self, window: &mut Window, f: impl FnOnce(&mut Window) -> R) -> R {
        let (setting, rem) = (zoom(), px(crate::TEXT * self.zoom));
        set_zoom(self.zoom);
        let done = window.with_rem_size(Some(rem), |window| window.with_text_style(Some(style(rem)), f));
        set_zoom(setting);
        done
    }
}

impl Element for At {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, AnyElement) {
        let make = self.make.take();
        self.with(window, |window| {
            let mut child = make.map_or_else(|| gpui::Empty.into_any_element(), |make| make(window, cx));
            (child.request_layout(window, cx), child)
        })
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, child: &mut AnyElement, window: &mut Window, cx: &mut App) {
        self.with(window, |window| child.prepaint(window, cx));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, child: &mut AnyElement, _: &mut (), window: &mut Window, cx: &mut App) {
        self.with(window, |window| child.paint(window, cx));
    }
}

/// `child` drawn with a CSS rem (16 px, as the browser's default) times the text-size setting: for pages whose CSS is in
/// rem (the inbox), which the window's own `TEXT * z` would draw 22% too small.
pub fn rem(child: impl IntoElement) -> Rem {
    Rem { child: child.into_any_element(), size: 16.0 }
}

/// `child` drawn with the 12 px that the dialogs of the pages (`.pk`) set as their own font, times the text-size setting.
pub fn dialog(child: impl IntoElement) -> Rem {
    Rem { child: child.into_any_element(), size: 12.0 }
}

/// `child` at `by` times its size, letters and all.
pub fn scaled(child: impl IntoElement, by: f32) -> Rem {
    Rem { child: child.into_any_element(), size: crate::TEXT * by }
}

pub struct Rem {
    child: AnyElement,
    size: f32,
}

impl Element for Rem {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let rem = px(self.size * zoom());
        let id = window.with_rem_size(Some(rem), |window| window.with_text_style(Some(style(rem)), |window| self.child.request_layout(window, cx)));
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        let rem = px(self.size * zoom());
        window.with_rem_size(Some(rem), |window| window.with_text_style(Some(style(rem)), |window| self.child.prepaint(window, cx)));
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let rem = px(self.size * zoom());
        window.with_rem_size(Some(rem), |window| window.with_text_style(Some(style(rem)), |window| self.child.paint(window, cx)));
    }
}
