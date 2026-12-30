//! Running the user's own `git` and `gh`: same flags, environment and timeouts as the Mac and Windows apps.
//! No prompts ever: a command that wants a password fails at once. A read never runs a command the repo's own settings
//! name (filter drivers, fsmonitor, a fetch's ssh command): looking at a repo from a zip must not start anything.

mod child;
mod exe;
mod guards;

pub use child::{CancelToken, Opts, Out, run};
pub use exe::{gh_path, git_exe};

use guards::{NO_FETCH, config_env, guards, no_fetch, own_names};

/// A git setting and its value.
type Setting = (String, String);

/// Runs git in `dir`; None if it couldn't start (or, for a read, when the repo's own settings couldn't be looked at).
/// Never the folder's own fsmonitor: a repo's config can name any command as core.fsmonitor, and every status would run it.
pub fn exec(dir: &str, args: &[String], opts: &Opts) -> Option<Out> {
    if opts.locks { bare(dir, args, opts, &[]) } else { bare(dir, args, opts, &guards(dir)?) }
}

/// `exec` with the settings `over` on top of the repo's.
fn bare(dir: &str, args: &[String], opts: &Opts, over: &[Setting]) -> Option<Out> {
    let mut a: Vec<String> = strs(&["-C", dir, "-c", "core.fsmonitor=false", "-c", "core.quotePath=false"]);
    if cfg!(windows) {
        a.extend(strs(&["-c", "core.longpaths=true"]));
    }
    let mut env: Vec<(String, String)> = vec![];
    if !opts.locks {
        a.extend(strs(&["-c", "log.showSignature=false"]));
        // Reads don't take the index lock (VS Code's way), and a path is that path, never a pattern.
        env.extend([("GIT_OPTIONAL_LOCKS".into(), "0".into()), ("GIT_LITERAL_PATHSPECS".into(), "1".into())]);
        // Nobody asked for a look: it opens no password window, whatever askpass program the user has. (Only a partial
        // clone goes to the network on a read, for what it is missing.)
        env.extend([("GIT_ASKPASS", ""), ("SSH_ASKPASS_REQUIRE", "never"), ("GCM_INTERACTIVE", "never")].map(|(k, v)| (k.into(), v.into())));
    }
    // `-c` cuts at the first "=": a name with one in it ([filter "a=b"]) has to go through the environment.
    let (plain, odd): (Vec<&Setting>, Vec<&Setting>) = over.iter().filter(|s| s.0 != NO_FETCH).partition(|s| !s.0.contains('='));
    for (k, v) in plain {
        a.extend(["-c".into(), format!("{k}={v}")]);
    }
    env.extend(config_env(odd.into_iter().cloned()));
    if over.iter().any(|s| s.0 == NO_FETCH) {
        env.extend(no_fetch());
    }
    // Git doesn't climb into this folder or above it looking for a repo.
    if let Some(c) = &opts.ceiling {
        env.push(("GIT_CEILING_DIRECTORIES".into(), c.clone()));
    }
    env.extend(opts.env.iter().cloned());
    a.extend(args.iter().cloned());
    run(&git_exe()?, &a, None, &env, opts)
}

/// `exec` with plain `&str` arguments.
pub fn git(dir: &str, args: &[&str], opts: &Opts) -> Option<Out> {
    exec(dir, &strs(args), opts)
}

pub fn strs(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| s.to_string()).collect()
}

/// A read with `merge-tree`, which would run the merge drivers the repo's own config names: each is replaced by `false`.
/// Never `true`: that means "resolved", and a conflict would look clean.
pub fn merge_tree(dir: &str, args: &[&str]) -> Option<Out> {
    let mut over = guards(dir)?;
    over.extend(own_names(dir, None, "^merge\\..+\\.driver$")?.into_iter().map(|n| (n, "false".into())));
    let mut a = strs(&["merge-tree", "--write-tree"]);
    a.extend(strs(args));
    bare(dir, &a, &Opts::read(30), &over)
}

/// The guards of a read of `dir`, for a program that runs git itself (gh): `own` settings first, all of them as entries of its
/// environment. None: the repo's settings couldn't be read, so nothing may run.
pub fn guard_env(dir: Option<&str>, own: &[(&str, &str)]) -> Option<Vec<(String, String)>> {
    let mut over: Vec<Setting> = own.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
    if let Some(dir) = dir {
        over.extend(guards(dir)?);
    }
    let mut env = vec![];
    if over.iter().any(|s| s.0 == NO_FETCH) {
        env.extend(no_fetch());
    }
    env.extend(config_env(over.into_iter().filter(|s| s.0 != NO_FETCH)));
    Some(env)
}

// ---------- shorthands ----------

/// What git printed, or None when it failed (or printed more than `max`).
pub fn read_max(dir: &str, args: &[&str], max: usize, ceiling: Option<&str>) -> Option<String> {
    let o = Opts { ceiling: ceiling.map(String::from), ..Opts::read(6).max(max) };
    git(dir, args, &o).filter(|r| r.ok()).map(|r| r.out_str())
}

/// A read: at most 8 MB.
pub fn read(dir: &str, args: &[&str]) -> Option<String> {
    read_max(dir, args, 8 << 20, None)
}

/// A read, trimmed; empty when it failed.
pub fn text(dir: &str, args: &[&str]) -> String {
    read(dir, args).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// The commit a name of the repo's own config or refs means. None for a name git would take for an option.
pub fn commit_of(dir: &str, rev: &str) -> Option<String> {
    if rev.is_empty() || rev.starts_with('-') {
        return None;
    }
    Some(text(dir, &["rev-parse", "--verify", "-q", "--end-of-options", &format!("{rev}^{{commit}}")])).filter(|s| !s.is_empty())
}
