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

/// The font colour emoji come from.
pub fn emoji_font() -> SharedString {
    if cfg!(target_os = "macos") { "Apple Color Emoji".into() } else { "Segoe UI Emoji".into() }
}

/// The font of messages and names: the system's, as messages.css has it.
pub fn sans() -> SharedString {
    if cfg!(target_os = "macos") { ".SystemUIFont".into() } else { "Segoe UI".into() }
}
