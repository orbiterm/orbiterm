//! The app's live line to the API for friends and messages: one WebSocket the API pushes events into (a message, a friend
//! request, a friend coming online). It opens once this computer is signed in and reopens on its own after a drop, at once
//! when the network comes back. Each event goes, as the API sent it, to whoever listens. Ports Social.swift and the live
//! socket of cloud.js.
//!
//! One thread, from the first opening until the user signs out or the app stops. It waits on the socket and on its waker
//! together, so nothing turns to look whether something changed: at the keyboard it wakes for an event and every 25 s for
//! the ping, away also every 5 s to see the user come back.

use crate::client::{Backoff, Client};
use crate::cloud::{CloudEvent, Host};
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::protocol::WebSocketConfig;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// No input for this long reads as away from the keyboard (Social.awayAfter).
pub const AWAY_AFTER: f64 = 300.0;
/// The API pings every 25 s and this side says whether its user is away at the same pace (and checks the line: a dead
/// connection doesn't fail a ping, it just never answers).
const PING_EVERY: Duration = Duration::from_secs(25);
/// No answer within 10 s counts as dead.
const PONG_WITHIN: Duration = Duration::from_secs(10);
/// How often an away user is looked for (Social.watchInput). At the keyboard the next look is when they could be away.
const LOOK_EVERY: Duration = Duration::from_secs(5);
/// A line that lived this long was a good one: the next try starts over at 2 s. One the API lets go of right after its
/// `hello` keeps the growing wait.
const GOOD_AFTER: Duration = Duration::from_secs(30);
/// The next try while the API doesn't answer the heartbeat either; its answer opens the line at once.
const UNREACHABLE_WAIT: Duration = Duration::from_secs(60);
/// The API's events are a few KB; a frame past this isn't one.
const MAX_MESSAGE: usize = 8 << 20;

struct Ctl {
    /// Bumped to let go of the line there is for a fresh one.
    generation: u64,
    signed_in: bool,
    reachable: bool,
    running: bool,
    /// The line's thread and what wakes it, while there is one.
    waker: Option<Arc<wake::Waker>>,
    away: bool,
    /// Told to the API at once (the computer going to sleep), not at the next look.
    say_away: bool,
    /// Set when the computer goes to sleep, and held after it wakes until input comes after the wake: a wake at night (the
    /// network, Power Nap) is nobody at the keyboard, and the idle time may not count the sleep, so it can read a few minutes.
    asleep: bool,
    woke_at: Option<Instant>,
    /// The line's last `hello`, for a page that loaded again: its modules load their data on it, and the line stays open.
    last_hello: Option<String>,
    backoff: Backoff,
}

impl Ctl {
    fn wake(&self) {
        if let Some(w) = &self.waker {
            w.wake();
        }
    }

    fn wanted(&self) -> bool {
        self.signed_in && self.running
    }
}

struct Inner {
    client: Client,
    host: Arc<dyn Host>,
    events: async_channel::Sender<CloudEvent>,
    on_event: Box<dyn Fn(&Value) + Send + Sync>,
    ctl: Mutex<Ctl>,
}

#[derive(Clone)]
pub struct Live(Arc<Inner>);

impl Live {
    pub fn new(client: Client, host: Arc<dyn Host>, events: async_channel::Sender<CloudEvent>, on_event: Box<dyn Fn(&Value) + Send + Sync>) -> Self {
        Self(Arc::new(Inner {
            client,
            host,
            events,
            on_event,
            ctl: Mutex::new(Ctl {
                generation: 0,
                signed_in: false,
                reachable: false,
                running: false,
                waker: None,
                away: false,
                say_away: false,
                asleep: false,
                woke_at: None,
                last_hello: None,
                backoff: Backoff::doubling(Duration::from_secs(2), Duration::from_secs(60)),
            }),
        }))
    }

