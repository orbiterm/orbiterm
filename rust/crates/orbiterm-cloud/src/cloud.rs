//! The connection to the API: who this computer is (a hacker name and a device token), the heartbeat every minute, the
//! usage it sends, the updates the API offers and when to restart into them. Ports Cloud.swift, UpdateWatch.swift and
//! cloud.js.
//!
//! One thread does all of it and sleeps in between; only what may take long (a build's download, the usage, the first calls
//! of a new line) gets a short-lived one. Nothing here may be called with the UI waiting unless it says so: every call to
//! the API takes up to 15 s.

mod beat;
mod identity;
mod update;

pub use identity::Outcome;
use identity::*;
use update::*;

use crate::client::{About, ApiError, ApiResult, Client, Hooks, decode};
use crate::live::Live;
use crate::orbs::{self, Orb, OrbState};
use crate::updates::{self, Release, Staged};
use crate::xp::Xp;
use crate::{account, activity, platform, social, takeover, unseal};
use orbiterm_base::{now_ms, prefs};
use parking_lot::{Condvar, Mutex};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

/// How often the heartbeat goes.
pub const HEARTBEAT: Duration = Duration::from_secs(60);
/// Usage goes at most this often.
const USAGE_EVERY: Duration = Duration::from_secs(290);
/// Batches of days sent in one pass.
const USAGE_BATCHES: usize = 8;
/// Beside the old app: how often the account is read, for its name and to see that the API answers.
const BESIDE_EVERY: Duration = Duration::from_secs(600);

/// What the app knows that the crate can't: what the user is doing, what is running, how to quit. Called from this crate's
/// threads, never from the UI's.
pub trait Host: Send + Sync + 'static {
    /// The theme's id (a-z, 0-9, "-", 1 to 40 characters), None when it isn't one.
    fn theme(&self) -> Option<String> {
        None
    }
    /// The layout as their profile shows it, to be copied from there.
    fn layout(&self) -> Option<Value> {
        None
    }
    /// The mascot's level, 0 to 3; None: she is off.
    fn mascot(&self) -> Option<i64> {
        None
    }
    /// What this app can show (`social::can`), said on every connect: only what it really does, or friends spend ORB on an
    /// attack nobody sees.
    fn caps(&self) -> Vec<&'static str> {
        Vec::new()
    }
    /// The next batch of usage to send, None when nothing is left. `from`: the first day (`YYYY-MM-DD`) that may go out.
    /// May take minutes.
    fn usage_batch(&self, _from: Option<&str>) -> Option<UsageBatch> {
        None
    }
    /// A batch reached the API: its days are done, unless they changed since.
    fn usage_sent(&self, _batch: &UsageBatch) {}
    /// Whether the releases' builds are this app's: not for a trial build, whose bundle is another one.
    fn takes_updates(&self) -> bool {
        true
    }
    /// The app may restart now (nothing running that a restart would stop).
    fn can_restart(&self) -> bool {
        true
    }
    /// Chats or terminals with a live session in them, which a restart would end.
    fn has_live_sessions(&self) -> bool {
        false
    }
    /// Quit for an update: true when the app is on its way out, false when it stays. The quit's last step is
    /// `Cloud::install_on_quit`; one that is called off after this said true calls `Cloud::quit_cancelled`.
    fn quit_for_update(&self) -> bool {
        false
    }
}

/// `POST v1/usage`: 500 rows at most.
#[derive(Debug, Clone)]
pub struct UsageBatch {
    /// Where the numbers were counted: this computer's own id for its transcripts, 32 hex digits, always the same one.
    pub source: String,
    /// `{day, tool, model, effort, input, output, cacheRead, cacheWrite, reasoning, calls}` each.
    pub days: Vec<Value>,
}

/// What the app and its pages get told.
#[derive(Debug, Clone)]
pub enum CloudEvent {
    /// The state changed.
    State,
    /// A live line event, as JSON.
    Live(Value),
    /// A build is ready and waits for a quiet moment; the notice may say "restart".
    UpdateReady { version: String, forced: bool },
    /// A forced build restarts the app over what runs in it, at this time (milliseconds) at the soonest.
    ForceWarning { version: String, at_ms: f64 },
    /// That restart isn't coming any more: its notice goes.
    ForceOver,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Updating {
    /// The version being downloaded to go in at once (the user asked).
    Downloading(String),
    Restarting(String),
}

/// Whether the API answers and who this computer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    Unknown,
    Online,
    /// The account is suspended: the API still answers, and may still offer an update.
    Suspended,
    Unreachable,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub link: Link,
    /// Whether this computer has an account with the API; false: the welcome screen. None until the API said.
    pub registered: Option<bool>,
    pub hacker_name: Option<String>,
    pub tag: Option<i64>,
    /// Why a name chosen while offline wasn't taken (an `errors.` code).
    pub name_error: Option<String>,
    /// How many are here now, and how many of them are working.
    pub online: Option<i64>,
    pub working: Option<i64>,
    pub xp: Option<Xp>,
    pub xp_paused: bool,
    pub orb: Option<Orb>,
    /// What the API said when it refused (`account_suspended`): the reason and until when.
    pub suspension: Option<Value>,
    pub share_tokens: bool,
    /// The app this one replaces runs beside it and speaks for this computer: no heartbeat, no usage, no updates from here,
    /// and its notices and sounds are the ones the user gets.
    pub beside: bool,
    /// The build on offer, and whether it is downloaded and checked.
    pub update: Option<Release>,
    pub update_ready: bool,
    pub update_right_away: bool,
    /// 0 to 1 while a build downloads.
    pub update_progress: Option<f64>,
    pub updating: Option<Updating>,
    /// Why the last try to take a build in failed: "not_writable" or "failed".
    pub update_error: Option<String>,
    pub checking: bool,
    /// Milliseconds.
    pub checked_at: Option<f64>,
}

