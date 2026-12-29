//! Orbiterm's server: the signed client, the account, the leaderboard, messages, friends, notes and updates. Everything the
//! old Swift (Mac) and Electron (Windows) apps did against the API, as typed functions for the native UI to call.
//!
//! `client` is the base: every module takes a `&Client`. `cloud` runs this computer's side (identity, heartbeat, usage,
//! updates) and `live` is the line the API pushes events into. `takeover` brings the old app's sign-in over, once.

// ApiError carries the whole reply for the few answers that need it; the calls are rare, so its size costs nothing.
#![allow(clippy::result_large_err)]

pub mod account;
pub mod activity;
pub mod attachments;
pub mod badges;
pub mod client;
pub mod cloud;
pub mod comments;
pub mod feed;
pub mod feedback;
mod keyfile;
pub mod leaderboard;
pub mod live;
pub mod messages;
pub mod network;
pub mod notesocket;
pub mod orbited;
pub mod orbs;
pub mod pictures;
pub mod platform;
pub mod profanity;
pub mod profile;
pub mod roadmap;
pub mod safeopen;
pub mod social;
pub mod takeover;
pub mod unseal;
pub mod updates;
pub mod xp;

pub use client::{ApiError, ApiResult, Client};
pub use cloud::{Cloud, CloudEvent, Host};
