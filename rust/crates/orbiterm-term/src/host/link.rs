//! The app's side of the line to the session host: requests answered by `rid`, and the sessions' output and ends handed to
//! whoever took the session (`Events`). It never waits to send: what goes out is queued for a thread of its own, so typing,
//! a resize or an end can't stall the app's window.

use super::ring::{Modes, clean_cut};
use super::server::Conn;
use super::wire::{self, Info, PROTOCOL, Request, Response};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::io::BufReader;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

/// What a session's owner hears. Called on the line's reading thread: it must not wait.
pub trait Events: Send + Sync {
    fn data(&self, bytes: Vec<u8>);
    /// The session ended; its code, when there is one.
    fn exit(&self, code: Option<u32>);
    /// The host went away: the session with it.
    fn lost(&self);
}

pub struct Link {
    out: mpsc::Sender<Vec<u8>>,
    next: AtomicU64,
    waiting: Mutex<HashMap<u64, mpsc::Sender<Response>>>,
    sinks: Mutex<HashMap<String, Arc<dyn Events>>>,
    closed: AtomicBool,
    closer: Box<dyn Fn() + Send + Sync>,
    host_pid: AtomicU32,
    /// The host's sessions no app has, as it last said: what an app that comes back attaches to.
    survivors: Mutex<Vec<Info>>,
}

/// How long the host has to answer. A program can take its time to start (a virus scanner reads it first); the rest is
/// answered at once.
const START: Duration = Duration::from_secs(15);
pub const ANSWER: Duration = Duration::from_secs(4);

impl Link {
    /// Talks to the host on `conn`: its hello (a host of another protocol version is left alone) and its sessions.
    pub fn open(conn: Conn) -> anyhow::Result<Arc<Link>> {
        let (out, queue) = mpsc::channel::<Vec<u8>>();
        let mut writer = conn.writer;
        std::thread::Builder::new().name("host link out".into()).spawn(move || {
            for bytes in queue {
                if wire::write_all(&mut writer, &bytes).is_err() {
                    break;
                }
            }
        })?;
        let link = Arc::new(Link {
            out,
            next: AtomicU64::new(1),
            waiting: Mutex::default(),
            sinks: Mutex::default(),
            closed: AtomicBool::new(false),
            closer: conn.closer,
            host_pid: AtomicU32::new(0),
            survivors: Mutex::default(),
        });
        let reading = link.clone();
        std::thread::Builder::new().name("host link in".into()).spawn(move || reading.read(BufReader::with_capacity(1 << 16, conn.reader)))?;
        // Closed whatever goes wrong: left open, the host would count an app that isn't there.
        link.greet().inspect_err(|_| link.close())?;
        Ok(link)
    }

    fn greet(&self) -> anyhow::Result<()> {
        let hello = self.request(ANSWER, |rid| Request::Hello { rid })?;
        let Response::Hello { v, pid, .. } = hello else { anyhow::bail!("the session host's first words were not hello") };
        anyhow::ensure!(v == PROTOCOL, "the session host speaks version {v}, not {PROTOCOL}");
        self.host_pid.store(pid, Ordering::Relaxed);
        self.look()
    }

    /// Asks the host again which sessions no app has.
    pub fn look(&self) -> anyhow::Result<()> {
        let Response::List { mut sessions, .. } = self.request(ANSWER, |rid| Request::List { rid })? else { anyhow::bail!("the session host has no list") };
        sessions.retain(|s| !s.taken);
        sessions.sort_by_key(|s| s.started);
        *self.survivors.lock() = sessions;
        Ok(())
    }

    fn read(self: Arc<Self>, mut from: BufReader<Box<dyn std::io::Read + Send>>) {
        while let Ok(Some((response, bytes))) = wire::read::<Response, _>(&mut from) {
            // A replay is output in line: what comes after it is already behind it in this read.
            match &response {
                Response::Data { id, .. } | Response::Replay { id, .. } => {
                    let sink = self.sinks.lock().get(id).cloned();
                    if let Some(sink) = sink.filter(|_| !bytes.is_empty()) {
                        sink.data(bytes);
                    }
                }
                Response::Exit { id, code } => {
                    let sink = self.sinks.lock().remove(id);
                    if let Some(sink) = sink {
                        sink.exit(*code);
                    }
                }
                _ => {}
            }
            let rid = match &response {
                Response::Hello { rid, .. }
                | Response::Spawned { rid, .. }
                | Response::Ok { rid }
                | Response::Error { rid, .. }
                | Response::List { rid, .. }
                | Response::Replay { rid, .. } => *rid,
                _ => None,
            };
            if let Some(waiter) = rid.and_then(|r| self.waiting.lock().remove(&r)) {
                let _ = waiter.send(response);
            }
        }
        self.closed.store(true, Ordering::SeqCst);
        // The waiters hear it as their sender goes.
        self.waiting.lock().clear();
        let sinks: Vec<_> = self.sinks.lock().drain().map(|(_, s)| s).collect();
        for sink in sinks {
            sink.lost();
        }
    }