    /// Cloud's state changed: keep the line open while signed in and the API answers. Not before there's a name: a token from
    /// the welcome screen (`begin`) reaches no friends or messages yet.
    pub fn sync(&self, signed_in: bool, reachable: bool) {
        let mut c = self.0.ctl.lock();
        let changed = c.signed_in != signed_in || c.reachable != reachable;
        c.signed_in = signed_in;
        c.reachable = reachable;
        if signed_in && reachable {
            self.open_locked(&mut c);
        }
        if changed {
            c.wake();
        }
    }

    /// The network came back or the computer woke up: a line opened before may be dead without anyone noticing (no error
    /// comes until something is sent), so start a fresh one now instead of waiting out a backoff.
    pub fn kick(&self) {
        let mut c = self.0.ctl.lock();
        c.backoff.reset();
        c.generation += 1;
        c.last_hello = None;
        c.wake();
        self.open_locked(&mut c);
    }

    /// The computer is going to sleep: away at once, and until input comes after it wakes.
    pub fn sleeping(&self) {
        let mut c = self.0.ctl.lock();
        c.asleep = true;
        c.woke_at = None;
        c.away = true;
        c.say_away = true;
        c.wake();
    }

    /// The computer woke up for its user: a fresh line (`kick`), still away until input comes.
    pub fn woke(&self) {
        {
            let mut c = self.0.ctl.lock();
            if c.asleep {
                c.woke_at = Some(Instant::now());
            }
        }
        self.kick();
    }

    pub fn last_hello(&self) -> Option<String> {
        self.0.ctl.lock().last_hello.clone()
    }

    /// The line closes and its thread ends: at once when it is open or waiting for its next try, or when the try it is in
    /// the middle of is over (its own time limits).
    pub fn stop(&self) {
        let mut c = self.0.ctl.lock();
        c.running = false;
        c.wake();
    }

    pub fn start(&self) {
        self.0.ctl.lock().running = true;
    }

    fn open_locked(&self, c: &mut Ctl) {
        if !c.wanted() || c.waker.is_some() {
            return;
        }
        let waker = match wake::Waker::new() {
            Ok(w) => Arc::new(w),
            Err(e) => return tracing::warn!("live: cannot make the line's waker: {e}"),
        };
        let (inner, w) = (self.0.clone(), waker.clone());
        match std::thread::Builder::new().name("orbiterm-live".into()).spawn(move || line(&inner, &w)) {
            Ok(_) => c.waker = Some(waker),
            Err(e) => tracing::warn!("live: cannot start the line's thread: {e}"),
        }
    }
}

/// `{"type":"afk","afk":…,"why":…,"idle":…}`; `why` and `idle` only go to the API's log.
pub fn afk_message(away: bool, asleep: bool, idle: f64) -> String {
    let why = if asleep {
        "sleep"
    } else if away {
        "idle"
    } else {
        "input"
    };
    json!({ "type": "afk", "afk": away, "why": why, "idle": idle.max(0.0) as i64 }).to_string()
}

/// A live event as the pages may have it: they run it as code, so only JSON goes on, and a line that isn't JSON (broken, or
/// not the API's) is dropped.
pub fn page_json(text: &str) -> Option<Value> {
    serde_json::from_str::<Value>(text).ok()
}

/// The generation to open a line for, or None when none is wanted any more: the thread's place is free again then, in the
/// same breath, so a `sync` right after starts a new one.
fn next(inner: &Inner) -> Option<u64> {
    let mut c = inner.ctl.lock();
    c.last_hello = None;
    if c.wanted() {
        return Some(c.generation);
    }
    c.waker = None;
    None
}

fn current(inner: &Inner, me: u64) -> bool {
    let c = inner.ctl.lock();
    c.generation == me && c.wanted()
}

