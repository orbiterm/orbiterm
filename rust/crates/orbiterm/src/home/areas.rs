//! A column or a row of panels as a view of its own: a frame of the map draws the map only, and the panels are drawn again
//! when the dashboard says something in them changed.

use crate::ui::layout::Area;
use super::Home;
use gpui::prelude::*;
use gpui::*;

pub(super) struct AreaView {
    home: WeakEntity<Home>,
    area: Area,
    _watch: Subscription,
}

impl AreaView {
    pub fn new(home: WeakEntity<Home>, area: Area, of: &Entity<Home>, cx: &mut Context<Home>) -> Entity<Self> {
        cx.new(|cx| AreaView { home, area, _watch: cx.observe(of, |_, _, cx| cx.notify()) })
    }
}

impl Render for AreaView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let area = self.area;
        let drawn = self.home.upgrade().and_then(|home| home.update(cx, |h, cx| h.area(area, window, cx)));
        drawn.unwrap_or_else(|| div().size_full())
    }
}

/// The view, drawn again only when it was notified.
pub(super) fn cached(view: &Entity<AreaView>) -> impl IntoElement {
    AnyView::from(view.clone()).cached(StyleRefinement::default().size_full())
}
