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
mod pop;
mod share;
mod signin;

/// The sign-in card of a shared note's invite, drawn where the invite is: `done` runs once this computer has an account.
pub fn sign_in_card(done: std::rc::Rc<dyn Fn(&mut gpui::App)>, cx: &mut gpui::App) -> gpui::AnyView {
    let card = cx.new(|_| signin::SignIn::new("notes.si.text.open"));
    cx.subscribe(&card, move |_, _: &signin::SignedIn, cx| done(cx)).detach();
    card.into()
}
pub mod state;
mod strip;
pub mod transfer;
mod trust;
pub mod window;

pub use board::{NotesBoard, open, open_ai, open_shared};
pub use host::{Desktop, Host, set_host};
pub use orbiterm_ui::{c, ca, em, hair, line};
pub use panel::NotePanel;
pub use state::{Notes, NotesEvent, init, install, set_files, set_sharing, set_streamer};
pub use window::{close_window, present, reopen_windows, show, step_aside, windows};

use gpui::prelude::*;
use gpui::*;

/// A length of the earlier app's style sheet, in its pixels at a text size of 100 %.
pub(crate) fn pt(n: f32) -> Pixels {
    px(n * orbiterm_ui::scope::zoom())
}

/// The height of a line of text `size` big: WebKit cuts it to whole pixels.
pub(crate) fn line_px(size: f32, lines: f32) -> Pixels {
    pt(size * lines).floor()
}

/// Code in a note (`--note-mono`): a font every such system has, whatever the interface's is.
pub(crate) const CODE_FONT: &str = if cfg!(windows) { "Consolas" } else { "Menlo" };

/// The light round a button under the pointer.
pub(crate) fn glow(strength: f32) -> Vec<BoxShadow> {
    vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", strength)).blur_radius(pt(10.0))]
}

/// A button as the top bar has them (`.topbtn`): square, a hairline round its word; `main`: filled.
pub(crate) fn topbtn(id: impl Into<ElementId>, label: String, main: bool) -> Stateful<Div> {
    // The track theme lights the ground instead of the air around, and has thinner words.
    let soft = orbiterm_ui::shape::current().soft_lines;
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .px(pt(9.0))
        .py(pt(3.0))
        .border_1()
        .whitespace_nowrap()
        .cursor(orbiterm_ui::shape::pointer())
        .role(Role::Button)
        .aria_label(label.clone())
        .map(|d| {
            if main {
                d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(if soft { FontWeight::SEMIBOLD } else { FontWeight::BOLD })
            } else {
                d.border_color(orbiterm_ui::shape::frame()).text_color(c("dim"))
            }
        })
        .hover(move |s| {
            let s = s.border_color(c("accent"));
            let s = if soft { s } else { s.shadow(glow(0.35)) };
            match (main, soft) {
                (true, _) => s.bg(c("accent-soft")),
                (false, true) => s.bg(ca("accent", 0.08)).text_color(c("hi")),
                (false, false) => s.text_color(c("hi")),
            }
        })
        .child(label)
}

/// The browser's own cross of a search field with something in it (`type=search`). A click empties the field.
pub(crate) fn clear_find(field: &Entity<gpui_base::input::InputState>, cx: &App) -> Option<Stateful<Div>> {
    let full = !field.read(cx).value().is_empty();
    full.then(|| {
        div()
            .id("clear-find")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .ml(pt(4.0))
            .size(pt(10.0))
            .rounded_full()
            .bg(white().opacity(0.25))
            .text_color(c("bg"))
            // The press stays with the field, which keeps the caret.
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(glyph::sign(glyph::CLOSE, 7.0))
    })
}

/// A text of the catalogs, when they have it.
pub(crate) fn known(key: &str) -> Option<String> {
    Some(orbiterm_base::t(key)).filter(|s| s != key)
}

/// "A", "A and B", "A, B, and C".
pub(crate) fn and_list(items: &[&str]) -> String {
    let turkish = orbiterm_base::i18n::lang() == "tr";
    let and = if turkish { "ve" } else { "and" };
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [a, b] => format!("{a} {and} {b}"),
        [rest @ .., last] => format!("{}{} {and} {last}", rest.join(", "), if turkish { "" } else { "," }),
    }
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