/// The line's thread: ticket, connect, read, and again after a wait until the user signs out.
fn line(inner: &Inner, waker: &wake::Waker) {
    while let Some(me) = next(inner) {
        let mut lived = Duration::ZERO;
        match inner.client.live_ticket() {
            Some(_) if !current(inner, me) => {}
            Some(ticket) => match connect(inner, &ticket) {
                Ok(mut socket) => {
                    let opened = Instant::now();
                    run(inner, waker, me, &mut socket);
                    lived = opened.elapsed();
                    // A word of goodbye, if it goes through at once.
                    let _ = socket.close(None);
                    let _ = socket.flush();
                }
                Err(e) => tracing::debug!("live: cannot open the line: {e}"),
            },
            None => tracing::debug!("live: no ticket"),
        }
        wait_for_next(inner, waker, me, lived);
    }
}

/// Again after 2 s, then twice as long each time up to a minute; at once after a `kick`, or when the API answers again.
fn wait_for_next(inner: &Inner, waker: &wake::Waker, me: u64, lived: Duration) {
    let (wait, reachable) = {
        let mut c = inner.ctl.lock();
        if c.generation != me {
            return;
        }
        c.last_hello = None;
        if lived >= GOOD_AFTER {
            c.backoff.reset();
        }
        let wait = c.backoff.wait().unwrap_or(UNREACHABLE_WAIT);
        (if c.reachable { wait } else { UNREACHABLE_WAIT }, c.reachable)
    };
    let deadline = Instant::now() + wait;
    loop {
        {
            let c = inner.ctl.lock();
            if c.generation != me || !c.wanted() || (c.reachable && !reachable) {
                return;
            }
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        waker.wait(None, false, left);
    }
}

pub(crate) type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

pub(crate) fn tcp(socket: &Socket) -> Option<&TcpStream> {
    match socket.get_ref() {
        MaybeTlsStream::Plain(s) => Some(s),
        MaybeTlsStream::Rustls(s) => Some(&s.sock),
        _ => None,
    }
}

fn connect(inner: &Inner, ticket: &str) -> anyhow::Result<Socket> {
    let mut url = inner.client.live_url(ticket);
    // The staging gate's proof of its access key, in the address: a WebSocket may not carry a header.
    if let Some(proof) = inner.client.access().proof(ticket) {
        url.query_pairs_mut().append_pair("ak", &proof);
    }
    open(&inner.client, &url, MAX_MESSAGE)
}

/// A WebSocket to one of the API's addresses; nothing blocks on it once it is open.
pub(crate) fn open(client: &Client, url: &url::Url, max: usize) -> anyhow::Result<Socket> {
    let mut request = url.as_str().into_client_request()?;
    request.headers_mut().insert("user-agent", client.about().user_agent().parse()?);
    for (k, v) in client.gate_headers(url) {
        request.headers_mut().insert(k, v.parse()?);
    }
    let host = url.host_str().ok_or_else(|| anyhow::anyhow!("no host"))?.trim_matches(['[', ']']).to_owned();
    let port = url.port_or_known_default().unwrap_or(443);
    // Every address the name has: with one of them dead (IPv6 on a network that only claims it), the next one answers.
    let mut stream = Err(anyhow::anyhow!("no address"));
    for addr in (host.as_str(), port).to_socket_addrs()?.take(4) {
        match TcpStream::connect_timeout(&addr, Duration::from_secs(6)) {
            Ok(s) => {
                stream = Ok(s);
                break;
            }
            Err(e) => stream = Err(e.into()),
        }
    }
    let stream = stream?;
    stream.set_nodelay(true).ok();
    // The handshake gets as long as a call does; after it nothing blocks on the socket.
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    stream.set_write_timeout(Some(Duration::from_secs(15)))?;
    let config = WebSocketConfig::default().max_message_size(Some(max)).max_frame_size(Some(max));
    let (socket, _) = tungstenite::client_tls_with_config(request, stream, Some(config), None).map_err(|e| anyhow::anyhow!("handshake: {e}"))?;
    tcp(&socket).ok_or_else(|| anyhow::anyhow!("no stream"))?.set_nonblocking(true)?;
    Ok(socket)
}

pub(crate) fn would_block(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted))
}

