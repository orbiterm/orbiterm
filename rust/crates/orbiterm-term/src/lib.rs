//! Orbiterm's terminals. `session` runs a shell in a pty of the app's own, `vt` is libghostty-vt fed with what it prints,
//! `terminal` is the GPUI view that draws it and sends the keys and the mouse back.

pub mod host;
pub mod links;
pub mod session;
pub mod settings;
mod sprites;
pub mod terminal;
pub mod vt;
mod win32_keys;

pub use session::{Launch, Session};
pub use terminal::{TerminalEvent, TerminalView};
