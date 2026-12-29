//! Running the user's own `git` and `gh`: same flags, environment and timeouts as the Mac and Windows apps.
//! No prompts ever: a command that wants a password fails at once. A read never runs a command the repo's own settings
//! name (filter drivers, fsmonitor, a fetch's ssh command): looking at a repo from a zip must not start anything.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use orbiterm_base::{now_ms, t};
use parking_lot::Mutex;
use regex::Regex;

/// What a finished process left.
#[derive(Debug, Clone, Default)]
pub struct Out {
    /// The exit code; -1 when it was stopped (timeout, cancel, too much output) or killed by a signal.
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
    /// A change takes the index lock and runs the repo's own filters and hooks; a read does neither (`Guards`).
    pub locks: bool,
    pub input: Option<Vec<u8>>,
    pub env: Vec<(String, String)>,
    pub ceiling: Option<String>,
    pub cancel: Option<CancelToken>,
    /// Stopped when it prints more than this many bytes.
    pub max: usize,
}

impl Opts {
    pub fn read(secs: u64) -> Self {
        Opts { timeout: Duration::from_secs(secs), locks: false, input: None, env: vec![], ceiling: None, cancel: None, max: 32 << 20 }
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
    pub fn cancel(mut self, c: Option<CancelToken>) -> Self {
        self.cancel = c;
        self
    }
    pub fn max(mut self, bytes: usize) -> Self {
        self.max = bytes;
        self
    }
}

// ---------- the programs ----------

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
            let mut dirs = vec!["/opt/homebrew/bin".into(), "/usr/local/bin".into(), orbiterm_base::paths::home().join(".local").join("bin"), "/usr/bin".into()];
            dirs.extend(path_dirs());
            first_in(&dirs, "gh")
        }
    })
}

/// The environment git and gh run in: the app's own, with nothing that asks and git's sentences in English (they are read).
fn base_env(cmd: &mut Command) {
    #[cfg(not(windows))]
    {
        let mut path = std::ffi::OsString::from("/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:");
        path.push(std::env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin:/usr/sbin:/sbin".into()));
        cmd.env("PATH", path);
    }
    // Set in the shell the app was started from, these would point every run at one other repo.
    for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_COMMON_DIR", "GIT_OBJECT_DIRECTORY", "GIT_NAMESPACE", "GIT_PREFIX"] {
        cmd.env_remove(k);
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0").env("LC_MESSAGES", "C");
    // LC_ALL would win over LC_MESSAGES.
    if let Some(all) = std::env::var_os("LC_ALL") {
        cmd.env_remove("LC_ALL").env("LANG", all);
    } else if std::env::var_os("LANG").is_none() {
        cmd.env("LANG", "en_US.UTF-8");
    }
}

// ---------- running ----------

/// A child with everything it starts, to stop them together: git's ssh, a hook, gh's git.
#[cfg(not(windows))]
struct Family(i32);

#[cfg(not(windows))]
impl Family {
    fn of(child: &Child) -> Self {
        Family(child.id() as i32)
    }
    /// SIGTERM first: git takes its lock files away when it gets one, never on a SIGKILL.
    fn stop(&self, child: &mut Child) {
        // SAFETY: signals to the group this child leads; it hasn't been waited for, so the number is still its own.
        unsafe { libc::kill(-self.0, libc::SIGTERM) };
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end {
            if !matches!(child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // SAFETY: as above.
        unsafe { libc::kill(-self.0, libc::SIGKILL) };
    }
}

/// On Windows a job object: `cmd\git.exe` only starts the real git, and ending it alone leaves that one running.
#[cfg(windows)]
struct Family(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Family {
    fn of(child: &Child) -> Self {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW};
        // SAFETY: an unnamed job with default security; the child's handle is open. Without a job only the child is ended.
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if !job.is_null() {
                AssignProcessToJobObject(job, child.as_raw_handle() as _);
            }
            Family(job)
        }
    }
    fn stop(&self, child: &mut Child) {
        if !self.0.is_null() {
            // SAFETY: the job is ours and open.
            unsafe { windows_sys::Win32::System::JobObjects::TerminateJobObject(self.0, 1) };
        }
        let _ = child.kill();
    }
}

#[cfg(windows)]
impl Drop for Family {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: closed once; what is still in the job (a credential daemon) keeps running.
            unsafe { windows_sys::Win32::Foundation::CloseHandle(self.0) };
        }
    }
}

enum End {
    Closed,
    TooMuch,
}

type Bytes = Arc<Mutex<Vec<u8>>>;

/// Reads a pipe to its end on a thread of its own: git stops when one it writes to is full.
fn drain(mut pipe: impl Read + Send + 'static, max: usize, tell: mpsc::Sender<End>) -> std::io::Result<Bytes> {
    let kept: Bytes = Arc::default();
    let to = kept.clone();
    std::thread::Builder::new().name("git-pipe".into()).stack_size(256 << 10).spawn(move || {
        let mut buf = vec![0u8; 32 << 10];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    let mut v = to.lock();
                    if v.len() + n > max {
                        let _ = tell.send(End::TooMuch);
                        return;
                    }
                    v.extend_from_slice(&buf[..n]);
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        let _ = tell.send(End::Closed);
    })?;
    Ok(kept)
}

