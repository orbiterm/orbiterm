//! Worktrees: where a folder sits among a repo's worktrees (files only, no git process), the names a new one may have,
//! what is copied into it, the sheet that makes one, and `git worktree add` (Worktrees.swift, Git.swift `describe` and
//! `addWorktree`, web/worktree.js). Making a worktree exists on the Mac only today; here it is the same on both systems.

use std::collections::{HashMap, HashSet};
use std::path::Path;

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

// ---------- copying what git doesn't keep ----------

/// What a copy did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CopyResult {
    pub copied: usize,
    pub warnings: Vec<String>,
}

fn inside_real(p: &Path, root: &str) -> bool {
    std::fs::canonicalize(p).map(|r| fsx::standard(r.to_string_lossy().strip_prefix(r"\\?\").unwrap_or(&r.to_string_lossy()))).is_ok_and(|r| r == root || r.starts_with(&format!("{root}/")))
}

/// A plain file copied without ever overwriting.
fn copy_file_new(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut src = std::fs::File::open(from)?;
    let mut new = std::fs::OpenOptions::new();
    new.write(true).create_new(true);
    // Nobody else's until it has the permissions of the file it is a copy of: an .env stays private while it's copied.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    let mut dst = new.open(to)?;
    std::io::copy(&mut src, &mut dst)?;
    if let Ok(md) = src.metadata() {
        let _ = std::fs::set_permissions(to, md.permissions());
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let (f, d) = (e.path(), to.join(e.file_name()));
        let ty = e.file_type()?;
        if ty.is_dir() {
            copy_tree(&f, &d)?;
        } else if ty.is_file() {
            copy_file_new(&f, &d)?;
        } else if ty.is_symlink() {
            // A link is copied as the link it is, never followed.
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(&f)?, &d)?;
        }
    }
    Ok(())
}

/// A whole file or folder at once: a clone on APFS (no room used), else a plain copy.
fn copy_entry(from: &Path, to: &Path, is_dir: bool) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        if let (Ok(a), Ok(b)) = (CString::new(from.as_os_str().as_bytes()), CString::new(to.as_os_str().as_bytes())) {
            // SAFETY: both are valid nul-terminated paths; clonefile never overwrites and doesn't follow a link.
            let r = unsafe { libc::clonefile(a.as_ptr(), b.as_ptr(), 0x0001) };
            if r == 0 {
                return Ok(());
            }
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::AlreadyExists || err.kind() == std::io::ErrorKind::PermissionDenied {
                return Err(err);
            }
        }
    }
    if is_dir { copy_tree(from, to) } else { copy_file_new(from, to) }
}

