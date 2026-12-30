//! Discord's Rich Presence: how many chats run, how many are at work or wait, and the AI tools at work, on the user's Discord
//! profile; never a prompt, code or a file's name. It talks to the Discord app of this computer over its local socket (a named
//! pipe on Windows): an op and a length (little-endian u32 each), then that much JSON.

use crate::hub::{Hub, HubEvent};
use crate::ui::online::{Online, OnlineEvent};
use gpui::*;
use orbiterm_base::{paths, prefs, t, tp};
use orbiterm_engine::view::SessionBrief;
use orbiterm_ui_settings::{self as settings, Changed};
use serde_json::{Value, json};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

/// The Discord application whose name shows after "Playing"; the pictures are its assets.
const CLIENT_ID: &str = "1569329758775414905";
/// Without Discord it is looked for again this often; with it, this often whether it is still there.
const AGAIN: Duration = Duration::from_secs(15);
/// Discord takes five updates in twenty seconds.
const APART: Duration = Duration::from_secs(4);

enum Say {
    On(bool),
    Show(String),
}

/// Whether Discord is there and shows it.
static CONNECTED: AtomicBool = AtomicBool::new(false);

pub fn connected() -> bool {
    CONNECTED.load(Ordering::Relaxed)
}

struct Discord {
    thread: Sender<Say>,
    /// What was handed over last.
    shown: String,
    since: i64,
}
impl Global for Discord {}

pub fn init(cx: &mut App) {
    let (thread, said) = channel();
    let (moved, news) = async_channel::unbounded();
    let run = move || {
        run(&said, |on| {
            CONNECTED.store(on, Ordering::Relaxed);
            let _ = moved.send_blocking(());
        })
    };
    if std::thread::Builder::new().name("discord".into()).spawn(run).is_err() {
        return;
    }
    cx.set_global(Discord { thread, shown: String::new(), since: chrono::Utc::now().timestamp() });
    cx.spawn(async move |cx| {
        while news.recv().await.is_ok() {
            cx.update(|cx| {
                cx.global_mut::<Discord>().shown.clear();
                show(cx);
                settings::redraw(cx);
            });
        }
    })
    .detach();
    let hub = Hub::global(cx);
    cx.subscribe(&hub, |_, event: &HubEvent, cx| {
        if matches!(event, HubEvent::State) {
            show(cx);
        }
    })
    .detach();
    if let Some(online) = Online::global(cx) {
        cx.subscribe(&online, |_, event: &OnlineEvent, cx| {
            if matches!(event, OnlineEvent::State) {
                turn(cx);
                show(cx);
            }
        })
        .detach();
    }
    let bus = settings::bus(cx);
    cx.subscribe(&bus, |_, what: &Changed, cx| {
        if let Changed::Pref("discordPresence" | "discordPresenceProject" | "discordPresenceActive") = what {
            turn(cx);
            show(cx);
        }
    })
    .detach();
    turn(cx);
}

/// The installed app runs beside this one and says it already.
fn wanted(cx: &App) -> bool {
    prefs::bool("discordPresence", true) && !Online::global(cx).is_some_and(|o| o.read(cx).state.beside)
}

fn turn(cx: &App) {
    let _ = cx.global::<Discord>().thread.send(Say::On(wanted(cx)));
}

fn show(cx: &mut App) {
    let d = cx.global::<Discord>();
    if !connected() {
        return;
    }
    let now = activity(d.since, cx).to_string();
    let d = cx.global_mut::<Discord>();
    if now != d.shown {
        d.shown.clone_from(&now);
        let _ = d.thread.send(Say::Show(now));
    }
}

// ---------- what shows ----------

/// Claude's chats are Claude Code; the others carry their tool's name.
fn tool(b: &SessionBrief) -> &str {
    if b.id.starts_with("ai:") { &b.name } else { "Claude Code" }
}

/// The picture of a tool.
fn asset(tool: &str) -> Option<&'static str> {
    Some(match tool.to_lowercase().as_str() {
        "claude code" | "claude" => "claude",
        "codex" => "codex",
        "gemini" => "gemini",
        "antigravity" => "antigravity",
        "cursor" => "cursor",
        _ => return None,
    })
}

/// A folder's name, not the home folder's or the disk's.
fn project(cwd: &str) -> Option<String> {
    let path = Path::new(cwd);
    if cwd.is_empty() || path == paths::home() {
        return None;
    }
    path.file_name().map(|n| n.to_string_lossy().into_owned())
}

/// Discord takes 2 to 128 characters a line.
fn fit(s: String) -> String {
    match s.chars().count() {
        n if n > 128 => s.chars().take(127).chain(['…']).collect(),
        0 | 1 => format!("{s} "),
        _ => s,
    }
}

