//! Orbiterm's overlay screens: the Ring (shortcut wheel), the folder picker for a new terminal, Clean Up and the danger alarm.
//!
//! How the app uses it:
//! - `set_host(Rc<dyn Host>, cx)` once, with what only the app can do (every method has a harmless default).
//! - `start_triggers(cx)` once: the four-finger click (Mac) and Ctrl + middle click (Windows) open the Ring.
//! - `Watch::start(…)` once, kept: the rounds. Its `view()` goes over the main window, `set_active` hears every focus change.
//! - `open_ring(at, window, cx)` (the key), `open_picker(Options, window, cx)` (new terminal / new worktree), `open_cleanup`.
//! - `close_picker(window, cx)` when the worktree asked for in the picker is there, before its terminal opens.
//! - `push(name, json)` from the app's `CleanupHost::push`.

mod cleanup_page;
mod cleanup_parts;
mod cleanup_summary;
mod cleanup_view;
mod feed;
mod finder;
mod host;
mod icons;
mod motion;
pub mod picker;
pub mod places;
mod ring;
mod triggers;
pub mod watch;
pub mod slots;

pub use host::{AskAis, Host, set_host};
pub use picker::{Options, close_picker, open_picker};
pub use ring::open_ring;
pub use triggers::start_triggers;
pub use cleanup_page::open_cleanup;
pub use feed::push;
pub use watch::{Alarm, StripDismissed, Watch};

/// What the overlay tells the app happened.
#[derive(Clone, Debug)]
pub enum Event {
    /// A runaway or leftover program (pid) was ended: the orbit map may blow it up.
    BlowUp(i32),
    /// A closed terminal's leftovers (its id) were ended.
    TerminalGone(String),
}