/// What the cloud's thread is asked for.
#[derive(Default)]
struct Asked {
    running: bool,
    stop: bool,
    beat: bool,
    look: bool,
    /// The user asked: the state says when both are done.
    check: bool,
    /// What a finished download or a changed switch means for the restart.
    policy: bool,
}

/// How long ago something was, the computer's sleep counted: `Instant` stands still in it on the Mac, and a clock set back
/// mustn't make a wait longer.
#[derive(Clone, Copy)]
struct Since(Instant, f64);

impl Since {
    fn now() -> Self {
        Self(Instant::now(), now_ms())
    }

    fn elapsed(self) -> Duration {
        self.0.elapsed().max(Duration::from_millis((now_ms() - self.1).max(0.0) as u64))
    }
}

struct Inner {
    client: Client,
    host: Arc<dyn Host>,
    events: async_channel::Sender<CloudEvent>,
    state: Mutex<State>,
    /// One write of the kept parts of the state at a time, each of the state as it is then.
    keeping: Mutex<()>,
    orb: Mutex<OrbState>,
    updater: Mutex<Updater>,
    registering: Mutex<()>,
    asked: (Mutex<Asked>, Condvar),
    live: Live,
    usage_at: Mutex<Option<Instant>>,
    sending_usage: AtomicBool,
    /// Started with `--update`: this run puts a new build in without waiting for the user to be away.
    at_once: AtomicBool,
    beside_read: Mutex<Option<Instant>>,
    looked_at: Mutex<Option<Instant>>,
}

#[derive(Clone)]
pub struct Cloud(Arc<Inner>);

fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> bool {
    let made = std::thread::Builder::new().name(name.into()).spawn(f);
    if let Err(e) = &made {
        tracing::warn!("cannot start {name}: {e}");
    }
    made.is_ok()
}

impl Cloud {
    /// The channel the app listens on, and the cloud. Nothing runs until `start`.
    pub fn new(app_version: &str, build: u32, host: Arc<dyn Host>) -> (Self, async_channel::Receiver<CloudEvent>) {
        let client = Client::new(About::new(app_version, build));
        Self::with_client(client, host)
    }

    pub fn with_client(client: Client, host: Arc<dyn Host>) -> (Self, async_channel::Receiver<CloudEvent>) {
        takeover::run(&client);
        let (tx, rx) = async_channel::unbounded();
        // As the last run left it, for a launch without a network.
        let state = State {
            hacker_name: prefs::string("pendingHackerName").or_else(|| prefs::string("hackerName")),
            tag: prefs::number("hackerTag").map(|n| n as i64),
            xp: prefs::string("xp").and_then(|s| serde_json::from_str(&s).ok()).and_then(|v| decode(v).ok()),
            share_tokens: Self::share_tokens(),
            update_right_away: prefs::bool("updateRightAway", false),
            ..State::default()
        };
        let inner = Arc::new_cyclic(|weak: &Weak<Inner>| {
            let w = weak.clone();
            let on_event = Box::new(move |ev: &Value| {
                if let Some(i) = w.upgrade() {
                    Cloud(i).on_live(ev);
                }
            });
            Inner {
                live: Live::new(client.clone(), tx.clone(), on_event),
                client,
                host,
                events: tx,
                state: Mutex::new(state),
                keeping: Mutex::default(),
                orb: Mutex::default(),
                updater: Mutex::default(),
                registering: Mutex::default(),
                asked: Default::default(),
                usage_at: Mutex::default(),
                sending_usage: AtomicBool::new(false),
                at_once: AtomicBool::new(false),
                beside_read: Mutex::default(),
                looked_at: Mutex::default(),
            }
        });
        let (a, b) = (Arc::downgrade(&inner), Arc::downgrade(&inner));
        inner.client.set_hooks(Hooks {
            on_signed_out: Some(Box::new(move || {
                if let Some(i) = a.upgrade() {
                    Cloud(i).kick();
                }
            })),
            on_update_required: Some(Box::new(move || {
                if let Some(i) = b.upgrade() {
                    Cloud(i).look_soon();
                }
            })),
        });
        (Self(inner), rx)
    }

