//! The connection to the API: who this computer is (a hacker name and a device token), the heartbeat every minute, the
//! usage it sends, the updates the API offers and when to restart into them. Ports Cloud.swift and cloud.js.

use crate::client::{About, ApiError, Client, Hooks};
use crate::live::Live;
use crate::orbs::{Orb, OrbState};
use crate::updates::{self, Release, Staged};
use crate::xp::Xp;
use anyhow::Result;
use orbiterm_base::prefs;
use parking_lot::{Condvar, Mutex};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often the heartbeat goes.
pub const HEARTBEAT: Duration = Duration::from_secs(60);
/// Usage goes at most this often.
const USAGE_EVERY: Duration = Duration::from_secs(290);
/// Batches of days sent in one pass.
const USAGE_BATCHES: usize = 8;

/// What the app knows that the crate can't: what the user is doing, what is running, how to quit.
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
    /// The mascot, -1 (none) to 3.
    fn mascot(&self) -> Option<i64> {
        None
    }
    /// The AI tools at work since the last heartbeat (`activity::tools`).
    fn tools(&self) -> Vec<String> {
        crate::activity::tools()
    }
    /// The next batch of usage days to send, or None. `source`, then `days`: {"2026-12-27": {kind: tokens…}}.
    fn usage_batch(&self) -> Option<UsageBatch> {
        None
    }
    /// A batch reached the API: its days are done, unless they changed since.
    fn usage_sent(&self, _batch: &UsageBatch) {}
    /// The app may restart now (nothing running that a restart would stop).
    fn can_restart(&self) -> bool {
        true
    }
    /// Chats or terminals with a live session in them, which a restart would end.
    fn has_live_sessions(&self) -> bool {
        false
    }
    /// Quit so that the swap or installer takes over; false when the user cancelled the quit.
    fn quit_for_update(&self) -> bool {
        false
    }
}

/// A host with the defaults.
pub struct PlainHost;
impl Host for PlainHost {}

#[derive(Debug, Clone)]
pub struct UsageBatch {
    pub source: String,
    pub days: Value,
}

