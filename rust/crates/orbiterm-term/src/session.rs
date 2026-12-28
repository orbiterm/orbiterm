//! One terminal session: a pty with the user's shell in it, kept while no window shows it. It lives and ends with the app;
//! after an update's restart or a crash the app starts it again from its snapshot. On Windows it lives in the session host
//! instead (`host`): then it goes on without the app, and the app attaches to it again at the next start.

use crate::host::{self, Events, Link, Pump, wire::{Request, Response}};
use orbiterm_base::{paths, proc};
use parking_lot::{Condvar, Mutex};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, OnceLock, Weak, mpsc};
use std::time::Duration;

/// What a session sends its view.
pub enum Output {
    Data(Vec<u8>),
    /// Its shell exited (`exit`, Ctrl-D, a crash) or was ended: the exit code, when there is one.
    Ended(Option<u32>),
}

/// What to run in a session.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Launch {
    pub cwd: PathBuf,
    /// The AI to run first (`claude --resume …`, `codex …`): the shell stays when it exits. None: only the shell.
    pub command: Option<Vec<String>>,
    /// Another Claude account's folder (CLAUDE_CONFIG_DIR); None for the default one.
    pub account_dir: Option<PathBuf>,
}

/// A folder of the app's own programs, last on the sessions' PATH so one of the user's own comes first.
pub static EXTRA_PATH: OnceLock<PathBuf> = OnceLock::new();

pub struct Session {
    state: Mutex<State>,
    launch: Mutex<Launch>,
    input: mpsc::Sender<Vec<u8>>,
    output: async_channel::Receiver<Output>,
    ending: AtomicBool,
    /// When the user last typed or pasted here (ms since 1970); 0: never.
    typed: AtomicU64,
    /// Set when the shell lives in the session host.
    remote: Option<Remote>,
}

/// A session that lives in the session host: its output comes over the line, what is typed goes back over it.
struct Remote {
    link: Arc<Link>,
    /// What the host knows it by, for as long as it runs: a rename changes only the name.
    id: String,
    pump: Arc<Pump>,
    /// It was kept by the host through a restart: its output starts with a replay of what it showed.
    replayed: AtomicBool,
    /// The first resize after an attach goes a row short first, so the program draws itself again.
    nudge: AtomicBool,
    /// How often it was restarted: the watch over one restart leaves the next alone.
    restarts: AtomicU64,
    /// The app left on purpose: the line's end says nothing to the view.
    quiet: AtomicBool,
}

struct State {
    name: String,
    size: PtySize,
    master: Option<Box<dyn MasterPty + Send>>,
    pid: Option<proc::Pid>,
    relaunch: Option<Launch>,
    finished: bool,
}

/// Every live session, by name.
static LIVE: LazyLock<Mutex<HashMap<String, Weak<Session>>>> = LazyLock::new(Default::default);

/// How much a session may print ahead of its view: a program that floods waits, it never fills the memory.
const OUTPUT_AHEAD: usize = 64;

