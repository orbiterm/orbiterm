//! The app's side of the bridge: a local socket only this user can reach, with a token in a file (Swift's `McpServer`).
//! On the Mac and other Unix systems it is a Unix socket with mode 0600 in a folder with mode 0700, and the peer's user is checked.
//! On Windows it is a named pipe that only this user can open ([`super::pipe`]).

use super::{audit, dispatch, Context};
use crate::helpers::{self, codex};
use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::Arc;
use std::time::Duration;

const LINE_MAX: u64 = 1 << 20;

/// Who asks for a tool.
pub struct Asker<'a> {
    /// The bridge's process.
    pub peer: i32,
    /// The terminal session it runs in (any build's).
    pub session: Option<String>,
    /// Whether it still waits for the answer: one that gave up closes its end.
    pub connected: &'a dyn Fn() -> bool,
}

pub struct Server {
    ctx: Arc<Context>,
    state: Mutex<Option<Running>>,
}

struct Running {
    end: Box<dyn Fn() + Send + Sync>,
}

/// A request line: at most 1 MB, without its newline.
fn read_line(r: &mut impl Read) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    BufReader::new(r.take(LINE_MAX)).read_until(b'\n', &mut out).ok()?;
    if out.last() == Some(&b'\n') {
        out.pop();
        Some(out)
    } else {
        None
    }
}

fn reply(w: &mut (impl Write + ?Sized), v: &Value) {
    let mut line = v.to_string();
    line.push('\n');
    let _ = w.write_all(line.as_bytes());
}

fn serve_on_thread(f: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name("mcp-call".into()).spawn(f) {
        tracing::warn!("mcp call not served: {e}");
    }
}

/// Taking a caller failed (no descriptor left, say): not tried again at once, over and over.
fn rest_after(e: &std::io::Error) {
    tracing::warn!("mcp accept: {e}");
    std::thread::sleep(Duration::from_millis(500));
}

