//! The app's side of the bridge: a local socket only this user can reach, with a token in a file (Swift's `McpServer`).
//! On the Mac and other Unix systems it is a Unix socket with mode 0600 in a folder with mode 0700, and the peer's user is checked.
//! On Windows (no Unix sockets in the Rust std) it is a loopback TCP port written to a file beside the token; the peer's process
//! is found from the system's TCP table.

use super::{audit, dispatch, Context};
use anyhow::{anyhow, Result};
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const LINE_MAX: u64 = 1 << 20;

pub struct Server {
    ctx: Arc<Context>,
    state: Mutex<Option<Running>>,
    generation: AtomicU64,
}

struct Running {
    stop: Arc<AtomicBool>,
    wake: Box<dyn Fn() + Send + Sync>,
    cleanup: Box<dyn Fn() + Send + Sync>,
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
        Arc::new(Self { ctx, state: Mutex::new(None), generation: AtomicU64::new(0) })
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
        self.generation.fetch_add(1, Ordering::SeqCst);
        if let Some(r) = self.state.lock().take() {
            r.stop.store(true, Ordering::SeqCst);
            (r.wake)();
            (r.cleanup)();
        }
    }

    fn open(self: &Arc<Self>) -> Result<()> {
        let cfg = &self.ctx.config;
        std::fs::create_dir_all(&cfg.dir)?;
        orbiterm_base::paths::make_private(&cfg.dir);
        // A new token each time it is turned on: a bridge started for an earlier time reads the file at every call.
        orbiterm_base::paths::write_private(&cfg.token_file(), random_token()?.as_bytes())?;
        let stop = Arc::new(AtomicBool::new(false));
        let me = Arc::clone(self);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            use std::os::unix::net::{UnixListener, UnixStream};
            let path = cfg.socket();
            let _ = std::fs::remove_file(&path);
            // The folder is 0700, so nobody else gets to the socket meanwhile.
            let listener = UnixListener::bind(&path).map_err(|e| anyhow!("socket {}: {e}", path.display()))?;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
            let (stop2, path2, path3) = (stop.clone(), path.clone(), path.clone());
            std::thread::Builder::new().name("mcp-accept".into()).spawn(move || {
                for conn in listener.incoming() {
                    if stop2.load(Ordering::SeqCst) {
                        break;
                    }
                    match conn {
                        Ok(c) => {
                            let me = Arc::clone(&me);
                            std::thread::spawn(move || me.serve_unix(c));
                        }
                        Err(e) => tracing::debug!("mcp accept: {e}"),
                    }
                }
            })?;
            *self.state.lock() = Some(Running {
                stop,
                wake: Box::new(move || {
                    let _ = UnixStream::connect(&path2);
                }),
                cleanup: Box::new(move || {
                    let _ = std::fs::remove_file(&path3);
                }),
            });
        }
        #[cfg(windows)]
        {
            use std::net::{TcpListener, TcpStream};
            let listener = TcpListener::bind(("127.0.0.1", 0))?;
            let addr = listener.local_addr()?;
            orbiterm_base::paths::write_private(&cfg.port_file(), addr.port().to_string().as_bytes())?;
            let (stop2, port_file) = (stop.clone(), cfg.port_file());
            std::thread::Builder::new().name("mcp-accept".into()).spawn(move || {
                for conn in listener.incoming() {
                    if stop2.load(Ordering::SeqCst) {
                        break;
                    }
                    match conn {
                        Ok(c) => {
                            let me = Arc::clone(&me);
                            std::thread::spawn(move || me.serve_tcp(c, addr));
                        }
                        Err(e) => tracing::debug!("mcp accept: {e}"),
                    }
                }
            })?;
            *self.state.lock() = Some(Running {
                stop,
                wake: Box::new(move || {
                    let _ = TcpStream::connect(addr);
                }),
                cleanup: Box::new(move || {
                    let _ = std::fs::remove_file(&port_file);
                }),
            });
        }
        Ok(())
    }

    #[cfg(unix)]
    fn serve_unix(&self, mut c: std::os::unix::net::UnixStream) {
        use std::os::fd::AsRawFd;
        let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = c.set_write_timeout(Some(Duration::from_secs(5)));
        let fd = c.as_raw_fd();
        // Only this user's own processes.
        if !peer_is_me(fd) {
            return;
        }
        let peer = peer_pid(fd);
        self.serve(&mut c, peer);
    }

    #[cfg(windows)]
    fn serve_tcp(&self, mut c: std::net::TcpStream, server: std::net::SocketAddr) {
        let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
        let _ = c.set_write_timeout(Some(Duration::from_secs(5)));
        let Ok(from) = c.peer_addr() else { return };
        if !from.ip().is_loopback() {
            return;
        }
        let peer = windows_peer_pid(from, server).unwrap_or(0);
        self.serve(&mut c, peer);
    }

    fn serve(&self, c: &mut (impl Read + Write), peer: i32) {
        let Some(line) = read_line(c) else { return };
        let Some(req) = serde_json::from_slice::<Value>(&line).ok().and_then(|v| v.as_object().cloned()) else { return };
        let fail = |c: &mut dyn Write, why: &str| reply(&mut *c, &json!({ "ok": false, "error": why }));
        let token = std::fs::read_to_string(self.ctx.config.token_file()).unwrap_or_default();
        if token.is_empty() || !same_token(req.get("token").and_then(Value::as_str).unwrap_or(""), token.trim()) {
            return fail(c, "Orbiterm refused the request (wrong key).");
        }
        let mode = super::SHARED.mode();
        let scope = if req.get("scope").and_then(Value::as_str) == Some("notes") { "notes" } else { "full" };
        // The socket serves the Claude access and the notes' tools, each with its own switch; a call is checked against its own.
        if mode == "off" && crate::ai::mode() == crate::ai::Mode::Off {
            return fail(c, "Claude access is turned off in Orbiterm.");
        }
        let tool = req.get("tool").and_then(Value::as_str).unwrap_or("");
        let args: Map<String, Value> = req.get("args").and_then(Value::as_object).cloned().unwrap_or_default();
        let (ok, text) = dispatch::run(&self.ctx, tool, &args, peer, scope);
        let note = if ok { String::new() } else { text.chars().take(60).collect() };
        audit(&self.ctx.config, tool, args.get("id").and_then(Value::as_str), ok, text.len(), &note);
        if ok { reply(c, &json!({ "ok": true, "text": text })) } else { fail(c, &text) }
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

/// The process that owns the client end of a loopback connection, from the system's TCP table.
#[cfg(windows)]
fn windows_peer_pid(client: std::net::SocketAddr, server: std::net::SocketAddr) -> Option<i32> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL};
    use windows_sys::Win32::Networking::WinSock::AF_INET;
    let std::net::IpAddr::V4(c4) = client.ip() else { return None };
    let mut size: u32 = 0;
    // SAFETY: the first call only asks how big the table is.
    unsafe { GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, AF_INET as u32, TCP_TABLE_OWNER_PID_ALL, 0) };
    for _ in 0..3 {
        let mut buf = vec![0u8; size as usize + 4096];
        size = buf.len() as u32;
        // SAFETY: buf is at least `size` bytes.
        let r = unsafe { GetExtendedTcpTable(buf.as_mut_ptr().cast(), &mut size, 0, AF_INET as u32, TCP_TABLE_OWNER_PID_ALL, 0) };
        if r != 0 {
            continue;
        }
        let count = u32::from_ne_bytes(buf[0..4].try_into().ok()?) as usize;
        let row_size = std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
        for i in 0..count {
            let at = 4 + i * row_size;
            if at + row_size > buf.len() {
                break;
            }
            // SAFETY: the row lies inside buf; the struct is plain data.
            let row: MIB_TCPROW_OWNER_PID = unsafe { std::ptr::read_unaligned(buf.as_ptr().add(at).cast()) };
            let local_port = u16::from_be((row.dwLocalPort & 0xffff) as u16);
            let remote_port = u16::from_be((row.dwRemotePort & 0xffff) as u16);
            if row.dwLocalAddr == u32::from_ne_bytes(c4.octets()) && local_port == client.port() && remote_port == server.port() {
                return Some(row.dwOwningPid as i32);
            }
        }
        return None;
    }
    None
}