impl Session {
    pub fn start(name: &str, launch: Launch, cols: u16, rows: u16) -> anyhow::Result<Arc<Session>> {
        // In the session host when there is one (Windows): the terminal then goes on without the app. A host that cannot be
        // reached means it runs here, as before.
        if let Some(link) = host::link() {
            match Self::start_remote(&link, name, launch.clone(), cols, rows) {
                Ok(session) => return Ok(session),
                Err(e) if link.closed() => tracing::warn!("the session host went away while a terminal started, it runs in the app itself: {e:#}"),
                Err(e) => return Err(e),
            }
        }
        let (input, typed) = mpsc::channel::<Vec<u8>>();
        let (tx, output) = async_channel::bounded(OUTPUT_AHEAD);
        let size = PtySize { rows: rows.max(2), cols: cols.max(2), pixel_width: 0, pixel_height: 0 };
        let session = Arc::new(Session {
            state: Mutex::new(State { name: name.to_owned(), size, master: None, pid: None, relaunch: None, finished: false }),
            launch: Mutex::new(launch),
            input,
            output,
            ending: AtomicBool::new(false),
            typed: AtomicU64::new(0),
            remote: None,
        });
        let writer: Arc<Mutex<Option<Box<dyn Write + Send>>>> = Arc::default();
        let first = session.spawn(&writer)?;
        LIVE.lock().insert(name.to_owned(), Arc::downgrade(&session));
        std::thread::Builder::new().name(format!("{name} in")).spawn({
            let writer = writer.clone();
            move || {
                for bytes in typed {
                    // Taken out while it writes: a program that doesn't read holds only this thread.
                    let Some(mut w) = writer.lock().take() else { continue };
                    let ok = w.write_all(&bytes).and_then(|()| w.flush()).is_ok();
                    if ok {
                        writer.lock().get_or_insert(w);
                    }
                }
            }
        })?;
        std::thread::Builder::new().name(format!("{name} out")).spawn({
            let session = session.clone();
            move || session.run(first, &tx, &writer)
        })?;
        Ok(session)
    }

    /// Opens a pty and starts the shell in it.
    fn spawn(&self, writer: &Mutex<Option<Box<dyn Write + Send>>>) -> anyhow::Result<Running> {
        let launch = self.launch.lock().clone();
        let mut state = self.state.lock();
        let pair = native_pty_system().openpty(state.size)?;
        let (shell, args) = shell_command(&launch);
        let mut cmd = CommandBuilder::new(&shell);
        cmd.args(&args);
        cmd.env_clear();
        for (k, v) in environment(launch.account_dir.as_deref()) {
            cmd.env(k, v);
        }
        cmd.env("ORBITERM_SESSION", &state.name);
        cmd.cwd(if launch.cwd.is_dir() { launch.cwd.as_path() } else { paths::home() });
        let child = pair.slave.spawn_command(cmd)?;
        // Ours must go, or reading never ends.
        drop(pair.slave);
        let reader = pair.master.try_clone_reader()?;
        *writer.lock() = Some(pair.master.take_writer()?);
        state.pid = child.process_id().map(|p| p as proc::Pid);
        state.master = Some(pair.master);
        Ok(Running { child, reader })
    }

    /// Reads what the shell prints until it ends, and starts the next one when a restart was asked for.
    fn run(self: Arc<Session>, first: Running, tx: &async_channel::Sender<Output>, writer: &Mutex<Option<Box<dyn Write + Send>>>) {
        let mut running = first;
        loop {
            let Running { mut child, mut reader } = running;
            let drained = Arc::new((Mutex::new(false), Condvar::new()));
            let done = drained.clone();
            let out = tx.clone();
            let reading = std::thread::Builder::new().name("terminal read".into()).spawn(move || {
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            if out.send_blocking(Output::Data(buf[..n].to_vec())).is_err() {
                                break;
                            }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
                *done.0.lock() = true;
                done.1.notify_all();
            });
            let code = child.wait().ok().map(|s| s.exit_code());
            // Windows: the reader ends only when the pseudo console closes.
            if cfg!(windows) {
                self.state.lock().master = None;
            }
            // Its last words first. Something it left in the background can hold the pty open for good: not waited for.
            if reading.is_ok() {
                let mut all = drained.0.lock();
                if !*all {
                    drained.1.wait_for(&mut all, Duration::from_millis(400));
                }
            }
            let relaunch = {
                let mut s = self.state.lock();
                (s.pid, s.master) = (None, None);
                s.relaunch.take()
            };
            if let Some(next) = relaunch.filter(|_| !self.ending.load(Ordering::Relaxed)) {
                *self.launch.lock() = next;
                match self.spawn(writer) {
                    Ok(next) => {
                        running = next;
                        continue;
                    }
                    Err(e) => tracing::warn!("cannot restart a terminal: {e:#}"),
                }
            }
            *writer.lock() = None;
            let name = {
                let mut s = self.state.lock();
                s.finished = true;
                s.name.clone()
            };
            forget(&name, &self);
            let _ = tx.send_blocking(Output::Ended(code));
            return;
        }
    }

