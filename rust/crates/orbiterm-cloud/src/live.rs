//! The app's live line to the API for friends and messages: one WebSocket the API pushes events into (a message, a friend
//! request, a friend coming online). It opens once this computer is signed in and reopens on its own after a drop, at once
//! when the network comes back. Each event goes, as the API sent it, to whoever listens. Ports Social.swift and the live
//! socket of cloud.js.

use crate::client::{Backoff, Client};
use crate::cloud::{CloudEvent, Host};
use parking_lot::{Condvar, Mutex};
use serde_json::{Value, json};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

/// No input for this long reads as away from the keyboard (Social.awayAfter).
pub const AWAY_AFTER: f64 = 300.0;
/// The API pings every 25 s and this side says whether its user is away at the same pace (and checks the line: a dead
/// connection doesn't fail a ping, it just never answers).
const PING_EVERY: Duration = Duration::from_secs(25);
/// No answer within 10 s counts as dead.
const PONG_WITHIN: Duration = Duration::from_secs(10);
/// How often away is looked at (Social.watchInput's 5 s), which is also how long a read waits.
const LOOK_EVERY: Duration = Duration::from_secs(5);

struct Ctl {
    /// Bumped to forget the line there is: its thread ends within a few seconds and a new one may start.
    generation: u64,
    signed_in: bool,
    reachable: bool,
    running: bool,
    away: bool,
    /// Set when the computer goes to sleep, and held after it wakes until input comes after the wake: a wake at night (the
    /// network, Power Nap) is nobody at the keyboard, and the idle time may not count the sleep, so it can read a few minutes.
    asleep: bool,
    woke_at: Option<Instant>,
    /// The line's last `hello`, for a page that loaded again: its modules load their data on it, and the line stays open.
    last_hello: Option<String>,
    backoff: Backoff,
    /// Told to the line thread when something changed (so a sleeping retry looks again at once).
    outbox: Vec<String>,
}

struct Inner {
    client: Client,
    host: Arc<dyn Host>,
    events: async_channel::Sender<CloudEvent>,
    on_event: Box<dyn Fn(&Value) + Send + Sync>,
    ctl: Mutex<Ctl>,
    changed: Condvar,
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
                away: false,
                asleep: false,
                woke_at: None,
                last_hello: None,
                backoff: Backoff::doubling(Duration::from_secs(2), Duration::from_secs(60)),
                outbox: Vec::new(),
            }),
            changed: Condvar::new(),
        }))
    }

    /// Cloud's state changed: keep the line open while signed in and the API answers. Not before there's a name: a token from
    /// the welcome screen (`begin`) reaches no friends or messages yet.
    pub fn sync(&self, signed_in: bool, reachable: bool) {
        let mut c = self.0.ctl.lock();
        c.signed_in = signed_in;
        c.reachable = reachable;
        if signed_in && reachable {
            self.open_locked(&mut c);
        }
        if !signed_in {
            Self::close_locked(&mut c);
            self.0.changed.notify_all();
        }
    }

    /// The network came back or the computer woke up: a line opened before may be dead without anyone noticing (no error
    /// comes until something is sent), so start a fresh one now instead of waiting out a backoff.
    pub fn kick(&self) {
        let mut c = self.0.ctl.lock();
        c.backoff.reset();
        Self::close_locked(&mut c);
        self.0.changed.notify_all();
        if c.signed_in {
            self.open_locked(&mut c);
        }
    }

    /// The computer is going to sleep: away at once, and until input comes after it wakes.
    pub fn sleeping(&self) {
        let idle = self.0.host.idle_seconds();
        let mut c = self.0.ctl.lock();
        c.asleep = true;
        c.woke_at = None;
        c.away = true;
        let msg = afk_message(true, true, idle);
        c.outbox.push(msg);
        self.0.changed.notify_all();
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

    pub fn stop(&self) {
        let mut c = self.0.ctl.lock();
        c.running = false;
        Self::close_locked(&mut c);
        self.0.changed.notify_all();
    }

    pub fn start(&self) {
        self.0.ctl.lock().running = true;
    }

    fn close_locked(c: &mut Ctl) {
        c.generation += 1;
        c.last_hello = None;
    }

    fn open_locked(&self, c: &mut Ctl) {
        if !c.running || !c.signed_in {
            return;
        }
        // A line thread of this generation lives already: it is the one that was opened for it.
        if c.outbox.first().is_some_and(|m| m == "\0open") {
            return;
        }
        let me = c.generation;
        // One thread per generation; `kick` and `close` bump the number and the old one ends on its own.
        let inner = self.0.clone();
        let spawned = std::thread::Builder::new().name("orbiterm-live".into()).spawn(move || line(inner, me));
        if let Err(e) = spawned {
            tracing::warn!("live: cannot start the line's thread: {e}");
        }
        // Remember that a thread was started for this generation so a second `sync` doesn't start another.
        c.generation += 0;
        c.outbox.retain(|m| m != "\0open");
        c.outbox.insert(0, "\0open".into());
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
    json!({ "type": "afk", "afk": away, "why": why, "idle": idle.max(0.0).round() as i64 }).to_string()
}

/// A live event as the pages may have it: they run it as code, so only JSON goes on, and a line that isn't JSON (broken, or
/// not the API's) is dropped.
pub fn page_json(text: &str) -> Option<Value> {
    serde_json::from_str::<Value>(text).ok()
}

fn current(inner: &Inner, me: u64) -> bool {
    let c = inner.ctl.lock();
    c.generation == me && c.signed_in && c.running
}

/// The line's thread: ticket, connect, read, and again after a wait until its generation is past or the user signs out.
fn line(inner: Arc<Inner>, me: u64) {
    loop {
        if !current(&inner, me) {
            break;
        }
        match inner.client.live_ticket() {
            Some(ticket) => match connect(&inner, &ticket) {
                Ok(mut socket) => {
                    run(&inner, me, &mut socket);
                    let _ = socket.close(None);
                    let _ = socket.flush();
                }
                Err(e) => tracing::debug!("live: cannot open the line: {e}"),
            },
            None => tracing::debug!("live: no ticket"),
        }
        if !current(&inner, me) {
            break;
        }
        // Again after 2 s, then twice as long each time up to a minute; an event coming through starts over at 2 s.
        let wait = {
            let mut c = inner.ctl.lock();
            c.last_hello = None;
            c.backoff.wait().unwrap_or(Duration::from_secs(60))
        };
        let mut c = inner.ctl.lock();
        let deadline = Instant::now() + wait;
        while c.generation == me && c.signed_in && c.running && Instant::now() < deadline {
            inner.changed.wait_until(&mut c, deadline);
        }
    }
    // Let a later `sync` start a fresh thread.
    let mut c = inner.ctl.lock();
    if c.generation == me {
        c.outbox.retain(|m| m != "\0open");
    }
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

fn connect(inner: &Inner, ticket: &str) -> anyhow::Result<Socket> {
    let url = inner.client.live_url(ticket);
    // The staging gate's proof of its access key, in the address: a WebSocket may not carry a header.
    let mut url = url;
    if let Some(proof) = inner.client.access().proof(ticket) {
        url.query_pairs_mut().append_pair("ak", &proof);
    }
    let mut request = url.as_str().into_client_request()?;
    for (k, v) in inner.client.gate_headers(&url) {
        request.headers_mut().insert(k, v.parse()?);
    }
    let host = url.host_str().ok_or_else(|| anyhow::anyhow!("no host"))?.to_owned();
    let port = url.port_or_known_default().unwrap_or(443);
    let addr = (host.as_str(), port).to_socket_addrs()?.next().ok_or_else(|| anyhow::anyhow!("no address"))?;
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(10))?;
    stream.set_nodelay(true).ok();
    // The handshake gets as long as a call does; the reads that follow wait only as long as the away check does.
    stream.set_read_timeout(Some(Duration::from_secs(15)))?;
    stream.set_write_timeout(Some(Duration::from_secs(15)))?;
    let (mut socket, _) = tungstenite::client_tls(request, stream).map_err(|e| anyhow::anyhow!("handshake: {e}"))?;
    set_read_timeout(&mut socket, LOOK_EVERY);
    Ok(socket)
}

fn set_read_timeout(socket: &mut Socket, d: Duration) {
    match socket.get_mut() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_read_timeout(Some(d));
        }
        MaybeTlsStream::Rustls(s) => {
            let _ = s.sock.set_read_timeout(Some(d));
        }
        _ => {}
    }
}

