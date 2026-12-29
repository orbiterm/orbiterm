//! Orbiterm's Source Control, file editor and worktree screens.

mod card;
pub mod codicon;
mod data;
pub mod diffpane;
pub mod fileedit;
pub mod fileview;
mod graph;
mod highlight;
mod languages;
mod look;
mod parts;
mod parts_sheet;
pub mod scm;
mod side;
mod syntax;
mod worktree_ui;
mod wt_new;
mod wt_ship;

pub use data::{Last, badge, last, look_for_badge};
#[doc(hidden)]
pub use data::stand_in;
pub use worktree_ui::{Host, Live, ShipAi, set_host, ship_action, ship_action_from};
pub use wt_new::{Moving, NewOptions, Opened, new_worktree};
pub use wt_ship::on_ship_event;

use gpui::{App, AppContext as _, Window};
use orbiterm_ui::pages;

/// Loads the icon font; call once at start.
pub fn init(cx: &mut App) {
    codicon::load(cx);
}

/// The key the Source Control page is kept under.
pub const KEY: &str = "git";

/// The icon's click: opens the Source Control page or brings it to the front; there already, its side bar goes or comes back.
pub fn open(window: &mut Window, cx: &mut App) {
    let front = pages::frame(cx).and_then(|f| f.front_page(cx)).is_some_and(|k| k == KEY);
    match scm::open_page(cx) {
        Some(page) if front => page.update(cx, |p, cx| p.toggle_side(cx)),
        _ => show_page(window, cx),
    }
}

pub(crate) fn show_page(window: &mut Window, cx: &mut App) {
    pages::show(KEY, window, cx, |window, cx| cx.new(|cx| scm::SourceControl::new(KEY, window, cx)));
}

/// Opens the page at one repo: its changes and its history.
pub fn open_repo(root: &str, window: &mut Window, cx: &mut App) {
    show_page(window, cx);
    if let Some(page) = scm::open_page(cx) {
        page.update(cx, |p, cx| p.show_repo(root, window, cx));
    }
}
