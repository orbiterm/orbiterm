//! The community feed (community.js, feed.js, feed-draw.js, Messages.swift's FeedPanel) and what goes with it: head to head
//! with a friend and the weekly goal's moment.
//!
//! The feed is no page: a few lines that slide in, stay five seconds and dissolve. `KillFeed` draws them; the app gives it a
//! see-through window of its own at the top left corner of the screen, which never takes a click or the focus.

pub mod goal;
pub mod killfeed;
pub mod line;
pub mod rivalry;

pub use killfeed::KillFeed;
pub use rivalry::{Person, Rivalry};