    pub fn name(&self) -> String {
        self.state.lock().name.clone()
    }

    /// A tab moved into a split (or out of one) is named for its new kind, for the next launch.
    pub fn rename(self: &Arc<Self>, new: &str) {
        let old = std::mem::replace(&mut self.state.lock().name, new.to_owned());
        if let Some(r) = &self.remote {
            // The host lists it under the new name, for the next start's attach.
            r.link.send(Request::Rename { id: r.id.clone(), name: new.to_owned() });
        }
        let mut live = LIVE.lock();
        live.remove(&old);
        live.insert(new.to_owned(), Arc::downgrade(self));
    }

    /// The folder it started in.
    pub fn cwd(&self) -> PathBuf {
        self.launch.lock().cwd.clone()
    }

    /// The folder its shell is in now.
    pub fn current_dir(&self) -> PathBuf {
        self.pid().and_then(proc::cwd).unwrap_or_else(|| self.cwd())
    }

    pub fn launch(&self) -> Launch {
        self.launch.lock().clone()
    }

    pub fn size(&self) -> (u16, u16) {
        let s = self.state.lock();
        (s.size.cols, s.size.rows)
    }

    /// The shell, while it runs.
    pub fn pid(&self) -> Option<proc::Pid> {
        self.state.lock().pid
    }

    pub fn finished(&self) -> bool {
        self.state.lock().finished
    }

    /// It was kept by the session host through the app's restart and attached again: what it showed comes as its first
    /// output, so the view must not start from a saved text of its own.
    pub fn replayed(&self) -> bool {
        self.remote.as_ref().is_some_and(|r| r.replayed.load(Ordering::Relaxed))
    }

    /// Whether it lives in the session host (and so outlives the app).
    pub fn in_host(&self) -> bool {
        self.remote.is_some()
    }

    pub fn output(&self) -> async_channel::Receiver<Output> {
        self.output.clone()
    }

    pub fn input(&self, bytes: &[u8]) {
        if !bytes.is_empty() {
            let _ = self.input.send(bytes.to_vec());
        }
    }

    pub fn note_typed(&self) {
        self.typed.store(orbiterm_base::now_ms() as u64, Ordering::Relaxed);
    }

    pub fn typed_at(&self) -> f64 {
        self.typed.load(Ordering::Relaxed) as f64
    }

