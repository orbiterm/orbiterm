//! Finding a project's env files, and the check every read and write goes through.
use super::*;
use orbiterm_base::text::natural_cmp;

pub(super) const MAX_VISITED: usize = 20_000;

pub(super) const BUDGET: Duration = Duration::from_millis(1500);

/// Folders never entered (besides every hidden one: .git, .venv, .cache ...).
pub const SKIPPED: [&str; 20] = [
    "node_modules", "build", "dist", "out", "target", "vendor", "pods", "carthage", "deriveddata", "coverage", "venv",
    "__pycache__", "site-packages", "bower_components", "storybook-static", "library", "tmp", "temp", "bin", "obj",
];

pub(super) fn skipped(dir: &str) -> bool {
    SKIPPED.contains(&dir.to_lowercase().as_str())
}

pub(super) fn hidden_or_skipped(dir: &str) -> bool {
    dir.starts_with('.') || skipped(dir)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Path below the folder, "/"-separated.
    pub rel: String,
    pub name: String,
    /// The subproject's folder below the folder ("" for the folder itself).
    pub folder: String,
    pub kind: Kind,
    pub size: u64,
    pub mtime: f64,
    /// Enabled variables in it.
    pub keys: usize,
    /// Another name for the same file exists (a hard link, maybe from another worktree): shown, but only read.
    pub hard_linked: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub files: Vec<Found>,
    /// More files than the limit, or a limit of time or depth stopped the walk.
    pub truncated: bool,
}

/// The env files under `root`, including subfolders: depth up to 4, 100 files, 1.5 seconds. Hidden and heavy folders aren't
/// entered; a linked folder isn't followed; a linked file counts only when it points inside `root`. When `root` is the home
/// folder or the disk's root, only its own files are looked at.
pub fn discover(root: &str) -> Listing {
    let real_root = real(root);
    let shallow = is_shallow(&real_root);
    let mut out = Listing::default();
    let start = Instant::now();
    let mut visited = 0usize;
    let mut queue = std::collections::VecDeque::from([(real_root.clone(), String::new(), 0usize)]);
    while let Some((dir, rel, depth)) = queue.pop_front() {
        if start.elapsed() > BUDGET {
            out.truncated = true;
            break;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut names: Vec<String> = rd.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        let mut subdirs = Vec::new();
        for name in names {
            visited += 1;
            if visited > MAX_VISITED || start.elapsed() > BUDGET {
                out.truncated = true;
                break;
            }
            let path = format!("{dir}{SEP}{name}");
            let Ok(m) = std::fs::symlink_metadata(&path) else { continue };
            let ft = m.file_type();
            if ft.is_dir() {
                if shallow || depth >= MAX_DEPTH {
                    if depth >= MAX_DEPTH {
                        out.truncated = true;
                    }
                    continue;
                }
                if name.starts_with('.') || skipped(&name) {
                    continue;
                }
                // A Python virtualenv named env.
                if Path::new(&path).join("pyvenv.cfg").exists() {
                    continue;
                }
                subdirs.push(name);
            } else if ft.is_file() || ft.is_symlink() {
                let Some(k) = kind_of(&name) else { continue };
                let rel_path = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
                let Some(info) = check_in(&rel_path, &real_root, Some(shallow)) else { continue };
                if out.files.len() >= MAX_FILES {
                    out.truncated = true;
                    continue;
                }
                let keys = read_file(&info.real).map(|c| parse(&c.text).iter().filter(|l| l.kind == LineKind::Pair && l.enabled).count()).unwrap_or(0);
                out.files.push(Found { rel: rel_path, name, folder: rel.clone(), kind: k, size: info.size, mtime: info.mtime, keys, hard_linked: info.nlink > 1 });
            }
        }
        for s in subdirs {
            queue.push_back((format!("{dir}{SEP}{s}"), if rel.is_empty() { s.clone() } else { format!("{rel}/{s}") }, depth + 1));
        }
        if out.truncated && visited > MAX_VISITED {
            break;
        }
    }
    out.files.sort_by(order);
    out
}

/// Folder groups, the folder itself first; in a group .env, .env.local, the rest, .envrc, the templates last.
pub fn order(a: &Found, b: &Found) -> std::cmp::Ordering {
    if a.folder != b.folder {
        if a.folder.is_empty() != b.folder.is_empty() {
            return if a.folder.is_empty() { std::cmp::Ordering::Less } else { std::cmp::Ordering::Greater };
        }
        return natural_cmp(&a.folder, &b.folder);
    }
    fn rank(f: &Found) -> u8 {
        match f.kind {
            Kind::Template => 4,
            Kind::Envrc => 3,
            Kind::Env => match f.name.to_lowercase().as_str() {
                ".env" => 0,
                ".env.local" => 1,
                _ => 2,
            },
        }
    }
    rank(a).cmp(&rank(b)).then_with(|| natural_cmp(&a.name, &b.name))
}

#[derive(Clone, Debug)]
pub struct Info {
    pub real: String,
    pub size: u64,
    pub mtime: f64,
    pub nlink: u64,
}

/// A path as the API and the page hold it: "/"-separated parts, none empty, `.` or `..`. On Windows also no drive, stream,
/// wildcard or trailing dot or space.
pub(super) fn rel_parts(rel: &str) -> Option<Vec<&str>> {
    if rel.is_empty() || rel.starts_with('/') || rel.contains('\0') {
        return None;
    }
    if cfg!(windows) && (rel.chars().count() > 1024 || rel.chars().any(|c| matches!(c, '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))) {
        return None;
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.iter().any(|p| p.is_empty() || *p == "." || *p == "..") {
        return None;
    }
    if cfg!(windows) && parts.iter().any(|p| p.ends_with('.') || p.ends_with(' ')) {
        return None;
    }
    Some(parts)
}

/// The file `rel` below `root`, if it may be read or written: no `..` or absolute part, no hidden or skipped folder on the way,
/// an env name, and as the file it really is (links followed) a regular file inside `root`, at most 1 MB. The file a link
/// points at must itself have an env name and lie in no hidden or skipped folder.
pub fn check(rel: &str, root: &str) -> Option<Info> {
    check_in(rel, &real(root), None)
}

pub(super) fn check_in(rel: &str, real_root: &str, shallow: Option<bool>) -> Option<Info> {
    let parts = rel_parts(rel)?;
    kind_of(parts[parts.len() - 1])?;
    let is_shallow = shallow.unwrap_or_else(|| is_shallow(real_root));
    if is_shallow && parts.len() > 1 {
        return None;
    }
    if parts.len() - 1 > MAX_DEPTH {
        return None;
    }
    if parts[..parts.len() - 1].iter().any(|d| hidden_or_skipped(d)) {
        return None;
    }
    let prefix = if Path::new(real_root).parent().is_none() { real_root.to_owned() } else { with_sep(real_root) };
    let joined = format!("{prefix}{}", parts.join(&SEP.to_string()));
    let resolved = real(&joined);
    if !resolved.starts_with(&prefix) {
        return None;
    }
    let inner: Vec<&str> = resolved[prefix.len()..].split(SEP).filter(|s| !s.is_empty()).collect();
    let name = inner.last()?;
    kind_of(name)?;
    if is_shallow && inner.len() > 1 {
        return None;
    }
    if inner[..inner.len() - 1].iter().any(|d| hidden_or_skipped(d)) {
        return None;
    }
    let st = stat_path(&resolved)?;
    if !st.is_file || st.size > MAX_SIZE as u64 {
        return None;
    }
    Some(Info { real: resolved, size: st.size, mtime: st.mtime, nlink: st.nlink })
}
