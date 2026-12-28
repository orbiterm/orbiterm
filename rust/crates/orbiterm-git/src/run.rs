//! Running the user's own `git` and `gh`: same flags, environment and timeouts as the Mac and Windows apps.
//! No prompts ever: a command that wants a password fails at once.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use orbiterm_base::now_ms;
use orbiterm_base::t;
use parking_lot::Mutex;

/// What a finished process left.
#[derive(Debug, Clone, Default)]
pub struct Out {
    /// The exit code; -1 when it was stopped (timeout or cancel) or killed by a signal.
    pub status: i32,
    pub out: Vec<u8>,
    pub err: Vec<u8>,
}

impl Out {
    pub fn out_str(&self) -> String {
        String::from_utf8_lossy(&self.out).into_owned()
    }
    pub fn err_str(&self) -> String {
        String::from_utf8_lossy(&self.err).into_owned()
    }
    pub fn ok(&self) -> bool {
        self.status == 0
    }
}

/// Stops a long job from outside (as the Swift jobs' cancel flags do). Cheap to clone.
#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

/// How one run goes.
#[derive(Clone)]
pub struct Opts {
    pub timeout: Duration,
    /// Writes take the index lock; reads set GIT_OPTIONAL_LOCKS=0.
    pub locks: bool,
    pub input: Option<Vec<u8>>,
    pub env: Vec<(String, String)>,
    pub ceiling: Option<String>,
    pub cancel: Option<CancelToken>,
}

impl Opts {
    pub fn read(secs: u64) -> Self {
        Opts { timeout: Duration::from_secs(secs), locks: false, input: None, env: vec![], ceiling: None, cancel: None }
    }
    pub fn change(secs: u64) -> Self {
        Opts { locks: true, ..Self::read(secs) }
    }
    pub fn input(mut self, data: Vec<u8>) -> Self {
        self.input = Some(data);
        self
    }
    pub fn env(mut self, env: Vec<(String, String)>) -> Self {
        self.env = env;
        self
    }
    pub fn ceiling(mut self, dir: &str) -> Self {
        self.ceiling = Some(dir.to_string());
        self
    }
    pub fn cancel(mut self, c: Option<CancelToken>) -> Self {
        self.cancel = c;
        self
    }
}

// ---------- the programs ----------

/// The user's git: Homebrew's before Apple's on a Mac; `ATALAY_GIT` or the usual places on Windows.
pub fn git_exe() -> &'static str {
    static EXE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    EXE.get_or_init(|| {
        #[cfg(windows)]
        {
            if let Ok(p) = std::env::var("ATALAY_GIT")
                && Path::new(&p).is_absolute()
                && Path::new(&p).exists()
            {
                return p;
            }
            let mut dirs: Vec<std::path::PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
            if let Ok(pf) = std::env::var("ProgramFiles") {
                dirs.push(Path::new(&pf).join("Git").join("cmd"));
            }
            if let Ok(la) = std::env::var("LocalAppData") {
                dirs.push(Path::new(&la).join("Programs").join("Git").join("cmd"));
            }
            for d in dirs {
                let p = d.join("git.exe");
                if p.is_absolute() && p.exists() {
                    return p.to_string_lossy().into_owned();
                }
            }
            "git".to_string()
        }
        #[cfg(not(windows))]
        {
            ["/opt/homebrew/bin/git", "/usr/local/bin/git", "/usr/bin/git"].iter().find(|p| is_exec(Path::new(p))).map_or("/usr/bin/git", |p| p).to_string()
        }
    })
}

#[cfg(not(windows))]
fn is_exec(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
}

