//! The notifications inbox (the bell): an inbox in two panes, as Mail and Linear's Inbox. Left, what came, newest first,
//! under its day, with a filter on top (All, News, Badges, Friends); right, the one picked in full, each kind its own sheet.
//! Opening it reads everything; the dots stay while it is open. The bell for the top bar is `Bell`.

pub mod bell;
pub mod hooks;
pub mod items;
pub mod model;
mod page;
mod parts;
mod sheets;

pub use bell::Bell;
pub use hooks::{Hooks, set as set_hooks};
pub use model::{Model, ModelEvent};
pub use page::InboxPage;

use gpui::*;

/// The page's tab key.
pub const KEY: &str = "inbox";

/// Opens the inbox in a tab (or brings its tab forward).
pub fn open(window: &mut Window, cx: &mut App) {
    orbiterm_ui::pages::show(KEY, window, cx, |window, cx| cx.new(|cx| InboxPage::new(window, cx)));
}

/// The bell's number, for a badge on the activity bar's icon: what the bell would show now.
pub fn unread(cx: &mut App) -> usize {
    Model::global(cx).read(cx).bell_count()
}
