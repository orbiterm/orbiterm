//! What a read sets over a repo's own settings.

use super::{Opts, Setting, bare, strs};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Stands for "no fetch on the side" among the settings.
pub(super) const NO_FETCH: &str = "orbiterm.nofetch";

/// Settings as GIT_CONFIG_COUNT entries, after any the user's environment has.
pub(super) fn config_env(settings: impl Iterator<Item = Setting>) -> Vec<(String, String)> {
    let first: usize = std::env::var("GIT_CONFIG_COUNT").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut env = vec![];
    let mut n = first;
    for (k, v) in settings {
        env.extend([(format!("GIT_CONFIG_KEY_{n}"), k), (format!("GIT_CONFIG_VALUE_{n}"), v)]);
        n += 1;
    }
    if n > first {
        env.push(("GIT_CONFIG_COUNT".into(), n.to_string()));
    }
    env
}

/// In a partial clone a read fetches what is missing, with the ssh command the repo names. (Older gits don't know the first.)
pub(super) fn no_fetch() -> [(String, String); 2] {
    [("GIT_NO_LAZY_FETCH".into(), "1".into()), ("GIT_SSH_COMMAND".into(), "false".into())]
}

struct Guards {
    over: Vec<Setting>,
    /// The repo's settings files as they were; None: only good for ten seconds (a file they include can change).
    stamp: Option<Vec<(PathBuf, Stamp)>>,
    at: f64,
}

type Stamp = Option<(std::time::SystemTime, u64)>;

static GUARDS: LazyLock<Mutex<HashMap<String, Guards>>> = LazyLock::new(Mutex::default);

fn stamp(p: &Path) -> Stamp {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// The settings files of the repo `dir` is in, its worktree's and its submodules' with it, found from the files alone.
fn config_files(dir: &str) -> Option<Vec<PathBuf>> {
    let git = Path::new(dir).ancestors().map(|d| d.join(".git")).find(|g| g.exists())?;
    let own = if git.is_dir() {
        git
    } else {
        let text = std::fs::read_to_string(&git).ok()?;
        git.parent()?.join(text.strip_prefix("gitdir:")?.trim())
    };
    let common = std::fs::read_to_string(own.join("commondir")).map(|c| own.join(c.trim())).unwrap_or_else(|_| own.clone());
    let mut files = vec![common.join("config"), own.join("config.worktree")];
    // A submodule's git folder is in `modules`, at its name (which can have slashes), and can have modules of its own.
    let mut dirs = vec![(common.join("modules"), 0)];
    if own != common {
        dirs.push((own.join("modules"), 0));
    }
    while let Some((d, deep)) = dirs.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            if !e.file_type().is_ok_and(|t| t.is_dir()) || deep > 8 || files.len() > 500 {
                continue;
            }
            let at = e.path();
            if at.join("HEAD").exists() {
                files.push(at.join("config"));
                dirs.push((at.join("modules"), deep + 1));
            } else {
                dirs.push((at, deep + 1));
            }
        }
    }
    Some(files)
}

/// The names of a repo's own settings that match, from its config or, with `file`, from a submodule's. None: git couldn't say.
pub(super) fn own_names(dir: &str, file: Option<&Path>, pattern: &str) -> Option<Vec<String>> {
    let mut a = strs(&["config", "-z", "--includes", "--name-only"]);
    match file {
        Some(f) => a.extend(["--file".into(), f.to_string_lossy().into_owned()]),
        None => a.push("--show-scope".into()),
    }
    a.extend(strs(&["--get-regexp", pattern]));
    let r = bare(dir, &a, &Opts::read(6), &[])?;
    // 1: nothing matched.
    if r.status == 1 {
        return Some(vec![]);
    }
    if !r.ok() {
        return None;
    }
    let out = r.out_str();
    let fields: Vec<&str> = out.split('\0').filter(|f| !f.is_empty()).collect();
    if file.is_some() {
        return Some(fields.iter().map(|f| f.to_string()).collect());
    }
    // The user's own drivers (Git LFS, in the global config) stay.
    Some(fields.chunks(2).filter(|f| f.len() == 2 && (f[0] == "local" || f[0] == "worktree")).map(|f| f[1].to_string()).collect())
}

const FILTERS: &str = "^filter\\..+\\.(clean|smudge|process)$";
const FETCHES: &str = "^(core\\.(sshcommand|gitproxy|askpass)|remote\\..+\\.(uploadpack|vcs)|credential\\.(.+\\.)?helper|protocol\\.(.+\\.)?allow)$";

/// What a read sets over the repo's own settings, so that none of the commands they name runs: every filter driver of the
/// repo's own (and of its submodules, which `status` looks into with this git's settings) is empty, and a repo that names a
/// command for its fetches gets none. None: they couldn't be read, so nothing may run.
pub(super) fn guards(dir: &str) -> Option<Vec<Setting>> {
    let now = crate::now_ms();
    if let Some(g) = GUARDS.lock().get(dir)
        && match &g.stamp {
            Some(s) => s.iter().all(|(p, was)| stamp(p) == *was),
            None => now - g.at < 10_000.0,
        }
    {
        return Some(g.over.clone());
    }
    let files = config_files(dir);
    let stamps = files.as_ref().map(|fs| fs.iter().map(|f| (f.clone(), stamp(f))).collect::<Vec<_>>());
    let says = |f: &Path, word: &str| std::fs::read(f).is_ok_and(|b| String::from_utf8_lossy(&b).to_lowercase().contains(word));
    let mut over = vec![];
    for name in own_names(dir, None, &format!("{FILTERS}|{FETCHES}"))? {
        if name.starts_with("filter.") {
            over.push((name, String::new()));
        } else if !over.iter().any(|s: &Setting| s.0 == NO_FETCH) {
            over.push((NO_FETCH.into(), "1".into()));
        }
    }
    let files = files.unwrap_or_default();
    for f in files.iter().skip(2).filter(|f| says(f, "filter") || says(f, "include")) {
        over.extend(own_names(dir, Some(f), FILTERS)?.into_iter().map(|n| (n, String::new())));
    }
    let lasting = !files.is_empty() && !files.iter().any(|f| says(f, "include"));
    let mut g = GUARDS.lock();
    if g.len() > 500 {
        g.clear();
    }
    g.insert(dir.to_string(), Guards { over: over.clone(), stamp: stamps.filter(|_| lasting), at: now });
    Some(over)
}
