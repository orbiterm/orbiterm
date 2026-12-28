//! The repositories Source Control lists and what changed in each (Git.swift `repos`/`state`, windows/src/git.js).

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use orbiterm_base::now_ms;
use parking_lot::Mutex;
use serde::Serialize;

use crate::fsx;
use crate::run::{git, git_exe, read, read_max, text, Opts};

/// An AI session as Source Control needs it: where it works and how it's doing.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub title: String,
    pub status: String,
    pub live: bool,
    pub cwd: String,
}

/// What the listing starts from.
#[derive(Debug, Clone, Default)]
pub struct Sources {
    pub sessions: Vec<Session>,
    /// Files written today, with the sessions that wrote each.
    pub written: HashMap<String, Vec<String>>,
    /// Files shell commands wrote, deleted or moved today (`rm`, `mv`, redirects...), with the sessions that ran them.
    pub shell: HashMap<String, Vec<String>>,
    /// The folders the app's terminals are in now.
    pub terminals: Vec<String>,
}

/// One changed file in one of the two groups (index or work tree).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Change {
    pub path: String,
    /// The status letter: M A D R C U (U also for a new, untracked file; conflicts keep git's own letters).
    pub status: String,
    pub staged: bool,
    /// None for a binary file (or a count git didn't give).
    pub add: Option<u64>,
    pub del: Option<u64>,
    /// The sessions that wrote the file.
    pub editors: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Repo {
    pub root: String,
    pub name: String,
    /// The root with the home folder as "~".
    pub path: String,
    pub branch: String,
    pub ahead: Option<i64>,
    pub behind: Option<i64>,
    pub files: Vec<Change>,
    pub sessions: Vec<Session>,
}

impl Repo {
    pub fn live_sessions(&self) -> usize {
        self.sessions.iter().filter(|s| s.live).count()
    }
}

#[derive(Default)]
struct Caches {
    /// A folder with a `.git` in it -> its repo.
    roots: HashMap<String, (Option<String>, f64)>,
    list: (f64, Vec<Repo>),
    /// Goes up with every change made: a look that began before one isn't kept as fresh.
    changes: u64,
    shell_shown: HashSet<String>,
    project: HashMap<String, (String, f64)>,
}

static C: Mutex<Option<Caches>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Caches) -> R) -> R {
    f(C.lock().get_or_insert_with(Caches::default))
}

/// Asked for again at the next look (after a change was made).
pub fn forget() {
    with(|c| {
        c.list.0 = 0.0;
        c.changes += 1;
    });
}

/// The repos Source Control last listed: the ones its Open File may open a file in.
pub fn listed_roots() -> Vec<String> {
    with(|c| c.list.1.iter().map(|r| r.root.clone()).collect())
}

/// Whether `root` is a repo Source Control may point git at: one today's sources lead to, found again now (it can have
/// gone, or its folder can be another repo's since the list was made). Asked before every action.
pub fn check(src: &Sources, root: &str) -> bool {
    with(|c| c.roots.remove(root));
    repo_root(root).is_some_and(|r| r == root) && gather(src).order.iter().any(|r| r == root)
}

/// The repo a folder is in (asked again after a minute).
pub fn repo_root(dir: &str) -> Option<String> {
    // The folder with the `.git` is found from the files alone, so git is asked once per repo and not once per folder.
    let real = std::fs::canonicalize(dir).ok().filter(|d| d.is_dir())?;
    if real.components().any(|c| c.as_os_str() == ".git") {
        return None;
    }
    let top = real.ancestors().find(|d| d.join(".git").exists())?;
    let key = plain(top);
    let now = now_ms();
    if let Some((root, at)) = with(|c| c.roots.get(&key).cloned())
        && now - at < 60_000.0
    {
        return root;
    }
    let root = read(&key, &["rev-parse", "--show-toplevel"]).map(|o| fsx::slashes(o.trim_end_matches(['\n', '\r']))).filter(|r| !r.is_empty());
    with(|c| {
        if c.roots.len() > 2000 {
            c.roots.clear();
        }
        c.roots.insert(key, (root.clone(), now));
    });
    root
}

