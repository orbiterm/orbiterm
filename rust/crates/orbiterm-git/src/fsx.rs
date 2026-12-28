//! Path and folder helpers the git side shares: names worked out from the text alone, "is it a folder", the home
//! folder's neighbours, project names.

use std::path::Path;
use std::sync::OnceLock;

use orbiterm_base::paths;

/// How much of a path (with plain slashes) is its root: "/", and on Windows "C:/", "C:" and a share's "//".
fn root_len(s: &str) -> usize {
    let b = s.as_bytes();
    if cfg!(windows) {
        if s.starts_with("//") {
            return 2;
        }
        if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
            return if b.get(2) == Some(&b'/') { 3 } else { 2 };
        }
    }
    usize::from(b.first() == Some(&b'/'))
}

/// A path written with plain slashes, `.` and `..` folded away, no trailing slash but a root's (the way Swift's
/// `standardizedFileURL` does).
pub fn standard(p: &str) -> String {
    let s = slashes(p);
    let (root, rest) = s.split_at(root_len(&s));
    let mut parts: Vec<&str> = vec![];
    for seg in rest.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|l| *l != "..") {
                    parts.pop();
                } else if root.is_empty() {
                    parts.push("..");
                }
            }
            x => parts.push(x),
        }
    }
    format!("{root}{}", parts.join("/"))
}

/// A path as compared: folded, and on Windows whatever its case.
pub fn key(p: &str) -> String {
    let s = standard(p);
    if cfg!(windows) { s.to_lowercase() } else { s }
}

/// The folder a path is in (a root stays itself).
pub fn parent(p: &str) -> String {
    let s = standard(p);
    let (root, rest) = s.split_at(root_len(&s));
    format!("{root}{}", rest.rfind('/').map_or("", |i| &rest[..i]))
}

/// Whether nothing is above it: "/", a drive, a share.
pub fn is_root(p: &str) -> bool {
    let s = standard(p);
    s.is_empty() || s.len() == root_len(&s)
}

/// The last name of a path.
pub fn leaf(p: &str) -> String {
    let s = p.replace('\\', "/");
    let t = s.trim_end_matches('/');
    t.rsplit('/').next().unwrap_or(t).to_string()
}

pub fn is_dir(p: &str) -> bool {
    Path::new(p).is_dir()
}

pub fn exists(p: &str) -> bool {
    Path::new(p).exists()
}

/// `p` is `outer` or inside it.
pub fn within(p: &str, outer: &str) -> bool {
    let (p, o) = (key(p), key(outer));
    p.strip_prefix(o.trim_end_matches('/')).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The home folder as typed and as it really is (a symlinked home: sessions' folders are real paths).
pub fn homes() -> &'static Vec<String> {
    static H: OnceLock<Vec<String>> = OnceLock::new();
    H.get_or_init(|| {
        let h = standard(&paths::home().to_string_lossy());
        let mut v = vec![h.clone()];
        if let Ok(r) = std::fs::canonicalize(&h) {
            let r = r.to_string_lossy();
            let r = standard(r.strip_prefix(r"\\?\").unwrap_or(&r));
            if !v.contains(&r) {
                v.push(r);
            }
        }
        v
    })
}

/// The home folder's own text, for "~" paths.
pub fn home() -> String {
    standard(&paths::home().to_string_lossy())
}

/// "~/x" for a path under home (on Windows whatever its separators and case); the text unchanged otherwise.
pub fn tildify(p: &str) -> String {
    let h = home();
    let fold = |s: &str| if cfg!(windows) { slashes(s).to_lowercase() } else { s.to_string() };
    match (p.get(..h.len()), p.get(h.len()..)) {
        (Some(at), Some(rest)) if !h.is_empty() && fold(at) == fold(&h) && (rest.is_empty() || rest.starts_with(['/', '\\'])) => format!("~{rest}"),
        _ => p.to_string(),
    }
}

/// "~" and "~/x" written out.
pub fn expand(p: &str) -> String {
    if p == "~" {
        return home();
    }
    if let Some(r) = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\").filter(|_| cfg!(windows))) {
        return format!("{}/{r}", home());
    }
    p.to_string()
}

/// Whether a repo's root is the home folder, a folder above it or a drive's root: a dotfiles repo, no project.
pub fn above_home(root: &str) -> bool {
    is_root(root) || homes().iter().any(|h| within(h, root))
}

/// A folder too broad to be a project: a root, the home folder or a folder above it, and a folder straight in the home
/// folder (Documents, Desktop...).
pub fn broad(folder: &str) -> bool {
    above_home(folder) || homes().iter().any(|h| key(&parent(folder)) == key(h))
}

/// A project's name: its folder's, or the parent's when that starts with a dot (.bare, a git dir kept elsewhere).
pub fn project_name(dir: &str) -> String {
    let n = leaf(dir);
    if !n.starts_with('.') {
        return n;
    }
    let up = leaf(&parent(dir));
    if up.is_empty() || up == "/" { n } else { up }
}

/// `path` when it's a folder, else the nearest folder above it that still exists; None when that's only the home folder
/// or one above it: no git is run there for a file that isn't there.
pub fn existing(path: &str) -> Option<String> {
    let mut dir = standard(path);
    while !is_dir(&dir) {
        dir = parent(&dir);
        if above_home(&dir) {
            return None;
        }
    }
    Some(dir)
}

/// The folder of a file, or the nearest one above it that still exists.
pub fn existing_folder_of(file: &str) -> Option<String> {
    existing(&parent(file))
}

/// The path of `file` in `root`, when it's inside it (worked out from the names alone, as git takes them).
pub fn inside(root: &str, file: &str) -> Option<String> {
    if file.starts_with('/') {
        return None;
    }
    let f = if cfg!(windows) { file.replace('\\', "/") } else { file.to_string() };
    #[cfg(windows)]
    {
        // A drive, a stream or a name Windows trims ("a.", "a ") is another file than the one the text names.
        if f.contains(':') || f.split('/').any(|s| s != "." && s != ".." && (s.ends_with('.') || s.ends_with(' '))) {
            return None;
        }
    }
    let mut parts: Vec<&str> = vec![];
    for part in f.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part != ".." {
            parts.push(part);
        } else if parts.pop().is_none() {
            return None;
        }
    }
    if parts.is_empty() { None } else { Some(format!("{root}/{}", parts.join("/"))) }
}

/// Lines in a text file as git counts them (a last line with no newline counts).
pub fn count_lines(data: &[u8]) -> u64 {
    let n = data.iter().filter(|b| **b == b'\n').count() as u64;
    n + u64::from(data.last().is_some_and(|b| *b != b'\n'))
}

/// A path as git's output spells it (forward slashes), for a name from the disk.
pub fn slashes(s: &str) -> String {
    if cfg!(windows) { s.replace('\\', "/") } else { s.to_string() }
}