/// The GitHub CLI, when installed.
pub fn gh_path() -> Option<String> {
    static GH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    GH.get_or_init(|| {
        let mut dirs: Vec<std::path::PathBuf> = vec![];
        #[cfg(not(windows))]
        {
            for d in ["/opt/homebrew/bin", "/usr/local/bin"] {
                dirs.push(d.into());
            }
            dirs.push(orbiterm_base::paths::home().join(".local").join("bin"));
            dirs.push("/usr/bin".into());
        }
        if let Some(p) = std::env::var_os("PATH") {
            dirs.extend(std::env::split_paths(&p));
        }
        #[cfg(windows)]
        if let Ok(pf) = std::env::var("ProgramFiles") {
            dirs.push(Path::new(&pf).join("GitHub CLI"));
        }
        for d in dirs {
            #[cfg(windows)]
            let p = d.join("gh.exe");
            #[cfg(not(windows))]
            let p = d.join("gh");
            #[cfg(windows)]
            let ok = p.is_absolute() && p.exists();
            #[cfg(not(windows))]
            let ok = p.is_absolute() && is_exec(&p);
            if ok {
                return Some(p.to_string_lossy().into_owned());
            }
        }
        None
    })
    .clone()
}

/// The environment git runs with.
fn base_env() -> Vec<(String, String)> {
    let mut env: HashMap<String, String> = std::env::vars().collect();
    #[cfg(not(windows))]
    {
        let path = env.get("PATH").cloned().unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into());
        env.insert("PATH".into(), format!("/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:{path}"));
    }
    env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
    env.insert("LC_MESSAGES".into(), "C".into());
    #[cfg(windows)]
    {
        env.insert("GCM_INTERACTIVE".into(), "never".into());
        if !env.contains_key("LANG") && !env.contains_key("LC_ALL") {
            env.insert("LANG".into(), "en_US.UTF-8".into());
        }
    }
    env.into_iter().collect()
}

// ---------- running ----------

/// Runs a program to its end. None when it couldn't start. Stopped (status -1) after `timeout` or when cancelled.
pub fn run(program: &str, args: &[String], cwd: Option<&str>, env: Vec<(String, String)>, opts: &Opts) -> Option<Out> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    cmd.env_clear();
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.stdin(if opts.input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().ok()?;
    // Git may exit before it has read all of its input: a failed write is no error here.
    let writer = child.stdin.take().zip(opts.input.clone()).map(|(mut si, data)| {
        std::thread::spawn(move || {
            let _ = si.write_all(&data);
        })
    });
    // Both pipes are read at once: git stops when one it writes to is full.
    let mut so = child.stdout.take()?;
    let mut se = child.stderr.take()?;
    let r_out = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = so.read_to_end(&mut v);
        v
    });
    let r_err = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = se.read_to_end(&mut v);
        v
    });
    let start = Instant::now();
    let mut stopped = false;
    let mut nap = 1u64;
    let code = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st.code(),
            Ok(None) => {}
            Err(_) => break None,
        }
        if start.elapsed() > opts.timeout || opts.cancel.as_ref().is_some_and(|c| c.is_cancelled()) {
            stopped = true;
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(nap));
        nap = (nap * 2).min(20);
    };
    if let Some(w) = writer {
        let _ = w.join();
    }
    let out = r_out.join().unwrap_or_default();
    let err = r_err.join().unwrap_or_default();
    Some(Out { status: if stopped { -1 } else { code.unwrap_or(-1) }, out, err })
}

/// Runs git in `dir`; None if it couldn't start. Never the folder's own fsmonitor: a repo's config can name any command
/// as core.fsmonitor, and every status would run it.
pub fn exec(dir: &str, args: &[String], opts: &Opts) -> Option<Out> {
    let mut a: Vec<String> = vec!["-C".into(), dir.into(), "-c".into(), "core.fsmonitor=false".into()];
    #[cfg(windows)]
    a.extend(["-c".into(), "core.longpaths=true".into(), "-c".into(), "core.quotePath=false".into()]);
    a.extend(args.iter().cloned());
    let mut env: HashMap<String, String> = base_env().into_iter().collect();
    // Reads don't take the index lock (VS Code's way).
    if !opts.locks {
        env.insert("GIT_OPTIONAL_LOCKS".into(), "0".into());
    }
    // Git doesn't climb into this folder or above it looking for a repo.
    if let Some(c) = &opts.ceiling {
        env.insert("GIT_CEILING_DIRECTORIES".into(), c.clone());
    }
    for (k, v) in &opts.env {
        env.insert(k.clone(), v.clone());
    }
    run(git_exe(), &a, None, env.into_iter().collect(), opts)
}

