//! The little of git this panel needs (mac `Git.swift`, `GitShip.parseRemote`): the top of a repo, its remotes, and whether a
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
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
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
            if let (Some(scope), Some(name)) = (f.next(), f.next()) {
                if scope == "local" || scope == "worktree" {
                    args.push("-c".into());
                    args.push(format!("{name}="));
                }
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

#[derive(Clone, Debug, Default)]
pub struct Remote {
    pub host: String,
    pub owner: String,
    pub repo: String,
}

/// A remote's address taken apart: https, ssh://, git@host:path and a local path all come out as host + path.
pub fn parse_remote(url: &str) -> Remote {
    let (mut host, mut path) = (String::new(), String::new());
    if let Some(i) = url.find("://") {
        let rest = &url[i + 3..];
        let slash = rest.find('/').unwrap_or(rest.len());
        let mut h = rest[..slash].to_owned();
        path = rest[slash..].chars().skip(1).collect();
        if let Some(at) = h.rfind('@') {
            h = h[at + 1..].to_owned();
        }
        if let Some(colon) = h.find(':') {
            h.truncate(colon);
        }
        host = h;
    } else if !url.starts_with('/') {
        if let Some(colon) = url.find(':') {
            let mut h = url[..colon].to_owned();
            if let Some(at) = h.rfind('@') {
                h = h[at + 1..].to_owned();
            }
            host = h;
            path = url[colon + 1..].to_owned();
        }
    }
    host = host.to_lowercase();
    // An SSH alias for several accounts (github.com-work, gitlab.com-me) is still that host.
    for h in ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"] {
        if host.starts_with(&format!("{h}-")) {
            host = h.to_owned();
        }
    }
    let mut path = path.trim_matches('/').to_owned();
    if path.ends_with(".git") {
        path.truncate(path.len() - 4);
    }
    let comps: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    let mut r = Remote { host: host.clone(), owner: comps[..comps.len().saturating_sub(1)].join("/"), repo: comps.last().copied().unwrap_or("").to_owned() };
    if host == "dev.azure.com" || host == "ssh.dev.azure.com" || host.ends_with(".visualstudio.com") {
        // https://dev.azure.com/org/project/_git/repo, or git@ssh.dev.azure.com:v3/org/project/repo
        let mut c: Vec<&str> = comps.clone();
        if c.first() == Some(&"v3") {
            c.remove(0);
        }
        c.retain(|s| *s != "_git");
        if c.len() >= 3 {
            r.owner = format!("{}/{}", c[0], c[1]);
            r.repo = c[2].to_owned();
        }
    }
    r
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