    /// `cell` in device pixels.
    pub fn resize(&self, cols: u16, rows: u16, cell: (u32, u32)) {
        let px = |n: u16, c: u32| u16::try_from(u32::from(n) * c).unwrap_or(u16::MAX);
        let mut s = self.state.lock();
        s.size = PtySize { rows, cols, pixel_width: px(cols, cell.0), pixel_height: px(rows, cell.1) };
        if let Some(master) = &s.master
            && let Err(e) = master.resize(s.size)
        {
            tracing::warn!("cannot resize a terminal: {e:#}");
        }
        if let Some(r) = &self.remote {
            let id = r.id.clone();
            if r.nudge.swap(false, Ordering::Relaxed) && rows > 1 {
                r.link.send(Request::Resize { id: id.clone(), cols, rows: rows - 1 });
                let (link, name) = (r.link.clone(), s.name.clone());
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(60));
                    // The size it has by now, the window may have changed meanwhile; and no other goes out in between.
                    let session = named(&name);
                    let state = session.as_ref().map(|s| s.state.lock());
                    let (cols, rows) = state.as_ref().map_or((cols, rows), |s| (s.size.cols, s.size.rows));
                    link.send(Request::Resize { id, cols, rows });
                });
            } else {
                r.link.send(Request::Resize { id, cols, rows });
            }
        }
    }

    /// Goes on in the same terminal with another launch (another Claude account): the shell and what runs in it get a
    /// hangup, and once it has ended a new one starts in the same view, which never hears of an end.
    pub fn restart(&self, launch: Launch) -> bool {
        let pid = {
            let mut s = self.state.lock();
            if s.finished || s.relaunch.is_some() {
                return false;
            }
            s.relaunch = Some(launch);
            s.pid
        };
        if let Some(r) = &self.remote {
            // The host ends it, and its end brings the new one (`RemoteEvents::exit`). One that doesn't end is ended hard,
            // then given a little more; still there, the view hears an end.
            let (link, id, pump) = (r.link.clone(), r.id.clone(), r.pump.clone());
            let name = self.name();
            let me = LIVE.lock().get(&name).cloned();
            let nth = r.restarts.fetch_add(1, Ordering::Relaxed) + 1;
            link.send(Request::End { id: id.clone() });
            std::thread::spawn(move || {
                let me = || me.as_ref().and_then(Weak::upgrade).filter(|s| s.remote.as_ref().is_some_and(|r| r.restarts.load(Ordering::Relaxed) == nth));
                std::thread::sleep(Duration::from_secs(10));
                if !me().is_some_and(|s| s.state.lock().relaunch.is_some()) {
                    return;
                }
                link.send(Request::Kill { id });
                std::thread::sleep(Duration::from_secs(5));
                // Taken: a late end must not start a shell that no view shows.
                if me().is_some_and(|s| s.state.lock().relaunch.take().is_some()) {
                    tracing::warn!("a terminal did not stop for the restart");
                    pump.end(Some(1));
                }
            });
        } else if let Some(pid) = pid {
            hang_up(pid);
        }
        true
    }

    /// End Session: the shell and everything in it get a hangup (deepest first), TERM three seconds later and KILL two
    /// after that: it leaves nothing behind.
    pub fn end(&self) {
        if self.ending.swap(true, Ordering::Relaxed) {
            return;
        }
        if let Some(r) = &self.remote {
            r.link.send(Request::End { id: r.id.clone() });
            return;
        }
        if let Some(pid) = self.pid() {
            hang_up(pid);
        }
        // Closing the pseudo console is Windows' hangup.
        if cfg!(windows) {
            let master = self.state.lock().master.take();
            std::thread::spawn(move || drop(master));
        }
    }
}

struct Running {
    child: Box<dyn portable_pty::Child + Send + Sync>,
    reader: Box<dyn Read + Send>,
}

fn forget(name: &str, session: &Arc<Session>) {
    let mut live = LIVE.lock();
    if live.get(name).is_some_and(|s| std::ptr::eq(s.as_ptr(), Arc::as_ptr(session))) {
        live.remove(name);
    }
}

/// Every live session.
pub fn live() -> Vec<Arc<Session>> {
    LIVE.lock().values().filter_map(Weak::upgrade).collect()
}

pub fn named(name: &str) -> Option<Arc<Session>> {
    LIVE.lock().get(name)?.upgrade()
}

/// The session a process runs in: the one whose shell is above it.
pub fn hosting(pid: proc::Pid) -> Option<Arc<Session>> {
    let shells: Vec<(proc::Pid, Arc<Session>)> = live().into_iter().filter_map(|s| Some((s.pid()?, s))).collect();
    let mut cur = pid;
    for _ in 0..8 {
        if let Some((_, s)) = shells.iter().find(|(p, _)| *p == cur) {
            return Some(s.clone());
        }
        cur = proc::parent(cur).filter(|p| *p > 1)?;
    }
    None
}

/// The app quits: every session ends with everything in it. Blocks up to about three seconds (five with the session host):
/// call it off the main thread.
pub fn end_all() {
    host::end_all();
    end_local();
}

/// The app quits and the sessions in the session host go on, to be attached again at the next start (an update's restart, a
/// quit that leaves them be); the ones running in the app itself end. Without a host this is `end_all`. Same blocking.
pub fn detach_all() {
    host::detach();
    end_local();
}