/// Sent, or waiting in the socket's own buffer for `flush`; false: the line is dead.
pub(crate) fn send(socket: &mut Socket, m: Message) -> bool {
    match socket.send(m) {
        Ok(()) => true,
        Err(e) => would_block(&e),
    }
}

/// Reads the line until it ends, a `kick` or a `stop`; pings every 25 s.
fn run(inner: &Inner, waker: &wake::Waker, me: u64, socket: &mut Socket) {
    let mut next_ping = Instant::now() + PING_EVERY;
    // When the last ping must have been answered by.
    let mut answer_by: Option<Instant> = None;
    // Measured now, not the last word: it may be from before a sleep.
    let Some(mut next_look) = check_away(inner, socket, true) else { return };
    loop {
        // Everything that is there, in turns, so a flood of events never holds back the ping or a stop.
        let mut more = true;
        for _ in 0..64 {
            match socket.read() {
                Ok(Message::Close(_)) => return,
                Ok(m) => {
                    // Whatever comes says the line is alive (the API's pings the library answers by itself).
                    answer_by = None;
                    if let Message::Text(t) = m
                        && let Some(v) = page_json(t.as_str()) {
                            deliver(inner, v);
                        }
                }
                Err(e) if would_block(&e) => {
                    more = false;
                    break;
                }
                Err(e) => return tracing::debug!("live: the line ended: {e}"),
            }
        }
        let say_away = {
            let mut c = inner.ctl.lock();
            if c.generation != me || !c.wanted() {
                return;
            }
            std::mem::take(&mut c.say_away)
        };
        let now = Instant::now();
        let ping = now >= next_ping;
        if say_away || ping || now >= next_look {
            match check_away(inner, socket, say_away || ping) {
                Some(at) => next_look = at,
                None => return,
            }
        }
        if ping {
            next_ping = now + PING_EVERY;
            answer_by = Some(now + PONG_WITHIN);
            if !send(socket, Message::Ping(Vec::new().into())) {
                return;
            }
        }
        if answer_by.is_some_and(|by| now >= by) {
            return tracing::debug!("live: no answer to a ping, the line is dropped");
        }
        let unsent = match socket.flush() {
            Ok(()) => false,
            Err(e) if would_block(&e) => true,
            Err(_) => return,
        };
        if !more {
            let until = answer_by.map_or(next_ping, |by| by.min(next_ping)).min(next_look);
            waker.wait(tcp(socket), unsent, until.saturating_duration_since(Instant::now()));
        }
    }
}

fn deliver(inner: &Inner, v: Value) {
    if v.get("type").and_then(Value::as_str) == Some("hello") {
        inner.ctl.lock().last_hello = Some(v.to_string());
    }
    (inner.on_event)(&v);
    let _ = inner.events.try_send(CloudEvent::Live(v));
}

/// Like Discord's idle: no key, mouse or trackpad input anywhere on this computer for 5 minutes, or asleep. Friends then see
/// "AFK" and can't fire at it; any input brings it back, after a sleep within seconds. Told when it changed, or `always`.
/// The next time to look; None: the line is dead.
fn check_away(inner: &Inner, socket: &mut Socket, always: bool) -> Option<Instant> {
    let idle = inner.host.idle_seconds();
    let (changed, away, asleep) = {
        let mut c = inner.ctl.lock();
        // Input since the wake: less idle than the time since it (2 s left for the wake's own stir).
        if let Some(w) = c.woke_at.filter(|_| c.asleep)
            && idle < w.elapsed().as_secs_f64() - 2.0 {
                c.asleep = false;
            }
        let now_away = c.asleep || idle > AWAY_AFTER;
        let changed = now_away != c.away;
        c.away = now_away;
        (changed, now_away, c.asleep)
    };
    if (always || changed) && !send(socket, Message::text(afk_message(away, asleep, idle))) {
        return None;
    }
    let wait = if away { LOOK_EVERY } else { Duration::from_secs_f64((AWAY_AFTER - idle).clamp(1.0, AWAY_AFTER)) };
    Some(Instant::now() + wait)
}

