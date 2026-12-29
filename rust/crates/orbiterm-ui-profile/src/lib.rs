//! Orbiterm's profile, leaderboard, account, share card and year-end Wrap screens, drawn with GPUI.
//!
//! Pages: `profile` (yours and anybody's, with `edit`, `stats`, `badges`, `ghcal`, `comments`), `leaderboard` (with `flame`),
//! `account` (a settings pane and a sheet), `sharecard`. `wrapped` is the season's story. Views for the top bar: `orb` (the ORB
//! popover) and `level` (the level/XP chip). `common` holds what they share.

// The server's error type is big; every call that returns it is on a background task, not a hot path.
#![allow(clippy::result_large_err, clippy::type_complexity)]

pub mod account;
pub mod badge_art;
mod badge_reveal;
mod badge_shade;
mod board_rank;
mod board_week;
pub mod badges;
mod card;
pub mod comments;
pub mod common;
pub mod edit;
pub mod flame;
pub mod ghcal;
mod hero;
pub mod leaderboard;
pub mod level;
mod glow;
pub mod mine;
pub mod orb;
mod orbited_sky;
mod privacy;
pub mod profile;
pub mod sharecard;
pub mod slides;
mod staging;
pub mod stats;
mod story;
mod wrap;
pub mod wrapped;

use gpui::*;

/// What the screens here need once, before the first window.
pub fn init(cx: &mut App) {
    badge_art::hook();
    privacy::init(cx);
    staging::init(cx);
}

/// Opens the profile page of a person (`"me"` for your own) in a tab.
pub fn open_profile(id: &str, window: &mut Window, cx: &mut App) {
    profile::open(id, window, cx);
}

/// The same, with the Back button naming the page it came from ("friends").
pub fn open_profile_from(id: &str, from: &str, window: &mut Window, cx: &mut App) {
    profile::open_with(id, profile::Opts { from: Some(from.to_owned()), ..Default::default() }, window, cx);
}

/// Opens the leaderboard in a tab.
pub fn open_leaderboard(window: &mut Window, cx: &mut App) {
    leaderboard::open(window, cx);
}
