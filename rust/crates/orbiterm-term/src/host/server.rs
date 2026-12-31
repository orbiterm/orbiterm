//! The session host: what keeps the terminals running while the app is closed, restarting or updating. It knows nothing
//! of how a pty is made (`Backend`) nor of the line the app comes in on (`Listener`), so the same code runs behind a named
//! pipe on Windows and behind anything else a check wants.
//!
//! Each session keeps the end of its output (`Ring`), so an app that attaches after a restart starts from what was on
//! screen. The host goes by itself a little after its last session, once no app is connected. A session left with no app
//! for four hours, nothing typed into it nor printed by it, is ended the way End Session ends one; an app that asked for
//! it (Settings: end the background sessions when the app closes) takes every session with it when it goes without
//! leaving (End Task, a crash).

use super::ring::Ring;
use super::wire::{self, Info, Request, Response, PROTOCOL};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::{self, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, Instant};

/// What the host is asked to start.
pub struct Spawn {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    pub cols: u16,
    pub rows: u16,
}

pub enum Event {
    Output(Vec<u8>),
    /// Always after the last output.
    Exit(Option<u32>),
}

pub type Sink = Arc<dyn Fn(Event) + Send + Sync>;

pub trait Process: Send + Sync {
    fn pid(&self) -> u32;
    /// Never waits: the bytes go in a queue of the process's own.
    fn input(&self, bytes: &[u8]);
    fn resize(&self, cols: u16, rows: u16);
    /// End Session: a hangup, and what is still there three seconds on is ended.
    fn end(&self);
    fn kill(&self);
}

pub trait Backend: Send + Sync {
    fn spawn(&self, spec: Spawn, sink: Sink) -> anyhow::Result<Box<dyn Process>>;
}

/// One connection, in halves, with the way to cut it.
pub struct Conn {
    pub reader: Box<dyn Read + Send>,
    pub writer: Box<dyn Write + Send>,
    pub closer: Box<dyn Fn() + Send + Sync>,
}

pub trait Listener: Send {
    fn accept(&mut self) -> io::Result<Conn>;
}

pub struct Options {
    /// How long the host stays with nothing to do: no session, no app connected.
    pub linger: Duration,
    /// How long a session waits with no app, and nothing typed or printed, before it is ended. The time the computer slept
    /// doesn't count: an AI at work when the lid was closed goes on when it opens.
    pub orphan: Duration,
    /// How often it looks.
    pub tick: Duration,
    /// Called once, when the host has nothing left to do.
    pub on_idle: Box<dyn Fn() + Send + Sync>,
}

impl Options {
    pub fn new(on_idle: impl Fn() + Send + Sync + 'static) -> Options {
        Options { linger: Duration::from_secs(20), orphan: Duration::from_secs(4 * 3600), tick: Duration::from_secs(2), on_idle: Box::new(on_idle) }
    }
}

pub struct Host {
    backend: Arc<dyn Backend>,
    options: Options,
    sessions: Mutex<HashMap<String, Arc<HostSession>>>,
    clients: Mutex<Vec<Arc<Client>>>,
    clock: Clock,
    /// When an app last left, or the last session ended.
    last_seen: AtomicU64,
}

/// Milliseconds the host has been running, as `watch` counts them: they stand still while the computer sleeps.
type Clock = Arc<AtomicU64>;

struct HostSession {
    id: String,
    name: Mutex<String>,
    meta: String,
    /// Milliseconds since 1970.
    started: u64,
    process: OnceLock<Box<dyn Process>>,
    /// What it was told while its program is still being started, in order; None from then on.
    early: Mutex<Option<Vec<Told>>>,
    /// What it printed, and who gets the rest. One lock, so no output falls between a replay and the next data.
    state: Mutex<Printed>,
    size: Mutex<(u16, u16)>,
    /// Something was typed into it, or answered by a terminal.
    heard: AtomicBool,
    clock: Clock,
    last_io: AtomicU64,
}

type Told = Box<dyn FnOnce(&HostSession) + Send>;

struct Printed {
    ring: Ring,
    attached: Vec<Arc<Client>>,
}

struct Client {
    /// An empty message ends the writing thread.
    out: mpsc::Sender<Arc<Vec<u8>>>,
    queued: AtomicUsize,
    closer: Box<dyn Fn() + Send + Sync>,
    closed: AtomicBool,
    end_on_drop: AtomicBool,
}