fn duration(seconds: i64) -> String {
    let (h, m) = ((seconds / 3600).to_string(), (seconds % 3600 / 60).to_string());
    if h == "0" { tp("discord.duration.m", &[("m", &m)]) } else { tp("discord.duration.hm", &[("h", &h), ("m", &m)]) }
}

fn activity(since: i64, cx: &App) -> Value {
    let count = |key: &str, n: usize| tp(key, &[("count", &n.to_string())]);
    let live: Vec<&SessionBrief> = Hub::global(cx).read(cx).chats.briefs.values().filter(|b| b.live).collect();
    let busy: Vec<&SessionBrief> = live.iter().copied().filter(|b| b.status == "busy").collect();
    let waiting = live.iter().filter(|b| b.status == "waiting").count();
    let mut tools: Vec<&str> = busy.iter().map(|b| tool(b)).collect();
    tools.sort_unstable();
    tools.dedup();
    let details = if !tools.is_empty() {
        tp("discord.working", &[("tools", &tools.join(", "))])
    } else {
        t(if live.is_empty() { "discord.idle" } else { "discord.between" })
    };
    let mut parts = vec![if live.is_empty() { t("discord.sessions.none") } else { count("discord.sessions", live.len()) }];
    if !busy.is_empty() && live.len() > 1 {
        parts.push(count("discord.atWork", busy.len()));
    }
    if waiting > 0 {
        parts.push(count("discord.waiting", waiting));
    }
    // The chats at work, else all, the latest first: the first one's project and tool lead.
    let mut pool = if busy.is_empty() { live } else { busy };
    pool.sort_by(|a, b| b.status_since.total_cmp(&a.status_since));
    let mut projects: Vec<String> = Vec::new();
    if prefs::bool("discordPresenceProject", false) {
        for p in pool.iter().filter_map(|b| project(&b.cwd)) {
            if !projects.contains(&p) {
                projects.push(p);
            }
        }
    }
    if let Some(first) = projects.first() {
        parts.insert(0, if projects.len() > 1 { format!("{first} +{}", projects.len() - 1) } else { first.clone() });
    }
    let xp = Online::global(cx).and_then(|o| o.read(cx).state.xp.clone());
    if let Some(today) = xp.as_ref().map(|x| x.today).filter(|s| *s >= 60 && prefs::bool("discordPresenceActive", true)) {
        parts.push(tp("discord.today", &[("duration", &duration(today))]));
    }
    let level = xp.map_or_else(|| "Orbiterm".to_owned(), |x| tp("discord.level", &[("level", &x.level.to_string()), ("rank", &x.rank)]));
    let mut assets = json!({"large_image": "logo", "large_text": level});
    if let Some((name, picture)) = pool.first().and_then(|b| Some((tool(b), asset(tool(b))?))) {
        let all = if projects.len() > 1 { format!(" · {}", projects.join(", ")) } else { String::new() };
        assets["small_image"] = picture.into();
        assets["small_text"] = fit(format!("{name}{all}")).into();
    }
    json!({"details": fit(details), "state": fit(parts.join(" · ")), "timestamps": {"start": since}, "assets": assets, "instance": false})
}

// ---------- the socket ----------

/// An installed app beside a trial shows it, whichever server each of them talks to (`beside` is only told of the same one).
fn said_already() -> bool {
    crate::TRIAL && [false, true].into_iter().any(orbiterm_cloud::takeover::old_app_running)
}

