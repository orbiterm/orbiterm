//! The little of git this panel needs (mac `Git.swift`): the top of a repo, its remotes, and whether a
//! folder is too broad to be a project. Reads only; the repo's own config never gets to run a command (no fsmonitor, no filter
//! driver).

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn executable() -> &'static str {
    static EXE: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    EXE.get_or_init(|| {
        if cfg!(windows) {
            return "git";
        }
        ["/opt/homebrew/bin/git", "/usr/local/bin/git", "/usr/bin/git"].into_iter().find(|p| std::path::Path::new(p).is_file()).unwrap_or("/usr/bin/git")
    })
}

/// Runs git in `dir`; None if it couldn't start. A run longer than `timeout` is stopped.
fn exec(dir: &str, args: &[String], timeout: Duration) -> Option<(bool, Vec<u8>)> {
    let mut cmd = Command::new(executable());
    cmd.arg("-C").arg(dir).args(["-c", "core.fsmonitor=false"]).args(args);
    if !cfg!(windows) {
        let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin:/usr/sbin:/sbin".into());
        cmd.env("PATH", format!("/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:{path}"));
    }
    // No terminal to ask for a password on; reads take no index lock; git's words stay English.
    cmd.env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0").env("LC_MESSAGES", "C");
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    orbiterm_base::program::no_window(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = out.read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => break None,
        }
    };
    let data = reader.join().unwrap_or_default();
    Some((status.is_some_and(|s| s.success()), data))
}

/// Reads run none of the commands a repo's own config names for a filter driver: each such driver of the repo's own config gets
/// an empty clean, smudge and process; reads show no signatures either.
fn read_guards(dir: &str) -> Vec<String> {
    let mut args = vec!["-c".to_owned(), "log.showSignature=false".to_owned()];
    let cfg = ["config", "--show-scope", "--includes", "--name-only", "--get-regexp", "^filter\\..+\\.(clean|smudge|process)$"].map(String::from);
    if let Some((true, out)) = exec(dir, &cfg, Duration::from_secs(6)) {
        for line in String::from_utf8_lossy(&out).lines() {
            let mut f = line.trim().splitn(2, '\t');
            if let (Some(scope), Some(name)) = (f.next(), f.next())
                && (scope == "local" || scope == "worktree") {
                    args.push("-c".into());
                    args.push(format!("{name}="));
                }
        }
    }
    args
}

/// What git printed, or None when it failed.
pub fn read(dir: &str, args: &[&str]) -> Option<String> {
    let mut all = read_guards(dir);
    all.extend(args.iter().map(|s| (*s).to_owned()));
    match exec(dir, &all, Duration::from_secs(6)) {
        Some((true, out)) if out.len() <= 8 << 20 => Some(String::from_utf8_lossy(&out).into_owned()),
        _ => None,
    }
}

/// A folder too broad to be a project: `/`, the home folder or a folder above it, and a folder straight in the home folder.
pub fn broad(folder: &str) -> bool {
    let dir = crate::files::real(folder);
    let dir = dir.trim_end_matches(std::path::MAIN_SEPARATOR).to_owned();
    if dir.is_empty() || std::path::Path::new(&dir).parent().is_none() {
        return true;
    }
    let home = crate::files::real(&orbiterm_base::paths::home().to_string_lossy());
    let home = home.trim_end_matches(std::path::MAIN_SEPARATOR);
    let sep = std::path::MAIN_SEPARATOR;
    home == dir || home.starts_with(&format!("{dir}{sep}")) || std::path::Path::new(&dir).parent().is_some_and(|p| p.to_string_lossy() == home)
}