fn random_token() -> Result<String> {
    let mut raw = [0u8; 32];
    getrandom::fill(&mut raw).map_err(|e| anyhow!("no random bytes: {e}"))?;
    Ok(raw.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

impl Server {
    pub fn new(ctx: Arc<Context>) -> Arc<Self> {
        Arc::new(Self { ctx, state: Mutex::new(None) })
    }

    pub fn running(&self) -> bool {
        self.state.lock().is_some()
    }

    /// Opens the socket (only this user can reach it) and a fresh token. False when it couldn't.
    pub fn start(self: &Arc<Self>) -> bool {
        self.stop();
        match self.open() {
            Ok(()) => true,
            Err(e) => {
                tracing::warn!("mcp server did not start: {e:#}");
                false
            }
        }
    }

    /// Closes the socket at once and removes it; calls already waiting end at their next look.
    pub fn stop(&self) {
        if let Some(r) = self.state.lock().take() {
            (r.end)();
        }
    }

    fn token(&self) -> Result<()> {
        // A new token each time it is turned on: a bridge started for an earlier time reads the file at every call.
        Ok(orbiterm_base::paths::write_private(&self.ctx.config.token_file(), random_token()?.as_bytes())?)
    }

    #[cfg(unix)]
    fn open(self: &Arc<Self>) -> Result<()> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        use std::os::unix::net::{UnixListener, UnixStream};
        let cfg = &self.ctx.config;
        orbiterm_base::paths::make_private(&cfg.dir);
        self.token()?;
        let path = cfg.socket();
        // Another copy of this build that is on its way out may still have it: the one started last answers.
        let _ = std::fs::remove_file(&path);
        // The folder is 0700, so nobody else gets to the socket meanwhile.
        let listener = UnixListener::bind(&path).map_err(|e| anyhow!("socket {}: {e}", path.display()))?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        listener.set_nonblocking(true)?;
        let ours = std::fs::metadata(&path)?.ino();
        // Closing `end` wakes the thread below, which waits for a caller or for that.
        let (end, ended) = UnixStream::pair()?;
        let me = Arc::clone(self);
        std::thread::Builder::new().name("mcp-accept".into()).spawn(move || {
            let mut fds = [libc::pollfd { fd: listener.as_raw_fd(), events: libc::POLLIN, revents: 0 }, libc::pollfd { fd: ended.as_raw_fd(), events: libc::POLLIN, revents: 0 }];
            loop {
                // SAFETY: both descriptors are open while this thread runs, and the array outlives the call.
                unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
                if fds[1].revents != 0 {
                    return;
                }
                match listener.accept() {
                    Ok((c, _)) => {
                        let me = Arc::clone(&me);
                        serve_on_thread(move || me.serve_unix(c));
                    }
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted) => {}
                    Err(e) => rest_after(&e),
                }
            }
        })?;
        *self.state.lock() = Some(Running {
            end: Box::new(move || {
                let _ = end.shutdown(std::net::Shutdown::Both);
                if std::fs::metadata(&path).is_ok_and(|m| m.ino() == ours) {
                    let _ = std::fs::remove_file(&path);
                }
            }),
        });
        Ok(())
    }

    #[cfg(windows)]
    fn open(self: &Arc<Self>) -> Result<()> {
        let cfg = &self.ctx.config;
        orbiterm_base::paths::make_private(&cfg.dir);
        let mut listener = super::pipe::Listener::bind(&cfg.pipe()?).map_err(|e| anyhow!("the pipe: {e}"))?;
        // Only now: a second copy of this build that can't have the pipe never takes the first one's token.
        self.token()?;
        let stop = listener.stopper();
        let me = Arc::clone(self);
        std::thread::Builder::new().name("mcp-accept".into()).spawn(move || {
            loop {
                match listener.accept() {
                    Ok(Some(mut c)) => {
                        let me = Arc::clone(&me);
                        serve_on_thread(move || {
                            let peer = c.client_pid();
                            let connected = c.watch();
                            me.serve(&mut c, peer, &connected);
                            c.finish();
                        });
                    }
                    Ok(None) => return,
                    Err(e) => rest_after(&e),
                }
            }
        })?;
        *self.state.lock() = Some(Running { end: Box::new(stop) });
        Ok(())
    }

    #[cfg(unix)]
    fn serve_unix(&self, mut c: std::os::unix::net::UnixStream) {
        use std::os::fd::AsRawFd;
        let limit = Some(Duration::from_secs(5));
        // (Without its limits a caller that says nothing would hold a thread for good.)
        if c.set_nonblocking(false).and(c.set_read_timeout(limit)).and(c.set_write_timeout(limit)).is_err() {
            return;
        }
        let fd = c.as_raw_fd();
        let connected = move || {
            let mut b = 0u8;
            // SAFETY: the descriptor is open for as long as `c` is, which outlives this; one byte is looked at, into `b`.
            unsafe { libc::recv(fd, (&raw mut b).cast(), 1, libc::MSG_PEEK | libc::MSG_DONTWAIT) != 0 }
        };
        // Only this user's own processes.
        if !peer_is_me(fd) {
            return;
        }
        let peer = peer_pid(fd);
        self.serve(&mut c, peer, &connected);
    }

    fn serve(&self, c: &mut (impl Read + Write), peer: i32, connected: &dyn Fn() -> bool) {
        let Some(line) = read_line(c) else { return };
        let Some(req) = serde_json::from_slice::<Value>(&line).ok().and_then(|v| v.as_object().cloned()) else { return };
        let mut here = false;
        let fail = |c: &mut dyn Write, why: &str, here: bool| reply(&mut *c, &json!({ "ok": false, "error": why, "here": here }));
        let token = std::fs::read_to_string(self.ctx.config.token_file()).unwrap_or_default();
        if token.is_empty() || !same_token(req.get("token").and_then(Value::as_str).unwrap_or(""), token.trim()) {
            return fail(c, "Orbiterm refused the request (wrong key).", here);
        }
        let mode = super::SHARED.mode();
        let scope = super::scope(req.get("scope").and_then(Value::as_str));
        // The socket serves the Claude access, the notes' tools and the helpers', each with its own switch; a call is checked against
        // its own.
        if mode == "off" && crate::ai::mode() == crate::ai::Mode::Off && !helpers::on() {
            return fail(c, "Claude access is turned off in Orbiterm.", here);
        }
        let tool = req.get("tool").and_then(Value::as_str).unwrap_or("");
        let args: Map<String, Value> = req.get("args").and_then(Value::as_object).cloned().unwrap_or_default();
        // A helpers' call from a background service of the AI's own names its chat instead of coming from a terminal.
        let host = &*self.ctx.host;
        let service = scope == "helpers" && codex::via_service(peer);
        let session = if service {
            req.get("thread").and_then(Value::as_str).and_then(|t| codex::session_of(host, t))
        } else if peer > 0 {
            host.session_hosting(peer)
        } else {
            None
        };
        here = session.as_deref().is_some_and(|s| host.is_own_session(s) && host.shell_pid(s).is_some());
        let (ok, text) = if service && tool != "__tools" && !here {
            (false, codex::NOT_HERE.to_owned())
        } else {
            dispatch::run(&self.ctx, tool, &args, &Asker { peer, session, connected }, scope)
        };
        let note = if ok { String::new() } else { text.chars().take(60).collect() };
        audit(&self.ctx.config, tool, args.get("id").and_then(Value::as_str), ok, text.len(), &note);
        if ok { reply(c, &json!({ "ok": true, "text": text, "here": here })) } else { fail(c, &text, here) }
    }
}

#[cfg(unix)]
fn peer_is_me(fd: i32) -> bool {
    #[cfg(target_os = "macos")]
    {
        let (mut uid, mut gid) = (0 as libc::uid_t, 0 as libc::gid_t);
        // SAFETY: fd is a connected socket and both out-pointers are valid for the call.
        unsafe { libc::getpeereid(fd, &mut uid, &mut gid) == 0 && uid == libc::getuid() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut cred: libc::ucred = libc::ucred { pid: 0, uid: 0, gid: 0 };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: fd is a connected socket; cred and len are valid for the call.
        unsafe { libc::getsockopt(fd, libc::SOL_SOCKET, libc::SO_PEERCRED, (&mut cred as *mut libc::ucred).cast(), &mut len) == 0 && cred.uid == libc::getuid() }
    }
}

#[cfg(unix)]
fn peer_pid(fd: i32) -> i32 {
    #[cfg(target_os = "macos")]
    {
        // SOL_LOCAL = 0, LOCAL_PEERPID = 2
        let mut pid: libc::pid_t = 0;
        let mut len = std::mem::size_of::<libc::pid_t>() as libc::socklen_t;
        // SAFETY: fd is a connected socket; pid and len are valid for the call.
        let r = unsafe { libc::getsockopt(fd, 0, 2, (&mut pid as *mut libc::pid_t).cast(), &mut len) };
        if r == 0 { pid } else { 0 }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut cred: libc::ucred = libc::ucred { pid: 0, uid: 0, gid: 0 };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        // SAFETY: fd is a connected socket; cred and len are valid for the call.
        let r = unsafe { libc::getsockopt(fd, libc::SOL_SOCKET, libc::SO_PEERCRED, (&mut cred as *mut libc::ucred).cast(), &mut len) };
        if r == 0 { cred.pid } else { 0 }
    }
}
