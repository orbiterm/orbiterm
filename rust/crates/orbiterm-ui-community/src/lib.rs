//! Orbiterm's community screens, drawn with GPUI: the roadmap with the Build board, the feed of events, the notifications
//! inbox, the feedback window with the restrictions and appeals, the admins' moderation, the first launch's welcome, "what's
//! new" after an update, and the update button's notices.
//!
//! Each area is a module behind a feature of its own (all on by default), so one can be built while another is being written:
//! `cargo check -p orbiterm-ui-community --no-default-features --features roadmap`.

pub mod chrome;
pub mod common;
pub mod notes;
pub mod rich;

#[cfg(feature = "feed")]
pub mod feed;
#[cfg(feature = "feedback")]
pub mod feedback;
#[cfg(feature = "inbox")]
pub mod inbox;
#[cfg(feature = "moderation")]
pub mod moderation;
#[cfg(feature = "roadmap")]
pub mod roadmap;
#[cfg(feature = "welcome")]
pub mod welcome;

use gpui::*;

/// What the screens here need once, before the first window.
pub fn init(_cx: &mut App) {}
