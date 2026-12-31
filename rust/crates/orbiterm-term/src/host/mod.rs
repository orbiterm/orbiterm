//! The Windows session host: terminals that go on while the app is closed, restarting or updating, as `screen` keeps them on
//! the Mac. It is the app's own exe started with `--session-host <name>` (from a copy outside the app's folder, so an update
//! can replace the app while it runs), listening on a named pipe only this user can open; `Session` talks to it there
//! instead of owning a pty. The protocol (`wire`), the replay ring (`ring`), the server (`server`) and the app's line (`link`)
//! are plain Rust that builds on the Mac too; only the pipe, the job and the placing of the exe (`windows`) are Windows'.
//!
//! One host per build kind (`orbiterm_model::session::prefix()`, given to `warm_up`) and user: the Electron app's host, the
//! trial's and the release's never meet, and an app run as administrator has one of its own. Without a host (it cannot
//! start, `ORBITERM_NO_HOST` is set) sessions run in the app itself, and that is logged.

pub mod link;
pub mod pty;
pub mod ring;
pub mod server;
pub mod wire;
#[cfg(windows)]
mod windows;

pub use link::{Events, Link, Pump};
pub use server::{Backend, Conn, Host, Listener, Options};
pub use wire::{Info, PROTOCOL};

use crate::session::Launch;
use parking_lot::{Condvar, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// The line to the host.
enum Line {
    /// Nobody wants one: sessions run in the app.
    Unasked,
    Opening,
    /// None: there is no host to be had.
    Tried(Option<Arc<Link>>),
}

static LINE: Mutex<Line> = Mutex::new(Line::Unasked);
static OPENED: Condvar = Condvar::new();
/// The build kind (`atlr`): what the pipe's name says. Set once by `warm_up`.
static KIND: OnceLock<String> = OnceLock::new();
static END_ON_DROP: AtomicBool = AtomicBool::new(false);
/// The app let go of the host on purpose (a quit): what the line's end then says is not news to anyone.
static DETACHED: AtomicBool = AtomicBool::new(false);

/// The host's folder and the start of its pipe's name. The real app and the trial beside it have one each: uninstalling one ends
/// only its own terminals.
#[cfg(windows)]
const OWN: &str = if option_env!("ORBITERM_RELEASE").is_some() { "orbiterm-host" } else { "orbiterm-rust-host" };

/// How long a terminal being opened waits for a host that is still starting; it runs in the app after that.
const SOON: Duration = Duration::from_secs(3);
/// How long the restore waits for it: the terminals it brings back are in there.
const PATIENT: Duration = Duration::from_secs(30);

/// Starts finding (or starting) the host in the background, so the first terminal doesn't wait for it. `prefix`:
/// `orbiterm_model::session::prefix()`. Call it once at the start, before the first `Session::start`. Only Windows has a
/// host: nothing happens elsewhere.
pub fn warm_up(prefix: &str) {
    if cfg!(not(windows)) || KIND.set(prefix.trim_end_matches('-').to_owned()).is_err() {
        return;
    }
    if std::env::var_os("ORBITERM_NO_HOST").is_some() {
        return tracing::info!("ORBITERM_NO_HOST is set: terminals run in the app itself");
    }
    open_line(&mut LINE.lock());
}

fn open_line(line: &mut Line) {
    *line = Line::Opening;
    let opening = std::thread::Builder::new().name("session host".into()).spawn(|| {
        let link = KIND.get().ok_or_else(|| anyhow::anyhow!("no build kind")).and_then(|kind| open(kind));
        match &link {
            Ok(link) => tracing::info!("session host {} found: terminals go on without the app", link.host_pid()),
            Err(e) => tracing::warn!("no session host, terminals run in the app itself and end with it: {e:#}"),
        }
        set_line(link.ok());
    });
    if let Err(e) = opening {
        tracing::warn!("no session host, terminals run in the app itself and end with it: {e}");
        *line = Line::Tried(None);
    }
}

fn set_line(link: Option<Arc<Link>>) {
    *LINE.lock() = Line::Tried(link.clone());
    OPENED.notify_all();
    // Read after the line is there: `set_end_on_drop` tells it otherwise.
    if let Some(link) = link.filter(|_| END_ON_DROP.load(Ordering::SeqCst)) {
        link.send(wire::Request::Policy { end_on_drop: true });
    }
}

/// The line to the host for a terminal that starts now. One that went away took its terminals with it: another is started.
pub fn link() -> Option<Arc<Link>> {
    link_within(SOON)
}

fn link_within(limit: Duration) -> Option<Arc<Link>> {
    let until = Instant::now() + limit;
    let mut line = LINE.lock();
    loop {
        match &*line {
            Line::Unasked | Line::Tried(None) => return None,
            Line::Tried(Some(link)) if !link.closed() => return Some(link.clone()),
            Line::Tried(Some(_)) => {
                if DETACHED.load(Ordering::SeqCst) || KIND.get().is_none() {
                    return None;
                }
                tracing::warn!("the session host went away, and its terminals with it: starting another");
                open_line(&mut line);
            }
            Line::Opening => {
                if OPENED.wait_until(&mut line, until).timed_out() {
                    tracing::warn!("the session host is not there yet: a terminal starts in the app itself");
                    return None;
                }
            }
        }
    }
}

/// The line as it is now, without waiting for one.
fn current() -> Option<Arc<Link>> {
    match &*LINE.lock() {
        Line::Tried(Some(link)) if !link.closed() => Some(link.clone()),
        _ => None,
    }
}

#[cfg(windows)]
fn open(kind: &str) -> anyhow::Result<Arc<Link>> {
    let name = pipe_name(kind)?;
    // One that is there may be on its way out (nothing to do for a while): then it is started again.
    if let Ok(link) = windows::connect(&name).map_err(Into::into).and_then(Link::open) {
        return Ok(link);
    }
    windows::start_host(&windows::placed_exe()?, &name)?;
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        std::thread::sleep(Duration::from_millis(50));
        match windows::connect(&name).map_err(anyhow::Error::from).and_then(Link::open) {
            Ok(link) => return Ok(link),
            Err(e) if Instant::now() > until => return Err(e.context("the session host did not start")),
            Err(_) => {}
        }
    }
}

