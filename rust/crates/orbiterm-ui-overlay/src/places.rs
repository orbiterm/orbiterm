//! What the folder picker lists (FolderLister in Overlay.swift, overlay.js on Windows): the folders of a folder with their
//! badges, the usual places, and the folders the AIs ran in lately. All of it reads the disk: call it off the main thread.

use orbiterm_base::{paths, t};
use std::cmp::Ordering;
use std::path::Path;

/// The most folders one listing holds.
const MOST: usize = 600;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub hidden: bool,
    /// ms since 1970, 0 when unknown.
    pub modified: f64,
    pub git: bool,
    /// A linked worktree's folder (its `.git` is a file that points into the main repo's).
    pub worktree: bool,
    /// Claude ran in it.
    pub claude: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Listing {
    pub path: String,
    pub parent: Option<String>,
    pub error: Option<String>,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub name: String,
    pub path: String,
    /// home, desktop, doc, down or code.
    pub icon: Option<&'static str>,
    /// ms since 1970, for the recent folders.
    pub at: f64,
}

#[derive(Clone, Debug, Default)]
pub struct Places {
    pub home: String,
    pub favorites: Vec<Place>,
    pub recents: Vec<Place>,
}

/// `~` and `~/x` as the home folder.
pub fn expand(p: &str) -> String {
    let home = paths::home().to_string_lossy();
    if p == "~" {
        home.into_owned()
    } else if let Some(rest) = p.strip_prefix("~/").or_else(|| p.strip_prefix("~\\")) {
        format!("{}{}{rest}", home.trim_end_matches(['/', '\\']), std::path::MAIN_SEPARATOR)
    } else {
        p.to_owned()
    }
}

/// How Finder orders names: case aside, numbers by their value.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(p), Some(q)) if p.is_ascii_digit() && q.is_ascii_digit() => {
                let num = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(d) = it.next_if(char::is_ascii_digit) {
                        s.push(d);
                    }
                    s.trim_start_matches('0').to_owned()
                };
                let (n, m) = (num(&mut x), num(&mut y));
                let o = n.len().cmp(&m.len()).then_with(|| n.cmp(&m));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(p), Some(q)) => {
                let o = p.to_lowercase().cmp(q.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// The folder as Claude names its project (every character that isn't an ASCII letter or digit is a dash).
fn project_name(dir: &str) -> String {
    dir.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn parent_of(dir: &str) -> Option<String> {
    Path::new(dir).parent().map(|p| p.to_string_lossy().into_owned()).filter(|p| !p.is_empty())
}

/// The subfolders of `raw`, or of the nearest folder above it that exists. Only the first 600 folders are read, so a huge folder
/// costs no more than a small one.
pub fn list(raw: &str) -> Listing {
    let mut dir = crate::places::expand(if raw.is_empty() { "~" } else { raw });
    while parent_of(&dir).is_some() && !Path::new(&dir).is_dir() {
        dir = parent_of(&dir).unwrap_or_default();
    }
    let parent = parent_of(&dir);
    let read = match std::fs::read_dir(&dir) {
        Ok(r) => r,
        Err(e) => {
            let key = if e.kind() == std::io::ErrorKind::PermissionDenied { "overlay.err.noPermission" } else { "overlay.err.cannotOpen" };
            return Listing { path: dir, parent, error: Some(t(key)), entries: Vec::new() };
        }
    };
    let projects = paths::claude().join("projects");
    let mut entries = Vec::new();
    for e in read.flatten() {
        if entries.len() >= MOST {
            break;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let full = e.path();
        // A link counts as a folder when it leads to one.
        let is_folder = match e.file_type() {
            Ok(ft) if ft.is_dir() => true,
            Ok(ft) if ft.is_symlink() => full.is_dir(),
            _ => false,
        };
        if !is_folder || name.ends_with(".app") || (cfg!(windows) && (name.starts_with('$') || name.eq_ignore_ascii_case("System Volume Information"))) {
            continue;
        }
        let path = full.to_string_lossy().into_owned();
        let modified = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        entries.push(Entry {
            hidden: name.starts_with('.') || hidden(&e),
            git: full.join(".git").exists(),
            worktree: orbiterm_git::worktrees::is_linked_root(&path),
            claude: projects.join(project_name(&path)).exists(),
            name,
            path,
            modified,
        });
    }
    entries.sort_by(|a, b| natural(&a.name, &b.name));
    Listing { path: dir, parent, error: None, entries }
}

/// Windows hides its own folders with an attribute (AppData, the old profile's links) where a Mac starts their names with a dot.
#[cfg(windows)]
fn hidden(e: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    e.metadata().is_ok_and(|m| m.file_attributes() & 2 != 0)
}

#[cfg(not(windows))]
fn hidden(_: &std::fs::DirEntry) -> bool {
    false
}

fn place(name: String, path: &str, icon: Option<&'static str>) -> Option<Place> {
    Path::new(path).is_dir().then(|| Place { name, path: path.to_owned(), icon, at: 0.0 })
}

/// The usual places and the recent folders (`recents`: path and when, from the engine's history).
pub fn places(recents: Vec<(String, f64)>) -> Places {
    let home = paths::home().to_string_lossy().into_owned();
    let sub = |n: &str| paths::home().join(n).to_string_lossy().into_owned();
    let mut favorites: Vec<Place> = if cfg!(target_os = "macos") { crate::finder::favorites().unwrap_or_default() } else { Vec::new() };
    if favorites.is_empty() {
        let mut list = vec![
            place(t("overlay.place.home"), &home, Some("home")),
            place(t("overlay.place.desktop"), &sub("Desktop"), Some("desktop")),
            place(t("overlay.place.documents"), &sub("Documents"), Some("doc")),
            place(t("overlay.place.downloads"), &sub("Downloads"), Some("down")),
        ];
        // Windows has no Finder sidebar to follow: the folders code usually lives in, and the other drives.
        if cfg!(windows) {
            list.push(place("Repos".into(), &sub("source/repos"), Some("code")));
            list.push(place("Repos".into(), &sub("Documents/Repos"), Some("code")));
            list.push(place("Projects".into(), &sub("Projects"), Some("code")));
            list.push(place("Code".into(), &sub("Code"), Some("code")));
            list.extend("CDEFG".chars().map(|d| place(format!("{d}:"), &format!("{d}:\\"), None)));
        }
        favorites = list.into_iter().flatten().collect();
    }
    for f in &mut favorites {
        f.icon = f.icon.or_else(|| icon_for(&f.path, &home));
    }
    let recents = recents
        .into_iter()
        .filter(|(path, _)| Path::new(path).is_dir())
        .take(12)
        .map(|(path, at)| Place { name: crate::slots::base_name(&path), path, icon: None, at })
        .collect();
    Places { home, favorites, recents }
}

fn icon_for(path: &str, home: &str) -> Option<&'static str> {
    let home = home.trim_end_matches('/');
    match path {
        p if p == home => Some("home"),
        p if p == format!("{home}/Desktop") => Some("desktop"),
        p if p == format!("{home}/Documents") => Some("doc"),
        p if p == format!("{home}/Downloads") => Some("down"),
        p => ["Repos", "Projects", "Developer", "Code", "GitHub"].contains(&p.rsplit('/').next().unwrap_or("")).then_some("code"),
    }
}
