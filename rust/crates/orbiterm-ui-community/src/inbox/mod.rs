//! The notifications inbox (the bell): an inbox in two panes, as Mail and Linear's Inbox. Left, what came, newest first,
//! under its day, with a filter on top (All, News, Badges, Friends); right, the one picked in full, each kind its own sheet.
//! Opening it reads everything; the dots stay while it is open.

mod acts;
mod heroes;
pub mod hooks;
pub mod items;
pub mod model;
mod page;
mod parts;
mod rows;
mod sheets;

pub use hooks::{Hooks, set as set_hooks};
pub use model::{Model, ModelEvent};
pub use page::InboxPage;
pub(crate) use parts::art;

use gpui::*;

/// The page's tab key.
pub const KEY: &str = "inbox";

/// Opens the inbox in a tab (or brings its tab forward).
pub fn open(window: &mut Window, cx: &mut App) {
    orbiterm_ui::pages::show(KEY, window, cx, |window, cx| cx.new(|cx| InboxPage::new(window, cx)));
}

/// The bell's number, for a badge on the activity bar's icon: what the bell would show now.
pub fn unread(cx: &mut App) -> usize {
    let model = Model::global(cx);
    // Its tab is behind another one: closed, and what waits for an answer counts again.
    if model.read(cx).is_open && !crate::common::in_front(KEY, cx) {
        let model = model.clone();
        cx.defer(move |cx| model.update(cx, |m, cx| m.closed(cx)));
    }
    model.read(cx).bell_count()
}
