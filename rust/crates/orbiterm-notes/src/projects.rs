//! The projects notes are linked to (`{ dir, name }`), found from folders and never from what an AI says (Swift's
//! `NotesProjects` and `Git.projectDir/broad/projectName/covers`, Windows' notesprojects.js). A project is a folder: a repo's
//! main folder (every worktree of a repo, and every folder inside one, is the same project), a bare repo's folder when its
//! worktrees hang off it, or a plain folder when there is no git. No git process runs: the `.git` entries are read as files, a
//! few checks per folder, and the search never climbs into the home folder or a drive's root.

use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use std::time::{Duration, Instant};

fn key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/').to_owned();
    if cfg!(windows) { s.to_lowercase() } else { s }
}

fn same(a: &Path, b: &Path) -> bool {
    key(a) == key(b)
}

/// `p` is `outer` or inside it.
pub fn within(p: &Path, outer: &Path) -> bool {
    let (a, b) = (key(p), key(outer));
    a == b || a.starts_with(&format!("{b}/"))
}

fn homes() -> Vec<PathBuf> {
    let home = orbiterm_base::paths::home().to_path_buf();
    let mut list = vec![home.clone()];
    if let Ok(real) = std::fs::canonicalize(&home)
        && !same(&real, &home) {
            list.push(real);
        }
    list
}

fn is_root(p: &Path) -> bool {
    p.parent().is_none() || p.components().filter(|c| matches!(c, Component::Normal(_))).count() == 0
}

/// A folder too broad to be a project: a drive's root, the home folder or a folder above it, and a folder straight in the home
/// folder (Documents, Desktop…).
pub fn broad(folder: &str) -> bool {
    if folder.is_empty() {
        return true;
    }
    let dir = Path::new(folder);
    if is_root(dir) {
        return true;
    }
    homes().iter().any(|h| same(h, dir) || within(h, dir) || dir.parent().is_some_and(|p| same(p, h)))
}

/// A project's name: its folder's, or the parent's when that starts with a dot (.bare, a git folder kept apart).
pub fn project_name(dir: &str) -> String {
    let p = Path::new(dir);
    let n = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if !n.starts_with('.') {
        return if n.is_empty() { dir.to_owned() } else { n.to_owned() };
    }
    p.parent().and_then(|u| u.file_name()).and_then(|s| s.to_str()).filter(|s| !s.is_empty()).unwrap_or(n).to_owned()
}

/// The repo a `.git` file points to: "gitdir: <path>", relative to the folder it is in when not absolute.
fn gitdir_of(file: &Path, dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(file).ok()?;
    let rest = text.lines().find_map(|l| l.trim().strip_prefix("gitdir:"))?.trim().to_owned();
    let p = Path::new(&rest);
    Some(if p.is_absolute() { p.to_path_buf() } else { dir.join(p) })
}

/// A worktree's git folder names its repo's common folder in `commondir`; a submodule's has none.
fn common_of(gitdir: &Path) -> PathBuf {
    match std::fs::read_to_string(gitdir.join("commondir")) {
        Ok(rel) if !rel.trim().is_empty() => gitdir.join(rel.trim()),
        _ => gitdir.to_path_buf(),
    }
}

static ROOTS: LazyLock<Mutex<HashMap<String, (PathBuf, Instant)>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// The project a folder belongs to: the repo's main folder, found through the repo's common git folder, so every worktree and
/// every folder inside a repo is one project; a bare repo with worktrees is its own folder; a submodule is a project of its own;
/// a folder that is no git repo is its own project. Asked again after half a minute (an AI lists notes often).
pub fn project_dir(folder: &str) -> String {
    let dir = normalize(Path::new(folder));
    let k = key(&dir);
    if let Some((d, at)) = ROOTS.lock().get(&k)
        && at.elapsed() < Duration::from_secs(30) {
            return d.to_string_lossy().into_owned();
        }
    let mut found = dir.clone();
    if dir.is_dir() {
        let hs = homes();
        let mut at = dir.clone();
        while !hs.iter().any(|h| same(h, &at)) && at.parent().is_some() {
            let git = at.join(".git");
            if let Ok(meta) = std::fs::metadata(&git) {
                if meta.is_dir() {
                    found = at.clone();
                } else {
                    let common = gitdir_of(&git, &at).map(|g| normalize(&common_of(&g)));
                    match common {
                        None => found = at.clone(),
                        Some(c) => {
                            let text = c.to_string_lossy().replace('\\', "/").to_lowercase();
                            if c.file_name().and_then(|s| s.to_str()).is_some_and(|n| n.eq_ignore_ascii_case(".git")) {
                                found = c.parent().map(Path::to_path_buf).unwrap_or(c);
                            } else if text.contains("/.git/modules/") {
                                found = at.clone();
                            } else {
                                found = c;
                            }
                        }
                    }
                }
                break;
            }
            let Some(up) = at.parent() else { break };
            at = up.to_path_buf();
        }
    }
    let mut roots = ROOTS.lock();
    if roots.len() > 300 {
        roots.clear();
    }
    roots.insert(k, (found.clone(), Instant::now()));
    found.to_string_lossy().into_owned()
}

/// Whether a session in `folder` (whose project's folder is `root`) is in the project a note was linked to: the project's own
/// folder, or any folder inside it. An umbrella session (a folder holding several repos) also sees the notes of the projects
/// inside it, but only when the user tied a note to that very folder (`tied`), and never for a broad folder.
pub fn covers(project: &str, folder: &str, root: &str, tied: &[String]) -> bool {
    if project.is_empty() || folder.is_empty() || root.is_empty() {
        return false;
    }
    let (p, f, r) = (Path::new(project), Path::new(folder), Path::new(root));
    if within(r, p) || within(f, p) {
        return true;
    }
    let is_tied = tied.iter().any(|d| !d.is_empty() && same(Path::new(d), r));
    !broad(root) && is_tied && within(p, r)
}

/// Where a session is: its folder and its project's folder.
#[derive(Debug, Clone)]
pub struct Place {
    pub folder: String,
    pub root: String,
}

pub fn place(folder: &str) -> Option<Place> {
    if folder.is_empty() {
        return None;
    }
    Some(Place { folder: folder.to_owned(), root: project_dir(folder) })
}

/// The projects "move to project" offers: those of the folders the live terminals are in, broad ones left out, each once; and
/// which of `known` (the folders notes are linked to) are gone.
pub fn choices(known: &[String], folders: &[String]) -> (Vec<(String, String)>, Vec<String>) {
    let mut seen = Vec::new();
    let mut list = Vec::new();
    for f in folders {
        if f.is_empty() {
            continue;
        }
        let dir = project_dir(f);
        if broad(&dir) || seen.contains(&key(Path::new(&dir))) {
            continue;
        }
        seen.push(key(Path::new(&dir)));
        list.push((dir.clone(), project_name(&dir)));
    }
    let gone = known.iter().filter(|d| d.len() < 1024).take(200).filter(|d| !Path::new(d).is_dir()).cloned().collect();
    (list, gone)
}
