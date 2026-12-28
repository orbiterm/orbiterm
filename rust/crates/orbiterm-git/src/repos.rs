//! The repositories Source Control lists and what changed in each (Git.swift `repos`/`state`, windows/src/git.js).

use std::collections::{HashMap, HashSet};

use orbiterm_base::now_ms;
use parking_lot::Mutex;
use serde::Serialize;

use crate::fsx;
use crate::run::{git, read, read_max, text, Opts};

/// An AI session as Source Control needs it: where it works and how it's doing.
#[derive(Debug, Clone, Default, Serialize)]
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

#[derive(Debug, Clone, Serialize)]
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

struct Caches {
    roots: HashMap<String, (Option<String>, f64)>,
    list: (f64, Vec<Repo>),
    shell_shown: HashSet<String>,
    listed: HashSet<String>,
    project: HashMap<String, (String, f64)>,
}

static C: Mutex<Option<Caches>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Caches) -> R) -> R {
    let mut g = C.lock();
    let c = g.get_or_insert_with(|| Caches { roots: HashMap::new(), list: (0.0, vec![]), shell_shown: HashSet::new(), listed: HashSet::new(), project: HashMap::new() });
    f(c)
}

/// Asked for again at the next look (after a change was made).
pub fn forget() {
    with(|c| {
        c.list.0 = 0.0;
        c.roots.clear();
    });
}

/// The repos Source Control last listed: the ones its Open File may open a file in.
pub fn listed_roots() -> Vec<String> {
    with(|c| c.list.1.iter().map(|r| r.root.clone()).collect())
}

/// Whether `root` is a repo the page may point git at (one the last listing had).
pub fn is_listed(root: &str) -> bool {
    with(|c| c.listed.contains(root))
}