    pub fn client(&self) -> &Client {
        &self.0.client
    }

    pub fn live(&self) -> &Live {
        &self.0.live
    }

    pub fn state(&self) -> State {
        self.0.state.lock().clone()
    }

    pub fn build(&self) -> u32 {
        self.0.client.about().build
    }

    /// Changes the state: told, kept and passed on to the live line only when something did change.
    fn update(&self, f: impl FnOnce(&mut State)) {
        let (before, after) = {
            let mut s = self.0.state.lock();
            let before = s.clone();
            f(&mut s);
            (before, s.clone())
        };
        if before != after {
            if (&before.hacker_name, before.tag, &before.xp) != (&after.hacker_name, after.tag, &after.xp) {
                self.keep_state();
            }
            let _ = self.0.events.try_send(CloudEvent::State);
        }
        // Not before there's a name: a token from the welcome screen (`begin`) reaches no friends or messages yet.
        self.0.live.sync(self.0.client.has_token() && after.hacker_name.is_some(), after.link == Link::Online);
    }

    fn keep_state(&self) {
        let _one = self.0.keeping.lock();
        let s = self.state();
        let put = |key: &str, v: Option<Value>| match v {
            Some(v) => prefs::set(key, v),
            None => prefs::remove(key),
        };
        put("hackerName", s.hacker_name.map(Value::from));
        put("hackerTag", s.tag.map(Value::from));
        put("xp", s.xp.and_then(|x| serde_json::to_string(&x).ok()).map(Value::from));
    }

    // ----- the thread -----

    /// Starts the heartbeat's thread: the first beat at once, then every minute (and at once on `kick`), until `stop`.
    pub fn start(&self) {
        let mut a = self.0.asked.0.lock();
        a.stop = false;
        self.0.live.start();
        if !a.running {
            let me = self.clone();
            a.running = spawn("orbiterm-cloud", move || me.run());
        }
    }

    pub fn stop(&self) {
        self.0.live.stop();
        self.ask(|a| a.stop = true);
    }

    fn ask(&self, f: impl FnOnce(&mut Asked)) {
        f(&mut self.0.asked.0.lock());
        self.0.asked.1.notify_all();
    }

    /// A heartbeat now.
    pub fn kick(&self) {
        self.ask(|a| a.beat = true);
    }

    /// This build is too old for the API (a 426, which every call gets then): a look for the new one, not one for each.
    fn look_soon(&self) {
        if self.0.looked_at.lock().is_none_or(|t| t.elapsed() >= Duration::from_secs(5)) {
            self.ask(|a| a.look = true);
        }
    }

    fn run(&self) {
        self.leftover();
        let (mut beat_at, mut look_at) = (Instant::now(), Instant::now() + LOOK_FIRST);
        loop {
            let (beat, look, check) = {
                let mut a = self.0.asked.0.lock();
                loop {
                    if a.stop {
                        a.running = false;
                        return;
                    }
                    let now = Instant::now();
                    let beat = std::mem::take(&mut a.beat) || now >= beat_at;
                    // One due in a few seconds goes along with the beat, for one waking instead of two.
                    let look = std::mem::take(&mut a.look) || now + Duration::from_secs(if beat { 5 } else { 0 }) >= look_at;
                    if beat || look || std::mem::take(&mut a.policy) {
                        break (beat, look, std::mem::take(&mut a.check));
                    }
                    self.0.asked.1.wait_until(&mut a, beat_at.min(look_at));
                }
            };
            if beat {
                self.beat();
                beat_at = Instant::now() + HEARTBEAT;
            }
            if look {
                *self.0.looked_at.lock() = Some(Instant::now());
                self.look();
                look_at = Instant::now() + LOOK_EVERY;
            }
            if check {
                self.update(|s| {
                    s.checking = false;
                    s.checked_at = Some(now_ms());
                });
            }
            // Whatever the beat brought, a dead key or an API that is down included: a forced build still goes in.
            self.prepare_update();
            self.restart_policy();
        }
    }

    /// The network came up or went down (the app's reachability monitor says so); coming up beats and reopens the line.
    pub fn network_changed(&self, up: bool) {
        if up {
            self.0.live.kick();
            self.kick();
        } else {
            self.update(|s| s.link = Link::Unreachable);
        }
    }

    /// The computer is going to sleep.
    pub fn sleeping(&self) {
        self.0.live.sleeping();
    }

    /// It woke up: a beat, a look for a new build and a fresh line.
    pub fn woke(&self) {
        self.0.live.woke();
        self.ask(|a| {
            a.beat = true;
            a.look = true;
        });
    }

    /// Settings → "check for updates": a heartbeat and the open look; `State::checking` until both are done.
    pub fn check_for_updates(&self) {
        self.update(|s| s.checking = true);
        self.ask(|a| {
            a.beat = true;
            a.look = true;
            a.check = true;
        });
    }
}