#[cfg(not(windows))]
fn open(_: &str) -> anyhow::Result<Arc<Link>> {
    anyhow::bail!("only Windows has a session host")
}

/// The pipe of this user's host of this build kind. The Electron app's host (`atalay-terminal-host-v1-…`) has another name.
#[cfg(windows)]
fn pipe_name(kind: &str) -> std::io::Result<String> {
    let kind: String = kind.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '_' { c } else { '_' }).collect();
    let rights = if windows::elevated() { "-admin" } else { "" };
    Ok(format!("{OWN}-v{PROTOCOL}-{}-{kind}{rights}", windows::user_sid()?))
}

/// `--session-host <name>`: this process is the host. True when it was one, and it has ended: the caller returns at once.
/// Call it first thing in `main`, before the window or anything else exists: on Windows it also sets what the shells started
/// from this process need, host or not (`windows::settle`).
pub fn serve_if_asked() -> bool {
    #[cfg(windows)]
    {
        windows::settle();
        let mut args = std::env::args().skip(1);
        if args.next().as_deref() != Some("--session-host") {
            return false;
        }
        if let Some(name) = args.next().filter(|n| !n.is_empty()) {
            run(&name);
        }
        true
    }
    #[cfg(not(windows))]
    false
}

#[cfg(windows)]
fn run(name: &str) {
    // One host to a name: a second one started at the same moment leaves, as does one that finds the pipe taken.
    if !windows::host_start(name) {
        return;
    }
    let Ok(listener) = windows::PipeListener::new(name) else { return };
    let host = Host::new(Arc::new(pty::PtyBackend), Options::new(|| std::process::exit(0)));
    host.serve(listener);
}

/// What the host kept running from before this app started, not taken by a session of this process yet.
#[derive(Clone, Debug)]
pub struct Survivor {
    /// The session's name, as `Session::start` was given it.
    pub name: String,
    pub pid: u32,
    /// What it was started with, as the app stored it.
    pub launch: Launch,
    /// Milliseconds since 1970.
    pub started: u64,
    pub cols: u16,
    pub rows: u16,
}

/// The sessions the host kept through an update or a quit, for `restore.rs`: names, folders, pids. `Session::start` with one
/// of those names attaches to it instead of starting a new one. Not those another running app has. Empty without a host.
/// Blocks while the host starts: call it off the main thread.
pub fn survivors() -> Vec<Survivor> {
    let Some(link) = link_within(PATIENT) else { return Vec::new() };
    if let Err(e) = link.look() {
        tracing::warn!("the session host did not say what it kept: {e:#}");
    }
    link.survivors()
        .into_iter()
        .map(|s| Survivor {
            launch: serde_json::from_str(&s.meta).unwrap_or_default(),
            name: s.name,
            pid: s.pid,
            started: s.started,
            cols: s.cols,
            rows: s.rows,
        })
        .collect()
}

/// Ends the survivors nobody took, of those `survivors` last gave: call it once the restore has started its sessions. The
/// restore has to take all of them (the Electron app opens every one again): what is left here couldn't be attached to.
pub fn end_unclaimed() {
    if let Some(link) = current() {
        for s in link.survivors() {
            tracing::info!("ending {}: nothing took it", s.name);
            link.send(wire::Request::End { id: s.id });
        }
    }
}

/// Whether terminals started now go on without the app (they live in the host).
pub fn persistent() -> bool {
    current().is_some()
}

/// Settings' "end the background sessions when the app closes": with it on, the host ends its sessions when the last app
/// goes without leaving (End Task, a crash), as a quit ends them.
pub fn set_end_on_drop(on: bool) {
    END_ON_DROP.store(on, Ordering::SeqCst);
    if let Some(link) = current() {
        link.send(wire::Request::Policy { end_on_drop: on });
    }
}

/// The app leaves and the sessions stay: the host is told this is a quit, not a drop, and the line is let go. Blocks a
/// moment (the host answers once it has taken everything sent before).
pub fn detach() {
    let Some(link) = current() else { return };
    DETACHED.store(true, Ordering::SeqCst);
    if let Err(e) = link.request(link::ANSWER, |rid| wire::Request::Leave { rid }) {
        tracing::warn!("the session host was not told that the app leaves: {e:#}");
    }
    link.close();
}

/// Every session of this app ends, and those of the last run nobody took (hung up, what is left ended three seconds on), and
/// the line is let go. Another running app's stay. Blocks until they have ended, five seconds at most.
pub fn end_all() {
    let Some(link) = current() else { return };
    DETACHED.store(true, Ordering::SeqCst);
    let _ = link.look();
    for s in link.survivors() {
        link.send(wire::Request::End { id: s.id });
    }
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        let owned = link.owned();
        // Told again each time: one that was just being asked for may have come up after the first.
        for id in &owned {
            link.send(wire::Request::End { id: id.clone() });
        }
        if owned.is_empty() || link.closed() || Instant::now() >= until {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    detach();
}

pub(crate) fn detached() -> bool {
    DETACHED.load(Ordering::SeqCst)
}
