#![allow(clippy::type_complexity, clippy::too_many_arguments, clippy::collapsible_match)]
//! Orbiterm's friends and messages screens.

pub mod body;
pub mod chat;
pub mod data;
pub mod emoji;
pub mod friends;
pub mod notice;
pub mod parts;
pub mod store;
pub mod text;

use gpui::SharedString;

/// The font of an emoji: the system's own, which falls back to its colour emoji font (naming that font itself loads no glyphs).
pub fn emoji_font() -> SharedString {
    sans()
}

/// The font of messages and names: the system's, as messages.css has it.
pub fn sans() -> SharedString {
    if cfg!(target_os = "macos") { ".SystemUIFont".into() } else { "Segoe UI".into() }
}