    /// A request and its answer; an error when the host went away or doesn't answer within `limit`.
    pub fn request(&self, limit: Duration, make: impl FnOnce(Option<u64>) -> Request) -> anyhow::Result<Response> {
        let rid = self.next.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        self.waiting.lock().insert(rid, tx);
        // After it is in the list: a line that ends from here on empties the list, and the wait is over.
        if self.closed() {
            self.waiting.lock().remove(&rid);
            anyhow::bail!("the session host went away");
        }
        self.send(make(Some(rid)));
        let answer = rx.recv_timeout(limit);
        self.waiting.lock().remove(&rid);
        answer.map_err(|_| anyhow::anyhow!("the session host went away or does not answer"))
    }

    /// `Request::Spawn` or `Request::Attach`, which can take longer.
    pub fn start(&self, make: impl FnOnce(Option<u64>) -> Request) -> anyhow::Result<Response> {
        self.request(START, make)
    }

    /// Never waits. `payload`: the bytes after the line.
    pub fn send(&self, request: Request) {
        self.send_with(request, &[]);
    }

    pub fn send_with(&self, request: Request, payload: &[u8]) {
        if !self.closed() {
            let _ = self.out.send(wire::encode(&request, payload));
        }
    }

    pub fn closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    pub fn host_pid(&self) -> u32 {
        self.host_pid.load(Ordering::Relaxed)
    }

    /// Lets go of the host: what it keeps goes on without this app.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        (self.closer)();
    }

    /// Whoever hears the session `id` from now on. Before it is asked for: its first output can come with the answer.
    pub fn subscribe(&self, id: &str, events: Arc<dyn Events>) {
        self.sinks.lock().insert(id.to_owned(), events);
    }

    pub fn unsubscribe(&self, id: &str) {
        self.sinks.lock().remove(id);
    }

    /// The survivor of that name, once: the one who asks first takes it.
    pub fn take_survivor(&self, name: &str) -> Option<Info> {
        let mut all = self.survivors.lock();
        // The latest, should two have it.
        let at = all.iter().rposition(|s| s.name == name)?;
        Some(all.remove(at))
    }

    /// The host's sessions nobody took, the oldest first.
    pub fn survivors(&self) -> Vec<Info> {
        self.survivors.lock().clone()
    }

    /// The sessions of this app, by the ids the host knows them by.
    pub fn owned(&self) -> Vec<String> {
        self.sinks.lock().keys().cloned().collect()
    }
}

/// The output of one session, on its way to the view: what arrives while the view is busy waits here (a program that
/// floods must not hold up the line's reading, nor the other sessions) and is handed over in one piece.
#[derive(Default)]
pub struct Pump {
    state: Mutex<PumpState>,
    wake: parking_lot::Condvar,
}

#[derive(Default)]
struct PumpState {
    data: Vec<u8>,
    /// Some: the session ended, with this code.
    end: Option<Option<u32>>,
    dropped: bool,
    /// The modes the output dropped since the last piece set: without them the rest would be drawn on the wrong screen.
    modes: Modes,
}

/// More than this waiting means the view has stopped drawing: the oldest is dropped.
const MAX_WAITING: usize = 16 << 20;

impl Pump {
    pub fn push(&self, bytes: Vec<u8>) {
        let mut s = self.state.lock();
        if s.data.is_empty() {
            s.data = bytes;
        } else {
            s.data.extend_from_slice(&bytes);
        }
        if s.data.len() > MAX_WAITING {
            let s = &mut *s;
            let cut = clean_cut(&s.data, s.data.len() - MAX_WAITING / 2);
            s.modes.scan(&s.data[..cut]);
            s.data.splice(..cut, s.modes.sequences());
            if !std::mem::replace(&mut s.dropped, true) {
                tracing::warn!("a terminal's output piled up unread: the oldest was dropped");
            }
        }
        self.wake.notify_one();
    }

    pub fn end(&self, code: Option<u32>) {
        self.state.lock().end.get_or_insert(code);
        self.wake.notify_one();
    }

    /// The next piece, or the end once the pieces are all given. Blocks.
    pub fn next(&self) -> Result<Vec<u8>, Option<u32>> {
        let mut s = self.state.lock();
        loop {
            if !s.data.is_empty() {
                s.modes = Modes::default();
                return Ok(std::mem::take(&mut s.data));
            }
            if let Some(code) = s.end {
                return Err(code);
            }
            self.wake.wait(&mut s);
        }
    }
}