/// What the app and its pages get told.
#[derive(Debug, Clone)]
pub enum CloudEvent {
    /// The state changed (heartbeat, sign-in, rename, xp).
    State,
    /// A live line event, as JSON.
    Live(Value),
    /// A build is being downloaded or restarted into; None when neither.
    Updating(Option<Updating>),
    /// A build is staged and waits for a quiet moment; the notice may say "restart".
    UpdateReady { version: String, forced: bool },
    /// The forced build restarts in 5 minutes.
    ForceWarning,
    /// A build couldn't be taken in.
    UpdateFailed(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Updating {
    Downloading(String),
    Restarting(String),
}

/// Whether the API answers and who this computer is.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Link {
    #[default]
    Unknown,
    Online,
    /// The account is suspended: the API still answers, and may still offer an update.
    Suspended,
    Unreachable,
}

#[derive(Debug, Clone, Default)]
pub struct State {
    pub link: Link,
    pub hacker_name: Option<String>,
    pub tag: Option<i64>,
    pub online: i64,
    pub working: i64,
    pub xp: Option<Xp>,
    pub xp_paused: bool,
    pub orb: Option<Orb>,
    /// What the API said when it refused (`account_suspended`): the reason and until when.
    pub suspension: Option<Value>,
    pub hello: Option<Value>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct BeatReply {
    #[serde(rename = "hackerName")]
    hacker_name: Option<String>,
    tag: Option<i64>,
    online: Option<i64>,
    working: Option<i64>,
    update: Option<Release>,
    xp: Option<Xp>,
    #[serde(rename = "xpPaused")]
    xp_paused: Option<bool>,
    orb: Option<Orb>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct IdentifyReply {
    known: bool,
    #[serde(rename = "hackerName")]
    hacker_name: Option<String>,
    tag: Option<i64>,
    token: Option<String>,
}

struct Inner {
    client: Client,
    host: Arc<dyn Host>,
    events: async_channel::Sender<CloudEvent>,
    state: Mutex<State>,
    orb: Mutex<OrbState>,
    updater: Mutex<UpdateState>,
    registering: Mutex<bool>,
    wake: (Mutex<bool>, Condvar),
    stop: Mutex<bool>,
    live: Live,
    last_usage: Mutex<Option<Instant>>,
}

#[derive(Default)]
struct UpdateState {
    staged: Option<Staged>,
    release: Option<Release>,
    forced_since: Option<Instant>,
    force_warned: Option<Instant>,
    failed_build: Option<i64>,
    downloading: bool,
    right_away: bool,
    quit_pending: bool,
}

#[derive(Clone)]
pub struct Cloud(Arc<Inner>);

impl Cloud {
    /// The channel the app listens on, and the cloud. Nothing runs until `start`.
    pub fn new(app_version: &str, build: u32, host: Arc<dyn Host>) -> (Self, async_channel::Receiver<CloudEvent>) {
        let client = Client::new(About::new(app_version, build));
        Self::with_client(client, host)
    }

    pub fn with_client(client: Client, host: Arc<dyn Host>) -> (Self, async_channel::Receiver<CloudEvent>) {
        let (tx, rx) = async_channel::unbounded();
        let state = State {
            hacker_name: prefs::string("hackerName"),
            tag: prefs::number("hackerTag").map(|n| n as i64),
            xp: prefs::string("xp").and_then(|s| serde_json::from_str(&s).ok()),
            ..State::default()
        };
        let state_tx = tx.clone();
        let live_host = host.clone();
        let orb = Arc::new(Mutex::new(OrbState::default()));
        let _ = orb;
        let inner = Arc::new_cyclic(|weak: &std::sync::Weak<Inner>| {
            let w = weak.clone();
            let live = Live::new(
                client.clone(),
                live_host,
                state_tx,
                Box::new(move |ev| {
                    if let Some(i) = w.upgrade() {
                        Cloud(i).on_live(ev);
                    }
                }),
            );
            Inner {
                client: client.clone(),
                host,
                events: tx,
                state: Mutex::new(state),
                orb: Mutex::new(OrbState::default()),
                updater: Mutex::new(UpdateState { right_away: prefs::bool("updateRightAway", false), ..UpdateState::default() }),
                registering: Mutex::new(false),
                wake: (Mutex::new(false), Condvar::new()),
                stop: Mutex::new(false),
                live,
                last_usage: Mutex::new(None),
            }
        });
        let me = Cloud(inner);
        let (a, b) = (me.clone(), me.clone());
        client.set_hooks(Hooks {
            on_signed_out: Some(Box::new(move || a.kick())),
            on_update_required: Some(Box::new(move || {
                let b = b.clone();
                std::thread::spawn(move || b.check_open_release(true));
            })),
        });
        (me, rx)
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

    fn changed(&self) {
        let _ = self.0.events.try_send(CloudEvent::State);
        let s = self.0.state.lock();
        let signed_in = self.0.client.has_token() && s.hacker_name.is_some();
        let reachable = s.link == Link::Online;
        drop(s);
        self.0.live.sync(signed_in, reachable);
    }

    /// Starts the heartbeat thread: the first beat at once, then every minute (and at once on `kick`).
    pub fn start(&self) {
        self.0.live.start();
        if let Some(staged) = self.leftover() {
            self.0.updater.lock().staged = Some(staged);
        }
        let me = self.clone();
        let _ = std::thread::Builder::new().name("orbiterm-cloud".into()).spawn(move || me.run());
        // The open look at the newest build: 20 s after start, then every half hour.
        let me = self.clone();
        let _ = std::thread::Builder::new().name("orbiterm-update-watch".into()).spawn(move || {
            std::thread::sleep(updates::WATCH_FIRST);
            loop {
                if *me.0.stop.lock() {
                    return;
                }
                me.check_open_release(false);
                std::thread::sleep(updates::WATCH_EVERY);
            }
        });
    }

    pub fn stop(&self) {
        *self.0.stop.lock() = true;
        self.0.live.stop();
        self.kick();
    }

    /// A heartbeat now.
    pub fn kick(&self) {
        *self.0.wake.0.lock() = true;
        self.0.wake.1.notify_all();
    }

    fn run(&self) {
        loop {
            if *self.0.stop.lock() {
                return;
            }
            self.beat();
            let mut w = self.0.wake.0.lock();
            if !*w {
                self.0.wake.1.wait_for(&mut w, HEARTBEAT);
            }
            *w = false;
        }
    }

    /// The network came up or went down (the app's reachability monitor says so); coming up beats and reopens the line.
    pub fn network_changed(&self, up: bool) {
        if up {
            self.0.live.kick();
            self.kick();
        }
    }

    /// The computer is going to sleep / woke up.
    pub fn sleeping(&self) {
        self.0.live.sleeping();
    }

    pub fn woke(&self) {
        self.0.live.woke();
        self.kick();
        let me = self.clone();
        std::thread::spawn(move || me.check_open_release(false));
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

    fn client_body(&self, with_name: Option<&str>) -> Value {
        let a = self.0.client.about();
        let mut m = json!({ "deviceHash": Self::device_hash(), "appVersion": a.app_version, "build": a.build, "osVersion": a.os_version });
        if let Some(n) = with_name {
            m["hackerName"] = json!(n);
        }
        m
    }

    /// A device registered with a name (or none yet: `begin`). 409 `device_exists`: this computer registered already; sign in.
    pub fn register(&self, name: Option<&str>) -> Result<(), ApiError> {
        {
            let mut r = self.0.registering.lock();
            if *r {
                return Err(ApiError::new("busy"));
            }
            *r = true;
        }
        let result = (|| {
            let body = self.client_body(name);
            let mut r = self.0.client.request("POST", "v1/devices", Some(&body), None);
            if matches!(&r, Err(e) if e.code == "device_exists") {
                // It lost the token: sign in with the device hash, then retry once.
                if self.identify().is_ok() {
                    r = self.0.client.request("POST", "v1/devices", Some(&body), None);
                }
            }
            let v = r?.json;
            self.take_identity(&v);
            Ok(())
        })();
        *self.0.registering.lock() = false;
        result
    }

    /// Signs in from the device hash (the token is lost: another install, a deleted file).
    pub fn identify(&self) -> Result<(), ApiError> {
        let r: IdentifyReply = crate::client::decode(self.0.client.request("POST", "v1/devices/identify", Some(&self.client_body(None)), None)?.json)?;
        if r.known {
            if let Some(t) = r.token.as_deref() {
                self.0.client.set_token(Some(t));
            }
            let mut s = self.0.state.lock();
            if r.hacker_name.is_some() {
                s.hacker_name = r.hacker_name.clone();
                s.tag = r.tag;
                self.persist_name(&s);
            }
            s.link = Link::Online;
            drop(s);
            self.changed();
        }
        Ok(())
    }

    fn take_identity(&self, v: &Value) {
        if let Some(t) = v.get("token").and_then(Value::as_str) {
            self.0.client.set_token(Some(t));
        }
        let mut s = self.0.state.lock();
        if let Some(n) = v.get("hackerName").and_then(Value::as_str) {
            s.hacker_name = Some(n.to_owned());
        }
        if let Some(t) = v.get("tag").and_then(Value::as_i64) {
            s.tag = Some(t);
        }
        s.link = Link::Online;
        self.persist_name(&s);
        drop(s);
        self.changed();
    }

    fn persist_name(&self, s: &State) {
        match &s.hacker_name {
            Some(n) => prefs::set("hackerName", n.clone()),
            None => prefs::remove("hackerName"),
        }
        match s.tag {
            Some(t) => prefs::set("hackerTag", t),
            None => prefs::remove("hackerTag"),
        }
    }

    /// A token without a name (the welcome screen): the account and friends need one, but the app can already report.
    pub fn begin(&self) -> Result<(), ApiError> {
        self.register(None)
    }

    /// Changes the hacker name. Offline, it is kept (`pendingHackerName`) and goes with the next beat.
    pub fn rename(&self, name: &str) -> Result<(), ApiError> {
        let name = name.trim();
        if !self.0.client.has_token() {
            return self.register(Some(name));
        }
        match self.0.client.call("PATCH", "v1/me", Some(&json!({ "hackerName": name }))) {
            Ok(v) => {
                prefs::remove("pendingHackerName");
                self.take_identity(&v);
                Ok(())
            }
            Err(e) => {
                if e.status < 500 && e.status != 401 && !e.is_offline() {
                    prefs::remove("pendingHackerName");
                } else {
                    prefs::set("pendingHackerName", name);
                }
                Err(e)
            }
        }
    }

    /// Signs this computer out of the account (the token never goes to a page).
    pub fn sign_out(&self) -> Result<(), ApiError> {
        self.0.client.call("POST", "v1/account/signout", Some(&json!({})))?;
        self.0.client.set_token(None);
        let mut s = self.0.state.lock();
        s.hacker_name = None;
        s.tag = None;
        s.xp = None;
        self.persist_name(&s);
        prefs::remove("xp");
        drop(s);
        self.changed();
        Ok(())
    }

    /// Deletes the account with a reason (at most 40 characters) and a text (at most 1000).
    pub fn delete_account(&self, reason: &str, text: &str) -> Result<(), ApiError> {
        let body = json!({ "reason": reason.chars().take(40).collect::<String>(), "text": text.chars().take(1000).collect::<String>() });
        self.0.client.call("DELETE", "v1/account", Some(&body))?;
        self.0.client.set_token(None);
        let mut s = self.0.state.lock();
        *s = State::default();
        self.persist_name(&s);
        prefs::remove("xp");
        drop(s);
        self.changed();
        Ok(())
    }

    // ----- the heartbeat -----

    fn beat_body(&self) -> Value {
        let h = &self.0.host;
        let a = self.0.client.about();
        let mut m = json!({
            "appVersion": a.app_version, "build": a.build, "osVersion": a.os_version,
            "active": h.is_active(),
            "tz": chrono::Local::now().offset().local_minus_utc() / 60,
        });
        if let Some(t) = h.theme().filter(|t| (1..=40).contains(&t.len()) && t.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')) {
            m["theme"] = json!(t);
        }
        if let Some(x) = h.mascot().filter(|x| (-1..=3).contains(x)) {
            m["mascot"] = json!(x);
        }
        let mut tools: Vec<String> = h.tools().into_iter().filter(|t| crate::activity::TOOLS.contains(&t.as_str())).collect();
        tools.sort();
        tools.dedup();
        if !tools.is_empty() {
            m["tools"] = json!(tools);
        }
        m
    }

    fn beat(&self) {
        if !self.0.client.has_token() {
            // Not signed in on this computer: look the device up; nothing else to do before a name exists.
            if self.identify().is_err() {
                self.set_link(Link::Unreachable);
            }
            return;
        }
        // A name chosen offline goes first.
        if let Some(n) = prefs::string("pendingHackerName") {
            let _ = self.rename(&n);
        }
        match self.0.client.call("POST", "v1/heartbeat", Some(&self.beat_body())) {
            Ok(v) => {
                let r: BeatReply = serde_json::from_value(v).unwrap_or_default();
                self.take_beat(r);
                self.send_usage();
            }
            Err(e) if e.status == 401 => {
                self.0.client.set_token(None);
                if self.identify().is_err() {
                    self.set_link(Link::Unreachable);
                }
            }
            Err(e) if e.status == 403 && e.code == "account_suspended" => {
                {
                    let mut s = self.0.state.lock();
                    s.link = Link::Suspended;
                    s.suspension = Some(e.body.clone());
                }
                // A suspended account may still take an update.
                if let Some(rel) = e.body.get("update").and_then(|u| serde_json::from_value::<Release>(u.clone()).ok()) {
                    self.offer_update(rel, true);
                }
                self.changed();
            }
            Err(_) => self.set_link(Link::Unreachable),
        }
    }

    fn set_link(&self, l: Link) {
        let was = std::mem::replace(&mut self.0.state.lock().link, l.clone());
        if was != l {
            self.changed();
        }
    }

    fn take_beat(&self, r: BeatReply) {
        {
            let mut s = self.0.state.lock();
            s.link = Link::Online;
            if r.hacker_name.is_some() {
                s.hacker_name = r.hacker_name;
            }
            if r.tag.is_some() {
                s.tag = r.tag;
            }
            s.online = r.online.unwrap_or(s.online);
            s.working = r.working.unwrap_or(s.working);
            if let Some(x) = r.xp {
                prefs::set("xp", serde_json::to_string(&x).unwrap_or_default());
                s.xp = Some(x);
            }
            s.xp_paused = r.xp_paused.unwrap_or(false);
            self.persist_name(&s);
        }
        if let Some(o) = r.orb {
            self.0.orb.lock().set(&o, true);
            self.0.state.lock().orb = self.0.orb.lock().get().cloned();
        }
        if let Some(u) = r.update {
            self.offer_update(u, false);
        }
        self.changed();
        self.restart_policy();
    }

    /// Your ORB, and the live copy of it.
    pub fn orb(&self) -> Option<Orb> {
        self.0.orb.lock().get().cloned()
    }

    /// Takes a live event into the state: an `xp` push, an ORB push, the `hello`.
    fn on_live(&self, ev: &Value) {
        match ev.get("type").and_then(Value::as_str) {
            Some("xp") => self.apply_xp_event(ev),
            Some("orb" | "orb_settings") => {
                let reload = self.0.orb.lock().event(ev);
                self.0.state.lock().orb = self.0.orb.lock().get().cloned();
                let _ = reload;
            }
            Some("hello") => self.0.state.lock().hello = Some(ev.clone()),
            _ => {}
        }
    }

    /// An `xp` event: `{type:"xp", xp:{…}}`.
    pub fn apply_xp_event(&self, ev: &Value) {
        if let Some(x) = ev.get("xp").and_then(|x| serde_json::from_value::<Xp>(x.clone()).ok()) {
            prefs::set("xp", serde_json::to_string(&x).unwrap_or_default());
            self.0.state.lock().xp = Some(x);
            let _ = self.0.events.try_send(CloudEvent::State);
        }
    }

    // ----- usage -----

    /// Whether the user shares token counts (`shareTokens`, on by default).
    pub fn share_tokens() -> bool {
        prefs::bool("shareTokens", true)
    }

    /// Turning it off stops the sending; back on, only the days after today go (nothing from the time it was off).
    pub fn set_share_tokens(on: bool) {
        prefs::set("shareTokens", on);
        if on {
            let tomorrow = (chrono::Local::now() + chrono::Duration::days(1)).format("%Y-%m-%d").to_string();
            prefs::set("shareTokensFrom", tomorrow);
        } else {
            prefs::remove("shareTokensFrom");
        }
    }

    fn send_usage(&self) {
        if !Self::share_tokens() {
            return;
        }
        {
            let mut last = self.0.last_usage.lock();
            if last.is_some_and(|t| t.elapsed() < USAGE_EVERY) {
                return;
            }
            *last = Some(Instant::now());
        }
        let from = prefs::string("shareTokensFrom");
        for _ in 0..USAGE_BATCHES {
            let Some(b) = self.0.host.usage_batch() else { break };
            let body = json!({ "source": b.source, "days": b.days });
            match self.0.client.call("POST", "v1/usage", Some(&body)) {
                Ok(v) => {
                    if let Some(r) = v.get("rejected").filter(|r| r.as_array().is_some_and(|a| !a.is_empty())) {
                        tracing::debug!("usage: some days were rejected: {}", r.as_array().map_or(0, Vec::len));
                    }
                    if prefs::string("shareTokensFrom") == from {
                        self.0.host.usage_sent(&b);
                    }
                }
                // A batch the API won't take: counted as sent, or it would block the rest forever.
                Err(e) if e.status == 400 => self.0.host.usage_sent(&b),
                Err(_) => break,
            }
        }
    }

    // ----- updates -----

    fn leftover(&self) -> Option<Staged> {
        #[cfg(target_os = "macos")]
        {
            updates::mac::leftover()
        }
        #[cfg(not(target_os = "macos"))]
        {
            None
        }
    }

    pub fn set_update_right_away(&self, on: bool) {
        prefs::set("updateRightAway", on);
        self.0.updater.lock().right_away = on;
        self.restart_policy();
    }

    /// The open look at the newest build (`GET v1/releases/latest`, no key). Only when this build is known and an older one.
    pub fn check_open_release(&self, allow_retry_if_forced: bool) {
        let build = i64::from(self.build());
        if build == 0 {
            return;
        }
        #[cfg(windows)]
        {
            let _ = allow_retry_if_forced;
            self.check_windows();
        }
        #[cfg(not(windows))]
        {
            let Ok(v) = self.0.client.open_get("v1/releases/latest") else { return };
            let Ok(rel) = serde_json::from_value::<Release>(v) else { return };
            if rel.build > build {
                if allow_retry_if_forced && rel.is_forced() {
                    let mut u = self.0.updater.lock();
                    u.failed_build = None;
                }
                self.offer_update(rel, false);
            }
        }
    }

    #[cfg(windows)]
    fn check_windows(&self) {
        let Ok(w) = updates::windows_release(&self.0.client) else { return };
        let feed = if w.feed.is_empty() { updates::OWN_FEED.to_owned() } else { w.feed.clone() };
        if !w.version_ok() || !updates::feed_allowed(&feed) || !updates::newer_version(&w.version, &self.0.client.about().app_version) {
            return;
        }
        let rel = Release { build: i64::MAX, version: w.version, url: feed, force: Some(w.force), ..Release::default() };
        self.offer_update(rel, false);
    }

    /// A build is on offer (from the heartbeat, the open look or a 426): download it unless it is the one that failed.
    pub fn offer_update(&self, rel: Release, _suspended: bool) {
        let build = i64::from(self.build());
        if build == 0 || (rel.build <= build && cfg!(not(windows))) {
            return;
        }
        {
            let mut u = self.0.updater.lock();
            if u.downloading || u.staged.as_ref().is_some_and(|s| s.build >= rel.build && s.version == rel.version) || u.failed_build == Some(rel.build) {
                u.release = Some(rel);
                return;
            }
            if rel.is_forced() && u.forced_since.is_none() {
                u.forced_since = Some(Instant::now());
            }
            u.release = Some(rel.clone());
            u.downloading = true;
        }
        let me = self.clone();
        let _ = std::thread::Builder::new().name("orbiterm-update".into()).spawn(move || me.download(rel));
    }

    fn download(&self, rel: Release) {
        let _ = self.0.events.try_send(CloudEvent::Updating(Some(Updating::Downloading(rel.version.clone()))));
        let result = self.prepare(&rel);
        {
            let mut u = self.0.updater.lock();
            u.downloading = false;
            match &result {
                Ok(s) => {
                    u.staged = Some(s.clone());
                    u.failed_build = None;
                }
                Err(_) => u.failed_build = Some(rel.build),
            }
        }
        let _ = self.0.events.try_send(CloudEvent::Updating(None));
        match result {
            Ok(s) => {
                let _ = self.0.events.try_send(CloudEvent::UpdateReady { version: s.version, forced: rel.is_forced() });
                self.restart_policy();
            }
            Err(f) => {
                tracing::warn!("update: {f}");
                let _ = self.0.events.try_send(CloudEvent::UpdateFailed(f.code().to_owned()));
            }
        }
    }

    fn prepare(&self, rel: &Release) -> Result<Staged, updates::Failure> {
        let mut progress = |_f: f64| {};
        #[cfg(windows)]
        {
            let feed = rel.url.clone();
            let latest = updates::feed_latest(&feed).map_err(|e| updates::Failure::Other(e.to_string()))?;
            if latest.version != rel.version {
                return Err(updates::Failure::BadBundle);
            }
            updates::prepare(&self.0.client, rel, Some((&feed, &latest)), &mut progress)
        }
        #[cfg(not(windows))]
        {
            updates::prepare(&self.0.client, rel, None, &mut progress)
        }
    }

    /// Whether a forced build has waited past the hour: the app quits at its next chance (`overdue_forced_update`).
    pub fn overdue_forced_update(&self) -> bool {
        let u = self.0.updater.lock();
        u.staged.is_some() && u.release.as_ref().is_some_and(Release::is_forced) && u.forced_since.is_some_and(|t| t.elapsed() >= updates::FORCE_AFTER)
    }

    pub fn staged(&self) -> Option<Staged> {
        self.0.updater.lock().staged.clone()
    }

    /// When a staged build installs: idle for 10 minutes, or "right away", and the app can restart; a forced one at once when
    /// nothing is running, else after waiting out the hour with a warning 5 minutes before.
    fn restart_policy(&self) {
        let (staged, forced, right_away) = {
            let u = self.0.updater.lock();
            (u.staged.clone(), u.release.as_ref().is_some_and(Release::is_forced), u.right_away)
        };
        let Some(staged) = staged else { return };
        let idle = self.0.host.idle_seconds();
        let can = self.0.host.can_restart();
        if forced {
            let waited = self.0.updater.lock().forced_since.map_or(Duration::ZERO, |t| t.elapsed());
            if can && (!self.0.host.has_live_sessions() || right_away || idle >= updates::AWAY_BEFORE_INSTALL) {
                self.install(&staged);
                return;
            }
            let (warn_due, warned) = {
                let u = self.0.updater.lock();
                (waited + updates::FORCE_WARN >= updates::FORCE_AFTER && u.force_warned.is_none(), u.force_warned)
            };
            if warn_due {
                self.0.updater.lock().force_warned = Some(Instant::now());
                let _ = self.0.events.try_send(CloudEvent::ForceWarning);
            } else if waited >= updates::FORCE_AFTER && warned.is_some_and(|w| w.elapsed() >= updates::FORCE_WARN) {
                self.install(&staged);
            }
            return;
        }
        if can && (right_away || idle >= updates::AWAY_BEFORE_INSTALL) {
            self.install(&staged);
        }
    }

    /// Installs a staged build now (the user pressed "restart").
    pub fn install_update(&self) {
        if let Some(s) = self.staged() {
            self.install(&s);
        }
    }

    fn install(&self, staged: &Staged) {
        {
            let mut u = self.0.updater.lock();
            if u.quit_pending {
                return;
            }
            u.quit_pending = true;
        }
        let _ = self.0.events.try_send(CloudEvent::Updating(Some(Updating::Restarting(staged.version.clone()))));
        match updates::apply(staged, true) {
            Ok(pending) => {
                if !self.0.host.quit_for_update() {
                    pending.cancel();
                    self.0.updater.lock().quit_pending = false;
                    let _ = self.0.events.try_send(CloudEvent::Updating(None));
                }
            }
            Err(e) => {
                tracing::warn!("update: cannot install: {e}");
                self.0.updater.lock().quit_pending = false;
                let _ = self.0.events.try_send(CloudEvent::Updating(None));
            }
        }
    }

    /// The app is quitting for another reason: a staged build goes in (without starting it) so the next launch is the new one.
    pub fn install_on_quit(&self) {
        let staged = {
            let u = self.0.updater.lock();
            if u.quit_pending { None } else { u.staged.clone() }
        };
        if let Some(s) = staged {
            let _ = updates::apply(&s, false);
        }
    }

    // ----- what a page may call -----

    /// A friends/messages/account call for a page or window. A 401 or a 426 sets the matching work going on its own.
    pub fn social(&self, method: &str, path: &str, body: Option<&Value>) -> Value {
        self.0.client.page_call(method, path, body)
    }

    /// The device hash a page may show itself (never the token).
    pub fn device_id_hash() -> String {
        let h = Self::device_hash();
        h[..12].to_owned()
    }
}
