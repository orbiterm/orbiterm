//! Orbiterm's notes screens and editor: the board of notes, the note page (panel and window of its own), sharing and AI.

pub mod ai;
pub mod board;
pub mod editor;
pub mod panel;
pub mod share;
pub mod state;

pub use orbiterm_ui::{c, ca, em, hair, line};
pub use panel::{open_window, NotePanel};
pub use state::{init, install, Notes, NotesEvent};

use gpui::*;

/// The notes board as a tab (the activity bar's Notes).
pub fn open(window: &mut Window, cx: &mut App) {
    orbiterm_ui::pages::show("notes", window, cx, |window, cx| cx.new(|cx| board::NotesBoard::new(window, cx)));
}

/// The panel of the dashboard (`p-notes`): the pinned note as a page. The home page places it.
pub fn panel(window: &mut Window, cx: &mut App) -> Entity<NotePanel> {
    cx.new(|cx| NotePanel::new(None, window, cx))
}

/// The app is quitting: everything is kept.
pub fn close(cx: &mut App) {
    if let Some(lib) = state::library(cx)
        && !lib.close()
    {
        tracing::warn!("the notes could not all be kept: {}", lib.unsaved());
    }
}

/// The window got the focus: what other apps did to the notes is taken in.
pub fn focused(cx: &mut App) {
    if let Some(lib) = state::library(cx) {
        lib.refresh();
    }
}
