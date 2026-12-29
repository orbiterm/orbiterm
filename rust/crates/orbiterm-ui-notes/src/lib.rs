//! Orbiterm's notes screens and editor: the board of notes, the note page (panel and window of its own), sharing and AI.

// (The cloud crate's error is a big one.)
#![allow(clippy::result_large_err)]

mod ai;
mod aibar;
mod board;
mod clipboard;
pub mod editor;
mod glyph;
mod host;
mod motion;
mod native;
pub mod panel;
mod share;
mod signin;
pub mod state;
pub mod transfer;
mod trust;
pub mod window;

pub use board::{NotesBoard, open, open_ai, open_shared};
pub use host::{Desktop, Host, set_host};
pub use orbiterm_ui::{c, ca, em, hair, line};
pub use panel::NotePanel;
pub use state::{Notes, NotesEvent, init, install, set_files, set_sharing, set_streamer};
pub use window::{close_window, present, reopen_windows, show, step_aside, windows};

use gpui::*;

/// A length of the earlier app's style sheet, in its pixels at a text size of 100 %.
pub(crate) fn pt(n: f32) -> Rems {
    rems(n / orbiterm_ui::TEXT)
}

/// A text of the catalogs, when they have it.
pub(crate) fn known(key: &str) -> Option<String> {
    Some(orbiterm_base::t(key)).filter(|s| s != key)
}

/// The dashboard's notes panel (`p-notes`): the pinned note, whichever that is. The home page places it and keeps it.
pub fn panel(window: &mut Window, cx: &mut App) -> Entity<NotePanel> {
    cx.new(|cx| NotePanel::pinned(window, cx))
}

/// The app is quitting: everything is kept.
pub fn close(cx: &mut App) {
    if let Some(lib) = state::library(cx)
        && !lib.close()
    {
        tracing::warn!("the notes could not all be kept: {}", lib.unsaved());
    }
}

/// The app came to the front: what other programs did to the notes is taken in.
pub fn focused(cx: &mut App) {
    if let Some(lib) = state::library(cx) {
        cx.background_spawn(async move { lib.refresh() }).detach();
    }
}
