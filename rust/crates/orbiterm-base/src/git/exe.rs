//! Where the user's git and gh are.

use parking_lot::Mutex;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A program looked for again after a minute: one installed meanwhile is found without a restart.
type Found = Mutex<Option<(Option<String>, Instant)>>;

fn look(cache: &Found, find: impl FnOnce() -> Option<String>) -> Option<String> {
    let mut c = cache.lock();
    if let Some((path, at)) = c.as_ref()
        && at.elapsed() < Duration::from_secs(60)
    {
        return path.clone();
    }
    let path = find();
    *c = Some((path.clone(), Instant::now()));
    path
}

/// The folders of PATH (Windows allows quotes around one).
fn path_dirs() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).map(|d| d.to_str().map(|s| PathBuf::from(s.trim().trim_matches('"'))).unwrap_or(d)).collect()
}

/// `name` in the first of `dirs` that has it. Absolute folders only: a repo could hold a git.exe or a gh.exe.
fn first_in(dirs: &[PathBuf], name: &str) -> Option<String> {
    dirs.iter().filter(|d| d.is_absolute()).map(|d| d.join(name)).find(|p| is_exec(p)).map(|p| p.to_string_lossy().into_owned())
}

#[cfg(windows)]
fn program_files() -> Vec<PathBuf> {
    ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect()
}

/// The user's git: Homebrew's before Apple's on a Mac; `ATALAY_GIT`, PATH or the usual places on Windows. None when there
/// is none.
pub fn git_exe() -> Option<String> {
    static GIT: Found = Mutex::new(None);
    look(&GIT, || {
        #[cfg(windows)]
        {
            if let Some(p) = std::env::var_os("ATALAY_GIT").map(PathBuf::from).filter(|p| p.is_absolute() && is_exec(p)) {
                return Some(p.to_string_lossy().into_owned());
            }
            let mut dirs = path_dirs();
            dirs.extend(program_files().iter().map(|p| p.join("Git").join("cmd")));
            dirs.extend(std::env::var_os("LocalAppData").map(|l| PathBuf::from(l).join("Programs").join("Git").join("cmd")));
            first_in(&dirs, "git.exe")
        }
        #[cfg(not(windows))]
        first_in(&["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from), "git")
    })
}

#[cfg(not(windows))]
fn is_exec(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}
#[cfg(windows)]
fn is_exec(p: &Path) -> bool {
    p.is_file()
}

/// The GitHub CLI, when installed.
pub fn gh_path() -> Option<String> {
    static GH: Found = Mutex::new(None);
    look(&GH, || {
        #[cfg(windows)]
        {
            let mut dirs = path_dirs();
            dirs.extend(program_files().iter().map(|p| p.join("GitHub CLI")));
            dirs.extend(std::env::var_os("LocalAppData").map(|l| PathBuf::from(l).join("Programs").join("GitHub CLI")));
            first_in(&dirs, "gh.exe")
        }
        #[cfg(not(windows))]
        {
            let mut dirs = vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into(), crate::paths::home().join(".local").join("bin"), "/usr/bin".into()];
            dirs.extend(path_dirs());
            first_in(&dirs, "gh")
        }
    })
}
