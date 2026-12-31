//! One terminal session: a pty with the user's shell in it, kept while no window shows it. It lives and ends with the app;
//! after an update's restart or a crash the app starts it again from its snapshot. On Windows it lives in the session host
//! instead (`host`): then it goes on without the app, and the app attaches to it again at the next start.

mod remote;

use crate::host::{self, wire::Request};
use orbiterm_base::shell::{self, quote};
use orbiterm_base::{paths, proc, tp};
use parking_lot::{Condvar, Mutex};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use remote::Remote;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, OnceLock, Weak, mpsc};
use std::time::{Duration, Instant};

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
    /// Set once the shell lives in the session host.
    remote: OnceLock<Remote>,
    /// Closed once its shell runs, or once it is known that none will.
    up: async_channel::Receiver<()>,
    /// It never started: the terminal says why.
    failed: AtomicBool,
}

/// What a session that starts is given: what is typed meanwhile, where its output goes, and what says that it has started, by
/// being dropped.
struct Ends {
    typed: mpsc::Receiver<Vec<u8>>,
    tx: async_channel::Sender<Output>,
    up: async_channel::Sender<()>,
}

type Writer = Arc<Mutex<Option<Box<dyn Write + Send>>>>;

struct State {
    name: String,
    size: PtySize,
    master: Option<Box<dyn MasterPty + Send>>,
    pid: Option<proc::Pid>,
    /// Its pty is being made, with no lock held: `end_local` waits for it.
    spawning: bool,
    relaunch: Option<Launch>,
    finished: bool,
}

/// Every live session, by name.
static LIVE: LazyLock<Mutex<HashMap<String, Weak<Session>>>> = LazyLock::new(Default::default);

/// How much a session may print ahead of its view: a program that floods waits, it never fills the memory.
const OUTPUT_AHEAD: usize = 64;

impl Session {
    /// Starts a session and waits until its shell runs: only for what needs to know at once whether it was attached to
    /// (`replayed`). It can take as long as the session host does.
    pub fn start(name: &str, launch: Launch, cols: u16, rows: u16) -> anyhow::Result<Arc<Session>> {
        let (session, ends) = Self::new(name, launch, cols, rows);
        if let Err(e) = session.begin(ends.typed, ends.tx) {
            session.end();
            forget(name, &session);
            return Err(e);
        }
        Ok(session)
    }

    /// A session at once, whose shell starts in the background: what is typed, a resize, a restart or an end meanwhile reaches
    /// it when it is there. What went wrong is said in the terminal.
    pub fn open(name: &str, launch: Launch, cols: u16, rows: u16) -> Arc<Session> {
        let (session, Ends { typed, tx, up }) = Self::new(name, launch, cols, rows);
        let starting = std::thread::Builder::new().name(format!("{name} start")).spawn({
            let (session, tx) = (session.clone(), tx.clone());
            move || {
                match session.begin(typed, tx.clone()) {
                    Err(e) => session.fail(&e, &tx),
                    // Only this thread and the one that reads the shell know it: its view went before it was there.
                    Ok(()) if Arc::strong_count(&session) <= 2 => session.end(),
                    Ok(()) => {}
                }
                drop(up);
            }
        });
        if let Err(e) = starting {
            session.fail(&e.into(), &tx);
        }
        session
    }

    fn new(name: &str, launch: Launch, cols: u16, rows: u16) -> (Arc<Session>, Ends) {
        let (input, typed) = mpsc::channel::<Vec<u8>>();
        let (tx, output) = async_channel::bounded(OUTPUT_AHEAD);
        let (up, started) = async_channel::bounded(1);
        let size = PtySize { rows: rows.max(2), cols: cols.max(2), pixel_width: 0, pixel_height: 0 };
        let session = Arc::new(Session {
            state: Mutex::new(State { name: name.to_owned(), size, master: None, pid: None, spawning: false, relaunch: None, finished: false }),
            launch: Mutex::new(launch),
            input,
            output,
            ending: AtomicBool::new(false),
            typed: AtomicU64::new(0),
            remote: OnceLock::new(),
            up: started,
            failed: AtomicBool::new(false),
        });
        LIVE.lock().insert(name.to_owned(), Arc::downgrade(&session));
        (session, Ends { typed, tx, up })
    }

