//! A terminal as these layouts frame it in the window: a rounded pane with its own small header (`mods/t3-pane`).

use crate::look::{self, On, Size, ink, u};
use crate::lucide;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use std::rc::Rc;

/// What a pane's header says.
pub struct Facts {
    pub name: String,
    /// The folder, as it is shown ("~/code/app").
    pub folder: String,
    /// The AI in it, by its name ("Claude", "Codex"); "" for a shell.
    pub program: String,
    pub focused: bool,
    /// The only pane of its tab.
    pub alone: bool,
    pub zoomed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    SplitRight,
    SplitDown,
    Zoom,
    Close,
}

/// The header over a pane: what runs in it and where, and its buttons under the pointer.
pub fn header(facts: &Facts, act: Rc<dyn Fn(Act, &mut Window, &mut App)>) -> Div {
    const GROUP: &str = "dock-pane";
    let tool = |id: &'static str, icon: &'static str, name: &str, what: Act| {
        let act = act.clone();
        look::icon_button(id, icon, t(name), Size::Xs, On::Card).on_click(move |_, window, cx| {
            cx.stop_propagation();
            act(what, window, cx)
        })
    };
    let zoom = if facts.zoomed { (lucide::MINIMIZE_2, "t3.pane.unzoom") } else { (lucide::MAXIMIZE_2, "t3.pane.zoom") };
    let tools = div()
        .flex()
        .flex_none()
        .items_center()
        .invisible()
        .group_hover(GROUP, |s| s.visible())
        .child(tool("split-right", lucide::SQUARE_SPLIT_HORIZONTAL, "t3.pane.right", Act::SplitRight))
        .child(tool("split-down", lucide::SQUARE_SPLIT_VERTICAL, "t3.pane.down", Act::SplitDown))
        .children((!facts.alone).then(|| tool("zoom", zoom.0, zoom.1, Act::Zoom)))
        .child(tool("close", lucide::X, "common.close", Act::Close));
    div()
        .group(GROUP)
        .flex()
        .flex_none()
        .items_center()
        .h(u(28.0))
        .pl(u(4.0))
        .pr(u(2.0))
        .gap(u(6.0))
        .font_family(look::font())
        .text_size(u(14.0))
        .line_height(u(20.0))
        .when(!facts.focused && !facts.alone, |d| d.opacity(0.5).hover(|s| s.opacity(1.0)))
        .child(div().flex().flex_none().items_center().justify_center().size(u(16.0)).child(look::program_mark(look::program(&facts.program), 14.0, ink("muted"))))
        .child(div().flex_none().max_w(relative(0.5)).overflow_hidden().whitespace_nowrap().text_ellipsis().font_weight(FontWeight::MEDIUM).text_color(ink(if facts.focused { "foreground" } else { "muted" })).child(facts.name.clone()))
        .child(div().flex_1().min_w_0().ml(u(6.0)).overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(ink("dim")).child(facts.folder.clone()))
        .child(tools)
}

/// The frame a pane sits in.
pub fn frame(pane: Stateful<Div>) -> Stateful<Div> {
    pane.rounded(u(8.0)).border(u(2.0)).border_color(ink("background")).bg(ink("background"))
}

/// The room between two panes of a split: each is a card of its own.
pub fn gap() -> Pixels {
    u(8.0)
}
