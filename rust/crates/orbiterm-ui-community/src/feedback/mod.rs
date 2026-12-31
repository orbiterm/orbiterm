//! The feedback window (words, photos and videos, sending with progress) and the restrictions and appeals screens.
//!
//! `open` shows the feedback window over the window it is called with (the activity bar's speech bubble, the menu's Feedback).
//! `restrictions::open` shows the restrictions; `restrictions::{refresh, chip, model, open_if_suspended}` are what the top bar
//! and the app's timers call.

mod compose;
mod files;
mod parts;
mod quick;
mod still;
mod video;
pub mod restrictions;

pub use compose::{FeedbackWindow, open};