/// The thread: it holds the line to Discord while the presence is on.
fn run(said: &Receiver<Say>, tell: impl Fn(bool)) {
    let (mut on, mut next) = (false, None);
    let hear = |say: Say, on: &mut bool, next: &mut Option<String>| match say {
        Say::On(v) => *on = v,
        Say::Show(a) => *next = Some(a),
    };
    loop {
        if !on {
            let Ok(say) = said.recv() else { return };
            hear(say, &mut on, &mut next);
            continue;
        }
        if let Some(mut line) = (!said_already()).then(Line::open).flatten() {
            next = None;
            tell(true);
            let mut last: Option<Instant> = None;
            while on && line.look().is_ok() && !said_already() {
                let wait = if next.is_some() { last.map_or(Duration::ZERO, |l| APART.saturating_sub(l.elapsed())) } else { AGAIN };
                if wait.is_zero() {
                    let shown: Value = next.take().and_then(|a| serde_json::from_str(&a).ok()).unwrap_or_default();
                    let args = json!({"pid": std::process::id(), "activity": shown});
                    if line.write(1, &json!({"cmd": "SET_ACTIVITY", "nonce": uuid::Uuid::new_v4().to_string(), "args": args})).is_err() {
                        break;
                    }
                    last = Some(Instant::now());
                    continue;
                }
                match said.recv_timeout(wait) {
                    Ok(say) => hear(say, &mut on, &mut next),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
            tell(false);
        }
        if on {
            match said.recv_timeout(AGAIN) {
                Ok(say) => hear(say, &mut on, &mut next),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

struct Line {
    pipe: system::Pipe,
    inbox: Vec<u8>,
}

impl Line {
    /// The first of Discord's ten sockets that answers.
    fn open() -> Option<Line> {
        (0..10).find_map(|n| {
            let mut line = Line { pipe: system::open(n)?, inbox: Vec::new() };
            line.write(0, &json!({"v": 1, "client_id": CLIENT_ID})).ok()?;
            for _ in 0..50 {
                std::thread::sleep(Duration::from_millis(100));
                if line.look().ok()? {
                    return Some(line);
                }
            }
            None
        })
    }

    fn write(&mut self, op: u32, body: &Value) -> std::io::Result<()> {
        let body = body.to_string();
        let mut frame = Vec::with_capacity(8 + body.len());
        frame.extend(op.to_le_bytes());
        frame.extend((body.len() as u32).to_le_bytes());
        frame.extend(body.as_bytes());
        system::write(&mut self.pipe, &frame)
    }

    /// Reads what Discord sent, without waiting. Whether it said it is ready; an error: it is gone.
    fn look(&mut self) -> std::io::Result<bool> {
        system::read(&mut self.pipe, &mut self.inbox)?;
        let mut ready = false;
        while let Some((op, len)) = self.inbox.first_chunk::<8>().map(|h| (u32::from_le_bytes([h[0], h[1], h[2], h[3]]), u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize)) {
            if len >= 1 << 20 {
                return Err(std::io::ErrorKind::InvalidData.into());
            }
            if self.inbox.len() < 8 + len {
                break;
            }
            let body: Value = serde_json::from_slice(&self.inbox[8..8 + len]).unwrap_or_default();
            self.inbox.drain(..8 + len);
            match op {
                1 if body["evt"] == "READY" => ready = true,
                1 if body["evt"] == "ERROR" => tracing::warn!("discord: {}", body["data"]),
                2 => return Err(std::io::ErrorKind::ConnectionAborted.into()),
                3 => self.write(4, &body)?,
                _ => {}
            }
        }
        Ok(ready)
    }
}

#[cfg(unix)]
mod system {
    use super::*;
    use std::io::{Error, ErrorKind, Read, Write};
    use std::os::unix::net::UnixStream;

    pub type Pipe = UnixStream;

    pub fn open(n: usize) -> Option<Pipe> {
        let mut dirs = vec![std::env::temp_dir().to_string_lossy().trim_end_matches('/').to_owned(), "/tmp".into()];
        dirs.dedup();
        dirs.iter().find_map(|d| UnixStream::connect(format!("{d}/discord-ipc-{n}")).ok())
    }

    pub fn write(pipe: &mut Pipe, bytes: &[u8]) -> std::io::Result<()> {
        pipe.set_nonblocking(false)?;
        pipe.set_write_timeout(Some(Duration::from_secs(5)))?;
        pipe.write_all(bytes)
    }

    pub fn read(pipe: &mut Pipe, into: &mut Vec<u8>) -> std::io::Result<()> {
        pipe.set_nonblocking(true)?;
        let mut chunk = [0; 4096];
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => return Err(Error::from(ErrorKind::UnexpectedEof)),
                Ok(n) => into.extend(&chunk[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use std::fs::{File, OpenOptions};
    use std::io::{Error, Read, Write};
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::Pipes::PeekNamedPipe;

    pub type Pipe = File;

    pub fn open(n: usize) -> Option<Pipe> {
        OpenOptions::new().read(true).write(true).open(format!(r"\\?\pipe\discord-ipc-{n}")).ok()
    }

    pub fn write(pipe: &mut Pipe, bytes: &[u8]) -> std::io::Result<()> {
        pipe.write_all(bytes)
    }

    /// Only what is there already: a read that waited would hold up every write on this handle.
    pub fn read(pipe: &mut Pipe, into: &mut Vec<u8>) -> std::io::Result<()> {
        loop {
            let mut there = 0;
            // SAFETY: the handle is open for as long as `pipe` lives, and only the count is written.
            let ok = unsafe { PeekNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut there, std::ptr::null_mut()) };
            if ok == 0 {
                return Err(Error::last_os_error());
            }
            if there == 0 {
                return Ok(());
            }
            let at = into.len();
            into.resize(at + there as usize, 0);
            pipe.read_exact(&mut into[at..])?;
        }
    }
}
