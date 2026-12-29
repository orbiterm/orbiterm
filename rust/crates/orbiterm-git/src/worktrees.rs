//! Worktrees: where a folder sits among a repo's worktrees (files only, no git process), the names a new one may have,
//! what is copied into it, the sheet that makes one, and `git worktree add` (Worktrees.swift, Git.swift `describe` and
//! `addWorktree`, web/worktree.js). Making a worktree exists on the Mac only today; here it is the same on both systems.

mod copy;
mod create;

pub use copy::{CopyResult, copy, copy_list, copy_names};
pub use create::{AddError, AddKind, Added, CreateFail, Created, Step, StepState, WorktreeEvent, add_worktree, create, partial_summary, problem_text, steps};

use std::collections::{HashMap, HashSet};
use std::path::Path;

use orbiterm_base::folders::tildify;
use orbiterm_base::{now_ms, prefs, t, tp};
use parking_lot::Mutex;
use serde::Serialize;

use crate::fsx;
use crate::run::{commit_of, exec, git, no_hooks, read, said, strs, text, Opts};

/// Where a folder sits in a git repo's worktrees.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct WorktreeInfo {
    /// The main repo's folder (a plain repo's own).
    pub main: String,
    /// The root of the working copy the folder is in: `main` itself, or a linked worktree's folder.
    pub top: String,
    /// The branch checked out there, or the first 7 characters of the commit when it isn't on one.
    pub branch: String,
    /// The folder's path inside `top` ("" at the root, "mac", "mac/Resources", ...).
    pub sub: String,
    /// Made with `git worktree add` (its `.git` is a file that points into the main repo's), not the repo itself.
    pub linked: bool,
}

type InfoCache = HashMap<String, (Option<WorktreeInfo>, f64)>;
static CACHE: Mutex<Option<InfoCache>> = Mutex::new(None);

fn is_abs(p: &str) -> bool {
    p.starts_with('/') || p.as_bytes().get(1) == Some(&b':') || p.starts_with("\\\\")
}