/// What waits for one app: past this much it has stopped reading and is let go, so a slow reader never holds up a
/// session's output nor the other sessions.
const MAX_QUEUED: usize = 16 << 20;

impl Client {
    fn send(&self, bytes: Arc<Vec<u8>>) {
        if self.closed.load(Ordering::Relaxed) {
            return;
        }
        if self.queued.fetch_add(bytes.len(), Ordering::Relaxed) + bytes.len() > MAX_QUEUED {
            return self.close();
        }
        let _ = self.out.send(bytes);
    }

    fn reply(&self, r: &Response, payload: &[u8]) {
        self.send(Arc::new(wire::encode(r, payload)));
    }

    fn close(&self) {
        if !self.closed.swap(true, Ordering::Relaxed) {
            let _ = self.out.send(Arc::default());
            (self.closer)();
        }
    }
}

impl Host {
    pub fn new(backend: Arc<dyn Backend>, options: Options) -> Arc<Host> {
        Arc::new(Host { backend, options, sessions: Mutex::default(), clients: Mutex::default(), clock: Clock::default(), last_seen: AtomicU64::new(0) })
    }

    /// Takes apps for as long as the line gives them, and watches the clock.
    pub fn serve(self: &Arc<Self>, mut listener: impl Listener) {
        let me = self.clone();
        std::thread::Builder::new().name("host watch".into()).spawn(move || me.watch()).ok();
        loop {
            match listener.accept() {
                Ok(conn) => self.connected(conn),
                Err(e) => {
                    tracing::warn!("the session host cannot take an app: {e}");
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }

    pub fn connected(self: &Arc<Self>, conn: Conn) {
        let (out, queue) = mpsc::channel::<Arc<Vec<u8>>>();
        let client = Arc::new(Client { out, queued: AtomicUsize::new(0), closer: conn.closer, closed: AtomicBool::new(false), end_on_drop: AtomicBool::new(false) });
        self.clients.lock().push(client.clone());
        let mut writer = conn.writer;
        let writing = std::thread::Builder::new().name("host out".into()).spawn({
            let client = client.clone();
            move || {
                for bytes in queue.iter().take_while(|b| !b.is_empty()) {
                    client.queued.fetch_sub(bytes.len(), Ordering::Relaxed);
                    if wire::write_all(&mut writer, &bytes).is_err() {
                        break;
                    }
                }
                client.close();
            }
        });
        let reading = std::thread::Builder::new().name("host in".into()).spawn({
            let (host, client) = (self.clone(), client.clone());
            move || {
                let mut reader = BufReader::with_capacity(1 << 16, conn.reader);
                while let Ok(Some((request, bytes))) = wire::read::<Request, _>(&mut reader) {
                    host.handle(&client, request, bytes);
                }
                client.close();
                host.gone(&client);
            }
        });
        if let Some(e) = writing.err().or(reading.err()) {
            tracing::warn!("the session host cannot serve an app: {e}");
            client.close();
            self.gone(&client);
        }
    }

    fn find(&self, id: &str) -> Option<Arc<HostSession>> {
        self.sessions.lock().get(id).cloned()
    }

    fn handle(self: &Arc<Self>, c: &Arc<Client>, request: Request, bytes: Vec<u8>) {
        match request {
            Request::Hello { rid } => c.reply(&Response::Hello { rid, v: PROTOCOL, pid: std::process::id() }, &[]),
            Request::List { rid } => {
                let sessions = self.all().iter().map(|s| s.info()).collect();
                c.reply(&Response::List { rid, sessions }, &[]);
            }
            Request::Spawn { rid, id, name, program, args, cwd, env, cols, rows, meta } => {
                let spec = Spawn { program, args, cwd: PathBuf::from(cwd), env, cols, rows };
                if let Err(message) = self.start(c, rid, id.clone(), name, spec, meta) {
                    c.reply(&Response::Error { rid, id: Some(id), message }, &[]);
                }
            }
            Request::Attach { rid, id } => match self.find(&id) {
                None => c.reply(&Response::Error { rid, id: Some(id), message: "no such session".into() }, &[]),
                Some(s) => {
                    let c = c.clone();
                    s.once_up(move |s| {
                        if s.process.get().is_none() {
                            return c.reply(&Response::Error { rid, id: Some(id), message: "no such session".into() }, &[]);
                        }
                        let mut printed = s.state.lock();
                        let replay = printed.ring.replay(s.heard.load(Ordering::Relaxed));
                        c.reply(&Response::Replay { rid, id, pid: s.pid(), n: replay.len() }, &replay);
                        // One that went meanwhile would have it for good (`let_go` comes after `closed`).
                        if !c.closed.load(Ordering::SeqCst) && !printed.attached.iter().any(|a| Arc::ptr_eq(a, &c)) {
                            printed.attached.push(c.clone());
                        }
                    });
                }
            },
            Request::Input { id, .. } => {
                if let Some(s) = self.find(&id) {
                    s.touch();
                    s.heard.store(true, Ordering::Relaxed);
                    s.tell(move |p| p.input(&bytes));
                }
            }
            Request::Resize { id, cols, rows } => {
                if let Some(s) = self.find(&id)
                    && std::mem::replace(&mut *s.size.lock(), (cols, rows)) != (cols, rows)
                {
                    s.tell(move |p| p.resize(cols, rows));
                }
            }
            Request::Kill { id } => {
                if let Some(s) = self.find(&id) {
                    s.tell(|p| p.kill());
                }
            }
            Request::End { id } => {
                if let Some(s) = self.find(&id) {
                    s.end();
                }
            }
            Request::Rename { id, name } => {
                if let Some(s) = self.find(&id) {
                    *s.name.lock() = name;
                }
            }
            Request::Policy { end_on_drop } => c.end_on_drop.store(end_on_drop, Ordering::Relaxed),
            Request::Leave { rid } => {
                c.end_on_drop.store(false, Ordering::Relaxed);
                self.let_go(c);
                c.reply(&Response::Ok { rid }, &[]);
            }
            Request::Unknown => {}
        }
    }

    /// The session exists, with the app that asked for it attached, before the program does: nothing it prints at once is lost.
    /// The program is started in a thread of its own (a scanner, a slow disk), which also answers: the app's other sessions go
    /// on meanwhile, and what is asked of this one waits for it.
    fn start(self: &Arc<Self>, c: &Arc<Client>, rid: Option<u64>, id: String, name: String, spec: Spawn, meta: String) -> Result<(), String> {
        let session = Arc::new(HostSession {
            id: id.clone(),
            name: Mutex::new(name),
            meta,
            started: orbiterm_base::now_ms() as u64,
            process: OnceLock::new(),
            early: Mutex::new(Some(Vec::new())),
            state: Mutex::new(Printed { ring: Ring::default(), attached: vec![c.clone()] }),
            size: Mutex::new((spec.cols, spec.rows)),
            heard: AtomicBool::new(false),
            clock: self.clock.clone(),
            last_io: AtomicU64::new(self.clock.load(Ordering::Relaxed)),
        });
        {
            let mut all = self.sessions.lock();
            if all.contains_key(&id) {
                return Err(format!("there is a session {id} already"));
            }
            all.insert(id.clone(), session.clone());
        }
        let sink: Sink = {
            let (session, host) = (session.clone(), Arc::downgrade(self));
            Arc::new(move |event| match event {
                Event::Output(bytes) => session.printed(&bytes),
                Event::Exit(code) => {
                    // Never before the answer that it started.
                    let host = host.clone();
                    session.once_up(move |s| _ = host.upgrade().map(|host| host.ended(s, code)));
                }
            })
        };
        let starting = std::thread::Builder::new().name("session start".into()).spawn({
            let (host, c, id) = (self.clone(), c.clone(), id.clone());
            move || {
                match host.backend.spawn(spec, sink) {
                    Ok(process) => {
                        c.reply(&Response::Spawned { rid, id, pid: process.pid() }, &[]);
                        let _ = session.process.set(process);
                    }
                    Err(e) => {
                        host.sessions.lock().remove(&id);
                        c.reply(&Response::Error { rid, id: Some(id), message: format!("{e:#}") }, &[]);
                    }
                }
                session.is_up();
            }
        });
        starting.map(drop).map_err(|e| {
            self.sessions.lock().remove(&id);
            format!("no thread to start it in: {e}")
        })
    }

    fn ended(&self, s: &HostSession, code: Option<u32>) {
        {
            let mut all = self.sessions.lock();
            if all.get(&s.id).is_some_and(|x| std::ptr::eq(Arc::as_ptr(x), s)) {
                all.remove(&s.id);
            }
        }
        let line = Arc::new(wire::encode(&Response::Exit { id: s.id.clone(), code }, &[]));
        for c in s.state.lock().attached.drain(..) {
            c.send(line.clone());
        }
        self.seen();
    }

    fn seen(&self) {
        self.last_seen.store(self.clock.load(Ordering::Relaxed), Ordering::Relaxed);
    }

    fn all(&self) -> Vec<Arc<HostSession>> {
        self.sessions.lock().values().cloned().collect()
    }

    /// `c` hears no session any more.
    fn let_go(&self, c: &Arc<Client>) {
        for s in self.all() {
            s.state.lock().attached.retain(|a| !Arc::ptr_eq(a, c));
        }
    }

    fn gone(&self, c: &Arc<Client>) {
        let others = {
            let mut clients = self.clients.lock();
            clients.retain(|x| !Arc::ptr_eq(x, c));
            clients.len()
        };
        self.let_go(c);
        self.seen();
        // A quit or an update's restart turns this off first, so its sessions stay.
        if c.end_on_drop.load(Ordering::Relaxed) && others == 0 {
            self.all().iter().for_each(|s| s.end());
        }
    }

    fn watch(self: Arc<Self>) {
        let ms = |d: Duration| d.as_millis() as u64;
        let mut last = Instant::now();
        loop {
            std::thread::sleep(self.options.tick);
            // A round that took much longer slept with the computer.
            let round = std::mem::replace(&mut last, Instant::now()).elapsed().min(self.options.tick * 2);
            let now = self.clock.fetch_add(ms(round), Ordering::Relaxed) + ms(round);
            // The apps first: one that starts a session and goes in between leaves the session to be seen.
            let clients = self.clients.lock().len();
            let (sessions, left) = (self.all(), self.last_seen.load(Ordering::Relaxed));
            if clients > 0 {
                continue;
            }
            if sessions.is_empty() && now.saturating_sub(left) > ms(self.options.linger) {
                (self.options.on_idle)();
                return;
            }
            for s in sessions {
                if now.saturating_sub(s.last_io.load(Ordering::Relaxed).max(left)) > ms(self.options.orphan) {
                    s.end();
                }
            }
        }
    }

    /// How many sessions run (for a host that runs inside something else).
    pub fn sessions(&self) -> usize {
        self.sessions.lock().len()
    }
}

impl HostSession {
    fn pid(&self) -> u32 {
        self.process.get().map_or(0, |p| p.pid())
    }

    fn info(&self) -> Info {
        let (cols, rows) = *self.size.lock();
        let taken = !self.state.lock().attached.is_empty();
        Info { id: self.id.clone(), name: self.name.lock().clone(), taken, pid: self.pid(), meta: self.meta.clone(), started: self.started, cols, rows }
    }

    fn touch(&self) {
        self.last_io.store(self.clock.load(Ordering::Relaxed), Ordering::Relaxed);
    }

    /// Does it now; while the program is being started, as soon as that is over (without a `process` when it came to nothing).
    fn once_up(&self, act: impl FnOnce(&HostSession) + Send + 'static) {
        if let Some(early) = &mut *self.early.lock() {
            return early.push(Box::new(act));
        }
        act(self);
    }

    fn tell(&self, act: impl FnOnce(&dyn Process) + Send + 'static) {
        self.once_up(move |s| _ = s.process.get().map(|p| act(&**p)));
    }

    /// What waited goes first: whoever comes now waits for the lock. Nothing in there takes long.
    fn is_up(&self) {
        let mut early = self.early.lock();
        for act in early.take().into_iter().flatten() {
            act(self);
        }
    }

    fn end(&self) {
        self.tell(|p| p.end());
    }

    fn printed(&self, bytes: &[u8]) {
        self.touch();
        let mut printed = self.state.lock();
        printed.ring.push(bytes);
        if printed.attached.is_empty() {
            return;
        }
        let line = Arc::new(wire::encode(&Response::Data { id: self.id.clone(), n: bytes.len() }, bytes));
        for c in &printed.attached {
            c.send(line.clone());
        }
    }
}