/// `exec` with plain `&str` arguments.
pub fn git(dir: &str, args: &[&str], opts: &Opts) -> Option<Out> {
    let v: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    exec(dir, &v, opts)
}

pub fn strs(args: &[&str]) -> Vec<String> {
    args.iter().map(|s| s.to_string()).collect()
}

// ---------- the guards ----------

struct Guards {
    args: Vec<String>,
    at: f64,
}

static GUARDS: Mutex<Option<HashMap<String, Guards>>> = Mutex::new(None);

/// Reads run none of the commands a repo's own config names for a filter driver: each such driver of the repo's own
/// config gets an empty clean, smudge and process. The user's global and system drivers (Git LFS) stay, as do changes.
/// Reads show no signatures either. Asked again after ten seconds.
pub fn read_guards(dir: &str) -> Vec<String> {
    let now = now_ms();
    if let Some(h) = GUARDS.lock().as_ref().and_then(|m| m.get(dir))
        && now - h.at < 10_000.0
    {
        return h.args.clone();
    }
    let mut args = strs(&["-c", "log.showSignature=false"]);
    let r = git(dir, &["config", "--show-scope", "--includes", "--name-only", "--get-regexp", "^filter\\..+\\.(clean|smudge|process)$"], &Opts::read(6));
    if let Some(r) = r.filter(|r| r.ok()) {
        for line in r.out_str().lines() {
            let f: Vec<&str> = line.trim().splitn(2, '\t').collect();
            if f.len() == 2 && (f[0] == "local" || f[0] == "worktree") {
                args.push("-c".into());
                args.push(format!("{}=", f[1]));
            }
        }
    }
    let mut g = GUARDS.lock();
    let m = g.get_or_insert_with(HashMap::new);
    if m.len() > 500 {
        m.clear();
    }
    m.insert(dir.to_string(), Guards { args: args.clone(), at: now });
    args
}

/// `merge-tree` would run the merge drivers the repo's own config names: each is replaced by `false` for the check.
/// Never `true`: that means "resolved".
pub fn merge_driver_guards(dir: &str) -> Vec<String> {
    let mut args = vec![];
    let r = git(dir, &["config", "--show-scope", "--includes", "--name-only", "--get-regexp", "^merge\\..+\\.driver$"], &Opts::read(6));
    if let Some(r) = r.filter(|r| r.ok()) {
        for line in r.out_str().lines() {
            let f: Vec<&str> = line.trim().splitn(2, '\t').collect();
            if f.len() == 2 && (f[0] == "local" || f[0] == "worktree") {
                args.push("-c".into());
                args.push(format!("{}=false", f[1]));
            }
        }
    }
    args
}

/// What git printed, or None when it failed (or printed more than `max`).
pub fn read_max(dir: &str, args: &[&str], max: usize, ceiling: Option<&str>) -> Option<String> {
    let mut a = read_guards(dir);
    a.extend(strs(args));
    let mut o = Opts::read(6);
    o.ceiling = ceiling.map(|s| s.to_string());
    let r = exec(dir, &a, &o)?;
    (r.ok() && r.out.len() <= max).then(|| String::from_utf8_lossy(&r.out).into_owned())
}

/// A read: at most 8 MB.
pub fn read(dir: &str, args: &[&str]) -> Option<String> {
    read_max(dir, args, 8 << 20, None)
}