/// The path with links resolved (as given, folded, when it doesn't exist).
pub fn real(p: &str) -> String {
    match std::fs::canonicalize(p) {
        Ok(r) => {
            let s = r.to_string_lossy().into_owned();
            fsx::standard(s.strip_prefix(r"\\?\").unwrap_or(&s))
        }
        Err(_) => fsx::standard(p),
    }
}

/// The path with links resolved as far as it exists: a missing tail is kept as written (a folder just deleted).
pub fn real_up(p: &str) -> String {
    let mut tail: Vec<String> = vec![];
    let mut cur = fsx::standard(p);
    while !Path::new(&cur).exists() {
        let up = fsx::parent(&cur);
        if up == cur || up.is_empty() {
            return fsx::standard(p);
        }
        tail.push(fsx::leaf(&cur));
        cur = up;
    }
    let mut out = real(&cur);
    for n in tail.iter().rev() {
        out = format!("{}/{n}", out.trim_end_matches('/'));
    }
    out
}

/// What `cwd` is, by its `.git`: a repo, a linked worktree (of a repo or of a bare one), or neither (None: a submodule is a
/// repo of its own, and a folder under the home folder's own repo isn't in one). Only a few file reads, kept 30 seconds.
pub fn info(cwd: &str) -> Option<WorktreeInfo> {
    if !is_abs(cwd) {
        return None;
    }
    let now = now_ms();
    if let Some((i, at)) = CACHE.lock().as_ref().and_then(|m| m.get(cwd).cloned())
        && now - at < 30_000.0
    {
        return i;
    }
    let found = read_info(cwd);
    let mut g = CACHE.lock();
    let m = g.get_or_insert_with(HashMap::new);
    if m.len() > 2000 {
        m.clear();
    }
    m.insert(cwd.to_string(), (found.clone(), now));
    found
}

/// Forgets what was read (a worktree was just made or removed).
pub fn forget() {
    *CACHE.lock() = None;
}

fn same_path(a: &str, b: &str) -> bool {
    if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b }
}

fn read_info(cwd: &str) -> Option<WorktreeInfo> {
    // Through links: a repo reached by a symlink is the same repo (one card in the chats list).
    let mut dir = real(cwd);
    let cwd = dir.clone();
    let home = fsx::home();
    loop {
        if dir == "/" || dir.is_empty() || same_path(&dir, &home) || (dir.len() <= 3 && dir.ends_with(['/', ':'])) {
            return None;
        }
        let git = format!("{dir}/.git");
        let md = std::fs::metadata(&git);
        if let Ok(md) = md {
            let sub = relative(&cwd, &dir);
            if md.is_dir() {
                return Some(WorktreeInfo { main: dir.clone(), top: dir, branch: branch_of_head(&format!("{git}/HEAD")), sub, linked: false });
            }
            let txt = std::fs::read_to_string(&git).ok()?;
            let at = txt.find("gitdir:")?;
            let mut gitdir = txt[at + 7..].lines().next().map(|l| l.trim().to_string()).unwrap_or_default();
            if !is_abs(&gitdir) {
                gitdir = fsx::standard(&format!("{dir}/{gitdir}"));
            } else {
                gitdir = fsx::standard(&gitdir);
            }
            // A submodule's: a repo of its own.
            if is_submodule_gitdir(&gitdir) {
                return Some(WorktreeInfo { main: dir.clone(), top: dir, branch: branch_of_head(&format!("{gitdir}/HEAD")), sub, linked: false });
            }
            let head = branch_of_head(&format!("{gitdir}/HEAD"));
            if let Some(w) = gitdir.find("/.git/worktrees/") {
                return Some(WorktreeInfo { main: gitdir[..w].to_string(), top: dir, branch: head, sub, linked: true });
            }
            // A worktree of a bare repo: its folder is in `commondir` (relative to the worktree's own git folder).
            if let Ok(common) = std::fs::read_to_string(format!("{gitdir}/commondir")) {
                let c = common.trim();
                let resolved = if is_abs(c) { fsx::standard(c) } else { fsx::standard(&format!("{gitdir}/{c}")) };
                let main = resolved.strip_suffix("/.git").map(String::from).unwrap_or(resolved);
                return Some(WorktreeInfo { main, top: dir, branch: head, sub, linked: true });
            }
            return Some(WorktreeInfo { main: dir.clone(), top: dir, branch: head, sub, linked: false });
        }
        let up = fsx::parent(&dir);
        if up == dir {
            return None;
        }
        dir = up;
    }
}

/// A submodule's git folder: `.git/modules/<name>`, also inside a worktree's own (`.git/worktrees/<wt>/modules/<name>`).
fn is_submodule_gitdir(gitdir: &str) -> bool {
    match gitdir.rfind("/.git/") {
        None => gitdir.contains("/modules/"),
        Some(i) => {
            let tail = &gitdir[i + 6..];
            tail.starts_with("modules/") || tail.contains("/modules/")
        }
    }
}

/// `ref: refs/heads/<branch>` in a HEAD file gives the branch; else (a commit) its first 7 characters.
fn branch_of_head(path: &str) -> String {
    let Ok(txt) = std::fs::read_to_string(path) else { return String::new() };
    let line = txt.trim();
    match line.strip_prefix("ref: refs/heads/") {
        Some(b) => b.to_string(),
        None => line.chars().take(7).collect(),
    }
}

fn relative(path: &str, top: &str) -> String {
    let p = fsx::standard(path);
    p.strip_prefix(&format!("{top}/")).map(String::from).unwrap_or_default()
}

/// Whether `dir`'s own `.git` is a linked worktree's file (the folder picker's badge), not a submodule's.
pub fn is_linked_root(dir: &str) -> bool {
    let git = format!("{dir}/.git");
    if !Path::new(&git).is_file() {
        return false;
    }
    let Ok(txt) = std::fs::read_to_string(&git) else { return false };
    let Some(at) = txt.find("gitdir:") else { return false };
    if is_submodule_gitdir(&txt[at + 7..]) {
        return false;
    }
    txt.contains("/.git/worktrees/") || txt.contains("/worktrees/")
}

// ---------- names ----------

/// The repo's name and the folder it is in. A bare repo kept as `proj/.bare` (with worktrees beside it) is `proj`.
pub fn home(main: &str) -> (String, String) {
    let mut root = fsx::standard(main);
    if fsx::leaf(&root) == ".bare" {
        root = fsx::parent(&root);
    }
    (fsx::leaf(&root), fsx::parent(&root))
}

/// Where the worktree named `name` of the repo `main` goes: next to it, `<repo>-<name>` (a "/" in the name becomes "-").
pub fn folder(main: &str, name: &str) -> String {
    let (leaf, parent) = home(main);
    format!("{parent}/{leaf}-{}", name.replace('/', "-"))
}

const STARS: [&str; 20] = [
    "vega", "rigel", "lyra", "deneb", "altair", "sirius", "io", "europa", "titan", "callisto", "ganymede", "triton", "oberon", "ariel", "miranda", "phobos", "deimos", "carina", "orion",
    "kepler",
];

/// A name from Orbiterm's space world, the first that isn't taken (as a branch or as a folder next to the repo).
pub fn suggest(branches: &HashSet<String>, folders: &HashSet<String>, main: &str) -> String {
    let leaf = home(main).0;
    if let Some(s) = STARS.iter().find(|s| !branches.contains(**s) && !folders.contains(&format!("{leaf}-{s}"))) {
        return s.to_string();
    }
    let mut n = 1;
    while branches.contains(&format!("work-{n}")) || folders.contains(&format!("{leaf}-work-{n}")) {
        n += 1;
    }
    format!("work-{n}")
}

/// What's wrong with a worktree's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum NameError {
    Empty,
    Chars,
    Shape,
}

