//! What the list and the accounts need to know of git worktrees. The answers come from the git crate (read from files only);
//! it hands them over with `set_source` once at launch. Until then no folder is in a worktree.

use crate::util::folder_key;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

/// Where a folder sits in a git repo's worktrees.
#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeInfo {
    /// The main repo's folder (a plain repo's own).
    pub main: String,
    /// The root of the working copy the folder is in: `main` itself, or a linked worktree's folder.
    pub top: String,
    /// The branch checked out there, or the first 7 characters of the commit when it isn't on one.
    pub branch: String,
    /// The folder's path inside `top` ("" at the root, "mac", "mac/Resources", ...).
    pub sub: String,
    /// A worktree made with `git worktree add`, not the repo itself.
    pub linked: bool,
}

/// One entry of a worktree's own menu (create, pull request, merge, delete).
#[derive(Clone, Debug, PartialEq)]
pub struct ShipItem {
    pub id: String,
    pub title: String,
    pub enabled: bool,
}

/// What a worktree's header says on its right (`+42 -7`, `#48 ok`, `merged`, `deleted`) and its menu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShipView {
    pub text: String,
    pub deleted: bool,
    pub items: Vec<ShipItem>,
}

pub trait WorktreeSource: Send + Sync {
    /// What `cwd` is, by its `.git` (None: not in a repo, or not an absolute path).
    fn info(&self, cwd: &str) -> Option<WorktreeInfo>;
    /// Whether `dir` is the root of a linked worktree: one look at its `.git`, for a list of many folders.
    fn linked_root(&self, _dir: &str) -> bool {
        false
    }
    /// The path with links resolved (as given when it doesn't exist).
    fn real(&self, cwd: &str) -> String {
        cwd.to_owned()
    }
    /// The state of a linked worktree on the list. `streamer`: the made-up names mode (the menu names no branch).
    fn ship(&self, _top: &str, _streamer: bool) -> ShipView {
        ShipView::default()
    }
    /// The list shows this worktree now (its state is kept fresh), or no longer does.
    fn watch(&self, _top: &str, _on: bool) {}
}

struct NoWorktrees;
impl WorktreeSource for NoWorktrees {
    fn info(&self, _: &str) -> Option<WorktreeInfo> {
        None
    }
}

static SOURCE: LazyLock<RwLock<Arc<dyn WorktreeSource>>> = LazyLock::new(|| RwLock::new(Arc::new(NoWorktrees)));

pub fn set_source(source: Arc<dyn WorktreeSource>) {
    *SOURCE.write() = source;
}

pub fn source() -> Arc<dyn WorktreeSource> {
    SOURCE.read().clone()
}

/// Folders outside any repo, their links followed, and when that was read. The git crate keeps what it reads of a folder for 30
/// seconds; this is the one part of the answer it reads anew each time, a walk over the disk per folder at every look at the list.
static PLACES: LazyLock<Mutex<HashMap<String, (String, Instant)>>> = LazyLock::new(Mutex::default);

/// The key of the folder a path leads to (its links followed: two spellings of one folder are one card), and what it is of a repo.
pub fn place(source: &dyn WorktreeSource, cwd: &str) -> (String, Option<WorktreeInfo>) {
    if let Some(i) = source.info(cwd) {
        // Read with the links followed already: no second look at the disk.
        let key = if i.sub.is_empty() { folder_key(&i.top) } else { folder_key(&format!("{}/{}", i.top, i.sub)) };
        return (key, Some(i));
    }
    let mut places = PLACES.lock();
    if let Some((key, at)) = places.get(cwd)
        && at.elapsed() < Duration::from_secs(30)
    {
        return (key.clone(), None);
    }
    let key = folder_key(&source.real(cwd));
    if places.len() > 2000 {
        places.clear();
    }
    places.insert(cwd.to_owned(), (key.clone(), Instant::now()));
    (key, None)
}
