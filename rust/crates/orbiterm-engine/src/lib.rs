//! The watcher: every Claude, Codex, Antigravity and Cursor session on this computer, what it does and whose turn it is.

#![allow(clippy::type_complexity, clippy::unnecessary_sort_by)]

pub mod agy;
pub mod agy_rewind;
pub mod chat_paths;
pub mod claude;
pub mod cleanup;
pub mod engine;
pub mod codex;
pub mod cursor;
pub mod history;
pub mod last_reply;
pub mod lines;
mod links;
pub mod memory;
pub mod model;
pub mod processes;
pub mod record;
pub mod runaways;
mod shellfiles;
pub mod snapshot;
pub mod sqlite;
pub mod state;
pub mod support;
pub mod usage_glue;
pub mod view;
pub mod whose;


pub use engine::{Engine, GitSources};
use orbiterm_base::links::{Launch, Links};
use std::collections::HashSet;
pub use state::EngineEvent;

/// A Claude account as the engine needs it (its registry, its limits file).
#[derive(Clone, Debug, Default)]
pub struct ClaudeAccountInfo {
    pub id: String,
    /// None: the default account (Claude's own folder).
    pub dir: Option<String>,
    pub label: String,
    pub initial: String,
    pub hue: String,
    pub email: String,
    pub org_id: String,
    pub org_name: String,
    pub plan: String,
    /// The file its status line writes its limits to.
    pub limits_path: Option<String>,
}

/// A session as Source Control lists it.
#[derive(Clone, Debug, Default)]
pub struct GitSession {
    pub id: String,
    pub name: String,
    pub title: String,
    pub status: String,
    pub live: bool,
    pub cwd: String,
}

/// What a folder is of a git repo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeInfo {
    /// The main repo's folder, and the root of the working copy the folder is in.
    pub main: String,
    pub top: String,
    pub branch: String,
    /// The folder's path inside `top`.
    pub sub: String,
    /// A linked worktree, not the repo itself.
    pub linked: bool,
}

/// What the engine asks of the rest of the app: chat names, Claude accounts, worktrees. The defaults say "nothing known".
pub trait Host: Send + Sync + 'static {
    /// The name a chat has in the sidebar (a rename), else `fallback` (ChatNames.resolve).
    fn chat_title(&self, _id: &str, _conversation: Option<&str>, fallback: &str) -> String {
        fallback.to_owned()
    }
    /// Claude's own /rename wrote a title (ChatNames.noteCustom); `when` dates it (a reader of the transcript's file) when the chat is not live.
    fn note_custom_title(&self, _id: &str, _title: &str, _live: bool, _when: &dyn Fn(f64) -> Option<f64>) {}
    /// The saved chats still on disk: names remembered for others go (ChatNames.prune).
    fn prune_chat_names(&self, _keep: &HashSet<String>) {}
    /// Every Claude account, the default first. Empty: only Claude's own folder.
    fn claude_accounts(&self) -> Vec<ClaudeAccountInfo> {
        Vec::new()
    }
    fn worktree_info(&self, _cwd: &str) -> Option<WorktreeInfo> {
        None
    }
    /// The AIs a shell command opens in a terminal of their own.
    fn opens(&self, _command: &str) -> HashSet<&'static str> {
        HashSet::new()
    }
    /// Who works for whom: `live` is each live session's id and pid, `launches` the commands that opened one.
    fn links(&self, _live: &[(String, i32)], _launches: &[Launch]) -> Links {
        Links::default()
    }
    /// Once at start: the accounts' MCP servers follow the default account's, and the account new terminals start with is
    /// checked (ClaudeAccounts.syncMcp, checkPicked). It runs on the engine's thread.
    fn sync_claude_accounts(&self) {}
    /// True: the engine only reads. It installs no status line script or hooks and starts no Codex or Antigravity to ask
    /// for their limits (for trying it on real data).
    fn read_only(&self) -> bool {
        false
    }
}