fn end_local() {
    let all = live();
    for s in &all {
        s.ending.store(true, Ordering::Relaxed);
    }
    let shells: Vec<proc::Pid> = all.iter().filter(|s| s.remote.is_none()).filter_map(|s| s.pid()).collect();
    proc::end_sessions(&shells);
}

pub(crate) fn hang_up(shell: proc::Pid) {
    let tree = proc::tree(shell);
    #[cfg(unix)]
    proc::hang_up(shell);
    std::thread::spawn(move || {
        if cfg!(unix) {
            std::thread::sleep(Duration::from_secs(3));
        }
        // Each by its number and the moment it started: never a later process with the same number.
        for grace in [Duration::from_secs(2), Duration::ZERO] {
            for t in tree.iter().filter(|t| t.alive()) {
                proc::end_one(t.pid, grace.is_zero());
            }
            std::thread::sleep(grace);
        }
    });
}

/// A shell-safe word: POSIX single quotes, or PowerShell's.
pub fn quote(s: &str) -> String {
    if cfg!(windows) { format!("'{}'", s.replace('\'', "''")) } else { format!("'{}'", s.replace('\'', "'\\''")) }
}

/// The user's shell and its arguments for a launch: with an AI it runs that first and stays when it exits.
#[cfg(unix)]
fn shell_command(launch: &Launch) -> (PathBuf, Vec<String>) {
    let shell = user_shell();
    let Some(command) = &launch.command else { return (shell, vec!["-il".into()]) };
    let mut words: Vec<String> = Vec::new();
    // Another Claude account: its folder is set on the command itself (the shell's rc files run after our environment and
    // may set their own), and a key that would override its sign-in is dropped.
    if let Some(dir) = launch.account_dir.as_deref().filter(|_| command.first().is_some_and(|c| c == "claude")) {
        words.extend(["env", "-u", "ANTHROPIC_API_KEY", "-u", "ANTHROPIC_AUTH_TOKEN"].map(str::to_owned));
        words.push(format!("CLAUDE_CONFIG_DIR={}", dir.display()));
    }
    words.extend(command.iter().cloned());
    let line = words.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" ");
    let run = format!("cd -- {} && {line}; exec {} -il", quote(&launch.cwd.to_string_lossy()), quote(&shell.to_string_lossy()));
    (shell, vec!["-ilc".into(), run])
}

/// PowerShell 7 when it's there, else Windows PowerShell.
#[cfg(windows)]
fn shell_command(launch: &Launch) -> (PathBuf, Vec<String>) {
    let shell = user_shell();
    let mut args = vec!["-NoLogo".to_owned()];
    if let Some(command) = &launch.command {
        let mut run = String::new();
        if let Some(dir) = launch.account_dir.as_deref().filter(|_| command.first().is_some_and(|c| c == "claude")) {
            run.push_str("Remove-Item Env:ANTHROPIC_API_KEY, Env:ANTHROPIC_AUTH_TOKEN -ErrorAction SilentlyContinue; ");
            run.push_str(&format!("$env:CLAUDE_CONFIG_DIR = {}; ", quote(&dir.to_string_lossy())));
        }
        run.push_str("& ");
        run.push_str(&command.iter().map(|w| quote(w)).collect::<Vec<_>>().join(" "));
        args.extend(["-NoExit".to_owned(), "-Command".to_owned(), run]);
    }
    (shell, args)
}

/// The user's login shell.
#[cfg(unix)]
pub fn user_shell() -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;
    let shell = unsafe {
        let pw = libc::getpwuid(libc::getuid());
        (!pw.is_null() && !(*pw).pw_shell.is_null())
            .then(|| PathBuf::from(std::ffi::OsStr::from_bytes(std::ffi::CStr::from_ptr((*pw).pw_shell).to_bytes())))
    };
    shell
        .filter(|s| std::fs::metadata(s).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
        .unwrap_or_else(|| "/bin/zsh".into())
}

