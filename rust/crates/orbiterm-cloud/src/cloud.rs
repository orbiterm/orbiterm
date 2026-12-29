//! The connection to the API: who this computer is (a hacker name and a device token), the heartbeat every minute, the
//! usage it sends, the updates the API offers and when to restart into them. Ports Cloud.swift, UpdateWatch.swift and
//! cloud.js.
//!
//! One thread does all of it and sleeps in between; only what may take long (a build's download, the usage, the first calls
//! of a new line) gets a short-lived one. Nothing here may be called with the UI waiting unless it says so: every call to
//! the API takes up to 15 s.

use crate::client::{About, ApiError, ApiResult, Client, Hooks, decode};
use crate::live::Live;
use crate::orbs::{self, Orb, OrbState};
use crate::updates::{self, Release, Staged};
use crate::xp::Xp;
use crate::{account, social, takeover, unseal};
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
/// The first look for a new build after the launch, and the ones after it.
const LOOK_FIRST: Duration = if cfg!(windows) { Duration::from_secs(10) } else { updates::WATCH_FIRST };
const LOOK_EVERY: Duration = if cfg!(windows) { updates::FEED_EVERY } else { updates::WATCH_EVERY };

/// What the app knows that the crate can't: what the user is doing, what is running, how to quit. Called from this crate's
/// threads, never from the UI's.
pub trait Host: Send + Sync + 'static {
    /// Seconds since the last key, mouse or trackpad input anywhere on this computer.
    fn idle_seconds(&self) -> f64 {
        crate::platform::idle_seconds()
    }
    /// Working right now (see `activity::active`).
    fn is_active(&self) -> bool {
        crate::activity::active(self.idle_seconds())
    }
    /// The theme's id (a-z, 0-9, "-", 1 to 40 characters), None when it isn't one.
    fn theme(&self) -> Option<String> {
        None
    }
    /// The mascot's level, 0 to 3; None: she is off.
    fn mascot(&self) -> Option<i64> {
        None
    }
    /// The AI tools at work since the last heartbeat (`activity::tools`).
    fn tools(&self) -> Vec<String> {
        crate::activity::tools()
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
    /// Whether the app this one replaces runs right now; None: this crate looks for it (`takeover::old_app_running`).
    fn old_app_running(&self) -> Option<bool> {
        None
    }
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

/// A host with the defaults.
pub struct PlainHost;
impl Host for PlainHost {}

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

/// How choosing a name (or `begin`) went.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Done,
    /// The API can't be reached: the name shows at once and goes with the next heartbeat.
    Queued,
    /// An `errors.` code.
    Failed(String),
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct BeatReply {
    hacker_name: Option<String>,
    tag: Option<i64>,
    online: Option<i64>,
    working: Option<i64>,
    update: Option<Release>,
    xp: Option<Xp>,
    xp_paused: bool,
    orb: Option<Orb>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Identity {
    known: bool,
    hacker_name: Option<String>,
    tag: Option<i64>,
    token: Option<String>,
}

enum Sent {
    Saved(Option<String>, Option<i64>),
    Refused(String),
    Later,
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

/// A build that couldn't be taken in: how often, when, and whether the same one may come through later.
struct Failed {
    build: i64,
    count: usize,
    at: Since,
    may_pass: bool,
}

impl Failed {
    /// Tried again after a minute, 5, 15, 30 when the network or the disk failed; a build that isn't right only when it is
    /// forced, every half hour (it may have been published again).
    fn due(&self, forced: bool) -> bool {
        let last = updates::RETRY_STEPS[updates::RETRY_STEPS.len() - 1];
        let wait = if self.may_pass { *updates::RETRY_STEPS.get(self.count - 1).unwrap_or(&last) } else { last };
        (self.may_pass || forced) && self.at.elapsed() >= wait
    }
}

#[derive(Default)]
struct Updater {
    staged: Option<Staged>,
    /// The forced build on offer and since when, and the one the user was warned of.
    forced: Option<(i64, Since)>,
    warned: Option<(i64, Since)>,
    failed: Option<Failed>,
    downloading: bool,
    /// The user asked for it while it wasn't here yet.
    restart_when_ready: bool,
    /// The app is on its way out for a build.
    quitting: bool,
    /// The quit doesn't wait for anything: the user was warned and the hour is over.
    overdue: bool,
    /// Handed to the swap or the installer.
    applied: bool,
    #[cfg(windows)]
    feed_read: Option<Since>,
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
                live: Live::new(client.clone(), host.clone(), tx.clone(), on_event),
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

    // ----- identity -----

    fn device_hash() -> String {
        let mut id = crate::platform::machine_id();
        if id.is_empty() {
            id = prefs::string("fallbackDeviceID").unwrap_or_else(|| {
                let id = uuid::Uuid::new_v4().to_string().to_uppercase();
                prefs::set("fallbackDeviceID", id.clone());
                id
            });
        }
        crate::client::sha256_hex(format!("atalay-terminal/device/v1:{id}").as_bytes())
    }

    /// The app and the system, as every identity call and heartbeat says them. `build` is the Mac releases' number: Windows
    /// has none, and the API takes one from there for a program that isn't the app.
    fn about_body(&self) -> Value {
        let a = self.0.client.about();
        let mut m = json!({ "appVersion": a.app_version });
        if !cfg!(windows) {
            m["build"] = json!(a.build);
        }
        m["osVersion"] = json!(a.os_version);
        m
    }

    fn refused_beside(&self) -> ApiResult<()> {
        if self.0.client.beside() { Err(ApiError::new("old_app_running")) } else { Ok(()) }
    }

    /// The welcome screen's name for a guest, or the name of a new account after `begin`. Blocks.
    pub fn register(&self, name: &str) -> Outcome {
        let o = self.register_once(Some(name.trim()));
        if o == Outcome::Done {
            // Online under it at once.
            self.kick();
        }
        o
    }

    /// The welcome screen's sign-in: it needs a token, so this computer gets one without a name. The account signed in to
    /// brings its name, XP and friends; a new one picks its name after (`register`). Blocks.
    pub fn begin(&self) -> Outcome {
        self.register_once(None)
    }

    /// One at a time: a second click, or a name typed while a `begin` is on its way, waits for it and then goes on its
    /// token, instead of making another device (which would take this computer's hash from the first).
    fn register_once(&self, name: Option<&str>) -> Outcome {
        let _one = self.0.registering.lock();
        if self.0.client.has_token() {
            return name.map_or(Outcome::Done, |n| self.rename_now(n));
        }
        if let Err(e) = self.refused_beside() {
            return Outcome::Failed(e.code);
        }
        self.create(name)
    }

    fn create(&self, name: Option<&str>) -> Outcome {
        let mut body = self.about_body();
        body["deviceHash"] = json!(Self::device_hash());
        if let Some(n) = name {
            body["hackerName"] = json!(n);
        }
        let mut tries = 0;
        let made: Identity = loop {
            tries += 1;
            match self.0.client.request("POST", "v1/devices", Some(&body), None).and_then(|r| decode(r.json)) {
                Ok(i) => break i,
                // Another copy of the app registering this computer at the same moment: once more (the API frees the hash).
                Err(e) if e.code == "device_exists" && tries == 1 => {}
                // Still taken: the name waits here and goes with the next heartbeat.
                Err(e) if e.code == "device_exists" => return name.map_or(Outcome::Failed(e.code), |n| self.keep_name(n)),
                Err(e) if e.is_offline() => {
                    self.update(|s| s.link = Link::Unreachable);
                    return name.map_or(Outcome::Failed(e.code), |n| self.keep_name(n));
                }
                Err(e) => return Outcome::Failed(e.code),
            }
        };
        let Some(token) = made.token.filter(|t| !t.is_empty()) else { return Outcome::Failed("bad_answer".into()) };
        self.0.client.set_token(Some(&token));
        if name.is_some() && prefs::string("pendingHackerName").as_deref() == name {
            prefs::remove("pendingHackerName");
        }
        self.update(|s| {
            s.link = Link::Online;
            s.registered = Some(true);
            s.hacker_name = made.hacker_name;
            s.tag = made.tag;
            s.name_error = None;
        });
        Outcome::Done
    }

    /// Changes the hacker name; one chosen while the API is out of reach shows at once and goes with the next heartbeat.
    /// Blocks.
    pub fn rename(&self, name: &str) -> Outcome {
        if self.0.client.has_token() { self.rename_now(name.trim()) } else { self.register(name) }
    }

    fn rename_now(&self, name: &str) -> Outcome {
        let Some(token) = self.0.client.token() else { return self.keep_name(name) };
        if self.0.state.lock().link == Link::Unreachable {
            return self.keep_name(name);
        }
        match self.send_name(name, &token) {
            Sent::Saved(n, t) => {
                prefs::remove("pendingHackerName");
                self.update(|s| {
                    s.hacker_name = n;
                    s.tag = t;
                    s.name_error = None;
                });
                Outcome::Done
            }
            Sent::Refused(code) => Outcome::Failed(code),
            Sent::Later => self.keep_name(name),
        }
    }

    fn send_name(&self, name: &str, token: &str) -> Sent {
        match self.0.client.request("PATCH", "v1/me", Some(&json!({ "hackerName": name })), Some(token)).and_then(|r| decode::<Identity>(r.json)) {
            Ok(i) => Sent::Saved(i.hacker_name.or_else(|| Some(name.to_owned())), i.tag),
            // Offline, signed out or too old a build: it goes later. Anything else is about the name.
            Err(e) if e.status == 0 || e.status >= 500 || matches!(e.status, 200..=299 | 401 | 426) => Sent::Later,
            Err(e) => Sent::Refused(e.code),
        }
    }

    fn keep_name(&self, name: &str) -> Outcome {
        // The heartbeat that would send it is the other app's now.
        if self.0.client.beside() {
            return Outcome::Failed("offline".into());
        }
        prefs::set("pendingHackerName", name);
        self.update(|s| {
            s.hacker_name = Some(name.to_owned());
            s.name_error = None;
        });
        Outcome::Queued
    }

    /// Without a token (a first launch, a lost token): the API recognises no computer by its hash any more, so this says
    /// whether it answers; a name chosen offline registers now, else the user picks one.
    fn identify(&self) {
        let mut body = self.about_body();
        body["deviceHash"] = json!(Self::device_hash());
        let found = self.0.client.request("POST", "v1/devices/identify", Some(&body), None).and_then(|r| decode::<Identity>(r.json));
        let Ok(found) = found else { return self.update(|s| s.link = Link::Unreachable) };
        let _one = self.0.registering.lock();
        if self.0.client.has_token() {
            // Registered from the welcome screen meanwhile.
            return self.kick();
        }
        if let (true, Some(t)) = (found.known, found.token.as_deref()) {
            self.0.client.set_token(Some(t));
            return self.kick();
        }
        let mut name_error = None;
        if let Some(name) = prefs::string("pendingHackerName") {
            prefs::remove("pendingHackerName");
            match self.create(Some(&name)) {
                Outcome::Done => return self.kick(),
                Outcome::Queued => return,
                Outcome::Failed(code) => name_error = Some(code),
            }
        }
        self.update(|s| {
            s.link = Link::Online;
            s.registered = Some(false);
            s.hacker_name = None;
            s.tag = None;
            if name_error.is_some() {
                s.name_error = name_error;
            }
        });
    }

    /// Settings → Account: this computer leaves the account and goes on as a guest, under the same name with a new tag; the
    /// account stays on the server, to sign in to again. The new token comes straight here, never to a page. Blocks.
    pub fn sign_out(&self) -> ApiResult<()> {
        self.refused_beside()?;
        let v = self.0.client.call("POST", "v1/account/signout", Some(&json!({})))?;
        let guest: Identity = decode(v)?;
        let Some(token) = guest.token.filter(|t| !t.is_empty()) else {
            // Signed out all the same: the heartbeat finds that out and starts over.
            self.kick();
            return Err(ApiError::new("bad_answer"));
        };
        self.0.client.set_token(Some(&token));
        *self.0.orb.lock() = OrbState::default();
        self.update(|s| {
            s.hacker_name = guest.hacker_name;
            s.tag = guest.tag;
            s.xp = None;
            s.orb = None;
            s.suspension = None;
        });
        self.kick();
        self.0.live.kick();
        Ok(())
    }

    /// Settings → Account: the account is deleted on the server (hidden at once, signed out on all its computers, erased
    /// after the days the API keeps it); this computer starts over with the welcome screen. `reason` (40 characters) and
    /// `text` (1000): why they're leaving, if they said. Blocks.
    pub fn delete_account(&self, reason: &str, text: &str) -> ApiResult<()> {
        self.refused_beside()?;
        let mut why = serde_json::Map::new();
        for (key, s, max) in [("reason", reason, 40), ("text", text, 1000)] {
            if !s.trim().is_empty() {
                why.insert(key.into(), json!(crate::messages::cut(s.trim(), max)));
            }
        }
        let why = Value::Object(why);
        self.0.client.call("DELETE", "v1/account", Some(&why).filter(|w| w.as_object().is_some_and(|o| !o.is_empty())))?;
        self.0.client.set_token(None);
        prefs::remove("pendingHackerName");
        *self.0.orb.lock() = OrbState::default();
        self.update(|s| {
            s.registered = Some(false);
            s.hacker_name = None;
            s.tag = None;
            s.name_error = None;
            s.xp = None;
            s.xp_paused = false;
            s.orb = None;
            s.suspension = None;
        });
        self.kick();
        Ok(())
    }

    // ----- beside the old app -----

    /// The old app's token when it isn't `used` (one the API refused): it signed in or out meanwhile, and both apps go on
    /// under the same one.
    fn take_old_token(&self, used: Option<&str>) -> bool {
        match takeover::old_token(&self.0.client.api_name()) {
            Ok(Some(t)) if Some(t.as_str()) != used => {
                self.0.client.set_token(Some(&t));
                true
            }
            _ => false,
        }
    }

    /// Whether the app this one replaces runs beside it. The API keeps one row per computer: what both would say of it (its
    /// version, whether it works, its usage, what it can show) only one may.
    fn look_beside(&self) {
        let c = &self.0.client;
        let staging = c.base().as_str().trim_end_matches('/') != crate::client::PRODUCTION_API;
        let now = self.0.host.old_app_running().unwrap_or_else(|| takeover::old_app_running(staging));
        let was = c.beside();
        if was == now {
            return;
        }
        c.set_beside(now);
        self.update(|s| s.beside = now);
        if now {
            *self.0.beside_read.lock() = None;
            self.no_offer();
        } else {
            // This app speaks for the computer from here on: a new line says again what it can show, and updates are its own.
            self.0.live.kick();
            self.ask(|a| a.look = true);
        }
    }

    /// Beside the old app: only who the account is and whether the API answers.
    fn beat_beside(&self) {
        let c = &self.0.client;
        if !c.has_token() && !self.take_old_token(None) {
            return self.update(|s| s.registered = Some(false));
        }
        let offline = self.0.state.lock().link != Link::Online;
        if !offline && self.0.beside_read.lock().is_some_and(|t| t.elapsed() < BESIDE_EVERY) {
            return;
        }
        let Some(token) = c.token() else { return };
        let got = c.request_quiet("GET", "v1/account", None, Some(&token)).and_then(|r| decode::<account::AccountInfo>(r.json));
        match got {
            Ok(a) => {
                *self.0.beside_read.lock() = Some(Instant::now());
                self.update(|s| {
                    s.link = Link::Online;
                    s.registered = Some(true);
                    s.suspension = None;
                    s.hacker_name = a.name;
                    s.tag = a.tag;
                });
            }
            Err(e) => self.refused(&token, e),
        }
    }

    // ----- the heartbeat -----

    fn beat(&self) {
        let c = &self.0.client;
        c.keep_token();
        self.look_beside();
        if c.beside() {
            return self.beat_beside();
        }
        let known = c.has_token() || takeover::run(c);
        let Some(token) = c.token() else {
            return if known { self.identify() } else { self.update(|s| s.link = Link::Unreachable) };
        };
        match c.request_quiet("POST", "v1/heartbeat", Some(&self.beat_body()), Some(&token)).and_then(|r| decode::<BeatReply>(r.json)) {
            Ok(r) => self.take_beat(&token, r),
            Err(e) => self.refused(&token, e),
        }
    }

    fn beat_body(&self) -> Value {
        let h = &self.0.host;
        let mut m = self.about_body();
        m["active"] = json!(h.is_active());
        m["tz"] = json!(chrono::Local::now().offset().local_minus_utc() / 60);
        if let Some(t) = h.theme().filter(|t| (1..=40).contains(&t.len()) && t.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')) {
            m["theme"] = json!(t);
        }
        // -1: she is off, else her Mischief level; a profile shows it.
        m["mascot"] = json!(h.mascot().filter(|x| (0..=3).contains(x)).unwrap_or(-1));
        let mut tools: Vec<String> = h.tools().into_iter().filter(|t| crate::activity::TOOLS.contains(&t.as_str())).collect();
        tools.sort();
        tools.dedup();
        m["tools"] = json!(tools);
        m
    }

    /// The API didn't take the call of `token`.
    fn refused(&self, token: &str, e: ApiError) {
        if e.status == 401 && e.code == "unauthorized" {
            // Signed out from another computer, or by the old app: its token then, else start over.
            // One that came from the old app's file is still there.
            let theirs = takeover::old_token(&self.0.client.api_name()).is_ok_and(|t| t.as_deref() == Some(token));
            self.0.client.drop_token(token, !theirs);
            if self.take_old_token(Some(token)) {
                return self.kick();
            }
            if self.0.client.beside() {
                return self.update(|s| s.registered = Some(false));
            }
            return self.identify();
        }
        if e.status == 403 && e.code == "account_suspended" {
            // A suspended account may still take an update.
            let offer = e.body.get("update").filter(|u| u.is_object()).and_then(|u| decode::<Release>(u.clone()).ok());
            self.update(|s| {
                s.link = Link::Suspended;
                s.registered = Some(true);
                s.suspension = Some(e.body);
            });
            if let Some(rel) = offer.filter(|_| !cfg!(windows)) {
                self.offer(rel);
            }
            return;
        }
        self.update(|s| s.link = Link::Unreachable);
    }

    fn take_beat(&self, token: &str, r: BeatReply) {
        // No name (nor tag) yet: a token from `begin`, before signing in or picking one.
        let (mut name, mut tag, mut name_error) = (r.hacker_name.clone(), r.tag, None);
        if let Some(wanted) = prefs::string("pendingHackerName") {
            let sent = self.send_name(&wanted, token);
            // Another name chosen meanwhile stays, for the next beat.
            if !matches!(sent, Sent::Later) && prefs::string("pendingHackerName").as_deref() == Some(&wanted) {
                prefs::remove("pendingHackerName");
            }
            match sent {
                Sent::Saved(n, t) => (name, tag) = (n, t),
                Sent::Refused(code) => name_error = Some(code),
                Sent::Later => {
                    name = Some(wanted);
                    tag = self.0.state.lock().tag.or(tag);
                }
            }
        }
        // Another account came to this computer while the beat was on its way (signed in, out): the next one speaks for it.
        if self.0.client.token().as_deref() != Some(token) {
            return self.kick();
        }
        let orb = r.orb.map(|o| {
            let mut kept = self.0.orb.lock();
            kept.set(&o, true);
            kept.get().cloned()
        });
        self.update(|s| {
            s.link = Link::Online;
            s.registered = Some(true);
            s.suspension = None;
            s.hacker_name = name;
            s.tag = tag;
            if name_error.is_some() {
                s.name_error = name_error;
            }
            s.online = r.online;
            s.working = r.working;
            if r.xp.is_some() {
                s.xp = r.xp;
            }
            s.xp_paused = r.xp_paused;
            if let Some(o) = orb {
                s.orb = o;
            }
        });
        // Without a name the API takes no usage yet: it waits here for the account it signs in to.
        if r.hacker_name.is_some() {
            self.send_usage(token);
        }
        // The Mac's offers; Windows has its own feed (`look`).
        if !cfg!(windows) {
            match r.update {
                Some(u) => self.offer(u),
                None => self.no_offer(),
            }
        }
    }

    /// A switch kept with your XP was saved (`show`, `board`): here now, not at the next heartbeat.
    pub fn change_xp(&self, change: impl FnOnce(&mut Xp)) {
        self.update(|s| _ = s.xp.as_mut().map(change));
    }

    /// Your ORB, the live copy of it.
    pub fn orb(&self) -> Option<Orb> {
        self.0.orb.lock().get().cloned()
    }

    /// The answer of a fire or a cancel carries your ORB too.
    pub fn take_orb(&self, o: &Orb) {
        let now = {
            let mut kept = self.0.orb.lock();
            kept.set(o, false);
            kept.get().cloned()
        };
        self.update(|s| s.orb = now);
    }

    /// Takes a live event into the state. On the line's own thread: what calls the API goes to another.
    fn on_live(&self, ev: &Value) {
        match ev.get("type").and_then(Value::as_str) {
            Some("xp") => {
                if let Some(x) = ev.get("xp").and_then(|x| decode::<Xp>(x.clone()).ok()) {
                    self.update(|s| s.xp = Some(x));
                }
            }
            Some("orb" | "orb_settings") => {
                let (reload, now) = {
                    let mut o = self.0.orb.lock();
                    (o.event(ev), o.get().cloned())
                };
                self.update(|s| s.orb = now);
                if reload {
                    let me = self.clone();
                    spawn("orbiterm-orb", move || {
                        if let Ok(orbs::OrbMe { orb: Some(o), .. }) = orbs::orb_me(&me.0.client) {
                            me.take_orb(&o);
                        }
                    });
                }
            }
            // Signed in, joined with another account, renamed: who this is comes with the heartbeat.
            Some("account") => {
                *self.0.beside_read.lock() = None;
                self.kick();
            }
            Some("hello") if !self.0.client.beside() => {
                let me = self.clone();
                spawn("orbiterm-hello", move || {
                    let caps = me.0.host.caps();
                    if !caps.is_empty()
                        && let Err(e) = social::announce_caps(&me.0.client, &caps) {
                            tracing::debug!("live: cannot say what this app shows: {e}");
                        }
                    unseal::run(&me.0.client);
                });
            }
            _ => {}
        }
    }

    // ----- usage -----

    /// Whether the user shares token counts (`shareTokens`, on by default).
    pub fn share_tokens() -> bool {
        prefs::bool("shareTokens", true) && takeover::settings_known()
    }

    /// Back on after being off, only the days after today go out from now on: today, the days it was off and any day not
    /// sent before stay on this computer, since it was off on all or part of them.
    pub fn set_share_tokens(&self, on: bool) {
        if on && !Self::share_tokens() {
            let from = (chrono::Local::now().date_naive() + chrono::Days::new(1)).format("%Y-%m-%d").to_string();
            if prefs::string("shareTokensFrom").is_none_or(|was| from > was) {
                prefs::set("shareTokensFrom", from);
            }
        }
        prefs::set("shareTokens", on);
        self.update(|s| s.share_tokens = on);
    }

    /// The usage that changed, at most every five minutes, a few hundred rows a call. On its own thread: the first read of
    /// every transcript takes minutes, and the beat must stay free meanwhile.
    fn send_usage(&self, token: &str) {
        if !Self::share_tokens() || self.0.usage_at.lock().is_some_and(|t| t.elapsed() < USAGE_EVERY) || self.0.sending_usage.swap(true, Ordering::AcqRel) {
            return;
        }
        *self.0.usage_at.lock() = Some(Instant::now());
        let (me, token) = (self.clone(), token.to_owned());
        let started = spawn("orbiterm-usage", move || {
            // Free again however the pass ends.
            struct Done(Cloud);
            impl Drop for Done {
                fn drop(&mut self) {
                    self.0.0.sending_usage.store(false, Ordering::Release);
                }
            }
            let me = Done(me);
            me.0.usage_pass(&token);
        });
        if !started {
            self.0.sending_usage.store(false, Ordering::Release);
        }
    }

    fn usage_pass(&self, token: &str) {
        for _ in 0..USAGE_BATCHES {
            let from = prefs::string("shareTokensFrom");
            let Some(b) = self.0.host.usage_batch(from.as_deref()) else { return };
            // Asked again right before each call: making a batch takes a while, and the switch may have been turned off
            // meanwhile (or off and on again, which moves the first day), or the account changed.
            let c = &self.0.client;
            if !Self::share_tokens() || prefs::string("shareTokensFrom") != from || c.beside() || c.token().as_deref() != Some(token) {
                return;
            }
            match c.request("POST", "v1/usage", Some(&json!({ "source": b.source, "days": b.days })), Some(token)) {
                Ok(r) => {
                    if let Some(n) = r.json.get("rejected").and_then(Value::as_array).map(Vec::len).filter(|n| *n > 0) {
                        tracing::warn!("usage: the API left out {n} rows of {}", b.days.len());
                    }
                    self.0.host.usage_sent(&b);
                }
                // A call it refuses whole isn't made again (it never would take it), or it would hold up the rest forever.
                Err(e) if e.status == 400 => self.0.host.usage_sent(&b),
                Err(_) => return,
            }
        }
    }

    // ----- updates: what is on offer -----

    fn updates_on(&self) -> bool {
        self.build() > 0 && self.0.host.takes_updates() && !self.0.client.beside()
    }

    /// A build an earlier run took in and never restarted into.
    fn leftover(&self) {
        #[cfg(target_os = "macos")]
        if self.updates_on() {
            self.0.updater.lock().staged = updates::mac::leftover();
        }
    }

    /// The same as the switch of Settings, for this run only.
    pub fn update_at_once(&self) {
        self.0.at_once.store(true, Ordering::Relaxed);
        self.ask(|a| a.policy = true);
    }

    pub fn set_update_right_away(&self, on: bool) {
        prefs::set("updateRightAway", on);
        self.update(|s| s.update_right_away = on);
        self.ask(|a| a.policy = true);
    }

    /// The open look at the newest build: no key, no token, so an app whose key or heartbeat has died still finds it.
    #[cfg(not(windows))]
    fn look(&self) {
        if !self.updates_on() {
            return;
        }
        match self.0.client.open_get("v1/releases/latest").and_then(decode::<Release>) {
            // One the heartbeat named already may be newer than what this address still answers.
            Ok(r) if self.0.state.lock().update.as_ref().is_none_or(|o| o.build <= r.build) => self.offer(r),
            Ok(_) => {}
            Err(e) => tracing::debug!("update: cannot look for a new build: {e}"),
        }
    }

    /// Windows: the API's word on the current release (its version, its feed, whether it is forced), and the feed itself,
    /// `latest.yml`, when that word names a newer version, when there is no word, and every half hour.
    #[cfg(windows)]
    fn look(&self) {
        if !self.updates_on() {
            return;
        }
        let c = &self.0.client;
        let mine = c.about().app_version.clone();
        let word = updates::windows_release(c).ok().filter(updates::WindowsRelease::version_ok);
        let named = word.as_ref().filter(|w| updates::newer_version(&w.version, &mine));
        let forced = |version: &str| match &word {
            Some(w) => Some(w.force && w.version == version),
            // No word: what was known stays.
            None => self.0.state.lock().update.as_ref().filter(|o| o.version == version).and_then(|o| o.force),
        };
        let known = self.0.state.lock().update.clone();
        if let (Some(w), Some(o)) = (named, &known)
            && o.version == w.version {
                return self.offer(Release { force: Some(w.force), ..o.clone() });
            }
        if word.is_some() && named.is_none() && self.0.updater.lock().feed_read.is_some_and(|t| t.elapsed() < updates::WATCH_EVERY) {
            return;
        }
        let feeds = named.map(|w| w.feed.as_str()).filter(|f| updates::feed_allowed(f)).into_iter().chain([updates::OWN_FEED]);
        for feed in feeds {
            match updates::feed_latest(feed) {
                Ok(l) => {
                    self.0.updater.lock().feed_read = Some(Since::now());
                    if updates::newer_version(&l.version, &mine) && known.as_ref().is_none_or(|o| !updates::newer_version(&o.version, &l.version)) {
                        let force = forced(&l.version);
                        return self.offer(Release { build: updates::version_build(&l.version), version: l.version, url: feed.to_owned(), notes: l.notes, force, ..Release::default() });
                    }
                }
                Err(e) => tracing::debug!("update: {e}"),
            }
        }
    }

    /// A build on offer; one that isn't newer than this one is none.
    fn offer(&self, rel: Release) {
        let newer = if cfg!(windows) { updates::newer_version(&rel.version, &self.0.client.about().app_version) } else { rel.build > i64::from(self.build()) };
        if !newer || !self.updates_on() {
            return;
        }
        let over = {
            let mut u = self.0.updater.lock();
            if !rel.is_forced() {
                u.forced = None;
            } else if u.forced.is_none_or(|(b, _)| b != rel.build) {
                u.forced = Some((rel.build, Since::now()));
            }
            // A warning is about one build: it goes when that one isn't forced any more or a newer one came.
            u.warned.take_if(|(b, _)| !rel.is_forced() || *b != rel.build).is_some()
        };
        let ready = self.0.updater.lock().staged.as_ref().is_some_and(|s| s.build == rel.build);
        self.update(|s| {
            s.update = Some(rel);
            s.update_ready = ready;
        });
        if over {
            let _ = self.0.events.try_send(CloudEvent::ForceOver);
        }
    }

    /// The API offers nothing (any more).
    fn no_offer(&self) {
        let over = {
            let mut u = self.0.updater.lock();
            u.forced = None;
            u.warned.take().is_some()
        };
        self.update(|s| {
            s.update = None;
            s.update_ready = false;
            s.update_error = None;
        });
        if over {
            let _ = self.0.events.try_send(CloudEvent::ForceOver);
        }
    }

    // ----- updates: taking a build in -----

    /// Fetches, checks and unpacks the build on offer in the background: nothing changes yet.
    fn prepare_update(&self) {
        let Some(rel) = self.0.state.lock().update.clone() else { return };
        if !self.updates_on() {
            return;
        }
        {
            let mut u = self.0.updater.lock();
            let here = u.staged.as_ref().is_some_and(|s| s.build == rel.build);
            let not_now = u.failed.as_ref().is_some_and(|f| f.build == rel.build && !f.due(rel.is_forced()));
            if u.downloading || u.quitting || here || not_now {
                return;
            }
            u.downloading = true;
            // An older one waiting makes room for it: a quit in the middle must not put a half-copied one in place.
            u.staged = None;
        }
        let me = self.clone();
        if !spawn("orbiterm-update", move || me.download(&rel)) {
            self.0.updater.lock().downloading = false;
        }
    }

    fn download(&self, rel: &Release) {
        let result = self.fetch(rel);
        let now = {
            let mut u = self.0.updater.lock();
            u.downloading = false;
            match &result {
                Ok(s) => {
                    u.staged = Some(s.clone());
                    u.failed = None;
                    std::mem::take(&mut u.restart_when_ready)
                }
                Err(f) => {
                    let count = u.failed.as_ref().filter(|x| x.build == rel.build).map_or(1, |x| x.count + 1);
                    u.failed = Some(Failed { build: rel.build, count, at: Since::now(), may_pass: f.may_pass() });
                    u.restart_when_ready = false;
                    false
                }
            }
        };
        if let Err(f) = &result {
            tracing::warn!("update: build {} couldn't be taken in: {f}", rel.version);
        }
        self.update(|s| {
            s.update_progress = None;
            s.update_ready = result.is_ok() && s.update.as_ref().is_some_and(|u| u.build == rel.build);
            match &result {
                Ok(_) => s.update_error = None,
                Err(f) => {
                    s.updating = None;
                    s.update_error = Some(f.code().to_owned());
                }
            }
        });
        if let Ok(s) = result {
            if now {
                return self.install(&s, false);
            }
            let _ = self.0.events.try_send(CloudEvent::UpdateReady { version: s.version, forced: rel.is_forced() });
            self.ask(|a| a.policy = true);
        }
    }

    fn fetch(&self, rel: &Release) -> Result<Staged, updates::Failure> {
        let mut progress = |f: f64| self.update(|s| s.update_progress = Some(f));
        #[cfg(windows)]
        {
            let latest = updates::feed_latest(&rel.url).map_err(|e| updates::Failure::Other(e.to_string()))?;
            if latest.version != rel.version {
                // A newer one went out meanwhile: the next look offers it.
                return Err(updates::Failure::Other("the feed holds another version".into()));
            }
            updates::prepare(&self.0.client, rel, Some((&rel.url, &latest)), &mut progress)
        }
        #[cfg(not(windows))]
        {
            updates::prepare(&self.0.client, rel, None, &mut progress)
        }
    }

    /// Whether the restart that is under way was announced and its hour is over: the quit then asks about nothing.
    pub fn overdue_forced_update(&self) -> bool {
        let u = self.0.updater.lock();
        u.quitting && u.overdue
    }

    /// A build that is in place goes in when it interrupts nothing: the user has been away 10 minutes (or wants updates right
    /// away) and the app may restart. A forced one doesn't wait for that when no session is open, and goes in an hour after
    /// it came whatever runs, never sooner than 5 minutes after the user was told when.
    fn restart_policy(&self) {
        let (offer, right_away) = {
            let s = self.0.state.lock();
            (s.update.clone(), s.update_right_away || self.0.at_once.load(Ordering::Relaxed))
        };
        let staged = {
            let u = self.0.updater.lock();
            u.staged.clone().filter(|_| !u.quitting && !u.downloading)
        };
        let (Some(offer), Some(staged)) = (offer, staged) else { return };
        if staged.build != offer.build || !self.updates_on() {
            return;
        }
        let h = &self.0.host;
        let quiet = right_away || h.idle_seconds() >= updates::AWAY_BEFORE_INSTALL;
        if h.can_restart() && (quiet || (offer.is_forced() && !h.has_live_sessions())) {
            return self.install(&staged, false);
        }
        if !offer.is_forced() {
            return;
        }
        let (warn, over) = {
            let mut u = self.0.updater.lock();
            let Some(waited) = u.forced.filter(|(b, _)| *b == offer.build).map(|(_, at)| at.elapsed()) else { return };
            let warn = u.warned.is_none() && waited + updates::FORCE_WARN >= updates::FORCE_AFTER;
            if warn {
                u.warned = Some((offer.build, Since::now()));
            }
            let left = updates::FORCE_AFTER.saturating_sub(waited).max(updates::FORCE_WARN);
            (warn.then(|| now_ms() + left.as_millis() as f64), waited >= updates::FORCE_AFTER && u.warned.is_some_and(|(_, at)| at.elapsed() >= updates::FORCE_WARN))
        };
        if let Some(at_ms) = warn {
            let _ = self.0.events.try_send(CloudEvent::ForceWarning { version: offer.version, at_ms });
        }
        if over {
            self.install(&staged, true);
        }
    }

    /// "Update now": at once, downloading first if it isn't here yet.
    pub fn install_update(&self) {
        let Some(offer) = self.0.state.lock().update.clone() else { return };
        let ready = {
            let mut u = self.0.updater.lock();
            if u.quitting {
                return;
            }
            let ready = u.staged.clone().filter(|s| s.build == offer.build);
            if ready.is_none() {
                u.restart_when_ready = true;
                u.failed = None;
            }
            ready
        };
        self.update(|s| {
            s.update_error = None;
            if ready.is_none() {
                s.updating = Some(Updating::Downloading(offer.version));
            }
        });
        let me = self.clone();
        match ready {
            // The app's quit may wait for the UI, whose thread this may be.
            Some(staged) => _ = spawn("orbiterm-update", move || me.install(&staged, false)),
            None => self.prepare_update(),
        }
    }

    fn install(&self, staged: &Staged, overdue: bool) {
        {
            let mut u = self.0.updater.lock();
            if u.quitting {
                return;
            }
            u.quitting = true;
            u.overdue = overdue;
            u.restart_when_ready = false;
        }
        self.update(|s| s.updating = Some(Updating::Restarting(staged.version.clone())));
        if !self.0.host.quit_for_update() {
            self.quit_cancelled();
        }
    }

    /// The quit for an update was called off (the user answered Cancel to what it would stop): this build stays for now.
    pub fn quit_cancelled(&self) {
        {
            let mut u = self.0.updater.lock();
            u.quitting = false;
            u.overdue = false;
        }
        self.update(|s| s.updating = None);
    }

    /// The app's last step, whatever it quits for: a build that is in place takes over once this process is gone, and starts
    /// when the quit was for it. After this the app must end.
    pub fn install_on_quit(&self) {
        let (staged, relaunch) = {
            let mut u = self.0.updater.lock();
            if std::mem::replace(&mut u.applied, true) {
                return;
            }
            (u.staged.clone(), u.quitting)
        };
        if let Some(s) = staged
            && let Err(e) = updates::apply(&s, relaunch) {
                tracing::warn!("update: cannot put build {} in place: {e}", s.version);
            }
    }

    // ----- what a page may call -----

    /// A friends/messages/account call for a page or window. A 401 or a 426 sets the matching work going on its own.
    pub fn social(&self, method: &str, path: &str, body: Option<&Value>) -> Value {
        self.0.client.page_call(method, path, body)
    }

    /// The device hash a page may show itself (never the token).
    pub fn device_id_hash() -> String {
        let mut h = Self::device_hash();
        h.truncate(12);
        h
    }
}
