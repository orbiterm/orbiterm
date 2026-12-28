//! The bar of icons at the far left: the app's screens, each opened as a tab.

use crate::home::Home;
use crate::pages;
use crate::ui::{self, c, ca, icon, icons};
use crate::workspace::{HOME, Workspace};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;

pub struct Place {
    /// The page's key: its icon is lit while that tab is in front.
    pub key: &'static str,
    pub icon: &'static str,
    /// The tooltip's text key.
    pub tip: &'static str,
    pub open: fn(&mut Window, &mut App),
    /// The number on its corner; 0 shows none.
    pub badge: fn(&App) -> usize,
    /// At the bar's foot.
    pub foot: bool,
}

fn none(_: &App) -> usize {
    0
}

pub fn places() -> Vec<Place> {
    vec![Place { key: HOME, icon: icons::DASHBOARD, tip: "git.ab.dash", open: Home::open, badge: none, foot: false }]
}

pub struct Activity {
    _tabs: Option<Subscription>,
}

impl Activity {
    pub fn new(workspace: &Entity<Workspace>, cx: &mut Context<Self>) -> Self {
        Activity { _tabs: Some(cx.observe(workspace, |_, _, cx| cx.notify())) }
    }
}

impl Render for Activity {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let front = pages::workspace(cx).and_then(|w| w.read(cx).front_page());
        let place = |p: Place| {
            let on = front.as_deref().is_some_and(|f| f == p.key || f.strip_prefix(p.key).is_some_and(|r| r.starts_with(':')));
            let badge = (p.badge)(cx);
            let open = p.open;
            div()
                .id(p.key)
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(36.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .aria_label(SharedString::from(t(p.tip)))
                .when(on, |d| d.bg(ca("accent", 0.18)))
                .hover(|s| s.bg(ca("accent", 0.1)))
                .tooltip(ui::tip(t(p.tip)))
                .on_click(move |_, window, cx| open(window, cx))
                .child(icon(p.icon, 1.55, c(if on { "accent" } else { "txt3" })))
                .when(badge > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(18.0))
                            .right(px(1.0))
                            .min_w(px(15.0))
                            .px(px(4.0))
                            .rounded_full()
                            .bg(c("accent"))
                            .text_color(c("ink"))
                            .text_size(px(9.0))
                            .text_center()
                            .font_weight(FontWeight::BOLD)
                            .child(if badge > 99 { "99+".to_owned() } else { badge.to_string() }),
                    )
                })
        };
        let (foot, top): (Vec<Place>, Vec<Place>) = places().into_iter().partition(|p| p.foot);
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.0))
            .py(px(5.0))
            .border_1()
            .border_color(ui::line())
            .bg(c("panel"))
            .children(top.into_iter().map(&place))
            .child(div().flex_1())
            .children(foot.into_iter().map(&place))
    }
}
