//! The shared env (mac `EnvSync.swift`, windows `envsync.js`): the env files of a project, shared with friends and kept the
//! same on every computer. What a variable holds lives in the user's own env file and in this process's memory only: it is
//! never logged, never written to this app's state files (only a salted hash, to tell "changed since the last sync"), and
//! never handed to anything but the screen that asks for it.
//!
//! Everything goes through the API with `EnvClient`. One thread runs a share at a time (`sync`). A short mutex guards the
//! state and is never held while waiting for the network, for git or for an env file: a pass takes what it needs, works, and
//! puts the result back with what the user decided meanwhile kept (`commit`). One thread rests (`clock.rs`): timers and the
//! watch of the linked files. Locks are taken in this order: a screen model's, this state's, an editor's `Tiny`.

mod file;
mod folders;
mod incoming;
mod keep;
mod pass;
mod server;
mod state;
mod watch;

pub(crate) use folders::name_of;
pub use folders::{remote_keys, root_of};
pub(crate) use state::State;
pub use state::LinkFor;
use file::*;
use incoming::Merge;
use pass::*;
use state::*;

use crate::api::{ApiReply, EnvClient, EnvEvent, Msg};
use crate::clock::{self, Clock};
use crate::editor::EditorModel;
use crate::files::{self, Failure, Line, LineKind};
use crate::installed::{self, Installed};
use crate::merge::{Eff, EffItem, Hasher, Memo, effective, effective_one, is_dangerous, same, sendable};
use crate::streamer;
use crate::types::*;
use parking_lot::Mutex;
use serde_json::{Value, json};
use sha2::Digest;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

const SEP: char = '\u{1}';

/// Everything is pulled this often, whatever the live line says (as the Mac and Windows apps do): an event may have been lost,
/// and a file on another computer's disk tells nobody that it changed.
const PULL_EVERY: Duration = Duration::from_secs(300);
/// A file that changed must have stayed the same this long before it is read (a save in several writes, a checkout).
const QUIET: Duration = Duration::from_millis(800);
/// How soon a change is looked at.
const NOTICE: Duration = Duration::from_millis(250);

pub(crate) fn key3(a: &str, b: &str, c: &str) -> String {
    format!("{a}{SEP}{b}{SEP}{c}")
}

pub(crate) fn key2(a: &str, b: &str) -> String {
    format!("{a}{SEP}{b}")
}

/// Work queued for a share, run on its thread before the next pass.
pub(crate) type Action = Box<dyn FnOnce(&Arc<EnvSync>) + Send>;

/// The shared env.
pub struct EnvSync {
    pub(crate) client: Arc<dyn EnvClient>,
    pub(crate) st: Mutex<State>,
    tx: async_channel::Sender<EnvEvent>,
    hasher: OnceLock<Hasher>,
    pub(crate) host: String,
    stop: AtomicBool,
    started: AtomicBool,
    pub(crate) clock: Clock,
    me: u64,
    installed: Installed,
    /// Whether the installed app may run on this computer beside this one: its folders are then left to it (`replace_installed`).
    beside: AtomicBool,
    /// Held for as long as this process owns the state folder.
    owns: Mutex<Option<std::fs::File>>,
    /// State files that wait to be written, the newest text of each.
    unsaved: Mutex<BTreeMap<PathBuf, Vec<u8>>>,
    /// What each holds (a digest), so the same text is not written twice.
    saved: Mutex<HashMap<PathBuf, [u8; 32]>>,
}

impl Drop for EnvSync {
    fn drop(&mut self) {
        self.clock.stop();
        self.save_now();
    }
}

impl EnvSync {
    /// The shared env over `client`. `events` hears `Changed` whenever a screen has something new to draw.
    pub fn new(client: Arc<dyn EnvClient>) -> (Arc<EnvSync>, async_channel::Receiver<EnvEvent>) {
        let (tx, rx) = async_channel::bounded(1);
        let host: String = client.host_key().chars().map(|c| if c.is_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
        let s = EnvSync {
            client,
            st: Mutex::new(State::new()),
            tx,
            hasher: OnceLock::new(),
            host,
            stop: AtomicBool::new(false),
            started: AtomicBool::new(false),
            clock: Clock::new(),
            me: clock::owner(),
            installed: Installed::default(),
            beside: AtomicBool::new(true),
            owns: Mutex::new(None),
            unsaved: Mutex::default(),
            saved: Mutex::default(),
        };
        (Arc::new(s), rx)
    }

    /// This app takes the installed one's place (said before `start`): what was decided there goes on here, its folders too.
    /// Until all of it could be copied they are left alone, and the next start tries again.
    pub fn replace_installed(&self) {
        match crate::installed::take_over() {
            Ok(()) => self.beside.store(false, Ordering::Release),
            Err(e) => tracing::warn!("the installed app's env sync state can't be copied: {e}"),
        }
    }

    /// The app started (or the line said hello): the list, then a pull and a reconcile for every link. Starts the watch of the
    /// linked files and the five-minute pull.
    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = Arc::downgrade(self);
        self.clock.on_change(move || {
            if let Some(s) = me.upgrade() {
                s.look_in(NOTICE);
            }
        });
        self.pull_later();
        self.refresh_all();
    }

    fn pull_later(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        self.clock.set((self.me, "pull"), PULL_EVERY, move || {
            if let Some(s) = me.upgrade() {
                s.kick();
                s.pull_later();
            }
        });
    }

    /// Stops the watch, the pull and the timers (the app is closing) and writes what waits to be saved.
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.clock.stop();
        self.save_now();
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    /// The network came back, the computer woke, or five minutes passed: pull everything.
    pub fn kick(self: &Arc<Self>) {
        self.refresh_all();
    }

    /// The app came to the front or left it. In front, what no event told of (a disk on another computer) is looked at once.
    pub fn set_active(self: &Arc<Self>, active: bool) {
        let was = std::mem::replace(&mut self.st.lock().active, active);
        if active && !was {
            self.look_in(Duration::ZERO);
        }
    }

    pub(crate) fn notify(&self) {
        // Full: an event nobody took yet says the same.
        let _ = self.tx.try_send(EnvEvent::Changed);
    }

    /// Bumps the counter and tells the screens (the state lock must not be held).
    pub(crate) fn bump(&self) {
        self.st.lock().bump();
        self.notify();
    }

    /// Runs `f` on the state, then tells the screens something changed.
    pub(crate) fn with_bump<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let r = {
            let mut st = self.st.lock();
            let r = f(&mut st);
            st.bump();
            r
        };
        self.notify();
        r
    }

    /// Bumped whenever anything the screens draw changed.
    pub fn rev(&self) -> u64 {
        self.st.lock().rev
    }

    /// Runs `f` on a thread of its own. False when none could be started: the caller puts back what it marked as running.
    pub(crate) fn work(self: &Arc<Self>, name: &str, f: impl FnOnce(&Arc<Self>) + Send + 'static) -> bool {
        let s = self.clone();
        match std::thread::Builder::new().name(name.to_owned()).spawn(move || f(&s)) {
            Ok(_) => true,
            Err(e) => {
                tracing::error!("no thread for {name}: {e}");
                false
            }
        }
    }

    /// Runs `f` after `wait` on the env thread, in the place of the same owner's timer of that name.
    pub(crate) fn after(self: &Arc<Self>, key: clock::Key, wait: Duration, f: impl FnOnce(&Arc<Self>) + Send + 'static) {
        let me = Arc::downgrade(self);
        self.clock.set(key, wait, move || {
            if let Some(s) = me.upgrade() {
                f(&s);
            }
        });
    }
}