impl NameError {
    /// "empty", "chars", "shape": the end of the catalog key.
    pub fn key(self) -> &'static str {
        match self {
            NameError::Empty => "empty",
            NameError::Chars => "chars",
            NameError::Shape => "shape",
        }
    }
}

/// The rules the page checks as it's typed, and git's own `check-ref-format --branch` after it. Letters, digits and
/// `- _ . /` only, so the name is safe as a folder name, as a git argument and on Windows. Ok(name).
pub fn validate(name: &str) -> Result<&str, NameError> {
    if name.is_empty() {
        return Err(NameError::Empty);
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/')) {
        return Err(NameError::Chars);
    }
    if name.chars().count() > 60
        || name.starts_with(['-', '.', '/'])
        || name.ends_with(['/', '.'])
        || name.contains("..")
        || name.contains("//")
        || name.contains("/.")
        || name == "@"
        || name.contains("@{")
        || name.split('/').any(|p| p.ends_with(".lock"))
    {
        return Err(NameError::Shape);
    }
    Ok(name)
}

// ---------- what the name sheet shows ----------

/// Why there is no sheet to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum DescribeError {
    /// The folder is gone.
    Gone,
    NotRepo,
}

/// A thing that stops a worktree from being made yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Problem {
    NoCommits,
    NoPermission,
}

/// The AIs the sheet offers.
pub const AIS: [&str; 5] = ["claude", "codex", "agy", "cursor", "terminal"];
pub const AI_PREF: &str = "worktreeAI";

/// The name an AI is shown with.
pub fn ai_label(id: &str) -> String {
    match id {
        "claude" => "Claude".into(),
        "codex" => "Codex".into(),
        "agy" => "Antigravity".into(),
        "cursor" => "Cursor".into(),
        _ => t("worktree.ai.terminal"),
    }
}

/// What the name sheet needs to know about a repo.
#[derive(Debug, Clone, Serialize)]
pub struct Describe {
    pub repo: String,
    pub main: String,
    /// The folder the worktree goes in, with "~".
    pub parent: String,
    pub parent_abs: String,
    pub sub: String,
    pub linked: bool,
    /// The branch it starts from (empty on a detached HEAD).
    pub base: String,
    /// The short commit.
    pub short: String,
    pub branches: Vec<String>,
    /// Folders next to the repo that start with `<repo>-`.
    pub folders: Vec<String>,
    pub suggest: String,
    pub last_ai: String,
    pub problem: Option<Problem>,
    /// Changes that stay in the main folder.
    pub dirty: usize,
    /// What would be copied.
    pub copy: Vec<String>,
    pub include_file: bool,
}

fn writable(dir: &str) -> bool {
    std::fs::metadata(dir).is_ok_and(|m| m.is_dir() && !m.permissions().readonly()) && {
        #[cfg(unix)]
        {
            use std::ffi::CString;
            CString::new(dir).is_ok_and(|c| unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 })
        }
        #[cfg(not(unix))]
        {
            true
        }
    }
}

