//! A narrow window (`@media (max-width: 920px)`): the map and the panels one under the other, each as tall as it is there, with
//! nothing to move. The page that scrolls them is the window's (`window/frame.rs`).

use crate::ui::layout::Area;
use super::{GAP, Home, areas};
use crate::ui::scope::cpx;
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui_profile::wrapped;

/// The chats list's and the map's height: `70vh`.
pub fn tall(window: &Window) -> Pixels {
    window.viewport_size().height * 0.7
}

/// `#right .panel`, `#bottom .panel`
pub(super) fn high(area: Area) -> Pixels {
    cpx(if area == Area::Right { 260.0 } else { 240.0 })
}

impl Home {
    pub(super) fn stacked(&self, map: AnyElement, [right, bottom]: [Entity<areas::AreaView>; 2], window: &Window, cx: &mut App) -> Div {
        // The year's story is as tall as what is in it, so its column is measured, not kept.
        let told = wrapped::EntryCard::shown(cx);
        let part = |area: Area, view: Entity<areas::AreaView>| {
            let n = self.layout.read(cx).shown(area).len();
            let story = area == Area::Right && told;
            (n > 0).then(|| if story { div().flex_none().w_full().child(view) } else { div().flex_none().w_full().h(high(area) * n as f32).child(areas::cached(&view)) })
        };
        let known = self.layout.read(cx).stacked.clone();
        div()
            .relative()
            .flex()
            .flex_none()
            .flex_col()
            .w_full()
            .gap(cpx(GAP))
            .child(div().flex_none().w_full().h(tall(window)).child(map))
            .children(part(Area::Right, right))
            .children(part(Area::Bottom, bottom))
            .child(crate::window::measured(known))
    }
}
