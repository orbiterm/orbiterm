//! The env panel: a project's env files, shared with a team: history, people, invites and sync. Everything but the drawing.
//! The app gives `EnvSync` an `EnvClient` (its signed requests); screens read view models and call actions.

pub mod actions;
pub mod api;
mod clock;
pub mod editor;
pub mod files;
pub mod git;
pub mod history;
pub mod hub;
mod installed;
pub mod kit;
pub mod link;
pub mod people;
pub mod share_sheet;
pub mod merge;
pub mod streamer;
pub mod sync;
pub mod types;

pub use api::{ApiReply, EnvClient, EnvEvent, Msg};
pub use editor::EditorModel;
pub use sync::{EnvSync, LinkFor};