/// A real path as git writes it (Windows puts `\\?\` before one).
fn plain(p: &Path) -> String {
    let s = p.to_string_lossy();
    fsx::slashes(if cfg!(windows) { s.strip_prefix(r"\\?\").filter(|r| !r.starts_with("UNC")).unwrap_or(&s) } else { &s })
}

/// The repo a folder a shell command named is in: looked for as a `.git` in it or above it, below the home folder.
fn shell_repo(dir: &str) -> Option<String> {
    let mut d = fsx::standard(dir);
    while d.len() > 1 && !fsx::above_home(&d) {
        if fsx::exists(&format!("{d}/.git")) {
            return repo_root(&d).filter(|r| !fsx::above_home(r));
        }
        d = fsx::parent(&d);
    }
    None
}

/// The project a folder belongs to, for the notes: the repo's main folder (found through git's common dir, so every
/// worktree of a repo, and every folder inside one, is the same project); a folder that is no git repo is its own project.
pub fn project_dir(folder: &str) -> String {
    let dir = fsx::standard(folder);
    let now = now_ms();
    if let Some((d, at)) = with(|c| c.project.get(&dir).cloned())
        && now - at < 30_000.0
    {
        return d;
    }
    let mut found = dir.clone();
    if fsx::is_dir(&dir)
        && let Some(out) = read_max(&dir, &["rev-parse", "--git-common-dir"], 8 << 20, Some(&fsx::home()))
    {
        let out = out.trim();
        if !out.is_empty() {
            let common = if out.starts_with('/') || out.as_bytes().get(1) == Some(&b':') { fsx::standard(out) } else { fsx::standard(&format!("{dir}/{out}")) };
            if fsx::leaf(&common) == ".git" {
                found = fsx::parent(&common);
            } else if common.contains("/.git/modules/") {
                // A submodule's own git dir: the folder git says the work tree is in.
                if let Some(top) = repo_root(&dir) {
                    found = fsx::standard(&top);
                }
            } else {
                // A bare repo (repo.git) with worktrees: the bare folder itself.
                found = common;
            }
        }
    }
    with(|c| {
        if c.project.len() > 300 {
            c.project.clear();
        }
        c.project.insert(dir, (found.clone(), now));
    });
    found
}

/// Whether a session in `folder` (whose project's folder is `root`) is in the project a note was linked to.
pub fn covers(project: &str, folder: &str, root: &str, tied: &HashSet<String>) -> bool {
    let here = fsx::standard(folder);
    if fsx::within(root, project) || fsx::within(&here, project) {
        return true;
    }
    !fsx::broad(root) && tied.contains(root) && fsx::within(project, root)
}

/// File -> lines added and deleted (None for a binary file), from `--numstat -z`: names as they are, a renamed file by its
/// new one.
pub fn numstat(out: Option<&str>) -> HashMap<String, (Option<u64>, Option<u64>)> {
    let mut m = HashMap::new();
    let mut fields = out.unwrap_or("").split('\0');
    while let Some(f) = fields.next() {
        let cols: Vec<&str> = f.trim_start_matches('\n').splitn(3, '\t').collect();
        let [add, del, name] = cols[..] else { continue };
        let name = if name.is_empty() { fields.nth(1).unwrap_or("") } else { name };
        m.insert(name.to_string(), (add.parse().ok(), del.parse().ok()));
    }
    m
}

/// What `status` says of a repo.
#[derive(Debug, Default)]
struct Status {
    branch: String,
    /// Commits ahead of and behind the upstream, when there is one.
    track: Option<(i64, i64)>,
    renamed: bool,
    /// The letters of the index and the work tree (" " for none), and the file.
    entries: Vec<(char, char, String)>,
}

fn status_of(out: &str) -> Status {
    let mut s = Status { branch: "?".into(), ..Default::default() };
    let mut born = true;
    let mut fields = out.split('\0');
    while let Some(e) = fields.next() {
        if let Some(h) = e.strip_prefix("# branch.") {
            match h.split_once(' ') {
                Some(("oid", v)) => born = v != "(initial)",
                Some(("head", v)) if born => s.branch = if v == "(detached)" { "HEAD".into() } else { v.into() },
                Some(("ab", v)) => s.track = v.split_once(' ').and_then(|(a, b)| Some((a.trim_start_matches('+').parse().ok()?, b.trim_start_matches('-').parse().ok()?))),
                _ => {}
            }
            continue;
        }
        // How many fields come before the name.
        let before = match e.as_bytes() {
            [b'?', b' ', ..] => 1,
            [b'1', b' ', ..] => 8,
            [b'2', b' ', ..] => {
                // The name it had before.
                fields.next();
                s.renamed = true;
                9
            }
            [b'u', b' ', ..] => 10,
            _ => continue,
        };
        let Some(name) = e.splitn(before + 1, ' ').nth(before) else { continue };
        let mut xy = if before == 1 { "??" } else { e.get(2..4).unwrap_or("") }.chars().map(|c| if c == '.' { ' ' } else { c });
        if let (Some(x), Some(y)) = (xy.next(), xy.next()) {
            s.entries.push((x, y, name.to_string()));
        }
    }
    s
}

fn state(root: &str, members: &[Session], written: &HashMap<String, Vec<String>>) -> Option<Repo> {
    let out = git(root, &["status", "--porcelain=v2", "--branch", "--ahead-behind", "-z", "--untracked-files=all"], &Opts::read(6).max(8 << 20)).filter(|r| r.ok())?;
    let st = status_of(&out.out_str());
    // The counts, asked for only where something changed, and of those files only: without their names git goes through the
    // whole folder once more. (Names from before a rename aren't in the list: then it does.)
    let counts = |side: fn(&(char, char, String)) -> char, args: &[&str]| {
        let names: Vec<&str> = st.entries.iter().filter(|e| !matches!(side(e), ' ' | '?')).map(|e| e.2.as_str()).collect();
        if names.is_empty() {
            return HashMap::new();
        }
        let mut a = args.to_vec();
        if names.len() <= 200 && !st.renamed && names.iter().map(|n| n.len() + 3).sum::<usize>() < 16_000 {
            a.push("--");
            a.extend(names);
        }
        numstat(read(root, &a).as_deref())
    };
    let index = counts(|e| e.0, &["diff", "--cached", "--numstat", "-z", "--no-ext-diff", "--no-textconv"]);
    let work = counts(|e| e.1, &["diff", "--numstat", "-z", "--no-ext-diff", "--no-textconv"]);
    let mut files = vec![];
    for (x, y, file) in st.entries {
        let abs = format!("{root}/{file}");
        let editors = written.get(&abs).cloned().unwrap_or_default();
        if x == '?' {
            // A new file: all its lines are added.
            let small = std::fs::symlink_metadata(&abs).is_ok_and(|m| m.is_file() && m.len() < 1 << 20);
            let add = if small { std::fs::read(&abs).ok().map(|d| fsx::count_lines(&d)) } else { None };
            files.push(Change { path: file, status: "U".into(), staged: false, add, del: Some(0), editors });
            continue;
        }
        for (code, staged, counts) in [(x, true, index.get(&file)), (y, false, work.get(&file))] {
            if code != ' ' {
                files.push(Change {
                    path: file.clone(),
                    status: code.to_string(),
                    staged,
                    add: counts.and_then(|c| c.0),
                    del: counts.and_then(|c| c.1),
                    editors: editors.clone(),
                });
            }
        }
    }
    Some(Repo {
        root: root.to_string(),
        name: fsx::leaf(root),
        path: fsx::tildify(root),
        branch: st.branch,
        ahead: st.track.map(|t| t.0),
        behind: st.track.map(|t| t.1),
        files,
        sessions: members.to_vec(),
    })
}

/// The repos the sources lead to, in the order they were met, and the sessions in each.
#[derive(Default)]
struct Found {
    order: Vec<String>,
    members: HashMap<String, Vec<Session>>,
    /// Those only a shell command led to.
    via_shell: HashSet<String>,
}

impl Found {
    fn join(&mut self, root: &str, s: Option<&Session>) {
        if !self.members.contains_key(root) {
            self.order.push(root.to_string());
        }
        let m = self.members.entry(root.to_string()).or_default();
        if let Some(s) = s
            && !m.iter().any(|x| x.id == s.id)
        {
            m.push(s.clone());
        }
    }
}

fn gather(src: &Sources) -> Found {
    let mut found = Found::default();
    for s in &src.sessions {
        if let Some(root) = repo_root(&s.cwd) {
            found.join(&root, Some(s));
        }
    }
    let by_id: HashMap<&str, &Session> = src.sessions.iter().map(|s| (s.id.as_str(), s)).collect();
    // A stable order: the map's own order would shuffle the list.
    let mut written: Vec<(&String, &Vec<String>)> = src.written.iter().collect();
    written.sort_by(|a, b| a.0.cmp(b.0));
    for (file, editors) in written {
        let Some(dir) = fsx::existing_folder_of(file) else { continue };
        let Some(root) = repo_root(&dir) else { continue };
        // The repo is in even when no listed session wrote the file (Codex's apply_patch).
        found.join(&root, None);
        for id in editors {
            if let Some(s) = by_id.get(id.as_str()) {
                found.join(&root, Some(s));
            }
        }
    }
    for dir in &src.terminals {
        if let Some(root) = repo_root(dir) {
            found.join(&root, None);
        }
    }
    // Files and folders the AI's shell commands deleted, moved or wrote: a repo found only this way is in when it has
    // changes, or had them today; the sessions that ran the commands join it either way.
    let mut folders: Vec<(String, Vec<String>)> = vec![];
    let mut shell: Vec<(&String, &Vec<String>)> = src.shell.iter().collect();
    shell.sort_by(|a, b| a.0.cmp(b.0));
    for (path, ids) in shell {
        if let Some(dir) = fsx::existing(path) {
            match folders.iter_mut().find(|f| f.0 == dir) {
                Some(f) => f.1.extend(ids.iter().cloned()),
                None => folders.push((dir, ids.clone())),
            }
        }
    }
    for (dir, ids) in &folders {
        let Some(root) = shell_repo(dir) else { continue };
        if !found.members.contains_key(&root) {
            found.via_shell.insert(root.clone());
        }
        found.join(&root, None);
        for id in ids {
            if let Some(s) = by_id.get(id.as_str()) {
                found.join(&root, Some(s));
            }
        }
    }
    found
}

/// The repos Source Control lists: those today's sessions work in (their folder, or a file they wrote), those a
/// terminal is in, and those the AI's shell commands changed (only while they have changes, or had some today).
/// Live sessions first, then by how much changed. Looked at again after two seconds.
pub fn repos(src: &Sources) -> Vec<Repo> {
    // One look at a time: who comes meanwhile waits for its answer instead of starting the same gits again.
    static LOOKING: Mutex<()> = Mutex::new(());
    let _one = LOOKING.lock();
    if let Some(l) = with(|c| (now_ms() - c.list.0 < 2000.0).then(|| c.list.1.clone())) {
        return l;
    }
    let (began, shown) = with(|c| (c.changes, c.shell_shown.clone()));
    let Found { order, members, via_shell } = gather(src);
    let mut editors = src.written.clone();
    for (k, v) in &src.shell {
        let e = editors.entry(k.clone()).or_default();
        for id in v {
            if !e.contains(id) {
                e.push(id.clone());
            }
        }
    }
    let states = each(&order, |root| state(root, members.get(root).map_or(&[], |v| v.as_slice()), &editors));
    let mut listed: Vec<Repo> = states.into_iter().flatten().filter(|r| !via_shell.contains(&r.root) || !r.files.is_empty() || shown.contains(&r.root)).collect();
    // Repos with sessions working in them first, then by how much changed (a stable sort keeps the rest in order).
    listed.sort_by(|a, b| b.live_sessions().cmp(&a.live_sessions()).then(b.files.len().cmp(&a.files.len())));
    with(|c| {
        // Only today's: tomorrow no command has named them yet.
        c.shell_shown = listed.iter().map(|r| r.root.clone()).filter(|r| via_shell.contains(r)).collect();
        c.list = (if c.changes == began { now_ms() } else { 0.0 }, listed.clone());
    });
    listed
}

/// `f` for each item, a few at a time, in the same order. Each is a git process that asks the disk about every file: more than
/// four at once only wait for each other (measured on a Mac: as long with eight, and a third more CPU).
fn each<T: Send>(items: &[String], f: impl Fn(&str) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new((0..items.len()).map(|_| None).collect::<Vec<Option<T>>>());
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 4).min(items.len());
    std::thread::scope(|sc| {
        for _ in 0..workers {
            sc.spawn(|| {
                loop {
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(item) = items.get(at) else { return };
                    let v = f(item);
                    done.lock()[at] = Some(v);
                }
            });
        }
    });
    done.into_inner().into_iter().flatten().collect()
}

/// The user's git, found (Windows: a missing git is told to the page as `noGit`).
pub fn git_found() -> bool {
    git_exe().is_some()
}

/// The current branch's name of a folder (empty when detached).
pub fn branch_of(dir: &str) -> String {
    text(dir, &["symbolic-ref", "--short", "-q", "HEAD"])
}
