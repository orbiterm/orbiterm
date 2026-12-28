//! The community feed (community.js, feed.js, feed-draw.js, Messages.swift's FeedPanel) and what goes with it: head to head
//! with a friend and the weekly goal's moment.
//!
//! Today's feed is no page: it is a few lines in the top left corner that slide in, stay five seconds and dissolve. On the
//! Mac they sit on a see-through panel over whatever app is in front; Windows draws them over the dashboard. Here they are
//! a view (`KillFeed`) the main window places over its content, at the top left under the bar, with clicks passing through.

pub mod goal;
pub mod killfeed;
pub mod line;
pub mod rivalry;

pub use killfeed::KillFeed;
pub use rivalry::{Person, Rivalry};
