//! One run of a program: its environment, its pipes, and how it is stopped with everything it started.

use parking_lot::Mutex;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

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
    crate::program::no_window(&mut cmd);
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