/// Waits for the socket or for another thread's word, whichever comes first.
pub(crate) mod wake {
    use std::net::TcpStream;
    use std::time::Duration;

    /// As poll counts it, rounded up: a wait that ended a hair before its deadline would turn once more for nothing.
    fn millis(d: Duration) -> i32 {
        i32::try_from(d.as_millis() + 1).unwrap_or(i32::MAX)
    }

    #[cfg(unix)]
    pub struct Waker {
        tx: std::os::unix::net::UnixStream,
        rx: std::os::unix::net::UnixStream,
    }

    #[cfg(unix)]
    impl Waker {
        pub fn new() -> std::io::Result<Self> {
            let (tx, rx) = std::os::unix::net::UnixStream::pair()?;
            tx.set_nonblocking(true)?;
            rx.set_nonblocking(true)?;
            Ok(Self { tx, rx })
        }

        /// Full means a wake is waiting already.
        pub fn wake(&self) {
            use std::io::Write;
            let _ = (&self.tx).write(&[1]);
        }

        pub fn wait(&self, socket: Option<&TcpStream>, write: bool, timeout: Duration) {
            use std::io::Read;
            use std::os::fd::AsRawFd;
            // A descriptor of -1 is left out by poll.
            let mut fds = [
                libc::pollfd { fd: self.rx.as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: socket.map_or(-1, AsRawFd::as_raw_fd), events: libc::POLLIN | if write { libc::POLLOUT } else { 0 }, revents: 0 },
            ];
            // SAFETY: two descriptors open for the length of the call.
            let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, millis(timeout)) };
            if n < 0 && std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                std::thread::sleep(timeout.min(Duration::from_secs(1)));
            }
            if fds[0].revents != 0 {
                let mut buf = [0u8; 64];
                while (&self.rx).read(&mut buf).is_ok_and(|n| n == buf.len()) {}
            }
        }
    }

    /// Windows polls only sockets: one to itself, on this computer's own address.
    #[cfg(windows)]
    pub struct Waker(std::net::UdpSocket);

    #[cfg(windows)]
    impl Waker {
        pub fn new() -> std::io::Result<Self> {
            let s = std::net::UdpSocket::bind(("127.0.0.1", 0))?;
            s.connect(s.local_addr()?)?;
            s.set_nonblocking(true)?;
            Ok(Self(s))
        }

        pub fn wake(&self) {
            let _ = self.0.send(&[1]);
        }

        pub fn wait(&self, socket: Option<&TcpStream>, write: bool, timeout: Duration) {
            use std::os::windows::io::AsRawSocket;
            use windows_sys::Win32::Networking::WinSock::{POLLRDNORM, POLLWRNORM, SOCKET_ERROR, WSAPOLLFD, WSAPoll};
            let mut fds = vec![WSAPOLLFD { fd: self.0.as_raw_socket() as _, events: POLLRDNORM, revents: 0 }];
            if let Some(s) = socket {
                fds.push(WSAPOLLFD { fd: s.as_raw_socket() as _, events: POLLRDNORM | if write { POLLWRNORM } else { 0 }, revents: 0 });
            }
            // SAFETY: the sockets are open for the length of the call.
            if unsafe { WSAPoll(fds.as_mut_ptr(), fds.len() as u32, millis(timeout)) } == SOCKET_ERROR {
                std::thread::sleep(timeout.min(Duration::from_secs(1)));
            }
            if fds[0].revents != 0 {
                let mut buf = [0u8; 8];
                while self.0.recv(&mut buf).is_ok() {}
            }
        }
    }
}
