//! Source Control, worktrees and shipping, and the file side: the git and gh work of Orbiterm as typed state and actions
//! for the screens. Git runs the user's own `git` and `gh` exactly as the Mac and Windows apps do (same flags,
//! environment and timeouts, no prompts).

pub mod actions;
pub mod diff;
pub mod editor;
pub mod file_icons;
pub mod fsx;
pub mod history;
pub mod repos;
pub mod run;
pub mod ship;
pub mod ship_ops;
pub mod ship_state;
pub mod text;
pub mod trash;
pub mod worktrees;
pub mod nudge;
pub mod shellfiles;
pub mod files;
pub mod ship_sheet;
pub mod model_source;