/// What the name sheet shows for the folder `raw_dir`.
pub fn describe(raw_dir: &str) -> Result<Describe, DescribeError> {
    let dir = fsx::expand(raw_dir);
    if !fsx::is_dir(&dir) {
        return Err(DescribeError::Gone);
    }
    let info = info(&dir).ok_or(DescribeError::NotRepo)?;
    let top = info.top.clone();
    let (leaf, parent) = home(&info.main);
    let branch = text(&top, &["symbolic-ref", "--short", "-q", "HEAD"]);
    let short = text(&top, &["rev-parse", "--verify", "-q", "--short", "HEAD"]);
    let branches: Vec<String> = read(&top, &["for-each-ref", "--format=%(refname:short)", "refs/heads"]).unwrap_or_default().lines().map(String::from).collect();
    let prefix = format!("{leaf}-");
    let folders: Vec<String> = std::fs::read_dir(&parent)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with(&prefix)).take(2000).collect())
        .unwrap_or_default();
    let bset: HashSet<String> = branches.iter().cloned().collect();
    let fset: HashSet<String> = folders.iter().cloned().collect();
    let saved = prefs::string(AI_PREF).unwrap_or_else(|| "claude".into());
    let problem = if short.is_empty() {
        Some(Problem::NoCommits)
    } else if !writable(&parent) {
        Some(Problem::NoPermission)
    } else {
        None
    };
    // Changes that stay in the main folder: the worktree starts from the last commit.
    let status = read(&top, &["status", "--porcelain=v1", "-z", "--untracked-files=normal"]).unwrap_or_default();
    let entries: Vec<&str> = status.split('\0').collect();
    let (mut dirty, mut i) = (0, 0);
    while i < entries.len() {
        let e = entries[i];
        i += 1;
        if e.chars().count() < 3 {
            continue;
        }
        dirty += 1;
        if e.starts_with('R') || e.starts_with('C') {
            i += 1;
        }
    }
    let (copy, include_file) = copy_list(&top);
    Ok(Describe {
        repo: leaf,
        main: info.main.clone(),
        parent: tildify(&parent),
        parent_abs: parent,
        sub: info.sub.clone(),
        linked: info.linked,
        base: branch,
        short,
        suggest: suggest(&bset, &fset, &info.main),
        branches,
        folders,
        last_ai: if AIS.contains(&saved.as_str()) { saved } else { "claude".into() },
        problem,
        dirty,
        copy,
        include_file,
    })
}

// ---------- the new-worktree sheet ----------

/// What is wrong with the typed name, with the sentence the sheet shows.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum NameCheck {
    Ok { folder: String },
    Empty,
    Chars,
    Shape,
    Head,
    Branch,
    Folder { folder: String },
}

/// The rules the sheet checks as the name is typed.
pub fn check(name: &str, info: &Describe) -> NameCheck {
    if name.is_empty() {
        return NameCheck::Empty;
    }
    if name.chars().any(|c| !(c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-'))) {
        return NameCheck::Chars;
    }
    if name == "HEAD" {
        return NameCheck::Head;
    }
    if validate(name).is_err() {
        return NameCheck::Shape;
    }
    if info.branches.iter().any(|b| b == name) {
        return NameCheck::Branch;
    }
    let folder = format!("{}-{}", info.repo, name.replace('/', "-"));
    if info.folders.iter().any(|f| f.to_lowercase() == folder.to_lowercase()) {
        return NameCheck::Folder { folder };
    }
    NameCheck::Ok { folder }
}

fn plain(s: String) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

impl NameCheck {
    pub fn is_ok(&self) -> bool {
        matches!(self, NameCheck::Ok { .. })
    }
    /// The sentence under the field (plain text; the catalog's markup tags are dropped).
    pub fn message(&self, name: &str) -> Option<String> {
        Some(plain(match self {
            NameCheck::Ok { .. } => return None,
            NameCheck::Empty => t("worktree.err.empty"),
            NameCheck::Chars => t("worktree.err.chars"),
            NameCheck::Shape => t("worktree.err.shape"),
            NameCheck::Head => t("worktree.err.head"),
            NameCheck::Branch => tp("worktree.err.branch", &[("name", name)]),
            NameCheck::Folder { folder } => tp("worktree.err.folder", &[("folder", folder)]),
        }))
    }
}
