//! The socket of one shared note: bytes both ways, on a thread of its own that sleeps until there is something to do. What the
//! bytes mean is `orbiterm_notes::line`'s.

use crate::client::Client;
use crate::live::{self, wake::Waker};
use anyhow::Result;
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tungstenite::Message;
use url::Url;

/// A note's whole history in one message, at the most.
const MAX_MESSAGE: usize = 64 << 20;
/// The API pings; when nothing at all came for this long the line is dead.
const SILENCE: Duration = Duration::from_secs(70);
const PING_EVERY: Duration = Duration::from_secs(25);

#[derive(Debug)]
pub enum Said {
    Open,
    Binary(Vec<u8>),
    Text(String),
    /// With the close code; 0 when there was none.
    Closed(u16),
}

struct Shared {
    waker: Waker,
    out: Mutex<(Vec<Vec<u8>>, bool)>,
}

/// Dropped, the socket closes.
pub struct NoteSocket(Arc<Shared>);

impl NoteSocket {
    /// Returns at once; `on` hears from the socket's thread, and answers false when nobody listens any more.
    pub fn open(client: Client, url: Url, on: impl Fn(Said) -> bool + Send + 'static) -> Result<NoteSocket> {
        let shared = Arc::new(Shared { waker: Waker::new()?, out: Mutex::default() });
        let mine = shared.clone();
        std::thread::Builder::new().name("orbiterm-note".into()).spawn(move || {
            let code = match live::open(&client, &url, MAX_MESSAGE) {
                Ok(socket) if on(Said::Open) => run(&mine, socket, &on),
                Ok(_) => return,
                Err(e) => {
                    tracing::debug!("note: cannot open the line: {e}");
                    0
                }
            };
            on(Said::Closed(code));
        })?;
        Ok(NoteSocket(shared))
    }

    pub fn send(&self, bytes: Vec<u8>) {
        self.0.out.lock().0.push(bytes);
        self.0.waker.wake();
    }

    pub fn close(&self) {
        self.0.out.lock().1 = true;
        self.0.waker.wake();
    }
}

impl Drop for NoteSocket {
    fn drop(&mut self) {
        self.close();
    }
}

fn run(shared: &Shared, mut socket: live::Socket, on: &impl Fn(Said) -> bool) -> u16 {
    let mut heard = Instant::now();
    let mut next_ping = heard + PING_EVERY;
    loop {
        let mut more = true;
        for _ in 0..64 {
            match socket.read() {
                Ok(m) => {
                    heard = Instant::now();
                    let listens = match m {
                        Message::Binary(b) => on(Said::Binary(b.to_vec())),
                        Message::Text(t) => on(Said::Text(t.as_str().to_owned())),
                        Message::Close(f) => {
                            let _ = socket.flush();
                            return f.map_or(0, |f| f.code.into());
                        }
                        _ => true,
                    };
                    if !listens {
                        return end(&mut socket);
                    }
                }
                Err(e) if live::would_block(&e) => {
                    more = false;
                    break;
                }
                Err(_) => return 0,
            }
        }
        let (out, close) = {
            let mut o = shared.out.lock();
            (std::mem::take(&mut o.0), o.1)
        };
        for bytes in out {
            if !live::send(&mut socket, Message::binary(bytes)) {
                return 0;
            }
        }
        if close {
            return end(&mut socket);
        }
        let now = Instant::now();
        if now >= heard + SILENCE {
            return 0;
        }
        if now >= next_ping {
            next_ping = now + PING_EVERY;
            if !live::send(&mut socket, Message::Ping(Vec::new().into())) {
                return 0;
            }
        }
        let unsent = match socket.flush() {
            Ok(()) => false,
            Err(e) if live::would_block(&e) => true,
            Err(_) => return 0,
        };
        if !more {
            shared.waker.wait(live::tcp(&socket), unsent, next_ping.saturating_duration_since(Instant::now()));
        }
    }
}

fn end(socket: &mut live::Socket) -> u16 {
    // What was written last still goes out: up to two seconds of it.
    if let Some(tcp) = live::tcp(socket) {
        tcp.set_nonblocking(false).ok();
        tcp.set_write_timeout(Some(Duration::from_secs(2))).ok();
    }
    let _ = socket.close(None);
    let _ = socket.flush();
    1000
}