/// Copies `rel` (paths of the folder `src`, a directory's with a trailing "/") into `dst`: a plain file, or a whole
/// directory as one. Never over something that's there already (skipped, with a warning), nothing that isn't a plain file or
/// a directory (a link in the list is skipped), and nothing outside either folder: a path with `..`, or one that goes
/// through a link out of `src`, isn't copied.
pub fn copy(rel: &[String], src: &str, dst: &str) -> CopyResult {
    let mut out = CopyResult::default();
    let (Ok(sr), Ok(dr)) = (std::fs::canonicalize(src), std::fs::canonicalize(dst)) else {
        out.warnings.push(t("wtship.copy.unreadable"));
        return out;
    };
    let clean = |p: &Path| fsx::standard(p.to_string_lossy().strip_prefix(r"\\?\").unwrap_or(&p.to_string_lossy()));
    let (src_real, dst_real) = (clean(&sr), clean(&dr));
    for entry in rel {
        let is_dir_entry = entry.ends_with('/');
        let path = entry.strip_suffix('/').unwrap_or(entry);
        let parts: Vec<&str> = path.split('/').collect();
        let warn = |key: &str| tp(key, &[("entry", entry)]);
        if path.is_empty() || path.starts_with('/') || parts.contains(&"..") || parts.contains(&"") || parts.iter().any(|p| p.eq_ignore_ascii_case(".git")) {
            out.warnings.push(warn("wtship.copy.notPath"));
            continue;
        }
        let (from, to) = (format!("{src}/{path}"), format!("{dst}/{path}"));
        // What's there to copy: a plain file or a directory itself, not a link to one.
        let Ok(md) = std::fs::symlink_metadata(&from) else { continue };
        if !(md.is_file() || md.is_dir()) {
            out.warnings.push(warn("wtship.copy.notFile"));
            continue;
        }
        if md.is_dir() != is_dir_entry && is_dir_entry {
            continue;
        }
        // The way to it mustn't leave the repo through a link.
        let from_parent = fsx::parent(&from);
        if !inside_real(Path::new(&from_parent), &src_real) {
            out.warnings.push(warn("wtship.copy.outsideRepo"));
            continue;
        }
        if std::fs::symlink_metadata(&to).is_ok() {
            out.warnings.push(warn("wtship.copy.exists"));
            continue;
        }
        // Its folders in the worktree, folder by folder, never through a link: one that is a link stops the copy.
        let mut level = dst.to_string();
        let mut blocked = false;
        for part in &parts[..parts.len() - 1] {
            level = format!("{level}/{part}");
            match std::fs::symlink_metadata(&level) {
                Ok(m) => {
                    if !m.is_dir() {
                        blocked = true;
                        break;
                    }
                }
                Err(_) => {
                    if std::fs::create_dir(&level).is_err() {
                        blocked = true;
                        break;
                    }
                }
            }
        }
        if blocked || !inside_real(Path::new(&fsx::parent(&to)), &dst_real) {
            out.warnings.push(warn("wtship.copy.outsideWorktree"));
            continue;
        }
        match copy_entry(Path::new(&from), Path::new(&to), md.is_dir()) {
            Ok(()) => out.copied += 1,
            Err(e) => {
                let denied = e.kind() == std::io::ErrorKind::PermissionDenied;
                out.warnings.push(warn(if denied { "wtship.copy.noPermission" } else { "wtship.copy.failed" }));
            }
        }
    }
    out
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
        parent: fsx::tildify(&parent),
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

/// What a new worktree would get from the folder `top` that git doesn't keep: the files that match `.worktreeinclude`
/// (`.env*` when there is none) and that git ignores. Git's own matching both times. A directory comes as one entry,
/// with a "/" at its end.
pub fn copy_list(top: &str) -> (Vec<String>, bool) {
    let include_file = std::fs::symlink_metadata(format!("{top}/.worktreeinclude")).is_ok_and(|m| m.is_file());
    let pattern = if include_file { "--exclude-from=.worktreeinclude" } else { "--exclude=.env*" };
    let Some(listed) = git(top, &["ls-files", "--others", "--ignored", "--directory", "-z", pattern], &Opts::read(20).max(8 << 20)).filter(|r| r.ok()) else { return (vec![], include_file) };
    let found: Vec<String> = listed.out_str().split('\0').filter(|s| !s.is_empty()).map(String::from).collect();
    if found.is_empty() {
        return (vec![], include_file);
    }
    // `check-ignore` is the one command that can't be told to take paths literally: "./" keeps a ":" at the start plain.
    let mut input = vec![];
    for f in &found {
        if f.starts_with(':') {
            input.extend_from_slice(b"./");
        }
        input.extend_from_slice(f.as_bytes());
        input.push(0);
    }
    // Exit 1 is "none of them is ignored".
    let literal = vec![("GIT_LITERAL_PATHSPECS".into(), "0".into())];
    let Some(kept) = git(top, &["check-ignore", "--stdin", "-z"], &Opts::read(20).input(input).env(literal)).filter(|r| r.ok()) else { return (vec![], include_file) };
    let ignored: HashSet<String> = kept.out_str().split('\0').filter(|s| !s.is_empty()).map(|s| s.strip_prefix("./").unwrap_or(s).to_string()).collect();
    // Only plain files and directories (a link isn't copied, so it isn't offered).
    let dirs: Vec<&String> = found.iter().filter(|f| f.ends_with('/') && ignored.contains(*f)).collect();
    let plain = found
        .iter()
        .filter(|entry| {
            if !ignored.contains(*entry) {
                return false;
            }
            // Inside a directory that is listed itself: it comes with the directory.
            if dirs.iter().any(|d| *d != *entry && entry.starts_with(d.as_str())) {
                return false;
            }
            let rel = entry.strip_suffix('/').unwrap_or(entry);
            std::fs::symlink_metadata(format!("{top}/{rel}")).is_ok_and(|m| m.is_file() || m.is_dir())
        })
        .cloned()
        .collect();
    (plain, include_file)
}

// ---------- git worktree add ----------

/// Why a worktree wasn't made: the kind tells the sheet where to show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AddKind {
    Repo,
    Name,
    Branch,
    Folder,
    Permission,
    Commits,
    Git,
}

#[derive(Debug, Clone, Serialize)]
pub struct AddError {
    pub kind: AddKind,
    /// In plain words, in the app's language.
    pub error: String,
}

/// A worktree that was made.
#[derive(Debug, Clone, Serialize)]
pub struct Added {
    pub path: String,
    /// Where the AI starts: the same folder inside it as the one picked.
    pub open: String,
    pub branch: String,
    /// What to copy into it.
    pub copy: Vec<String>,
    /// The folder the files are copied from.
    pub source: String,
}

fn add_err(kind: AddKind, error: String) -> AddError {
    AddError { kind, error }
}

fn branch_exists(top: &str, name: &str) -> bool {
    exec(top, &strs(&["show-ref", "--verify", "--quiet", &format!("refs/heads/{name}")]), &Opts::read(10)).is_some_and(|r| r.ok())
}

/// `git worktree add` for the folder `raw_dir` is in: a new branch `name` from its HEAD, in the folder next to the repo.
/// No hooks in any call: a repo that came in a zip can't run one of its own. The repo's filters stay. Nothing is pruned.
/// When git fails half way, what it made is removed again.
pub fn add_worktree(raw_dir: &str, name: &str) -> Result<Added, AddError> {
    let dir = fsx::expand(raw_dir);
    let Some(info) = info(&dir) else { return Err(add_err(AddKind::Repo, t("gitNative.wt.err.noRepo"))) };
    if name == "HEAD" {
        return Err(add_err(AddKind::Name, t("gitNative.wt.err.headName")));
    }
    if let Err(bad) = validate(name) {
        return Err(add_err(AddKind::Name, t(&format!("gitNative.wt.err.{}", bad.key()))));
    }
    let top = info.top.clone();
    let shape = || add_err(AddKind::Name, t("gitNative.wt.err.shape"));
    match exec(&top, &strs(&["check-ref-format", "--branch", name]), &Opts::read(10)) {
        Some(r) if r.ok() => {}
        _ => return Err(shape()),
    }
    if branch_exists(&top, name) {
        return Err(add_err(AddKind::Branch, tp("gitNative.wt.err.branchExists", &[("name", name)])));
    }
    let (leaf, parent) = home(&info.main);
    let folder_path = folder(&info.main, name);
    let taken = || add_err(AddKind::Folder, tp("gitNative.wt.err.folderExists", &[("folder", &fsx::leaf(&folder_path))]));
    if std::fs::symlink_metadata(&folder_path).is_ok() {
        return Err(taken());
    }
    if !writable(&parent) {
        return Err(add_err(AddKind::Permission, tp("gitNative.wt.err.noPermission", &[("leaf", &leaf)])));
    }
    let Some(head) = commit_of(&top, "HEAD") else { return Err(add_err(AddKind::Commits, t("gitNative.wt.err.noCommits"))) };
    // Made here and empty, so what is taken away after a failure is never a folder somebody else made meanwhile.
    match std::fs::create_dir(&folder_path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(taken()),
        Err(_) => return Err(add_err(AddKind::Permission, tp("gitNative.wt.err.noPermission", &[("leaf", &leaf)]))),
    }
    let safe = no_hooks();
    let with = |rest: &[&str]| -> Vec<String> { safe.iter().cloned().chain(rest.iter().map(|s| s.to_string())).collect() };
    let r = exec(&top, &with(&["worktree", "add", "-b", name, "--", &folder_path, &head]), &Opts::change(120));
    if !r.as_ref().is_some_and(|r| r.ok()) {
        let mut why = said(r.as_ref());
        // An old record of a worktree at this path (its folder deleted by hand): not overridden.
        let stale = r.as_ref().is_some_and(|r| r.err_str().contains("already registered"));
        if stale {
            why = t("gitNative.wt.err.staleRecord");
        }
        // What this run made is taken away again; nothing else is touched. A stale record isn't this run's: it stays.
        if !stale {
            let _ = exec(&top, &with(&["worktree", "remove", "--force", "--", &folder_path]), &Opts::change(60));
        }
        if std::fs::symlink_metadata(&folder_path).is_ok()
            && let Err(e) = std::fs::remove_dir_all(&folder_path)
        {
            tracing::warn!("{folder_path} stays after a failed worktree: {e}");
        }
        // Only while it still is at the commit it was made from.
        if branch_exists(&top, name) {
            let _ = exec(&top, &with(&["update-ref", "-d", &format!("refs/heads/{name}"), &head]), &Opts::change(10));
        }
        forget();
        return Err(add_err(if stale { AddKind::Folder } else { AddKind::Git }, why));
    }
    // Where it was made from, kept as VS Code keeps it: the PR, merge and delete pages read it back as the branch this
    // work goes into.
    let from = text(&top, &["symbolic-ref", "--short", "-q", "HEAD"]);
    if !from.is_empty() {
        let _ = exec(&top, &strs(&["config", &format!("branch.{name}.vscode-merge-base"), &from]), &Opts::change(10));
    }
    forget();
    // Anything remembered about a worktree of this name (it was removed outside the app and made again) is old.
    crate::ship::forget_ship(&folder_path);
    crate::ship::forget_ship(&real(&folder_path));
    let mut open = folder_path.clone();
    if !info.sub.is_empty() && fsx::is_dir(&format!("{folder_path}/{}", info.sub)) {
        open = format!("{folder_path}/{}", info.sub);
    }
    let (copy, _) = copy_list(&top);
    Ok(Added { path: folder_path, open, branch: name.to_string(), copy, source: top })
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

/// The files the sheet says it copies: all of them joined as a list when up to three, else the first three and "and N more".
pub fn copy_names(list: &[String]) -> String {
    if list.len() <= 3 {
        let and = if orbiterm_base::i18n::lang() == "tr" { "ve" } else { "and" };
        return match list.len() {
            0 => String::new(),
            1 => list[0].clone(),
            2 => format!("{} {and} {}", list[0], list[1]),
            _ => format!("{}, {and} {}", list[..list.len() - 1].join(", "), list[list.len() - 1]),
        };
    }
    tp("worktree.copy.andMore", &[("names", &list[..3].join(", ")), ("count", &(list.len() - 3).to_string())])
}

/// One line of the steps list.
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub label: String,
    /// The folder's name, for the first.
    pub detail: String,
    pub state: StepState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum StepState {
    Todo,
    Now,
    Done,
    Warn,
}

/// The three steps (make, copy, open) with where the job is: `k` 0 making, 1 copying, 2 opening; `partial` after a copy
/// that left warnings.
pub fn steps(info: &Describe, name: &str, ai: &str, copy_count: usize, k: usize, partial: bool) -> Vec<Step> {
    let folder = format!("{}-{}", info.repo, name.replace('/', "-"));
    let labels = [
        (t(if k == 0 && !partial { "worktree.step.making" } else { "worktree.step.made" }), folder),
        (if copy_count > 0 { tp("worktree.step.copying", &[("count", &copy_count.to_string())]) } else { t("worktree.step.nothingToCopy") }, String::new()),
        (if ai == "terminal" { t("worktree.step.openTerminal") } else { tp("worktree.step.openAi", &[("ai", &ai_label(ai))]) }, String::new()),
    ];
    labels
        .into_iter()
        .enumerate()
        .map(|(i, (label, detail))| {
            let state = if partial {
                match i {
                    0 => StepState::Done,
                    1 => StepState::Warn,
                    _ => StepState::Todo,
                }
            } else if i < k {
                StepState::Done
            } else if i == k {
                StepState::Now
            } else {
                StepState::Todo
            };
            Step { label, detail, state }
        })
        .collect()
}

/// A problem line for a repo that can't make a worktree yet: (title, text).
pub fn problem_text(p: Problem, repo: &str) -> (String, String) {
    match p {
        Problem::NoCommits => (t("worktree.problem.noCommits"), t("worktree.problem.noCommitsHint")),
        Problem::NoPermission => (tp("worktree.problem.noPermission", &[("repo", repo)]), String::new()),
    }
}

/// How the sheet's job reports itself.
#[derive(Debug, Clone)]
pub enum WorktreeEvent {
    /// 1: git made the worktree; 2: the files are copied.
    Step(usize),
    Done(Result<Created, CreateFail>),
}

/// A worktree made and filled.
#[derive(Debug, Clone, Serialize)]
pub struct Created {
    pub path: String,
    pub open: String,
    pub branch: String,
    pub copied: usize,
    /// Copy problems: the worktree is there, the AI can still open in it ("Open anyway").
    pub warnings: Vec<String>,
}

/// A failure shaped for the sheet.
#[derive(Debug, Clone, Serialize)]
pub struct CreateFail {
    pub kind: AddKind,
    /// A field error (name, branch, folder), or the title of the call-out.
    pub title: String,
    pub text: String,
    /// What git said.
    pub git: String,
}

/// Makes the worktree on a thread and copies what git doesn't keep; progress and the end come over the channel. Remembers
/// the AI picked (`worktreeAI`).
pub fn create(dir: String, name: String, ai: String) -> async_channel::Receiver<WorktreeEvent> {
    let (tx, rx) = async_channel::unbounded();
    let ai = if AIS.contains(&ai.as_str()) { ai } else { "claude".into() };
    prefs::set(AI_PREF, ai);
    std::thread::spawn(move || {
        let end = match add_worktree(&dir, &name) {
            Ok(a) => {
                let _ = tx.send_blocking(WorktreeEvent::Step(1));
                let done = copy(&a.copy, &a.source, &a.path);
                let _ = tx.send_blocking(WorktreeEvent::Step(2));
                Ok(Created { path: a.path, open: a.open, branch: a.branch, copied: done.copied, warnings: done.warnings })
            }
            Err(e) => Err(match e.kind {
                AddKind::Git => CreateFail { kind: e.kind, title: t("worktree.err.gitFailed"), text: t("worktree.err.nothingChanged"), git: e.error },
                AddKind::Name | AddKind::Branch | AddKind::Folder => CreateFail { kind: e.kind, title: e.error, text: String::new(), git: String::new() },
                _ => CreateFail { kind: e.kind, title: e.error, text: String::new(), git: String::new() },
            }),
        };
        let _ = tx.send_blocking(WorktreeEvent::Done(end));
    });
    rx
}

/// The warning list's first line with its entry in code style: "entry: what happened" (split at the first ": ").
pub fn partial_summary(warnings: &[String]) -> (String, String, String) {
    let title = tp("worktree.partial.title", &[("count", &warnings.len().to_string())]);
    let more = if warnings.len() > 1 { tp("worktree.partial.more", &[("count", &(warnings.len() - 1).to_string())]) } else { String::new() };
    (title, warnings.first().cloned().unwrap_or_default(), more)
}
