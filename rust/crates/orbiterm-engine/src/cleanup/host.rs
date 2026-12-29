//! What Cleanup asks of the app: its chats, terminals, worktrees and helpers.
use super::*;

/// A session's root process: a pty session's shell (the app's own child), or the screen daemon of one an older build left.
#[derive(Clone, Debug)]
pub struct SessionRoot {
    pub pid: Pid,
    pub started: u64,
}

/// A card's memory: its whole session's tree and its heaviest parts.
#[derive(Clone, Debug, Default)]
pub struct Tree {
    pub bytes: u64,
    pub top: Vec<(String, u64)>,
}

/// A closed terminal's leftover process (Runaways.left).
#[derive(Clone, Debug)]
pub struct Leftover {
    pub pid: Pid,
    pub cwd: String,
    pub started: f64,
}

/// A runaway (Runaways.found): what it burns.
#[derive(Clone, Debug)]
pub struct RunawayItem {
    pub pid: Pid,
    pub name: String,
    /// Percent of a core.
    pub cpu: f64,
    /// CPU time used, seconds.
    pub cpu_time: f64,
}

/// A live chat as the window system tells it.
#[derive(Clone, Debug, Default)]
pub struct ChatBrief {
    pub id: String,
    /// busy, waiting or idle.
    pub status: String,
    pub status_since: f64,
    pub pid: Option<Pid>,
    pub cwd: String,
    /// The AI's name as a worktree's "in use" message names it (WorktreeNudge.name).
    pub display_name: String,
}

/// A chat Clean Up may list (MainWindowController.cleanupChats).
#[derive(Clone, Debug, Default)]
pub struct ChatCandidate {
    pub brief: ChatBrief,
    /// When the user last typed in it (ms).
    pub last_input: f64,
    pub in_front: bool,
    /// Why ending it would end more than listed (another chat in its terminal, the app itself).
    pub blocker: Option<String>,
    pub title: String,
    /// claude, codex, agy or cursor.
    pub ai: String,
    pub ai_name: String,
}

/// The memory of the computer in Clean Up's words (MemoryWatch.State).
#[derive(Clone, Debug, Default)]
pub struct MemState {
    pub ram: u64,
    pub used: u64,
    pub free: u64,
    pub swap: u64,
    /// fine, low or out.
    pub pressure: String,
    /// What the apps and the compressed memory hold (the picture's scale).
    pub appc: u64,
}

/// The repo a folder is in (Worktrees.info).
#[derive(Clone, Debug, Default)]
pub struct WorktreeInfoLite {
    pub main: String,
    pub branch: String,
    pub linked: bool,
}

/// An entry of `git worktree list`.
#[derive(Clone, Debug, Default)]
pub struct GitWorktree {
    pub path: String,
    pub branch: Option<String>,
    pub locked: bool,
    pub prunable: bool,
}

/// What is known of a worktree's work (Git.CleanupProof).
#[derive(Clone, Debug, Default)]
pub struct WorktreeProof {
    pub key: String,
    pub unknown: bool,
    pub text: String,
    pub done: bool,
    pub files: i64,
}

/// How moving a worktree to the Trash went (WorktreeShip.cleanupTrash).
#[derive(Clone, Debug, Default)]
pub struct TrashResult {
    pub ok: bool,
    pub sha: String,
    pub title: String,
    pub text: String,
}

/// What came of asking a chat's window to end it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EndChat {
    Ended,
    /// Edits to its env file aren't saved: the window asks about them, and the chat goes on.
    EnvUnsaved,
    NoWindow,
}

/// What Clean Up asks of the rest of the app. The ones with a default say "nothing known".
pub trait CleanupHost: Send + Sync + 'static {
    /// This build's sessions' roots among `pids` (Detached.sessionRoots; on Windows the terminals whose parent is the session host).
    fn session_roots(&self, pids: &[Pid]) -> Vec<SessionRoot>;
    /// The AIs' own processes the engine found (MemoryWatch.aiPids).
    fn ai_pids(&self) -> Vec<Pid>;
    /// The cards' memory (MemoryWatch.publish).
    fn publish_trees(&self, trees: HashMap<Pid, Tree>);
    fn leftovers(&self) -> Vec<Leftover>;
    fn runaways(&self) -> Vec<RunawayItem>;
    /// Whether a leftover is one of this build's terminals'.
    fn own_leftover(&self, pid: Pid) -> bool;
    fn chats(&self) -> Vec<ChatCandidate>;
    fn live_briefs(&self) -> Vec<ChatBrief> {
        Vec::new()
    }
    fn brief(&self, sid: &str) -> Option<ChatBrief>;
    /// Ends a chat as its window's End does.
    fn end_chat(&self, sid: &str) -> EndChat;
    fn memory(&self) -> MemState;
    /// A fresh look at the memory (MemoryWatch.refresh).
    fn refresh_memory(&self) {}
    /// Processes that are sessions' own daemons or shells: never ended as programs.
    fn daemons(&self) -> HashSet<Pid> {
        HashSet::new()
    }
    /// The app's own processes (never part of a program).
    fn own_pids(&self) -> HashSet<Pid> {
        HashSet::new()
    }
    fn streamer_on(&self) -> bool {
        false
    }
    fn streamer_fake(&self, _kind: &str, text: &str) -> String {
        text.to_owned()
    }
    fn streamer_project(&self, path: &str) -> String {
        path.to_owned()
    }
    /// A folder's repo (Worktrees.info).
    fn worktree_info(&self, _cwd: &str) -> Option<WorktreeInfoLite> {
        None
    }
    /// A path with its links resolved (Worktrees.real).
    fn real_path(&self, path: &str) -> String {
        std::fs::canonicalize(path).map_or_else(|_| path.to_owned(), |p| p.to_string_lossy().into_owned())
    }
    /// The folders of this build's chats (MainWindowController.cleanupFolders).
    fn worktree_folders(&self) -> Vec<String> {
        Vec::new()
    }
    fn worktree_list(&self, _main: &str) -> Vec<GitWorktree> {
        Vec::new()
    }
    /// The key that tells whether a worktree changed since its proof was made (Git.cleanupProofKey).
    fn worktree_proof_key(&self, _top: &str) -> String {
        String::new()
    }
    fn worktree_proof(&self, _top: &str) -> WorktreeProof {
        WorktreeProof { unknown: true, ..Default::default() }
    }
    /// The branch's last commit and the newest file changed since (ms since 1970); 0 when unknown.
    fn worktree_last_change(&self, _top: &str) -> f64 {
        0.0
    }
    fn worktree_trash(&self, _top: &str, _main: &str, _branch: &str) -> TrashResult {
        TrashResult::default()
    }
    /// For the page, when it is open.
    fn tell(&self, news: News);
}
