//! Orbiterm's Source Control, file editor and worktree screens.

pub mod codicon;
pub mod data;
pub mod diffpane;
pub mod fileedit;
pub mod graph;
pub mod highlight;
pub mod look;
pub mod parts;
pub mod scm;
pub mod worktree_ui;

use gpui::{App, AppContext as _};
use orbiterm_ui::pages;

/// Loads the icon font; call once at start.
pub fn init(cx: &mut App) {
    codicon::load(cx);
}

/// The key the Source Control page is kept under.
pub const KEY: &str = "git";

/// Opens (or brings to the front) the Source Control page.
pub fn open(window: &mut gpui::Window, cx: &mut App) {
    pages::show(KEY, window, cx, |window, cx| cx.new(|cx| scm::SourceControl::new(KEY, window, cx)));
}