/// Reads the line until it ends, looking at away every few seconds and pinging every 25.
fn run(inner: &Inner, me: u64, socket: &mut Socket) {
    let mut last_look = Instant::now();
    let mut last_ping = Instant::now();
    // When something was last heard, and when a ping was sent that wants an answer.
    let mut heard = Instant::now();
    let mut ping_sent: Option<Instant> = None;
    // Measured now, not the last word: it may be from before a sleep.
    check_away(inner, socket, true);
    loop {
        if !current(inner, me) {
            return;
        }
        match socket.read() {
            Ok(Message::Text(t)) => {
                heard = Instant::now();
                ping_sent = None;
                inner.ctl.lock().backoff.reset();
                if let Some(v) = page_json(t.as_str()) {
                    deliver(inner, v);
                }
            }
            Ok(Message::Close(_)) => return,
            Ok(_) => {
                // A pong, the API's ping (answered by the library) or anything else: the line is alive.
                heard = Instant::now();
                ping_sent = None;
            }
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return,
        }
        // What was queued for the line (the computer going to sleep).
        let queued: Vec<String> = {
            let mut c = inner.ctl.lock();
            let (mut keep, mut send) = (Vec::new(), Vec::new());
            for m in c.outbox.drain(..) {
                if m.starts_with('\0') { keep.push(m) } else { send.push(m) }
            }
            c.outbox = keep;
            send
        };
        for m in queued {
            if socket.send(Message::text(m)).is_err() {
                return;
            }
        }
        let now = Instant::now();
        if now.duration_since(last_look) >= LOOK_EVERY {
            last_look = now;
            check_away(inner, socket, false);
        }
        if now.duration_since(last_ping) >= PING_EVERY {
            last_ping = now;
            tell_away(inner, socket, inner.host.idle_seconds());
            if socket.send(Message::Ping(Vec::new().into())).is_err() {
                return;
            }
            ping_sent = Some(now);
        }
        if let Some(sent) = ping_sent
            && now.duration_since(sent) >= PONG_WITHIN && heard < sent {
                tracing::debug!("live: no answer to a ping, the line is dropped");
                return;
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
/// "AFK" and can't fire at it; any input brings it back, after a sleep within seconds.
fn check_away(inner: &Inner, socket: &mut Socket, always: bool) {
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
    if always || changed {
        let _ = socket.send(Message::text(afk_message(away, asleep, idle)));
    }
}

fn tell_away(inner: &Inner, socket: &mut Socket, idle: f64) {
    let (away, asleep) = {
        let c = inner.ctl.lock();
        (c.away, c.asleep)
    };
    let _ = socket.send(Message::text(afk_message(away, asleep, idle)));
}
