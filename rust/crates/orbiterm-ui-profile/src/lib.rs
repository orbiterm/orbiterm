//! Orbiterm's profile, leaderboard, account, share card and year-end Wrap screens, drawn with GPUI.
//!
//! Pages: `profile` (yours and anybody's, with `edit`, `stats`, `badges`, `ghcal`, `comments`), `leaderboard` (with `flame`),
//! `account` (a settings pane and a sheet), `sharecard`, `wrapped`. Views for the top bar: `orb` (the ORB popover) and
//! `level` (the level/XP chip). `common` holds what they share.

// The server's error type is big; every call that returns it is on a background task, not a hot path.
#![allow(clippy::result_large_err)]
// Fields kept for the app crate and for fork-written helpers that mirror the JS one for one.
#![allow(dead_code, clippy::type_complexity, clippy::too_many_arguments)]

pub mod account;
pub mod badge_art;
pub mod board_week;
pub mod badges;
pub mod comments;
pub mod common;
pub mod edit;
pub mod flame;
pub mod ghcal;
pub mod leaderboard;
pub mod level;
pub mod orb;
pub mod profile;
pub mod sharecard;
pub mod stats;
pub mod wrapped;

use gpui::*;

/// What the screens here need once, before the first window.
pub fn init(_cx: &mut App) {}

/// Opens the profile page of a person (`"me"` for your own) in a tab.
pub fn open_profile(id: &str, window: &mut Window, cx: &mut App) {
    profile::open(id, window, cx);
}

/// Opens the leaderboard in a tab.
pub fn open_leaderboard(window: &mut Window, cx: &mut App) {
    leaderboard::open(window, cx);
}