/// The repo a folder is in (asked again after a minute).
pub fn repo_root(dir: &str) -> Option<String> {
    let now = now_ms();
    if let Some((root, at)) = with(|c| c.roots.get(dir).cloned())
        && now - at < 60_000.0
    {
        return root;
    }
    let mut root = None;
    if fsx::is_dir(dir)
        && let Some(out) = read(dir, &["rev-parse", "--show-toplevel"])
    {
        let r = out.trim();
        if !r.is_empty() {
            root = Some(fsx::slashes(r));
        }
    }
    with(|c| {
        if c.roots.len() > 2000 {
            c.roots.clear();
        }
        c.roots.insert(dir.to_string(), (root.clone(), now));
    });
    root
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

/// File -> lines added and deleted (None for a binary file).
pub fn numstat(out: Option<&str>) -> HashMap<String, (Option<u64>, Option<u64>)> {
    let mut m = HashMap::new();
    for line in out.unwrap_or("").split('\n') {
        let cols: Vec<&str> = line.splitn(3, '\t').collect();
        if cols.len() == 3 {
            m.insert(cols[2].to_string(), (cols[0].parse().ok(), cols[1].parse().ok()));
        }
    }
    m
}

fn state(root: &str, members: &[Session], written: &HashMap<String, Vec<String>>) -> Option<Repo> {
    let status = read(root, &["status", "--porcelain=v1", "-z", "--untracked-files=all"])?;
    let branch = read(root, &["rev-parse", "--abbrev-ref", "HEAD"]).map(|s| s.trim().to_string());
    let track: Vec<i64> = read(root, &["rev-list", "--left-right", "--count", "HEAD...@{u}"]).unwrap_or_default().split_whitespace().filter_map(|s| s.parse().ok()).collect();
    let work = numstat(read(root, &["diff", "--numstat"]).as_deref());
    let index = numstat(read(root, &["diff", "--cached", "--numstat"]).as_deref());
    let mut files = vec![];
    let entries: Vec<&str> = status.split('\0').collect();
    let mut i = 0;
    while i < entries.len() {
        let e = entries[i];
        i += 1;
        let c: Vec<char> = e.chars().collect();
        if c.len() < 4 {
            continue;
        }
        let (x, y) = (c[0], c[1]);
        let file: String = c[3..].iter().collect();
        // The old name follows a rename or a copy (Windows: also one in the work tree).
        if x == 'R' || x == 'C' || (cfg!(windows) && (y == 'R' || y == 'C')) {
            i += 1;
        }
        let abs = format!("{root}/{file}");
        let editors = written.get(&abs).cloned().unwrap_or_default();
        if x == '?' {
            // A new file: all its lines are added.
            let mut add = None;
            if let Ok(md) = std::fs::symlink_metadata(&abs)
                && md.is_file()
                && md.len() < 1 << 20
                && let Ok(data) = std::fs::read(&abs)
            {
                add = Some(fsx::count_lines(&data));
            }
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
        branch: branch.unwrap_or_else(|| "?".into()),
        ahead: (track.len() == 2).then(|| track[0]),
        behind: (track.len() == 2).then(|| track[1]),
        files,
        sessions: members.to_vec(),
    })
}

fn join(order: &mut Vec<String>, members: &mut HashMap<String, Vec<Session>>, root: &str, s: Option<&Session>) {
    if !members.contains_key(root) {
        order.push(root.to_string());
        members.insert(root.to_string(), vec![]);
    }
    if let Some(s) = s
        && let Some(m) = members.get_mut(root)
        && !m.iter().any(|x| x.id == s.id)
    {
        m.push(s.clone());
    }
}

/// The repos Source Control lists: those today's sessions work in (their folder, or a file they wrote), those a
/// terminal is in, and those the AI's shell commands changed (only while they have changes, or had some today).
/// Live sessions first, then by how much changed. Looked at again after two seconds.
pub fn repos(src: &Sources) -> Vec<Repo> {
    if let Some(l) = with(|c| (now_ms() - c.list.0 < 2000.0).then(|| c.list.1.clone())) {
        return l;
    }
    let mut order: Vec<String> = vec![];
    let mut members: HashMap<String, Vec<Session>> = HashMap::new();
    for s in &src.sessions {
        if let Some(root) = repo_root(&s.cwd) {
            join(&mut order, &mut members, &root, Some(s));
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
        join(&mut order, &mut members, &root, None);
        for id in editors {
            if let Some(s) = by_id.get(id.as_str()) {
                join(&mut order, &mut members, &root, Some(s));
            }
        }
    }
    for dir in &src.terminals {
        if let Some(root) = repo_root(dir) {
            join(&mut order, &mut members, &root, None);
        }
    }
    // Files and folders the AI's shell commands deleted, moved or wrote: a repo found only this way is in when it has
    // changes, or had them today; the sessions that ran the commands join it either way.
    let mut via_shell: HashSet<String> = HashSet::new();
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
        if !members.contains_key(&root) {
            via_shell.insert(root.clone());
        }
        join(&mut order, &mut members, &root, None);
        for id in ids {
            if let Some(s) = by_id.get(id.as_str()) {
                join(&mut order, &mut members, &root, Some(s));
            }
        }
    }
    let mut editors = src.written.clone();
    for (k, v) in &src.shell {
        let e = editors.entry(k.clone()).or_default();
        for id in v {
            if !e.contains(id) {
                e.push(id.clone());
            }
        }
    }
    let states: Vec<Option<Repo>> = std::thread::scope(|sc| {
        let hs: Vec<_> = order.iter().map(|root| sc.spawn(|| state(root, members.get(root).map(|v| v.as_slice()).unwrap_or(&[]), &editors))).collect();
        hs.into_iter().map(|h| h.join().ok().flatten()).collect()
    });
    let shown = with(|c| c.shell_shown.clone());
    let mut listed: Vec<Repo> = states.into_iter().flatten().filter(|r| !via_shell.contains(&r.root) || !r.files.is_empty() || shown.contains(&r.root)).collect();
    // Repos with sessions working in them first, then by how much changed (a stable sort keeps the rest in order).
    listed.sort_by(|a, b| b.live_sessions().cmp(&a.live_sessions()).then(b.files.len().cmp(&a.files.len())));
    with(|c| {
        // Only today's: tomorrow no command has named them yet.
        c.shell_shown = listed.iter().map(|r| r.root.clone()).filter(|r| via_shell.contains(r)).collect();
        c.listed = listed.iter().map(|r| r.root.clone()).collect();
        c.list = (now_ms(), listed.clone());
    });
    listed
}

/// The user's git, found (Windows: a missing git is told to the page as `noGit`).
pub fn git_found() -> bool {
    git(".", &["--version"], &Opts::read(6)).is_some_and(|r| r.ok())
}

/// The current branch's name of a folder (empty when detached).
pub fn branch_of(dir: &str) -> String {
    text(dir, &["symbolic-ref", "--short", "-q", "HEAD"])
}
