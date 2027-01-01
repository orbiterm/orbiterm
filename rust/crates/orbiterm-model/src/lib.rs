//! What the app keeps about its chats and terminals.

pub mod acct_chat;
pub mod accounts;
pub mod aicolors;
pub mod chats_view;
pub mod import;
pub mod inbox;
pub mod input;
pub mod launch;
pub mod leveldb;
pub mod names;
pub mod places;
pub mod plist;
pub mod session;
pub mod shortcuts;
pub mod sidebar;
pub mod slots;
pub mod termlook;
pub mod trash;
pub mod util;
pub mod webstore;
pub mod worktree;

/// Streamer mode, which every screen asks: it sits in the base with the texts.
pub use orbiterm_base::streamer;