#[cfg(windows)]
pub fn user_shell() -> PathBuf {
    let on_path = std::env::var_os("PATH").and_then(|path| {
        // Only folders on a drive: not the current one, and no network one that may be offline.
        std::env::split_paths(&path).filter(|d| d.to_str().is_some_and(|d| d.as_bytes().get(1) == Some(&b':'))).map(|d| d.join("pwsh.exe")).find(|p| p.is_file())
    });
    on_path.unwrap_or_else(|| {
        let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
        root.join("System32\\WindowsPowerShell\\v1.0\\powershell.exe")
    })
}

/// The app's environment minus anything that would make Claude think it runs inside another terminal or Claude.
pub fn environment(account_dir: Option<&Path>) -> Vec<(String, String)> {
    const DROP: [&str; 14] = [
        "TERM_SESSION_ID", "LC_TERMINAL", "LC_TERMINAL_VERSION", "TERM_PROGRAM_VERSION", "OLDPWD", "NO_COLOR", "LC_ALL",
        "LC_CTYPE", "GIT_PAGER", "GH_PAGER", "ORBITERM_SESSION", "CLAUDE_PID", "TERM", "TERM_PROGRAM",
    ];
    const PREFIXES: [&str; 5] = ["ITERM_", "CLAUDECODE", "CLAUDE_CODE_", "CODEX_", "WT_"];
    const OVERRIDES: [&str; 3] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CONFIG_DIR"];
    let same = |a: &str, b: &str| if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b };
    let mut env: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .filter(|(k, _)| {
            // On Windows nothing sets these again, as a Mac's login shell does.
            let kept = cfg!(windows) && ["CODEX_HOME", "CLAUDE_CODE_GIT_BASH_PATH"].iter().any(|x| same(k, x));
            let upper = if cfg!(windows) { k.to_ascii_uppercase() } else { k.clone() };
            let dropped = PREFIXES.iter().any(|p| upper.starts_with(p)) || DROP.iter().any(|d| same(k, d));
            let overrides = account_dir.is_some() && OVERRIDES.iter().any(|o| same(k, o));
            kept || !(dropped || overrides)
        })
        .collect();
    let mut set = |key: &str, value: String| {
        env.retain(|(k, _)| !same(k, key));
        env.push((key.to_owned(), value));
    };
    if let Some(dir) = account_dir {
        set("CLAUDE_CONFIG_DIR", dir.to_string_lossy().into_owned());
    }
    // Claude's full-screen renderer keeps the whole conversation scrollable inside Claude; the classic one redraws by
    // clearing the screen, which takes the top of a long conversation out of the scrollback. A user who chose the classic
    // one (/tui default) keeps it.
    if claude_tui().as_deref() != Some("default") {
        set("CLAUDE_CODE_NO_FLICKER", "1".into());
    }
    set("TERM", "xterm-256color".into());
    set("COLORTERM", "truecolor".into());
    set("TERM_PROGRAM", if cfg!(windows) { "Orbiterm" } else { "AtalaysTerminal" }.into());
    if cfg!(unix) {
        if !env.iter().any(|(k, _)| k == "LANG") {
            env.push(("LANG".into(), "en_US.UTF-8".into()));
        }
        if !env.iter().any(|(k, _)| k == "HOME") {
            env.push(("HOME".into(), paths::home().to_string_lossy().into_owned()));
        }
    }
    if let Some(extra) = EXTRA_PATH.get() {
        let separator = if cfg!(windows) { ';' } else { ':' };
        match env.iter_mut().find(|(k, _)| same(k, "PATH")) {
            Some((_, path)) => *path = format!("{path}{separator}{}", extra.display()),
            None => env.push(("PATH".into(), format!("/usr/bin:/bin:/usr/sbin:/sbin{separator}{}", extra.display()))),
        }
    }
    env
}

