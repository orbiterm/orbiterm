//! Orbiterm's community screens, drawn with GPUI: the roadmap with the Build board, the feed of events, the notifications
//! inbox, the feedback window with the restrictions and appeals, the admins' moderation, the first launch's welcome, "what's
//! new" after an update, and the update button's notices.

#![allow(clippy::type_complexity, clippy::too_many_arguments, clippy::result_large_err)]

pub mod chrome;
pub mod common;
pub mod feed;
pub mod feedback;
pub mod flame;
pub mod inbox;
pub mod moderation;
pub mod notes;
pub mod rich;
pub mod roadmap;
pub mod welcome;

use gpui::*;

/// What the screens here need once, before the first window.
pub fn init(_cx: &mut App) {}
