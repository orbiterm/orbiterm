//! The host's real programs: a shell in a pty (ConPTY on Windows), as `session.rs` starts one in the app. On Windows each
//! session's processes are also in a job object that ends them with the host, and End Session waits on it.

use super::server::{Backend, Event, Process, Sink, Spawn};
use orbiterm_base::paths;
use orbiterm_base::proc::{self, Seen};
use parking_lot::{Condvar, Mutex};
use portable_pty::{CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

pub struct PtyBackend;

impl Backend for PtyBackend {
    fn spawn(&self, spec: Spawn, sink: Sink) -> anyhow::Result<Box<dyn Process>> {
        let pair = native_pty_system().openpty(size(spec.cols, spec.rows))?;
        let mut cmd = CommandBuilder::new(&spec.program);
        cmd.args(&spec.args);
        cmd.env_clear();
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }
        cmd.cwd(if spec.cwd.is_dir() { spec.cwd.as_path() } else { paths::home() });
        let mut child = pair.slave.spawn_command(cmd)?;
        // Ours must go, or reading never ends.
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader()?;
        let mut writer = pair.master.take_writer()?;
        let pid = child.process_id().unwrap_or(0);
        // Before the shell gets to run anything: it takes far longer to come up than this.
        #[cfg(windows)]
        let job = super::windows::Job::holding(child.as_raw_handle());
        let root = Seen { pid: pid as proc::Pid, started: proc::info(pid as proc::Pid).map_or(0, |i| i.started) };
        let (input, typed) = mpsc::channel::<Vec<u8>>();
        let process = Arc::new(Pty {
            root,
            master: Mutex::new(Some(pair.master)),
            input: Mutex::new(Some(input)),
            waiting: AtomicUsize::new(0),
            ending: AtomicBool::new(false),
            end_by: Mutex::new(None),
            #[cfg(windows)]
            job,
        });
        // What is typed waits in a queue of its own: a program that doesn't read holds only this thread.
        std::thread::Builder::new().name("session in".into()).spawn({
            let process = process.clone();
            move || {
                for bytes in typed {
                    process.waiting.fetch_sub(bytes.len(), Ordering::Relaxed);
                    if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
                        break;
                    }
                }
            }
        })?;
        let drained = Arc::new((Mutex::new(false), Condvar::new()));
        std::thread::Builder::new().name("session out".into()).spawn({
            let (sink, done) = (sink.clone(), drained.clone());
            move || {
                let mut buf = vec![0u8; 32 * 1024];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => sink(Event::Output(buf[..n].to_vec())),
                        Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
                *done.0.lock() = true;
                done.1.notify_all();
            }
        })?;
        std::thread::Builder::new().name("session wait".into()).spawn({
            let process = process.clone();
            move || {
                let code = child.wait().ok().map(|s| s.exit_code());
                // Windows: the reader ends only when the pseudo console closes.
                if cfg!(windows) {
                    process.hang_up();
                }
                // Its last words first. Something it left in the background can hold the pty open for good: it has a moment
                // to stop by itself.
                let drain = |limit| {
                    let mut all = drained.0.lock();
                    if !*all {
                        drained.1.wait_for(&mut all, limit);
                    }
                };
                drain(if cfg!(windows) { GRACE } else { Duration::from_millis(400) });
                process.input.lock().take();
                // An ended session's programs have the rest of their three seconds to stop by themselves (a dev server
                // closing its port), even when the shell went first.
                process.wait_out();
                process.sweep();
                // With them gone the pseudo console ends too, once it has handed over what they printed last.
                if cfg!(windows) {
                    drain(GRACE);
                }
                sink(Event::Exit(code));
            }
        })?;
        Ok(Box::new(Handle(process)))
    }
}

struct Pty {
    /// The shell: with the moment it started, so a later process with its number is never taken for it.
    root: Seen,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    input: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    /// How many typed bytes the programs have not read yet.
    waiting: AtomicUsize,
    ending: AtomicBool,
    end_by: Mutex<Option<Instant>>,
    #[cfg(windows)]
    job: Option<super::windows::Job>,
}

/// What an End Session leaves the programs to stop by themselves.
const GRACE: Duration = Duration::from_secs(3);
/// A program that has stopped reading for good doesn't keep everything typed into it: past this, more is dropped.
const MAX_TYPED: usize = 32 << 20;

/// What a pseudo console takes: its sizes are signed.
fn size(cols: u16, rows: u16) -> PtySize {
    PtySize { rows: rows.clamp(1, 1000), cols: cols.clamp(2, 1000), pixel_width: 0, pixel_height: 0 }
}

impl Pty {
    /// Closes the pseudo console: every program on it gets its close event and can save and stop. In a thread of its own, as
    /// Windows before 11 24H2 waits in there until they have gone.
    fn hang_up(&self) {
        if let Some(master) = self.master.lock().take() {
            std::thread::spawn(move || drop(master));
        }
    }

    /// The session's processes that still run.
    fn tree(&self) -> Vec<Seen> {
        if self.root.alive() { proc::tree(self.root.pid) } else { Vec::new() }
    }

    fn active(&self) -> usize {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            return job.active() as usize;
        }
        self.tree().len()
    }

    /// An End Session under way: until its programs are gone, or their time is up.
    fn wait_out(&self) {
        while self.end_by.lock().is_some_and(|t| Instant::now() < t) && self.active() > 0 {
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Whatever is left of the session goes (Windows: the job; elsewhere `end` does it).
    fn sweep(&self) {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.terminate();
        }
    }

    fn kill(&self) {
        #[cfg(windows)]
        if let Some(job) = &self.job {
            return job.terminate();
        }
        for t in self.tree() {
            proc::end_one(t.pid, true);
        }
    }
}

struct Handle(Arc<Pty>);

impl Process for Handle {
    fn pid(&self) -> u32 {
        self.0.root.pid as u32
    }

    fn input(&self, bytes: &[u8]) {
        let input = self.0.input.lock();
        let Some(tx) = input.as_ref() else { return };
        if self.0.waiting.load(Ordering::Relaxed) + bytes.len() > MAX_TYPED {
            return tracing::warn!("a program does not read what is typed into it: some of it was dropped");
        }
        self.0.waiting.fetch_add(bytes.len(), Ordering::Relaxed);
        let _ = tx.send(bytes.to_vec());
    }

    fn resize(&self, cols: u16, rows: u16) {
        if let Some(master) = self.0.master.lock().as_ref()
            && let Err(e) = master.resize(size(cols, rows))
        {
            tracing::warn!("the session host cannot resize a terminal: {e:#}");
        }
    }

    fn end(&self) {
        let pty = self.0.clone();
        if pty.ending.swap(true, Ordering::Relaxed) {
            return;
        }
        *pty.end_by.lock() = Some(Instant::now() + GRACE);
        if cfg!(windows) {
            pty.hang_up();
            std::thread::spawn(move || {
                pty.wait_out();
                pty.kill();
            });
        } else {
            // A hangup (deepest first), TERM three seconds later and KILL two after that: it leaves nothing behind.
            crate::session::hang_up(pty.root.pid);
        }
    }

    fn kill(&self) {
        self.0.kill();
    }
}