/// The renderer the user picked in Claude Code (`/tui`): "fullscreen", "default" or None.
pub fn claude_tui() -> Option<String> {
    let bytes = std::fs::read(paths::claude().join("settings.json")).ok()?;
    serde_json::from_slice::<serde_json::Value>(&bytes).ok()?.get("tui")?.as_str().map(str::to_owned)
}

// ---------- in the session host ----------

impl Session {
    /// A session in the host: attached to the one of that name the host kept, else a new one.
    fn start_remote(link: &Arc<Link>, name: &str, launch: Launch, cols: u16, rows: u16) -> anyhow::Result<Arc<Session>> {
        let (input, typed) = mpsc::channel::<Vec<u8>>();
        let (tx, output) = async_channel::bounded(OUTPUT_AHEAD);
        let survivor = link.take_survivor(name);
        let (cols, rows) = survivor.as_ref().map_or((cols, rows), |s| (s.cols, s.rows));
        let size = PtySize { rows: rows.max(2), cols: cols.max(2), pixel_width: 0, pixel_height: 0 };
        let pump = Arc::new(Pump::default());
        // Of this app's own: two sessions never share one, whatever they are named.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = survivor.as_ref().map_or_else(
            || format!("{}-{}-{}", std::process::id(), orbiterm_base::now_ms() as u64, NEXT.fetch_add(1, Ordering::Relaxed)),
            |s| s.id.clone(),
        );
        let session = Arc::new(Session {
            state: Mutex::new(State { name: name.to_owned(), size, master: None, pid: None, relaunch: None, finished: false }),
            launch: Mutex::new(survivor.as_ref().and_then(|s| serde_json::from_str(&s.meta).ok()).unwrap_or(launch)),
            input,
            output,
            ending: AtomicBool::new(false),
            typed: AtomicU64::new(0),
            remote: Some(Remote {
                link: link.clone(),
                id: id.clone(),
                pump: pump.clone(),
                replayed: AtomicBool::new(false),
                nudge: AtomicBool::new(false),
                restarts: AtomicU64::new(0),
                quiet: AtomicBool::new(false),
            }),
        });
        let remote = session.remote.as_ref().expect("just made");
        // Heard from before it is asked for: its first output can come with the answer.
        link.subscribe(&id, Arc::new(RemoteEvents { session: Arc::downgrade(&session), pump: pump.clone() }));
        let mut attached = false;
        if survivor.is_some() {
            match link.start(|rid| Request::Attach { rid, id: id.clone() }) {
                Ok(Response::Replay { pid, .. }) => {
                    session.state.lock().pid = Some(pid as proc::Pid);
                    remote.replayed.store(true, Ordering::Relaxed);
                    remote.nudge.store(true, Ordering::Relaxed);
                    attached = true;
                }
                Ok(_) => tracing::info!("the session host no longer has {name}: it starts again"),
                // It may well be there: left as it is, for the next start to find.
                Err(e) => {
                    link.unsubscribe(&id);
                    return Err(e.context(format!("cannot attach to {name}")));
                }
            }
        }
        if !attached {
            if let Err(e) = session.spawn_remote() {
                link.unsubscribe(&id);
                // Should it come up after all: nothing shows it.
                link.send(Request::End { id });
                return Err(e);
            }
        }
        LIVE.lock().insert(name.to_owned(), Arc::downgrade(&session));
        std::thread::Builder::new().name(format!("{name} in")).spawn({
            let link = link.clone();
            move || {
                // In pieces: the host takes no message without end.
                for bytes in typed {
                    for part in bytes.chunks(1 << 20) {
                        link.send_with(Request::Input { id: id.clone(), n: part.len() }, part);
                    }
                }
            }
        })?;
        std::thread::Builder::new().name(format!("{name} out")).spawn({
            let session = session.clone();
            move || session.run_remote(pump, &tx)
        })?;
        Ok(session)
    }

    /// Asks the host for a shell under this session's name (a restart asks again, under the same one).
    fn spawn_remote(&self) -> anyhow::Result<()> {
        let Some(r) = &self.remote else { anyhow::bail!("not a session of the host") };
        let launch = self.launch.lock().clone();
        let (program, args) = shell_command(&launch);
        let mut env = environment(launch.account_dir.as_deref());
        let (name, size) = { let s = self.state.lock(); (s.name.clone(), s.size) };
        env.retain(|(k, _)| k != "ORBITERM_SESSION");
        env.push(("ORBITERM_SESSION".into(), name.clone()));
        let cwd = if launch.cwd.is_dir() { launch.cwd.clone() } else { paths::home().to_path_buf() };
        let meta = serde_json::to_string(&launch).unwrap_or_default();
        let answer = r.link.start(|rid| Request::Spawn {
            rid,
            id: r.id.clone(),
            name,
            program: program.to_string_lossy().into_owned(),
            args,
            cwd: cwd.to_string_lossy().into_owned(),
            env,
            cols: size.cols,
            rows: size.rows,
            meta,
        })?;
        match answer {
            Response::Spawned { pid, .. } => {
                self.state.lock().pid = Some(pid as proc::Pid);
                Ok(())
            }
            Response::Error { message, .. } => anyhow::bail!("the session host cannot start it: {message}"),
            _ => anyhow::bail!("the session host answered something else"),
        }
    }

    /// Hands the host's output to the view until the session ends.
    fn run_remote(self: Arc<Session>, pump: Arc<Pump>, tx: &async_channel::Sender<Output>) {
        let code = loop {
            match pump.next() {
                // In pieces, as a pty gives them: the view does one at a time between two frames.
                Ok(bytes) => {
                    for part in bytes.chunks(64 * 1024) {
                        if tx.send_blocking(Output::Data(part.to_vec())).is_err() {
                            return;
                        }
                    }
                }
                Err(code) => break code,
            }
        };
        let name = {
            let mut s = self.state.lock();
            (s.finished, s.pid) = (true, None);
            s.name.clone()
        };
        forget(&name, &self);
        if !self.remote.as_ref().is_some_and(|r| r.quiet.load(Ordering::Relaxed)) {
            let _ = tx.send_blocking(Output::Ended(code));
        }
    }
}