    /// Reaches the host and starts the shell. Blocks for as long as that takes.
    fn begin(self: &Arc<Self>, typed: mpsc::Receiver<Vec<u8>>, tx: async_channel::Sender<Output>) -> anyhow::Result<()> {
        // In the session host when there is one (Windows): the terminal then goes on without the app. A host that cannot be
        // reached means it runs here, as before.
        if let Some(link) = host::link() {
            match self.begin_remote(&link) {
                Ok(()) => return self.serve_remote(typed, tx),
                Err(e) if link.closed() && !host::detached() => tracing::warn!("the session host went away while a terminal started, it runs in the app itself: {e:#}"),
                Err(e) => return Err(e),
            }
        }
        let name = self.name();
        let writer = Writer::default();
        let first = self.spawn(&writer)?;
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
            let session = self.clone();
            move || session.run(first, &tx, &writer)
        })?;
        Ok(())
    }

    /// No shell came up: the terminal says why and counts as ended.
    fn fail(self: &Arc<Self>, e: &anyhow::Error, tx: &async_channel::Sender<Output>) {
        if !self.ending.load(Ordering::SeqCst) {
            tracing::error!("cannot start a terminal: {e:#}");
            self.failed.store(true, Ordering::Relaxed);
            let _ = tx.send_blocking(Output::Data(tp("chat.startFailed", &[("error", &format!("{e:#}"))]).replace('\n', "\r\n").into_bytes()));
        }
        // Whatever did come up of it goes.
        self.end();
        let name = {
            let mut s = self.state.lock();
            s.finished = true;
            s.name.clone()
        };
        forget(&name, self);
        let _ = tx.send_blocking(Output::Ended(None));
    }

    /// Starts the shell in a pty of its own, and gives it what changed while that took.
    fn spawn(&self, writer: &Mutex<Option<Box<dyn Write + Send>>>) -> anyhow::Result<Running> {
        let launch = self.launch.lock().clone();
        let (name, size) = {
            let mut s = self.state.lock();
            // Looked at with the lock: `end_local` sees either that it is being made or that it never will be.
            anyhow::ensure!(!self.ending.load(Ordering::SeqCst), "it was ended before it started");
            s.spawning = true;
            (s.name.clone(), s.size)
        };
        let made = open_pty(&launch, &name, size, writer);
        let (running, pid, ended, relaunch) = {
            let mut s = self.state.lock();
            s.spawning = false;
            let (running, master) = made?;
            s.pid = running.child.process_id().map(|p| p as proc::Pid);
            if s.size != size
                && let Err(e) = master.resize(s.size)
            {
                tracing::warn!("cannot resize a terminal: {e:#}");
            }
            s.master = Some(master);
            (running, s.pid, self.ending.load(Ordering::SeqCst), s.relaunch.is_some())
        };
        // Asked for while there was nothing to end.
        if ended {
            self.hang(pid);
        } else if let Some(pid) = pid.filter(|_| relaunch) {
            hang_up(pid);
        }
        Ok(running)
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
        if let Some(r) = self.remote.get() {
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
        self.remote.get().is_some_and(|r| r.replayed.load(Ordering::Relaxed))
    }

    /// Whether it lives in the session host (and so outlives the app).
    pub fn in_host(&self) -> bool {
        self.remote.get().is_some()
    }

    /// Its shell isn't there yet, but is on its way: no pid is no end then.
    pub fn starting(&self) -> bool {
        !self.up.is_closed()
    }

    /// Never gives anything, and closes once the shell runs or is known not to.
    pub fn up(&self) -> async_channel::Receiver<()> {
        self.up.clone()
    }

    /// It never started, and its terminal says why.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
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
        let px = |n: u16, c: u32| u16::try_from(u32::from(n).saturating_mul(c)).unwrap_or(u16::MAX);
        let mut s = self.state.lock();
        s.size = PtySize { rows, cols, pixel_width: px(cols, cell.0), pixel_height: px(rows, cell.1) };
        if let Some(master) = &s.master
            && let Err(e) = master.resize(s.size)
        {
            tracing::warn!("cannot resize a terminal: {e:#}");
        }
        if let Some(r) = self.remote.get() {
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
        let (remote, pid) = {
            let mut s = self.state.lock();
            if s.finished || s.relaunch.is_some() {
                return false;
            }
            s.relaunch = Some(launch);
            (self.remote.get(), s.pid)
        };
        // Neither: it is still starting, and makes way once it is there.
        self.make_way(remote, pid);
        true
    }

    /// The shell ends, for the launch that waits in `relaunch`.
    fn make_way(&self, remote: Option<&Remote>, pid: Option<proc::Pid>) {
        if let Some(r) = remote {
            // The host ends it, and its end brings the new one (`RemoteEvents::exit`). One that doesn't end is ended hard,
            // then given a little more; still there, the view hears an end.
            let (link, id, pump) = (r.link.clone(), r.id.clone(), r.pump.clone());
            let name = self.name();
            let me = LIVE.lock().get(&name).cloned();
            let nth = r.restarts.fetch_add(1, Ordering::Relaxed) + 1;
            link.send(Request::End { id: id.clone() });
            std::thread::spawn(move || {
                let me = || me.as_ref().and_then(Weak::upgrade).filter(|s| s.remote.get().is_some_and(|r| r.restarts.load(Ordering::Relaxed) == nth));
                std::thread::sleep(Duration::from_secs(10));
                if me().is_none_or(|s| s.state.lock().relaunch.is_none()) {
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
    }

    /// End Session: the shell and everything in it get a hangup (deepest first), TERM three seconds later and KILL two
    /// after that: it leaves nothing behind.
    pub fn end(&self) {
        let (remote, pid) = {
            let s = self.state.lock();
            if self.ending.swap(true, Ordering::SeqCst) {
                return;
            }
            (self.remote.get(), s.pid)
        };
        // One that is still starting ends as soon as it is there; nobody waits for it any more.
        self.up.close();
        if let Some(r) = remote {
            r.link.send(Request::End { id: r.id.clone() });
            return;
        }
        self.hang(pid);
    }

    /// The hangup of a shell in the app itself.
    fn hang(&self, pid: Option<proc::Pid>) {
        if let Some(pid) = pid {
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

/// Opens a pty and starts the shell in it.
fn open_pty(launch: &Launch, name: &str, size: PtySize, writer: &Mutex<Option<Box<dyn Write + Send>>>) -> anyhow::Result<(Running, Box<dyn MasterPty + Send>)> {
    let pair = native_pty_system().openpty(size)?;
    let (shell, args) = shell_command(launch);
    let mut cmd = CommandBuilder::new(&shell);
    cmd.args(&args);
    cmd.env_clear();
    for (k, v) in shell::environment(launch.account_dir.as_deref(), EXTRA_PATH.get().map(PathBuf::as_path)) {
        cmd.env(k, v);
    }
    cmd.env("ORBITERM_SESSION", name);
    cmd.cwd(if launch.cwd.is_dir() { launch.cwd.as_path() } else { paths::home() });
    let child = pair.slave.spawn_command(cmd)?;
    // Ours must go, or reading never ends.
    drop(pair.slave);
    let reader = pair.master.try_clone_reader()?;
    *writer.lock() = Some(pair.master.take_writer()?);
    Ok((Running { child, reader }, pair.master))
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
    // First: one that is still starting must not come up behind the quit.
    for s in live() {
        s.ending.store(true, Ordering::SeqCst);
    }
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
    let until = Instant::now() + Duration::from_secs(3);
    let all = live();
    for s in &all {
        s.ending.store(true, Ordering::SeqCst);
    }
    let (mut shells, mut late) = (Vec::new(), Vec::new());
    for session in all.iter().filter(|s| !s.in_host()) {
        let s = session.state.lock();
        shells.extend(s.pid);
        late.extend(s.spawning.then_some(session));
    }
    proc::end_sessions(&shells);
    // One whose pty was being made: nobody has seen its shell, it goes at once.
    for session in late {
        while session.state.lock().spawning && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        for t in session.pid().map(proc::tree).unwrap_or_default() {
            proc::end_one(t.pid, true);
        }
    }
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

/// The user's shell and its arguments for a launch: with an AI it runs that first and stays when it exits.
#[cfg(unix)]
fn shell_command(launch: &Launch) -> (PathBuf, Vec<String>) {
    let shell = shell::user_shell();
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
    let shell = shell::user_shell();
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
