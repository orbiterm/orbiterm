//! The half of a session that lives in the session host: how it is asked for or attached to, and what goes between it and the
//! view.

use super::{EXTRA_PATH, Output, Session, forget, shell_command};
use crate::host::{self, Events, Link, Pump, wire::{Request, Response}};
use orbiterm_base::{paths, proc, shell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak, mpsc};

/// A session that lives in the session host: its output comes over the line, what is typed goes back over it.
pub(super) struct Remote {
    pub(super) link: Arc<Link>,
    /// What the host knows it by, for as long as it runs: a rename changes only the name.
    pub(super) id: String,
    pub(super) pump: Arc<Pump>,
    /// It was kept by the host through a restart: its output starts with a replay of what it showed.
    pub(super) replayed: AtomicBool,
    /// The first resize after an attach goes a row short first, so the program draws itself again.
    pub(super) nudge: AtomicBool,
    /// How often it was restarted: the watch over one restart leaves the next alone.
    pub(super) restarts: AtomicU64,
    /// The app left on purpose: the line's end says nothing to the view.
    pub(super) quiet: AtomicBool,
}

impl Session {
    /// Has the host run it: attached to the one of that name the host kept, else a new one.
    pub(super) fn begin_remote(self: &Arc<Self>, link: &Arc<Link>) -> anyhow::Result<()> {
        let name = self.name();
        let survivor = link.take_survivor(&name);
        if let Some(s) = &survivor {
            let mut state = self.state.lock();
            (state.size.cols, state.size.rows) = (s.cols.max(2), s.rows.max(2));
            drop(state);
            if let Ok(launch) = serde_json::from_str(&s.meta) {
                *self.launch.lock() = launch;
            }
        }
        let pump = Arc::new(Pump::default());
        // Of this app's own: two sessions never share one, whatever they are named.
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = survivor.as_ref().map_or_else(
            || format!("{}-{}-{}", std::process::id(), orbiterm_base::now_ms() as u64, NEXT.fetch_add(1, Ordering::Relaxed)),
            |s| s.id.clone(),
        );
        // Heard from before it is asked for: its first output can come with the answer.
        link.subscribe(&id, Arc::new(RemoteEvents { session: Arc::downgrade(self), pump: pump.clone() }));
        let mut attached = None;
        if survivor.is_some() {
            match link.start(|rid| Request::Attach { rid, id: id.clone() }) {
                Ok(Response::Replay { pid, .. }) => attached = Some(pid as proc::Pid),
                Ok(_) => tracing::info!("the session host no longer has {name}: it starts again"),
                // It may well be there: left as it is, for the next start to find.
                Err(e) => {
                    link.unsubscribe(&id);
                    return Err(e.context(format!("cannot attach to {name}")));
                }
            }
        }
        let replayed = attached.is_some();
        let pid = match attached.map_or_else(|| self.spawn_remote(link, &id), Ok) {
            Ok(pid) => pid,
            Err(e) => {
                link.unsubscribe(&id);
                // Should it come up after all: nothing shows it.
                link.send(Request::End { id });
                return Err(e);
            }
        };
        let (ended, relaunch) = {
            let mut s = self.state.lock();
            s.pid = Some(pid);
            // As they are by now; the host passes over what it has already.
            link.send(Request::Rename { id: id.clone(), name: s.name.clone() });
            link.send(Request::Resize { id: id.clone(), cols: s.size.cols, rows: s.size.rows });
            let _ = self.remote.set(Remote {
                link: link.clone(),
                id: id.clone(),
                pump,
                replayed: AtomicBool::new(replayed),
                nudge: AtomicBool::new(replayed),
                restarts: AtomicU64::new(0),
                quiet: AtomicBool::new(false),
            });
            (self.ending.load(Ordering::SeqCst), s.relaunch.is_some())
        };
        // Asked for while there was nothing to end.
        if ended {
            link.send(Request::End { id });
        } else if relaunch {
            self.make_way(self.remote.get(), None);
        }
        Ok(())
    }

    /// The threads between the host and the view.
    pub(super) fn serve_remote(self: &Arc<Self>, typed: mpsc::Receiver<Vec<u8>>, tx: async_channel::Sender<Output>) -> anyhow::Result<()> {
        let (name, Some(r)) = (self.name(), self.remote.get()) else { anyhow::bail!("not a session of the host") };
        std::thread::Builder::new().name(format!("{name} in")).spawn({
            let (link, id) = (r.link.clone(), r.id.clone());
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
            let (session, pump) = (self.clone(), r.pump.clone());
            move || session.run_remote(pump, &tx)
        })?;
        Ok(())
    }

    /// Asks the host for a shell under this session's name (a restart asks again, under the same one).
    fn spawn_remote(&self, link: &Link, id: &str) -> anyhow::Result<proc::Pid> {
        // `host::end_all` ends what is subscribed by now: nothing is asked for behind it.
        anyhow::ensure!(!self.ending.load(Ordering::SeqCst), "it was ended before it started");
        let launch = self.launch.lock().clone();
        let (program, args) = shell_command(&launch);
        let mut env = shell::environment(launch.account_dir.as_deref(), EXTRA_PATH.get().map(PathBuf::as_path));
        let (name, size) = { let s = self.state.lock(); (s.name.clone(), s.size) };
        env.retain(|(k, _)| k != "ORBITERM_SESSION");
        env.push(("ORBITERM_SESSION".into(), name.clone()));
        let cwd = if launch.cwd.is_dir() { launch.cwd.clone() } else { paths::home().to_path_buf() };
        let meta = serde_json::to_string(&launch).unwrap_or_default();
        let answer = link.start(|rid| Request::Spawn {
            rid,
            id: id.to_owned(),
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
            Response::Spawned { pid, .. } => Ok(pid as proc::Pid),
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
        if !self.remote.get().is_some_and(|r| r.quiet.load(Ordering::Relaxed)) {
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
                s.relaunch.take().filter(|_| session.remote.get().is_some() && !session.ending.load(Ordering::Relaxed))
            };
            if let Some(next) = next {
                let pump = self.pump.clone();
                // Not here: the answer to its request comes on this very thread.
                std::thread::spawn(move || {
                    *session.launch.lock() = next;
                    let Some(r) = session.remote.get() else { return };
                    r.link.subscribe(&r.id, Arc::new(RemoteEvents { session: Arc::downgrade(&session), pump: pump.clone() }));
                    match session.spawn_remote(&r.link, &r.id) {
                        Ok(pid) => session.state.lock().pid = Some(pid),
                        Err(e) => {
                            r.link.unsubscribe(&r.id);
                            tracing::warn!("cannot restart a terminal: {e:#}");
                            return pump.end(code);
                        }
                    }
                    if session.ending.load(Ordering::SeqCst) {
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
        if let Some(r) = session.as_ref().and_then(|s| s.remote.get()) {
            r.quiet.store(host::detached(), Ordering::Relaxed);
        }
        self.pump.end(Some(1));
    }
}