/// What the line says about one session of the host.
struct RemoteEvents {
    session: Weak<Session>,
    pump: Arc<Pump>,
}

impl Events for RemoteEvents {
    fn data(&self, bytes: Vec<u8>) {
        self.pump.push(bytes);
    }

    fn exit(&self, code: Option<u32>) {
        // A restart asked for it: the same terminal goes on with another launch, and the view never hears of an end.
        if let Some(session) = self.session.upgrade() {
            let next = {
                let mut s = session.state.lock();
                s.pid = None;
                s.relaunch.take().filter(|_| !session.ending.load(Ordering::Relaxed))
            };
            if let Some(next) = next {
                let pump = self.pump.clone();
                // Not here: the answer to its request comes on this very thread.
                std::thread::spawn(move || {
                    *session.launch.lock() = next;
                    let Some(r) = &session.remote else { return };
                    r.link.subscribe(&r.id, Arc::new(RemoteEvents { session: Arc::downgrade(&session), pump: pump.clone() }));
                    if let Err(e) = session.spawn_remote() {
                        r.link.unsubscribe(&r.id);
                        tracing::warn!("cannot restart a terminal: {e:#}");
                        pump.end(code);
                    } else if session.ending.load(Ordering::Relaxed) {
                        // Ended while there was nothing to end.
                        r.link.send(Request::End { id: r.id.clone() });
                    }
                });
                return;
            }
        }
        self.pump.end(code);
    }

    fn lost(&self) {
        let session = self.session.upgrade();
        if let Some(r) = session.as_ref().and_then(|s| s.remote.as_ref()) {
            r.quiet.store(host::detached(), Ordering::Relaxed);
        }
        self.pump.end(Some(1));
    }
}
