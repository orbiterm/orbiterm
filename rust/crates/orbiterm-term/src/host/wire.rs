//! The line protocol between the app and its session host. Every message is one line of JSON; one that carries bytes (what
//! a terminal prints, what is typed into it) names their count in `n` and the bytes follow the line as they are, so no
//! output is ever escaped, decoded or cut in the middle of a character. The first message is `hello`: it carries the
//! protocol version, and an app that doesn't speak the host's version leaves it alone.

use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Read, Write};

/// Bumped when a message changes in a way an older side would misread.
pub const PROTOCOL: u32 = 1;

/// The longest header line and the biggest payload a side accepts: a peer that sends more is let go.
const MAX_LINE: u64 = 1 << 20;
const MAX_PAYLOAD: usize = 64 << 20;

/// From the app. `rid`: the answer carries it back.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Request {
    Hello { rid: Option<u64> },
    List { rid: Option<u64> },
    Spawn {
        rid: Option<u64>,
        /// The app's own, never used before: the session keeps it for good, whatever it is named later.
        id: String,
        name: String,
        program: String,
        args: Vec<String>,
        cwd: String,
        env: Vec<(String, String)>,
        cols: u16,
        rows: u16,
        /// Whatever the app wants back with the list (what to start again, in its own words).
        meta: String,
    },
    /// Takes the session's output from now on, after a replay of the end of what it printed.
    Attach { rid: Option<u64>, id: String },
    /// Typed or pasted bytes follow.
    Input { id: String, n: usize },
    Resize { id: String, cols: u16, rows: u16 },
    /// Ended at once, with everything in it.
    Kill { id: String },
    /// A hangup first, as closing a terminal window is, and what is still there three seconds on is ended.
    End { id: String },
    /// A tab moved into a split is named for its new kind.
    Rename { id: String, name: String },
    /// With it on, the sessions end with this app when it goes without leaving (End Task, a crash). No answer.
    Policy { end_on_drop: bool },
    /// This app is about to go and its sessions stay: none of them is its own from here on.
    Leave { rid: Option<u64> },
    #[serde(other)]
    Unknown,
}

/// From the host.
#[derive(Serialize, Deserialize, Debug)]
#[serde(tag = "t", rename_all = "lowercase")]
pub enum Response {
    Hello { rid: Option<u64>, v: u32, pid: u32 },
    Spawned { rid: Option<u64>, id: String, pid: u32 },
    Ok { rid: Option<u64> },
    Error { rid: Option<u64>, id: Option<String>, message: String },
    List { rid: Option<u64>, sessions: Vec<Info> },
    /// The end of what the session printed, for a window that comes later; `n` bytes follow.
    Replay { rid: Option<u64>, id: String, pid: u32, n: usize },
    Data { id: String, n: usize },
    Exit { id: String, code: Option<u32> },
    #[serde(other)]
    Unknown,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Info {
    pub id: String,
    pub name: String,
    /// An app that is connected has it.
    pub taken: bool,
    pub pid: u32,
    pub meta: String,
    /// Milliseconds since 1970.
    pub started: u64,
    pub cols: u16,
    pub rows: u16,
}

/// A message and the bytes that follow it.
pub trait Framed {
    fn payload(&self) -> usize;
}

impl Framed for Request {
    fn payload(&self) -> usize {
        if let Request::Input { n, .. } = self { *n } else { 0 }
    }
}

impl Framed for Response {
    fn payload(&self) -> usize {
        match self {
            Response::Replay { n, .. } | Response::Data { n, .. } => *n,
            _ => 0,
        }
    }
}

/// The bytes to write for one message: its line, then its payload.
pub fn encode<T: Serialize>(head: &T, payload: &[u8]) -> Vec<u8> {
    let mut line = serde_json::to_vec(head).unwrap_or_default();
    line.push(b'\n');
    line.extend_from_slice(payload);
    line
}

/// The next message and its bytes. None at the end of the line; an error for something that can't be followed.
pub fn read<T: for<'a> Deserialize<'a> + Framed, R: BufRead>(from: &mut R) -> io::Result<Option<(T, Vec<u8>)>> {
    loop {
        let mut line = Vec::new();
        let n = from.by_ref().take(MAX_LINE + 1).read_until(b'\n', &mut line)?;
        if n == 0 {
            return Ok(None);
        }
        if line.last() != Some(&b'\n') {
            return if n as u64 > MAX_LINE { Err(io::Error::new(io::ErrorKind::InvalidData, "a line too long")) } else { Ok(None) };
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let head: T = serde_json::from_slice(&line).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let n = head.payload();
        if n > MAX_PAYLOAD {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "a payload too big"));
        }
        let mut bytes = vec![0u8; n];
        from.read_exact(&mut bytes)?;
        return Ok(Some((head, bytes)));
    }
}

pub fn write_all<W: Write>(to: &mut W, bytes: &[u8]) -> io::Result<()> {
    to.write_all(bytes)?;
    to.flush()
}
