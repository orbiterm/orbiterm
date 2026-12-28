//! Small helpers every part of the model shares: how a folder is written and named, and where a program is.

use orbiterm_base::paths;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The same folder however it's written (a trailing slash, `.`, `..`, a doubled slash): Swift's `standardizingPath` and the
/// list's folder key.
pub fn folder_key(cwd: &str) -> String {
    let win = cfg!(windows);
    let sep = |c: char| c == '/' || (win && c == '\\');
    let rooted = cwd.starts_with('/') || (win && cwd.starts_with('\\'));
    let (drive, rest) = if win && cwd.len() >= 2 && cwd.as_bytes()[1] == b':' { cwd.split_at(2) } else { ("", cwd) };
    let mut parts: Vec<&str> = Vec::new();
    for p in rest.split(sep) {
        match p {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|l| *l != "..") {
                    parts.pop();
                } else if !rooted && drive.is_empty() {
                    parts.push("..");
                }
            }
            _ => parts.push(p),
        }
    }
    // /private/var, /private/tmp and /private/etc are the system's links to /var, /tmp and /etc.
    if cfg!(target_os = "macos") && parts.first() == Some(&"private") && matches!(parts.get(1), Some(&"var" | &"tmp" | &"etc")) {
        parts.remove(0);
    }
    let joiner = if win { "\\" } else { "/" };
    let body = parts.join(joiner);
    if rooted || !drive.is_empty() {
        // The root alone stays "/"; any other path has no trailing slash.
        if body.is_empty() { format!("{drive}{joiner}") } else { format!("{drive}{joiner}{body}") }
    } else {
        body
    }
}

/// `~/x` for a path under the home folder (Swift `tildify`: a plain prefix test on the home folder's text).
pub fn tildify(p: &str) -> String {
    if p.is_empty() {
        return String::new();
    }
    let home = paths::home().to_string_lossy().into_owned();
    match p.strip_prefix(&home) {
        Some(rest) if !home.is_empty() => format!("~{rest}"),
        _ => p.to_owned(),
    }
}

fn path_parts(p: &str) -> Vec<String> {
    tildify(p).split(['/', '\\']).filter(|s| !s.is_empty()).map(str::to_owned).collect()
}

/// The last two parts of a folder's path ("repo/sub").
pub fn project_label(cwd: &str) -> String {
    let parts = path_parts(cwd);
    parts[parts.len().saturating_sub(2)..].join("/")
}

/// Shortest path suffix that tells projects apart: "05_AI" twice becomes "0019_F1Reels/…/05_AI" and
/// "0020_SecondReels/…/05_AI". At least `least` of the path's last parts.
pub fn distinct_labels(cwds: &[String], least: usize) -> HashMap<String, String> {
    let parts: HashMap<&str, Vec<String>> = {
        let mut m = HashMap::new();
        for c in cwds {
            m.entry(c.as_str()).or_insert_with(|| path_parts(c));
        }
        m
    };
    let mut out = HashMap::new();
    let mut pending: Vec<&str> = parts.keys().copied().collect();
    pending.sort_unstable();
    let mut k = least.max(1);
    while !pending.is_empty() {
        let mut seen: HashMap<String, Vec<&str>> = HashMap::new();
        for cwd in &pending {
            let p = &parts[cwd];
            let tail = &p[p.len().saturating_sub(k)..];
            let label = if tail.len() <= 2 { tail.join("/") } else { format!("{}/…/{}", tail[0], tail[tail.len() - 1]) };
            seen.entry(label).or_default().push(cwd);
        }
        let mut done: Vec<&str> = Vec::new();
        for (label, owners) in &seen {
            if owners.len() == 1 || owners.iter().all(|o| parts[o].len() <= k) {
                for o in owners {
                    out.insert((*o).to_owned(), if owners.len() == 1 { label.clone() } else { tildify(o) });
                    done.push(o);
                }
            }
        }
        pending.retain(|c| !done.contains(c));
        k += 1;
    }
    out
}

/// One line of at most `n` characters: whitespace runs become one space, a longer text ends in "…" (Swift `clip`).
pub fn clip(s: &str, n: usize) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n { format!("{}…", t.chars().take(n.saturating_sub(1)).collect::<String>()) } else { t }
}

/// The last part of a path, whichever slash it uses.
pub fn last_part(s: &str) -> String {
    s.split(['/', '\\']).rfind(|p| !p.is_empty()).map_or_else(|| s.to_owned(), str::to_owned)
}

/// Whether anything is at `p`, a link counting too, where it points or not.
pub fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

pub fn is_dir(p: &str) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_dir())
}

/// When a file was last written (ms).
pub fn modified_ms(p: &Path) -> Option<f64> {
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64() * 1000.0)
}

/// A file or folder deleted without following a link: a link is unlinked.
pub fn remove_item(p: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(p)?;
    if meta.file_type().is_symlink() {
        // On Windows a link to a folder goes by remove_dir.
        std::fs::remove_file(p).or_else(|_| std::fs::remove_dir(p))
    } else if meta.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

/// A program by name: the folders the installers use, then PATH (on Windows with PATHEXT's endings; only folders written out in
/// full on a drive, never the current one).
pub fn find_program(name: &str, extra: &[PathBuf]) -> Option<PathBuf> {
    #[cfg(unix)]
    let runnable = |p: &Path| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    #[cfg(not(unix))]
    let runnable = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.is_file());
    let mut dirs: Vec<PathBuf> = extra.to_vec();
    if let Some(path) = std::env::var_os("PATH").or_else(|| std::env::var_os("Path")) {
        dirs.extend(std::env::split_paths(&path));
    }
    let exts: Vec<String> = if cfg!(windows) && Path::new(name).extension().is_none() {
        let pe = std::env::var("PATHEXT").unwrap_or_default();
        let mut v: Vec<String> = pe.split(';').map(|e| e.trim().to_lowercase()).filter(|e| e.len() > 1 && e.starts_with('.')).collect();
        if v.is_empty() {
            v = vec![".com".into(), ".exe".into(), ".bat".into(), ".cmd".into()];
        }
        v
    } else {
        vec![String::new()]
    };
    for dir in dirs {
        if !dir.is_absolute() {
            continue;
        }
        for e in &exts {
            let f = dir.join(format!("{name}{e}"));
            if runnable(&f) {
                return Some(f);
            }
        }
    }
    None
}

/// A word for a POSIX shell: single quotes.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// A word for PowerShell: single quotes, and the typographic ones doubled as `'` is.
pub fn ps_quote(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        out.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// The quote of this computer's shell.
pub fn quote(s: &str) -> String {
    if cfg!(windows) { ps_quote(s) } else { shell_quote(s) }
}