/// A read, trimmed; empty when it failed.
pub fn text(dir: &str, args: &[&str]) -> String {
    read(dir, args).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// A read with a longer timeout (a big status).
pub fn read_long(dir: &str, args: &[&str], secs: u64, max: usize) -> Option<Out> {
    let mut a = read_guards(dir);
    a.extend(strs(args));
    let r = exec(dir, &a, &Opts::read(secs))?;
    (r.ok() && r.out.len() <= max).then_some(r)
}

/// Git's last words after a failure, for the screen: its reason ("fatal: ..."), or the last lines it wrote.
pub fn said(r: Option<&Out>) -> String {
    let Some(r) = r else { return t("gitNative.git.didntStart") };
    let raw = if r.err.is_empty() { &r.out } else { &r.err };
    let lines: Vec<String> = String::from_utf8_lossy(raw).lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
    if let Some(reason) = lines.iter().find(|l| l.starts_with("fatal: ") || l.starts_with("error: ")) {
        return reason[7..].to_string();
    }
    if lines.is_empty() {
        return t("gitNative.git.failed");
    }
    lines[lines.len().saturating_sub(3)..].join(" ")
}

/// A change to the repo; when it fails, git's last words. Ok(()) when done.
pub fn change(dir: &str, args: &[String]) -> Result<(), String> {
    match exec(dir, args, &Opts::change(60)) {
        None => Err(t("gitNative.git.didntStart")),
        Some(r) if r.ok() => Ok(()),
        Some(r) => Err(said(Some(&r))),
    }
}

/// What a push runs with: the user's own ssh settings stay, but with no terminal and no credential window a push that
/// needs a password fails at once. An ssh command the user set is left alone.
pub fn push_env(dir: &str) -> Vec<(String, String)> {
    if std::env::var("GIT_SSH_COMMAND").is_ok() {
        return vec![];
    }
    let set = text(dir, &["config", "--get", "core.sshCommand"]);
    if !set.is_empty() {
        return vec![];
    }
    vec![("GIT_SSH_COMMAND".into(), "ssh -o BatchMode=yes".into())]
}

/// The environment `gh` runs with: no prompts, no update notice, no colour; another host's address for an Enterprise one.
/// On Windows gh also gets the guards git gets (gh runs git itself in the worktree): never the folder's own fsmonitor, long
/// paths, no signature check, and the repo's own filter drivers emptied, as GIT_CONFIG_COUNT entries. The Mac has none yet.
pub fn gh_env(dir: Option<&str>, host: &str) -> Vec<(String, String)> {
    let mut env: HashMap<String, String> = base_env().into_iter().collect();
    env.insert("GH_PROMPT_DISABLED".into(), "1".into());
    env.insert("GH_NO_UPDATE_NOTIFIER".into(), "1".into());
    env.insert("NO_COLOR".into(), "1".into());
    if !host.is_empty() && host != "github.com" {
        env.insert("GH_HOST".into(), host.to_string());
    }
    #[cfg(windows)]
    {
        let mut pairs: Vec<(String, String)> =
            vec![("core.fsmonitor".into(), "false".into()), ("core.longpaths".into(), "true".into()), ("log.showSignature".into(), "false".into())];
        for a in dir.map(read_guards).unwrap_or_default().chunks(2) {
            if a.len() == 2
                && a[0] == "-c"
                && let Some((k, v)) = a[1].split_once('=')
                && !k.is_empty()
                && !pairs.iter().any(|(k2, v2)| k2 == k && v2 == v)
            {
                pairs.push((k.to_string(), v.to_string()));
            }
        }
        let mut n: usize = env.get("GIT_CONFIG_COUNT").and_then(|v| v.parse().ok()).unwrap_or(0);
        for (k, v) in pairs {
            env.insert(format!("GIT_CONFIG_KEY_{n}"), k);
            env.insert(format!("GIT_CONFIG_VALUE_{n}"), v);
            n += 1;
        }
        env.insert("GIT_CONFIG_COUNT".into(), n.to_string());
    }
    #[cfg(not(windows))]
    let _ = dir;
    env.into_iter().collect()
}

/// Runs `gh`.
pub fn run_gh(gh: &str, args: &[&str], cwd: &str, host: &str, opts: &Opts) -> Option<Out> {
    run(gh, &strs(args), Some(cwd), gh_env(Some(cwd), host), opts)
}

/// Forgets what was learned about a folder's config (after a change of it).
pub fn forget_guards() {
    *GUARDS.lock() = None;
}
