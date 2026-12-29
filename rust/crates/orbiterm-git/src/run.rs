//! What git and gh are asked, on the runner every part shares (`orbiterm_base::git`): changes, their last words, a push's
//! environment, gh.

use std::sync::LazyLock;

use orbiterm_base::t;
use regex::Regex;

pub use orbiterm_base::git::{CancelToken, Opts, Out, commit_of, exec, gh_path, git, git_exe, merge_tree, read, read_max, run, strs, text};

use orbiterm_base::git::guard_env;

/// Without the user name and password an address can carry (https://name:token@host).
pub fn without_password(s: &str) -> String {
    static R: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"://[^/\s]+@").expect("pattern"));
    R.replace_all(s, "://").into_owned()
}

/// Git's last words after a failure in a worktree or a Ship step. Without a reason of git's each system's app has its own.
pub fn said(r: Option<&Out>) -> String {
    if cfg!(windows) {
        last_words(r, 2, if r.is_some_and(|r| r.status == -1) { "gitNative.git.tookTooLong" } else { "gitNative.git.itFailed" })
    } else {
        page_said(r)
    }
}

/// The same after a failure in the git page.
pub fn page_said(r: Option<&Out>) -> String {
    last_words(r, 3, "gitNative.git.failed")
}

/// Git's reason ("fatal: ..."), or the last `most` lines it wrote, or `none`.
fn last_words(r: Option<&Out>, most: usize, none: &str) -> String {
    let Some(r) = r else { return t("gitNative.git.didntStart") };
    let raw = without_password(&String::from_utf8_lossy(if r.err.is_empty() { &r.out } else { &r.err }));
    let lines: Vec<&str> = raw.lines().map(|l| l.trim()).filter(|l| !l.is_empty()).collect();
    if let Some(reason) = lines.iter().find_map(|l| l.strip_prefix("fatal: ").or_else(|| l.strip_prefix("error: "))) {
        return reason.to_string();
    }
    if lines.is_empty() {
        return t(none);
    }
    lines[lines.len().saturating_sub(most)..].join(" ")
}

/// A change to the repo; when it fails, git's last words.
pub fn change(dir: &str, args: &[String]) -> Result<(), String> {
    match exec(dir, args, &Opts::change(60)) {
        Some(r) if r.ok() => Ok(()),
        r => Err(page_said(r.as_ref())),
    }
}

/// `change` on some paths of the repo, each that path alone and never a pattern ("[id].tsx" is a file's name). Sent in
/// parts: Windows takes a command line of 32,000 characters.
pub fn change_paths(dir: &str, args: &[&str], paths: &[String]) -> Result<(), String> {
    for part in parts(paths) {
        let mut a = strs(&["--literal-pathspecs"]);
        a.extend(strs(args));
        a.push("--".into());
        a.extend(part.iter().cloned());
        change(dir, &a)?;
    }
    Ok(())
}

/// Paths in lists a command line holds.
pub fn parts(paths: &[String]) -> Vec<&[String]> {
    let (mut out, mut from, mut size) = (vec![], 0, 0);
    for (i, p) in paths.iter().enumerate() {
        if i > from && size + p.len() + 3 > 24_000 {
            out.push(&paths[from..i]);
            (from, size) = (i, 0);
        }
        size += p.len() + 3;
    }
    if from < paths.len() {
        out.push(&paths[from..]);
    }
    out
}

/// Turns every hook off for a run: the folder named holds none.
pub fn no_hooks() -> [String; 2] {
    let nowhere = if cfg!(windows) { std::env::temp_dir().join("orbiterm-no-hooks-here").to_string_lossy().into_owned() } else { "/dev/null".into() };
    ["-c".into(), format!("core.hooksPath={nowhere}")]
}

/// What a push from a sheet runs with: the user's own ssh settings stay, but with no terminal and no credential window a
/// push that needs a password fails at once. An ssh command the user set is left alone.
pub fn push_env(dir: &str) -> Vec<(String, String)> {
    let mut env = vec![];
    if cfg!(windows) {
        env.push(("GCM_INTERACTIVE".into(), "never".into()));
    }
    let own = std::env::var_os("GIT_SSH_COMMAND").is_some() || std::env::var_os("GIT_SSH").is_some();
    if !own && text(dir, &["config", "--get", "core.sshCommand"]).is_empty() {
        env.push(("GIT_SSH_COMMAND".into(), "ssh -o BatchMode=yes".into()));
    }
    env
}

/// Runs `gh`: no prompts, no update notice, no colour; another host's address for an Enterprise one. gh runs git itself in
/// the worktree (`cwd`), so that git gets the guards a read gets, as GIT_CONFIG_COUNT entries.
pub fn run_gh(gh: &str, args: &[&str], cwd: Option<&str>, host: &str, opts: &Opts) -> Option<Out> {
    let mut env: Vec<(String, String)> = [("GH_PROMPT_DISABLED", "1"), ("GH_NO_UPDATE_NOTIFIER", "1"), ("NO_COLOR", "1"), ("GCM_INTERACTIVE", "never")].map(|(k, v)| (k.into(), v.into())).to_vec();
    if !host.is_empty() && host != "github.com" {
        env.push(("GH_HOST".into(), host.into()));
    }
    env.extend(guard_env(cwd, &[("core.fsmonitor", "false"), ("core.longpaths", "true"), ("log.showSignature", "false")])?);
    let home = orbiterm_base::paths::home().to_string_lossy().into_owned();
    run(gh, &strs(args), Some(cwd.unwrap_or(&home)), &env, opts)
}