/// Runs a program to its end, in `env` over the app's own (`base_env`). None when it couldn't start.
pub fn run(program: &str, args: &[String], cwd: Option<&str>, env: &[(String, String)], opts: &Opts) -> Option<Out> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(d) = cwd {
        cmd.current_dir(d);
    }
    base_env(&mut cmd);
    cmd.envs(env.iter().map(|(k, v)| (k, v)));
    cmd.stdin(if opts.input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    orbiterm_base::program::no_window(&mut cmd);
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("{program} didn't start: {e}");
            return None;
        }
    };
    let family = Family::of(&child);
    let (tell, ends) = mpsc::channel();
    let pipes = (|| {
        if let (Some(mut pipe), Some(data)) = (child.stdin.take(), opts.input.clone()) {
            // Git may exit before it has read all of its input: a failed write is no error here.
            std::thread::Builder::new().name("git-input".into()).stack_size(256 << 10).spawn(move || {
                let _ = pipe.write_all(&data);
            })?;
        }
        let none = || std::io::Error::other("no pipe");
        let out = drain(child.stdout.take().ok_or_else(none)?, opts.max, tell.clone())?;
        let err = drain(child.stderr.take().ok_or_else(none)?, opts.max, tell)?;
        std::io::Result::Ok((out, err))
    })();
    let (out, err) = match pipes {
        Ok(p) => p,
        Err(e) => {
            tracing::warn!("{program}: {e}");
            family.stop(&mut child);
            let _ = child.wait();
            return None;
        }
    };
    let start = Instant::now();
    let mut open = 2;
    let mut gone: Option<(std::process::ExitStatus, Instant)> = None;
    let mut nap = 1;
    loop {
        if opts.cancel.as_ref().is_some_and(|c| c.is_cancelled()) || (gone.is_none() && start.elapsed() >= opts.timeout) {
            break;
        }
        if open == 0 {
            if gone.is_some() {
                break;
            }
            // Both pipes are closed: it ends now, or it went on without them.
            match child.try_wait() {
                Ok(Some(st)) => gone = Some((st, Instant::now())),
                _ => {
                    std::thread::sleep(Duration::from_millis(nap));
                    nap = (nap * 2).min(50);
                }
            }
            continue;
        }
        // Something it started (ssh, a credential helper) can hold the pipes after it's gone: waited for a moment only.
        if gone.as_ref().is_some_and(|g| g.1.elapsed() > Duration::from_secs(1)) {
            break;
        }
        match ends.recv_timeout(opts.timeout.saturating_sub(start.elapsed()).min(Duration::from_millis(100))) {
            Ok(End::Closed) => open -= 1,
            Ok(End::TooMuch) => break,
            Err(RecvTimeoutError::Disconnected) => open = 0,
            Err(RecvTimeoutError::Timeout) => {
                if gone.is_none()
                    && let Ok(Some(st)) = child.try_wait()
                {
                    gone = Some((st, Instant::now()));
                }
            }
        }
    }
    if gone.is_none() {
        family.stop(&mut child);
        let _ = child.wait();
    }
    let status = gone.and_then(|g| g.0.code()).unwrap_or(-1);
    let (out, err) = (std::mem::take(&mut *out.lock()), std::mem::take(&mut *err.lock()));
    Some(Out { status, out, err })
}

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

// ---------- the guards ----------

/// A git setting and its value.
type Setting = (String, String);

/// Stands for "no fetch on the side" among the settings.
const NO_FETCH: &str = "orbiterm.nofetch";

/// Settings as GIT_CONFIG_COUNT entries, after any the user's environment has.
fn config_env(settings: impl Iterator<Item = Setting>) -> Vec<(String, String)> {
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
fn no_fetch() -> [(String, String); 2] {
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
fn own_names(dir: &str, file: Option<&Path>, pattern: &str) -> Option<Vec<String>> {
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
fn guards(dir: &str) -> Option<Vec<Setting>> {
    let now = now_ms();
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

/// A read with `merge-tree`, which would run the merge drivers the repo's own config names: each is replaced by `false`.
/// Never `true`: that means "resolved", and a conflict would look clean.
pub fn merge_tree(dir: &str, args: &[&str]) -> Option<Out> {
    let mut over = guards(dir)?;
    over.extend(own_names(dir, None, "^merge\\..+\\.driver$")?.into_iter().map(|n| (n, "false".into())));
    let mut a = strs(&["merge-tree", "--write-tree"]);
    a.extend(strs(args));
    bare(dir, &a, &Opts::read(30), &over)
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
    let mut over: Vec<Setting> = [("core.fsmonitor", "false"), ("core.longpaths", "true"), ("log.showSignature", "false")].map(|(k, v)| (k.into(), v.into())).to_vec();
    if let Some(dir) = cwd {
        over.extend(guards(dir)?);
    }
    if over.iter().any(|s| s.0 == NO_FETCH) {
        env.extend(no_fetch());
    }
    env.extend(config_env(over.into_iter().filter(|s| s.0 != NO_FETCH)));
    let home = orbiterm_base::paths::home().to_string_lossy().into_owned();
    run(gh, &strs(args), Some(cwd.unwrap_or(&home)), &env, opts)
}
