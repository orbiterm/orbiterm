//! The shared env (mac `EnvSync.swift`, windows `envsync.js`): the env files of a project, shared with friends and kept the
//! same on every computer. What a variable holds lives in the user's own env file and in this process's memory only: it is
//! never logged, never written to this app's state files (only a salted hash, to tell "changed since the last sync"), and
//! never handed to anything but the screen that asks for it.
//!
//! Everything goes through the API with `EnvClient`. One thread runs a share at a time (`sync`). A short mutex guards the
//! state and is never held while waiting for the network, for git or for an env file: a pass takes what it needs, works, and
//! puts the result back with what the user decided meanwhile kept (`commit`). One thread rests (`clock.rs`): timers and the
//! watch of the linked files. Locks are taken in this order: a screen model's, this state's, an editor's `Tiny`.

use crate::api::{ApiReply, EnvClient, EnvEvent, Msg};
use crate::clock::{self, Clock};
use crate::editor::EditorModel;
use crate::files::{self, Failure, Line, LineKind};
use crate::git;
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

/// A pending change to push: path, name, op ("set" or "delete"), value, enabled, the version it was made on.
#[derive(Clone)]
struct Push {
    path: String,
    name: String,
    op: &'static str,
    value: Option<String>,
    enabled: bool,
    base: i64,
}

#[derive(Default)]
struct FilePass {
    held: usize,
    skipped: bool,
    missing: bool,
    wrote: bool,
    /// It is there and can't be written or read here.
    locked: bool,
    /// What was to be written doesn't read back as the same variables: nothing was written.
    odd: bool,
    /// A new file (or one that came back) the editor has unsaved edits of: left alone, untouched, until the editor is clean.
    editing: bool,
    pushes: Vec<Push>,
    items: Vec<AppliedItem>,
    notes: Vec<String>,
    who: String,
    /// The file's inode after this pass (0: not known).
    ino: u64,
    /// The file's signature as this pass read or wrote it.
    sig: Option<String>,
}

/// One file of a link to go through.
struct Job<'a> {
    share: &'a EnvShare,
    root: &'a str,
    path: &'a str,
    changes: Vec<(String, EnvRemote)>,
    is_new: bool,
    initial: Option<&'a EnvInitial>,
    allow_danger: &'a HashSet<String>,
    reappeared: bool,
    known_ino: Option<u64>,
    /// The server's copy of the file.
    server: BTreeMap<String, EnvRemote>,
}

pub(crate) struct CallResult {
    pub json: Value,
    pub error: Option<String>,
}

/// A linked file as it was last seen.
struct Seen {
    sig: String,
    at: Instant,
    /// It changed and wasn't read since.
    changed: bool,
}

pub(crate) struct State {
    pub rev: u64,
    /// Goes up when the account changes: a pass begun for the one before puts nothing back.
    epoch: u64,
    pub shares: Vec<EnvShare>,
    /// Goes up when an event or an action changes the list: a list asked for before is then old.
    list_rev: u64,
    pub online: bool,
    pub syncing: bool,
    pub applied: Option<EnvApplied>,
    /// A message for the env view of a share that ended (removed, stopped), shown once.
    pub ended: Option<Msg>,
    /// A folder that was linked without asking (a new computer): its env view says so once.
    pub linked_note: Option<(String, String)>,
    /// The last error a sync met (a limit, a bad name) for the share it concerns.
    pub error_text: HashMap<String, Msg>,
    error_at: HashMap<String, Instant>,
    pub signed_in: Option<bool>,
    pub account_id: Option<String>,
    pub friends: Vec<EnvPerson>,
    pub my_avatar: Option<String>,
    my_avatar_for: Option<String>,
    pub store: EnvStore,
    /// The server's variables, by share, path, name. Only in memory; complete once a pull from 0 came.
    pub remote: HashMap<String, Snapshot>,
    pub complete: HashSet<String>,
    busy: HashSet<String>,
    again: HashSet<String>,
    pub full_next: HashSet<String>,
    pub last_full: HashMap<String, Instant>,
    actions: HashMap<String, VecDeque<Action>>,
    waiting: HashSet<String>,
    pub held: HashMap<String, usize>,
    pub locked_files: HashSet<String>,
    /// New files (or ones that came back) held back because the editor has unsaved edits of them.
    editing_new: HashSet<String>,
    /// Shares this account is ending itself (leave, stop sharing): the live event that comes before the HTTP answer ends them silently.
    pub ending_by_me: HashSet<String>,
    pending_initial: HashMap<String, EnvInitial>,
    /// Where each folder asked about stands, worked out on another thread. By the folder as it was asked for.
    places: HashMap<String, Place>,
    resolving: HashSet<String>,
    known: Option<(Instant, Vec<Known>)>,
    sigs: HashMap<String, Seen>,
    loading: bool,
    offer_keys: HashMap<String, Vec<String>>,
    pub opened_waiting: HashSet<String>,
    editors: Vec<Weak<EditorModel>>,
    real_cache: HashMap<String, String>,
    /// The folders the installed app syncs (`installed.rs`); None: not known (yet), so none is free.
    taken: Option<HashSet<String>>,
    /// This process holds the state folder: no second copy of this app writes the same files.
    alone: bool,
    /// The app is in front.
    active: bool,
}

impl State {
    fn new() -> State {
        State {
            rev: 0,
            epoch: 0,
            shares: Vec::new(),
            list_rev: 0,
            online: true,
            syncing: false,
            applied: None,
            ended: None,
            linked_note: None,
            error_text: HashMap::new(),
            error_at: HashMap::new(),
            signed_in: None,
            account_id: None,
            friends: Vec::new(),
            my_avatar: None,
            my_avatar_for: None,
            store: EnvStore::default(),
            remote: HashMap::new(),
            complete: HashSet::new(),
            busy: HashSet::new(),
            again: HashSet::new(),
            full_next: HashSet::new(),
            last_full: HashMap::new(),
            actions: HashMap::new(),
            waiting: HashSet::new(),
            held: HashMap::new(),
            locked_files: HashSet::new(),
            editing_new: HashSet::new(),
            ending_by_me: HashSet::new(),
            pending_initial: HashMap::new(),
            places: HashMap::new(),
            resolving: HashSet::new(),
            known: None,
            sigs: HashMap::new(),
            loading: false,
            offer_keys: HashMap::new(),
            opened_waiting: HashSet::new(),
            editors: Vec::new(),
            real_cache: HashMap::new(),
            taken: None,
            alone: false,
            active: true,
        }
    }

    pub fn bump(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// A path with its links resolved, remembered. The first ask reads the disk: never on a thread that draws.
    fn real(&mut self, p: &str) -> String {
        if let Some(r) = self.real_cache.get(p) {
            return r.clone();
        }
        if self.real_cache.len() > 400 {
            self.real_cache.clear();
        }
        let r = files::real(p);
        self.real_cache.insert(p.to_owned(), r.clone());
        r
    }

    /// The share root of a folder, when it was worked out already.
    pub fn root_of(&self, folder: &str) -> Option<String> {
        self.places.get(folder).map(|p| p.root.clone())
    }

    pub fn share(&self, id: &str) -> Option<&EnvShare> {
        self.shares.iter().find(|s| s.id == id)
    }

    pub fn accepted(&self) -> Vec<EnvShare> {
        self.shares.iter().filter(|s| !s.is_pending()).cloned().collect()
    }

    pub fn upsert(&mut self, s: EnvShare) {
        match self.shares.iter().position(|x| x.id == s.id) {
            Some(i) => self.shares[i] = s,
            None => self.shares.insert(0, s),
        }
        self.bump();
    }

    /// The list changed by an event or an action: one asked for before that is thrown away.
    pub fn list_changed(&mut self) {
        self.list_rev += 1;
        self.bump();
    }

    pub fn linked_roots(&self) -> HashMap<String, String> {
        let mut m = HashMap::new();
        for (id, st) in &self.store.shares {
            for l in &st.links {
                m.insert(l.root.clone(), id.clone());
            }
        }
        m
    }

    /// The installed app syncs this folder, or a second copy of this app holds the state: nothing here syncs it.
    pub fn is_taken(&self, root: &str) -> bool {
        !self.alone || self.taken.as_ref().is_none_or(|t| installed::takes(t, root))
    }

    pub fn is_owner(&self, s: &EnvShare) -> bool {
        self.account_id.as_deref() == Some(s.owner.id.as_str())
    }

    pub fn is_admin(&self, s: &EnvShare, id: &str) -> bool {
        s.owner.id == id || s.members.iter().any(|m| m.id == id && m.admin == Some(true) && m.invited != Some(true))
    }

    /// Owner or admin: may invite and remove people.
    pub fn can_manage(&self, s: &EnvShare) -> bool {
        self.account_id.as_deref().is_some_and(|a| self.is_admin(s, a))
    }

    pub fn member_name(&self, share: Option<&EnvShare>, id: Option<&str>) -> String {
        let Some(id) = id else { return "?".into() };
        if let Some(s) = share {
            if s.owner.id == id {
                return s.owner.name.clone();
            }
            if let Some(m) = s.members.iter().find(|m| m.id == id) {
                return m.name.clone();
            }
        }
        self.friends.iter().find(|f| f.id == id).map_or_else(|| "?".into(), |f| f.name.clone())
    }

    fn set_error(&mut self, id: &str, m: Msg) {
        self.error_text.insert(id.to_owned(), m);
        self.error_at.insert(id.to_owned(), Instant::now());
    }

    fn clear_error(&mut self, id: &str) {
        self.error_text.remove(id);
        self.error_at.remove(id);
    }

    /// The editor of this root and path has unsaved edits (a sync would write over them).
    pub fn is_held(&mut self, root: &str, path: &str) -> bool {
        let r = self.real(root);
        let editors: Vec<Arc<EditorModel>> = self.editors.iter().filter_map(Weak::upgrade).collect();
        editors.iter().any(|m| {
            let Some((folder, rel)) = m.dirty_file() else { return false };
            let f = self.real(&folder);
            files::below(&f, &r).is_some_and(|p| (if p.is_empty() { rel } else { format!("{p}/{rel}") }) == path)
        })
    }

    /// The link a folder is in: share, root and the folder's place below the root. None in a folder the installed app syncs:
    /// here it is a plain folder.
    /// Asked for on every draw: it looks only at what is known, never at the disk.
    pub fn link_for(&self, folder: &str) -> Option<LinkFor> {
        let (id, p) = self.linked(folder)?;
        Some(LinkFor { share: self.share(id)?.clone(), prefix: p.prefix.clone(), root: p.root.clone() })
    }

    /// The share a folder is linked to, and where the folder stands in it.
    fn linked(&self, folder: &str) -> Option<(&String, &Place)> {
        let p = self.places.get(folder)?;
        if self.is_taken(&p.root) {
            return None;
        }
        self.store.shares.iter().find(|(_, st)| st.links.iter().any(|l| l.root == p.root)).map(|(id, _)| (id, p))
    }

    /// A friend changed something in the folder's share since its env view was last open. Asked for by every terminal's head on
    /// every draw. None: the folder's root isn't known yet.
    pub fn unseen(&self, folder: &str) -> Option<bool> {
        if !self.store.shares.values().any(|s| s.cursor > s.seen && !s.links.is_empty()) {
            return Some(false);
        }
        self.places.get(folder)?;
        Some(self.linked(folder).is_some_and(|(id, _)| self.share(id).is_some() && self.store.shares.get(id).is_some_and(|s| s.cursor > s.seen)))
    }

    pub fn link(&self, id: &str, root: &str) -> Option<&EnvLink> {
        self.store.shares.get(id)?.links.iter().find(|l| l.root == root)
    }

    pub fn link_mut(&mut self, id: &str, root: &str) -> Option<&mut EnvLink> {
        self.store.shares.get_mut(id)?.links.iter_mut().find(|l| l.root == root)
    }

    /// Files of the share a link has no state for yet: new on this computer (created, or merged by the safe rules).
    fn fresh_paths(&self, id: &str, link: &EnvLink, paths: &[String]) -> HashSet<String> {
        paths
            .iter()
            .filter(|f| !link.files.contains_key(*f) && !link.ignores(f) && !self.waiting.contains(&key3(id, &link.root, f)))
            .cloned()
            .collect()
    }

    /// Everything kept about one file of a link goes.
    pub fn forget_file(&mut self, id: &str, root: &str, path: &str) {
        let key = key3(id, root, path);
        self.held.remove(&key);
        self.waiting.remove(&key);
        self.editing_new.remove(&key);
        self.locked_files.remove(&key);
        self.sigs.remove(&key2(root, path));
    }
}

/// Where a folder stands: its share root (the git top level, or the folder itself) and its path below it.
#[derive(Clone)]
struct Place {
    root: String,
    prefix: String,
}

impl Place {
    /// Reads the disk and runs git.
    fn of(folder: &str) -> Place {
        let real = files::real(folder);
        let root = root_of(&real);
        Place { prefix: files::below(&real, &root).unwrap_or_default(), root }
    }
}

/// A folder's place in a share: the share, its root on this computer, and the folder's path below the root.
#[derive(Clone, Debug)]
pub struct LinkFor {
    pub share: EnvShare,
    pub root: String,
    pub prefix: String,
}

impl LinkFor {
    /// A file's path in the share, from its path below the folder.
    pub fn share_path(&self, rel: &str) -> String {
        if self.prefix.is_empty() { rel.to_owned() } else { format!("{}/{rel}", self.prefix) }
    }
}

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

    /// The key behind the hashes in the state file: random, in a file of this app's own (no keychain).
    pub(crate) fn hasher(&self) -> &Hasher {
        self.hasher.get_or_init(|| {
            let dir = orbiterm_base::paths::data().join("Keys");
            orbiterm_base::paths::make_private(&dir);
            let file = dir.join(format!("env-sync-salt-{}", self.host));
            let read = || std::fs::read(&file).ok().and_then(|d| <[u8; 32]>::try_from(d).ok());
            if let Some(k) = read() {
                return Hasher::new(k);
            }
            let mut fresh = [0u8; 32];
            fresh[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
            fresh[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
            // Written whole beside it, then given the name only while nothing has it: two copies of the app starting at once keep
            // one key, not two. A file that is no key (cut short by a crash) is replaced: kept, every start would make another key
            // and take every synced value for a changed one.
            let part = dir.join(format!("env-sync-salt-{}.{}", self.host, uuid::Uuid::new_v4().simple()));
            let made = orbiterm_base::paths::write_private(&part, &fresh).and_then(|()| {
                if file.exists() { std::fs::rename(&part, &file) } else { std::fs::hard_link(&part, &file).or_else(|_| if file.exists() { Ok(()) } else { std::fs::rename(&part, &file) }) }
            });
            if let Err(e) = made {
                tracing::error!("cannot keep the env sync key: {e}");
            }
            let _ = std::fs::remove_file(&part);
            Hasher::new(read().unwrap_or(fresh))
        })
    }

    pub fn hash_of(&self, value: &str) -> String {
        self.hasher().hash(value)
    }

    // MARK: calls

    /// One call to the API: the body as JSON, the answer's JSON and, when it failed, the error's code. Sets whether we are online.
    pub(crate) fn call(&self, method: &str, path: &str, body: Option<Value>) -> CallResult {
        let r: ApiReply = self.client.request(method, path, body.as_ref());
        if r.status == 0 {
            self.set_online(false);
            return CallResult { json: json!({}), error: Some("offline".into()) };
        }
        let obj = if r.json.is_object() { r.json } else { json!({}) };
        let error = obj.get("error").and_then(Value::as_str).map(str::to_owned).or_else(|| (r.status >= 400).then(|| format!("http_{}", r.status)));
        match error {
            Some(e) => {
                self.set_online(e != "offline");
                let e = if r.status == 429 || e == "Too Many Requests" { "rate_limited".to_owned() } else { e };
                CallResult { json: obj, error: Some(e) }
            }
            None => {
                self.set_online(true);
                CallResult { json: obj, error: None }
            }
        }
    }

    fn set_online(&self, v: bool) {
        let changed = {
            let mut st = self.st.lock();
            let c = st.online != v;
            if c {
                st.online = v;
                st.bump();
            }
            c
        };
        if changed {
            self.notify();
        }
    }

    /// An API error code as words (the code never reaches the screen).
    pub(crate) fn error_message(e: &str) -> Msg {
        const KNOWN: [&str; 22] = [
            "offline", "not_friends", "too_many_members", "too_many_files", "too_many_vars", "too_big", "too_many_shares", "file_exists",
            "already_member", "owner_cannot_leave", "not_owner", "not_shared_file", "bad_change", "self", "members_required", "rate_limited",
            "bad_name", "bad_path", "duplicate", "not_allowed", "not_member", "owner",
        ];
        if e == "sign_in" {
            return Msg::new("env.share.signIn");
        }
        if KNOWN.contains(&e) { Msg::new(&format!("env.share.err.{e}")) } else { Msg::new("env.share.err.failed") }
    }

    pub(crate) fn fail(self: &Arc<Self>, id: &str, code: &str) {
        self.say_error(id, Self::error_message(code));
    }

    /// A message for a share's env view. It goes away after a while, and after a clean pass.
    pub(crate) fn say_error(self: &Arc<Self>, id: &str, m: Msg) {
        self.with_bump(|st| st.set_error(id, m));
        self.expire_errors();
    }

    fn expire_errors(self: &Arc<Self>) {
        let key = (self.me, "errors");
        if self.clock.waits(key) || self.st.lock().error_text.is_empty() {
            return;
        }
        self.after(key, Duration::from_secs(12), |s| {
            s.with_bump(|st| {
                let old: Vec<String> = st.error_at.iter().filter(|(_, t)| t.elapsed() >= Duration::from_secs(10)).map(|(k, _)| k.clone()).collect();
                for id in old {
                    st.clear_error(&id);
                }
            });
            s.expire_errors();
        });
    }

    // MARK: who else syncs here

    /// Takes the state folder for this process: a second copy of this app beside it (the same data folder) then only reads.
    fn take_state(&self) -> bool {
        let mut owns = self.owns.lock();
        if owns.is_some() {
            return true;
        }
        let dir = orbiterm_base::paths::data().join("EnvSync").join(&self.host);
        orbiterm_base::paths::make_private(&dir);
        let file = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(dir.join("lock"));
        match file {
            Ok(f) => match f.try_lock() {
                Ok(()) => {
                    *owns = Some(f);
                    true
                }
                Err(std::fs::TryLockError::WouldBlock) => false,
                // A disk that knows no locks: nothing to tell the two apart by.
                Err(std::fs::TryLockError::Error(e)) => {
                    tracing::warn!("the env sync state can't be locked: {e}");
                    *owns = Some(f);
                    true
                }
            },
            Err(e) => {
                tracing::warn!("no lock for the env sync state: {e}");
                false
            }
        }
    }

    /// Looks again at who syncs what on this computer. True when that changed. Reads files: never on a thread that draws.
    pub(crate) fn look_around(&self) -> bool {
        let alone = self.take_state();
        let taken = if self.beside.load(Ordering::Acquire) { self.installed.roots() } else { Some(HashSet::new()) };
        if taken.is_none() {
            tracing::warn!("the installed app's env sync state can't be read: no folder is synced here");
        }
        let changed = {
            let mut st = self.st.lock();
            let c = st.alone != alone || st.taken != taken;
            st.alone = alone;
            st.taken = taken;
            if c {
                st.bump();
            }
            c
        };
        if changed {
            self.notify();
        }
        changed
    }

    /// The folder is synced by the installed Orbiterm (or by another copy of this one): here it is a plain folder, nothing is
    /// shared, linked or written by the sync.
    pub fn other_app(&self, folder: &str) -> bool {
        let st = self.st.lock();
        // The folder itself while its root isn't known yet.
        let root = st.root_of(folder).unwrap_or_else(|| folder.to_owned());
        st.taken.is_some() && st.is_taken(&root)
    }

    // MARK: identity and the list

    /// Who this account is (its id names the state file) and its friends; whether it is signed in with GitHub or e-mail.
    pub(crate) fn identify(self: &Arc<Self>) -> bool {
        let r = self.call("GET", "v1/social", None);
        let me = r.error.is_none().then(|| r.json.pointer("/me/id").and_then(Value::as_str).map(str::to_owned)).flatten();
        let Some(me) = me else { return false };
        let friends: Vec<EnvPerson> = r
            .json
            .get("friends")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|f| {
                        let id = f.get("id")?.as_str()?.to_owned();
                        let nick = f.get("nick").and_then(Value::as_str).filter(|s| !s.is_empty());
                        let name = nick.or_else(|| f.get("name").and_then(Value::as_str))?.to_owned();
                        Some(EnvPerson { id, name, tag: f.get("tag").and_then(Value::as_i64), avatar: f.get("avatar").and_then(Value::as_str).map(str::to_owned) })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let a = self.call("GET", "v1/account", None);
        self.look_around();
        let new = self.st.lock().account_id.as_deref() != Some(me.as_str());
        // Read before the lock; what waits to be written of this very account goes first.
        let store = if new {
            self.save_now();
            // Not read: nothing is synced now (an empty state would be saved over it), and it is tried again at the next refresh.
            let Some(store) = self.read_store(&me) else { return false };
            Some(store)
        } else {
            None
        };
        let want_avatar = {
            let mut st = self.st.lock();
            st.friends = friends;
            if a.error.is_none() {
                st.signed_in = a.json.get("signedIn").and_then(Value::as_bool);
            }
            // The account and its state change together: a state saved in between would go into the other account's file.
            if let Some(store) = store.filter(|_| st.account_id.as_deref() != Some(me.as_str())) {
                st.account_id = Some(me.clone());
                st.store = store;
                st.epoch += 1;
                st.shares.clear();
                st.list_rev += 1;
                st.remote.clear();
                st.complete.clear();
                st.full_next.clear();
                st.last_full.clear();
                st.actions.clear();
                st.waiting.clear();
                st.held.clear();
                st.locked_files.clear();
                st.editing_new.clear();
                st.ending_by_me.clear();
                st.pending_initial.clear();
                st.sigs.clear();
                st.error_text.clear();
                st.error_at.clear();
                st.applied = None;
            }
            let want = st.my_avatar_for.as_deref() != Some(me.as_str());
            if want {
                st.my_avatar_for = Some(me.clone());
                st.my_avatar = None;
            }
            st.bump();
            want
        };
        self.notify();
        if want_avatar && !self.work("env-avatar", move |s| s.load_my_avatar(&me)) {
            self.st.lock().my_avatar_for = None;
        }
        true
    }

    /// Once per account; a failed fetch is tried again on the next identify.
    fn load_my_avatar(&self, me: &str) {
        let r = self.call("GET", "v1/social/profile/me", None);
        if r.error.is_some() {
            let mut st = self.st.lock();
            if st.my_avatar_for.as_deref() == Some(me) {
                st.my_avatar_for = None;
            }
            return;
        }
        self.with_bump(|st| {
            if st.account_id.as_deref() == Some(me) {
                st.my_avatar = r.json.get("avatar").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
            }
        });
    }

    pub fn refresh_all(self: &Arc<Self>) {
        {
            let mut st = self.st.lock();
            if st.loading {
                return;
            }
            st.loading = true;
            st.waiting.clear();
        }
        let started = self.work("env-refresh", |s| {
            if s.identify() {
                s.load_shares();
                s.auto_link_all();
                let ids: Vec<String> = s.st.lock().store.shares.keys().cloned().collect();
                for id in ids {
                    s.sync(&id);
                }
            }
            s.st.lock().loading = false;
            s.look_in(Duration::ZERO);
        });
        if !started {
            self.st.lock().loading = false;
        }
    }

    pub(crate) fn load_shares(self: &Arc<Self>) {
        for _ in 0..4 {
            let (rev, epoch) = {
                let st = self.st.lock();
                (st.list_rev, st.epoch)
            };
            let r = self.call("GET", "v1/env/shares", None);
            let Some(list) = r.json.get("shares").and_then(Value::as_array).filter(|_| r.error.is_none()) else { return };
            let ids: HashSet<&str> = list.iter().filter_map(|s| s.get("id").and_then(Value::as_str)).collect();
            let gone: Vec<(String, String)> = {
                let mut st = self.st.lock();
                if st.epoch != epoch {
                    return;
                }
                // A share made, ended or answered while the list was on its way: the list may not know it, and a new share's state
                // would go as "over". Asked again.
                if st.list_rev != rev {
                    continue;
                }
                let previous = std::mem::take(&mut st.shares);
                // A share that fails to decode keeps what this Mac knew of it (if anything): only the server's list says a share is over.
                st.shares = list
                    .iter()
                    .filter_map(|raw| match serde_json::from_value::<EnvShare>(raw.clone()) {
                        Ok(s) => Some(s),
                        Err(_) => raw.get("id").and_then(Value::as_str).and_then(|id| previous.iter().find(|p| p.id == id).cloned()),
                    })
                    .collect();
                // A share this account is no longer in (removed or stopped while this computer was off): its state goes.
                st.store
                    .shares
                    .keys()
                    .filter(|id| !ids.contains(id.as_str()))
                    .map(|id| (id.clone(), previous.iter().find(|p| &p.id == id).map(|p| p.title.clone()).unwrap_or_default()))
                    .collect()
            };
            for (id, title) in gone {
                let silent = title.is_empty() || self.st.lock().ending_by_me.contains(&id);
                self.end_share(&id, if silent { None } else { Some(Msg::with("env.share.ended.removed", &[("title", streamer::shown(&title))])) });
            }
            self.bump();
            return;
        }
    }

    // MARK: live events

    /// A live event from the API's line (the app's social socket passes each message here). None of them carries a value or a
    /// variable's name. Never blocks.
    pub fn handle_live(self: &Arc<Self>, json: &str) {
        let Ok(o) = serde_json::from_str::<Value>(json) else { return };
        let Some(kind) = o.get("type").and_then(Value::as_str) else { return };
        let id = o.get("id").and_then(Value::as_str).map(str::to_owned);
        match kind {
            "hello" => self.refresh_all(),
            "env.changed" => {
                let (Some(id), Some(seq)) = (id, o.get("seq").and_then(Value::as_i64)) else { return };
                let go = self.st.lock().store.shares.get(&id).is_some_and(|st| seq > st.cursor);
                if go {
                    self.sync(&id);
                }
            }
            "env.members" => {
                let Some(id) = id else { return };
                let Some(m) = o.get("members").and_then(|m| serde_json::from_value::<Vec<EnvMember>>(m.clone()).ok()) else { return };
                self.with_bump(|st| {
                    if let Some(s) = st.shares.iter_mut().find(|s| s.id == id) {
                        s.members = m;
                        st.list_changed();
                    }
                });
            }
            "env.invite" | "env.added" => {
                if let Some(s) = o.get("share").and_then(|s| serde_json::from_value::<EnvShare>(s.clone()).ok()) {
                    self.with_bump(|st| {
                        st.upsert(s);
                        st.list_changed();
                    });
                }
                if kind == "env.added" {
                    self.work("env-link", |s| s.auto_link_all());
                }
            }
            "env.invite_gone" => {
                if let Some(id) = id {
                    self.with_bump(|st| {
                        st.shares.retain(|s| s.id != id);
                        st.list_changed();
                    });
                }
            }
            "env.removed" | "env.unshared" => {
                let Some(id) = id else { return };
                // After this Mac's own leave or removal the share is already gone here: nothing to say.
                let (known, mine, share) = {
                    let st = self.st.lock();
                    (st.store.shares.contains_key(&id) || st.share(&id).is_some(), st.ending_by_me.contains(&id), st.share(&id).cloned())
                };
                if !known {
                    return;
                }
                if mine {
                    self.end_share(&id, None);
                    return;
                }
                let title = share.as_ref().map(|s| s.title.clone()).unwrap_or_default();
                let text = if kind == "env.removed" {
                    Msg::with("env.share.ended.removed", &[("title", streamer::shown(&title))])
                } else {
                    Msg::with("env.share.ended.unshared", &[("name", share.map(|s| s.owner.name).unwrap_or_default()), ("title", streamer::shown(&title))])
                };
                self.end_share(&id, Some(text));
            }
            _ => {}
        }
    }

    /// The share is over for this account: its state and links are dropped, watching stops, no file is touched.
    pub(crate) fn end_share(self: &Arc<Self>, id: &str, text: Option<Msg>) {
        {
            let mut st = self.st.lock();
            let had = st.store.shares.contains_key(id) || st.share(id).is_some_and(|s| !s.is_pending());
            let roots: Vec<String> = st.store.shares.get(id).map(|s| s.links.iter().map(|l| l.root.clone()).collect()).unwrap_or_default();
            st.store.shares.remove(id);
            st.remote.remove(id);
            st.complete.remove(id);
            st.shares.retain(|s| s.id != id);
            st.list_changed();
            // Everything this Mac kept about the share and its folders goes with it.
            let mine = format!("{id}{SEP}");
            st.pending_initial.retain(|k, _| !k.starts_with(&mine));
            st.held.retain(|k, _| !k.starts_with(&mine));
            st.waiting.retain(|k| !k.starts_with(&mine));
            st.locked_files.retain(|k| !k.starts_with(&mine));
            st.editing_new.retain(|k| !k.starts_with(&mine));
            st.ending_by_me.remove(id);
            for r in &roots {
                let p = format!("{r}{SEP}");
                st.sigs.retain(|k, _| !k.starts_with(&p));
                st.offer_keys.remove(r);
                if st.applied.as_ref().is_some_and(|a| a.root == *r) {
                    st.applied = None;
                }
            }
            st.clear_error(id);
            st.full_next.remove(id);
            st.again.remove(id);
            st.actions.remove(id);
            st.last_full.remove(id);
            st.known = None;
            self.persist(&st);
            if had
                && let Some(t) = text {
                    st.ended = Some(t);
                }
            st.bump();
        }
        self.notify();
        self.look_in(NOTICE);
    }

    // MARK: the state file

    fn state_path(&self, account: &str) -> PathBuf {
        let safe: String = account.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
        orbiterm_base::paths::data().join("EnvSync").join(&self.host).join(format!("{safe}.json"))
    }

    /// None: the file is there and can't be read now (too many open files, a disk that sleeps).
    fn read_store(&self, account: &str) -> Option<EnvStore> {
        let path = self.state_path(account);
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(EnvStore::default()),
            Err(e) => {
                tracing::warn!("cannot read the env sync state: {e}");
                return None;
            }
        };
        Some(match serde_json::from_slice::<EnvStore>(&bytes) {
            Ok(s) if s.v == 1 => s,
            // Kept aside: it says which names are "Only me".
            other => {
                tracing::warn!("the env sync state doesn't read{}", other.err().map(|e| format!(" (line {}, column {})", e.line(), e.column())).unwrap_or_default());
                if self.st.lock().alone {
                    let _ = std::fs::rename(&path, path.with_extension("json.bad"));
                }
                EnvStore::default()
            }
        })
    }

    /// The state is to be saved: written whole and atomically by the env thread at once, so no caller waits for the disk.
    pub(crate) fn persist(self: &Arc<Self>, st: &State) {
        let Some(account) = st.account_id.as_deref().filter(|_| st.alone) else { return };
        match serde_json::to_vec(&st.store) {
            Ok(data) => {
                self.unsaved.lock().insert(self.state_path(account), data);
                self.save_in(Duration::ZERO);
            }
            Err(e) => tracing::error!("cannot write down the env sync state: {e}"),
        }
    }

    fn save_in(self: &Arc<Self>, wait: Duration) {
        let me = Arc::downgrade(self);
        self.clock.set((self.me, "save"), wait, move || {
            if let Some(s) = me.upgrade()
                && !s.save_now() {
                    // "Only me" lives nowhere else: tried until it is on the disk.
                    s.save_in(Duration::from_secs(5));
                }
        });
        // After `stop` no timer runs.
        if self.stopped() {
            self.save_now();
        }
    }

    /// Writes the state files that wait. False when one could not be written: it waits on.
    fn save_now(&self) -> bool {
        // Held through the writing: two writers would put an older text over a newer one.
        let mut saved = self.saved.lock();
        let mut fine = true;
        loop {
            let Some((path, data)) = self.unsaved.lock().pop_first() else { return fine };
            let digest: [u8; 32] = sha2::Sha256::digest(&data).into();
            if saved.get(&path) == Some(&digest) {
                continue;
            }
            if let Some(dir) = path.parent() {
                orbiterm_base::paths::make_private(dir);
            }
            let mut result = orbiterm_base::paths::write_private(&path, &data);
            // Another program (an antivirus, the indexer) holding the file a moment: tried again.
            for _ in 0..4 {
                if result.is_ok() || !cfg!(windows) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
                result = orbiterm_base::paths::write_private(&path, &data);
            }
            match result {
                Ok(()) => {
                    saved.insert(path, digest);
                }
                Err(e) => {
                    tracing::warn!("cannot save the env sync state: {e}");
                    self.unsaved.lock().entry(path).or_insert(data);
                    fine = false;
                    return fine;
                }
            }
        }
    }

    // MARK: roots (the git top level of a folder)

    /// The share root of a folder: the git top level, or the folder itself when it is no repo. Cached; the first ask works it
    /// out on another thread and the screens redraw when it is known.
    pub fn share_root(self: &Arc<Self>, folder: &str) -> Option<String> {
        let have = self.st.lock().root_of(folder);
        if have.is_none() {
            self.prepare(folder);
        }
        have
    }

    /// Works the folder's root out on another thread, once.
    pub fn prepare(self: &Arc<Self>, folder: &str) {
        {
            let mut st = self.st.lock();
            if st.places.contains_key(folder) || !st.resolving.insert(folder.to_owned()) {
                return;
            }
        }
        let k = folder.to_owned();
        let started = self.work("env-root", move |s| {
            let place = Place::of(&k);
            let opened = s.with_bump(|st| {
                st.resolving.remove(&k);
                st.places.insert(k.clone(), place);
                st.opened_waiting.remove(&k)
            });
            if opened {
                s.view_opened(&k);
            }
        });
        if !started {
            self.st.lock().resolving.remove(folder);
        }
    }

    /// The share root of a folder, worked out here and now (runs git: never on a thread that draws).
    pub fn share_root_blocking(&self, folder: &str) -> String {
        if let Some(r) = self.st.lock().root_of(folder) {
            return r;
        }
        let place = Place::of(folder);
        let root = place.root.clone();
        self.st.lock().places.insert(folder.to_owned(), place);
        root
    }

    pub fn link_for(self: &Arc<Self>, folder: &str) -> Option<LinkFor> {
        let have = self.st.lock().link_for(folder);
        if have.is_none() {
            // Not known yet: the root is worked out and the screens ask again.
            let _ = self.share_root(folder);
        }
        have
    }

    // MARK: known folders

    /// Every open terminal's folder, the recent ones and the linked roots, each as its share root, with its remote keys. Cached
    /// for a minute; runs git, so never on a thread that draws.
    pub fn known_roots(&self) -> Vec<Known> {
        let linked: Vec<String> = {
            let st = self.st.lock();
            if let Some((at, roots)) = &st.known
                && at.elapsed() < Duration::from_secs(60) {
                    return roots.clone();
                }
            st.store.shares.values().flat_map(|s| s.links.iter().map(|l| l.root.clone())).collect()
        };
        let mut folders = self.client.open_folders();
        folders.extend(linked);
        folders.extend(self.client.recent_folders(200));
        let mut asked = HashSet::new();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for f in folders {
            if !asked.insert(f.clone()) || !std::path::Path::new(&f).is_dir() {
                continue;
            }
            let root = root_of(&f);
            if git::broad(&root) || !seen.insert(root.clone()) {
                continue;
            }
            out.push(Known { keys: remote_keys(&root).into_iter().collect(), name: name_of(&root), root });
        }
        self.st.lock().known = Some((Instant::now(), out.clone()));
        out
    }

    /// Roots that match a share: the same repo (a remote in common), and ones that only share its name. Folders of another share
    /// and those the installed app syncs are left out.
    pub fn matches(&self, s: &EnvShare, among: &[Known]) -> (Vec<Known>, Vec<Known>) {
        let keys: HashSet<&String> = s.remotes.iter().flatten().collect();
        let free: Vec<&Known> = {
            let st = self.st.lock();
            let linked = st.linked_roots();
            among.iter().filter(|k| linked.get(&k.root).is_none_or(|l| *l == s.id) && !st.is_taken(&k.root)).collect()
        };
        let (same, other): (Vec<&Known>, Vec<&Known>) = free.into_iter().partition(|k| k.keys.iter().any(|x| keys.contains(x)));
        let title = s.title.to_lowercase();
        (same.into_iter().cloned().collect(), other.into_iter().filter(|k| k.name.to_lowercase() == title).cloned().collect())
    }

    /// A new computer or a sign-in: a share accepted on ANOTHER computer (this one has no state for it at all: a share accepted
    /// here, and one answered "Later", always has some) with exactly one matching known root is linked without asking.
    pub fn auto_link_all(self: &Arc<Self>) {
        let open: Vec<EnvShare> = {
            let st = self.st.lock();
            st.accepted().into_iter().filter(|s| !st.store.shares.contains_key(&s.id)).collect()
        };
        if open.is_empty() {
            return;
        }
        let roots = self.known_roots();
        for s in open {
            // The installed app's folders count too: with one of two matches taken, the other is still no clear choice (`link` then
            // refuses a taken one).
            let keys: HashSet<&String> = s.remotes.iter().flatten().collect();
            let linked = {
                let st = self.st.lock();
                if st.store.shares.contains_key(&s.id) {
                    continue;
                }
                st.linked_roots()
            };
            let m: Vec<&Known> = roots.iter().filter(|k| linked.get(&k.root).is_none_or(|l| *l == s.id) && k.keys.iter().any(|x| keys.contains(x))).collect();
            if let [only] = m.as_slice() {
                let _ = self.link(&s.id, &only.root, EnvInitial::default(), true);
            }
        }
    }

    /// An accepted share that matches the folder's root (same repo), has no link here, and was not turned down for this root.
    pub fn offer_for(self: &Arc<Self>, folder: &str) -> Option<EnvShare> {
        let root = self.share_root(folder)?;
        let load = {
            let mut st = self.st.lock();
            if st.is_taken(&root) || st.linked_roots().contains_key(&root) {
                return None;
            }
            let have = st.offer_keys.contains_key(&root);
            if !have {
                st.offer_keys.insert(root.clone(), Vec::new());
            }
            !have
        };
        if load {
            let r = root.clone();
            let started = self.work("env-remotes", move |s| {
                let k = remote_keys(&r);
                if !k.is_empty() {
                    s.with_bump(|st| st.offer_keys.insert(r, k));
                }
            });
            if !started {
                self.st.lock().offer_keys.remove(&root);
            }
        }
        let st = self.st.lock();
        let keys: HashSet<&String> = st.offer_keys.get(&root).into_iter().flatten().collect();
        if keys.is_empty() {
            return None;
        }
        st.accepted().into_iter().find(|s| {
            s.remotes.iter().flatten().any(|k| keys.contains(k)) && !st.store.shares.get(&s.id).is_some_and(|x| x.not_here.contains(&root))
        })
    }

    pub fn dismiss_offer(self: &Arc<Self>, id: &str, root: &str) {
        self.with_bump(|st| {
            let s = st.store.shares.entry(id.to_owned()).or_default();
            if !s.not_here.iter().any(|r| r == root) {
                s.not_here.push(root.to_owned());
            }
            self.persist(st);
        });
    }

    // MARK: links

    /// Whether a root can't be tied to share `id` (None: a new share): it belongs to another one, or the installed app syncs it.
    pub(crate) fn not_free(&self, root: &str, id: Option<&str>) -> bool {
        let st = self.st.lock();
        st.is_taken(root) || st.linked_roots().get(root).is_some_and(|l| Some(l.as_str()) != id)
    }

    /// Ties a root to a share and starts syncing it. A share's first state on this computer comes from one pull from 0. False,
    /// and nothing done, when the root belongs to another share or to the installed app, or the share is gone. Reads the
    /// installed app's state: never on a thread that draws.
    #[must_use]
    pub fn link(self: &Arc<Self>, id: &str, root: &str, initial: EnvInitial, announce: bool) -> bool {
        self.look_around();
        {
            let mut st = self.st.lock();
            let linked = st.linked_roots();
            if st.is_taken(root) || linked.get(root).is_some_and(|l| l != id) || st.share(id).is_none_or(EnvShare::is_pending) || st.account_id.is_none() {
                return false;
            }
            let s = st.store.shares.entry(id.to_owned()).or_default();
            if !s.links.iter().any(|l| l.root == root) {
                s.links.push(EnvLink::new(root, BTreeMap::new()));
            }
            s.not_here.retain(|x| x != root);
            s.later = None;
            self.persist(&st);
            st.pending_initial.insert(key2(id, root), initial);
            if announce {
                st.linked_note = Some((root.to_owned(), name_of(root)));
            }
            st.full_next.insert(id.to_owned());
        }
        self.sync(id);
        self.bump();
        true
    }

    // MARK: running a share (one at a time)

    pub fn sync(self: &Arc<Self>, id: &str) {
        {
            let mut st = self.st.lock();
            if self.stopped() || !st.alone {
                return;
            }
            st.again.insert(id.to_owned());
            if !st.busy.insert(id.to_owned()) {
                return;
            }
            st.syncing = true;
            st.bump();
        }
        self.notify();
        let sid = id.to_owned();
        let started = self.work("env-sync", move |s| {
            loop {
                let action = {
                    let mut st = s.st.lock();
                    let action = st.actions.get_mut(&sid).and_then(VecDeque::pop_front);
                    // Looked at and left in one go: what is asked for after this starts a thread of its own.
                    if s.stopped() || (action.is_none() && !st.again.remove(&sid)) {
                        st.busy.remove(&sid);
                        st.syncing = !st.busy.is_empty();
                        st.bump();
                        break;
                    }
                    action
                };
                match action {
                    Some(a) => {
                        // The installed app may have linked the folder since the button was pressed.
                        s.look_around();
                        let ours = {
                            let st = s.st.lock();
                            st.store.shares.get(&sid).is_some_and(|x| x.links.iter().any(|l| !st.is_taken(&l.root)))
                        };
                        if ours {
                            a(s);
                        }
                    }
                    None => s.run_share(&sid),
                }
            }
            s.notify();
            // The files to watch may be others now.
            s.look_in(NOTICE);
        });
        if !started {
            let mut st = self.st.lock();
            st.busy.remove(id);
            st.syncing = !st.busy.is_empty();
        }
    }

    pub(crate) fn enqueue(self: &Arc<Self>, id: &str, work: Action) {
        {
            let mut st = self.st.lock();
            if self.stopped() || !st.alone {
                return;
            }
            st.actions.entry(id.to_owned()).or_default().push_back(work);
        }
        self.sync(id);
    }

    fn parse_remote(d: &Value) -> Option<(String, String, EnvRemote)> {
        let path = d.get("path")?.as_str()?.to_owned();
        let name = d.get("name")?.as_str()?.to_owned();
        let int = |k: &str| d.get(k).and_then(Value::as_i64).unwrap_or(0);
        let text = |k: &str| d.get(k).and_then(Value::as_str).map(str::to_owned);
        let flag = |k: &str| d.get(k).and_then(Value::as_bool);
        let r = EnvRemote {
            value: text("value"),
            enabled: flag("enabled").unwrap_or(true),
            version: int("version"),
            seq: int("seq"),
            deleted: flag("deleted").unwrap_or(false),
            by: text("by"),
            at: text("at"),
            undo: flag("undo").unwrap_or(false),
        };
        Some((path, name, r))
    }

    pub(crate) fn parse_vars(json: &Value) -> Vec<(String, String, EnvRemote)> {
        json.get("vars").and_then(Value::as_array).map(|a| a.iter().filter_map(Self::parse_remote).collect()).unwrap_or_default()
    }

    fn run_share(self: &Arc<Self>, id: &str) {
        self.look_around();
        let (epoch, sh0, st0) = {
            let st = self.st.lock();
            let (Some(sh0), Some(st0)) = (st.share(id), st.store.shares.get(id)) else { return };
            if st.account_id.is_none() || sh0.is_pending() || st0.links.iter().all(|l| st.is_taken(&l.root)) {
                return;
            }
            (st.epoch, sh0.clone(), st0.clone())
        };
        // A file that is back after it was missing is compared with the whole share (its batch is the server's full copy).
        let back: HashMap<&str, Vec<String>> =
            st0.links.iter().map(|l| (l.root.as_str(), l.missing.iter().flatten().filter(|p| files::signature(p, &l.root).is_some()).cloned().collect())).collect();
        let need_full = {
            let mut st = self.st.lock();
            let forced = st.full_next.remove(id);
            let paths = sh0.paths();
            forced
                || st0.cursor == 0
                || !st.complete.contains(id)
                || back.values().any(|v| !v.is_empty())
                || st0.links.iter().any(|l| !st.fresh_paths(id, l, &paths).is_empty())
        };
        let since = if need_full { 0 } else { st0.cursor };
        let r = self.call("GET", &format!("v1/env/shares/{id}/changes?since={since}"), None);
        if let Some(e) = r.error {
            if e == "not_found" {
                if self.st.lock().epoch == epoch {
                    self.end_share(id, Some(Msg::with("env.share.ended.removed", &[("title", streamer::shown(&sh0.title))])));
                }
            } else if need_full {
                // Asked in full again next time.
                self.st.lock().full_next.insert(id.to_owned());
            }
            return;
        }
        let (Some(seq), Some(raw_files)) = (r.json.get("seq").and_then(Value::as_i64), r.json.get("files").and_then(Value::as_array)) else { return };
        let new_files: Vec<EnvFile> = raw_files
            .iter()
            .filter_map(|f| f.get("path").and_then(Value::as_str).map(|p| EnvFile { path: p.to_owned(), added_by: f.get("addedBy").and_then(Value::as_str).map(str::to_owned) }))
            .collect();
        let paths: Vec<String> = new_files.iter().map(|f| f.path.clone()).collect();
        // The API says so when it purged deletions this computer missed. A whole pull after an earlier one (this Mac was off, or
        // the app restarted, for longer than the server keeps a deletion) is the same: what the whole answer lacks was deleted.
        let api_reset = r.json.get("reset").and_then(Value::as_bool).unwrap_or(false);
        let absent_is_gone = api_reset || (since == 0 && st0.cursor > 0);
        let vars = Self::parse_vars(&r.json);
        let (share, st_now, remote) = {
            let mut st = self.st.lock();
            // It ended, or the account changed, while the answer was on its way: nothing of it is kept.
            if st.epoch != epoch || st.share(id).is_none() || !st.store.shares.contains_key(id) {
                return;
            }
            // The memory copy of the server's variables.
            if since == 0 {
                st.remote.insert(id.to_owned(), Snapshot::new());
                st.complete.insert(id.to_owned());
                st.last_full.insert(id.to_owned(), Instant::now());
            }
            let copy = st.remote.entry(id.to_owned()).or_default();
            for (p, n, v) in &vars {
                copy.entry(p.clone()).or_default().insert(n.clone(), v.clone());
            }
            copy.retain(|p, _| paths.contains(p));
            let remote = copy.clone();
            if let Some(mut s) = st.share(id).cloned()
                && (s.files != new_files || s.seq < seq) {
                    s.files = new_files;
                    s.seq = s.seq.max(seq);
                    st.upsert(s);
                }
            // A file that left the share: its state is dropped and it is no longer watched; the local file stays.
            if let Some(ss) = st.store.shares.get_mut(id) {
                for l in &mut ss.links {
                    l.files.retain(|p, _| paths.contains(p));
                    if let Some(m) = &mut l.missing {
                        m.retain(|p| paths.contains(p));
                    }
                    if let Some(ig) = &mut l.ignored {
                        ig.retain(|p| paths.contains(p));
                        if ig.is_empty() {
                            l.ignored = None;
                        }
                    }
                }
            }
            let (Some(share), Some(now)) = (st.share(id).cloned(), st.store.shares.get(id).cloned()) else { return };
            (share, now, remote)
        };
        let cursor = st_now.cursor;
        let mut held_any = false;
        for link in &st_now.links {
            let mut batch: BTreeMap<String, Vec<(String, EnvRemote)>> = BTreeMap::new();
            // What changed since this computer last dealt with the share (the whole share after a reset).
            for (p, n, v) in &vars {
                if api_reset || v.seq > cursor {
                    batch.entry(p.clone()).or_default().push((n.clone(), v.clone()));
                }
            }
            // A name the whole answer lacks was deleted for good while this computer was away (one only this computer has stays).
            if absent_is_gone {
                for (p, names) in &link.files {
                    for (n, s) in names {
                        let there = remote.get(p).is_some_and(|m| m.contains_key(n)) || batch.get(p).is_some_and(|b| b.iter().any(|x| &x.0 == n));
                        if !s.local && s.v > 0 && !there {
                            let gone = EnvRemote { value: None, enabled: true, version: s.v + 1, seq, deleted: true, by: None, at: None, undo: false };
                            batch.entry(p.clone()).or_default().push((n.clone(), gone));
                        }
                    }
                }
            }
            let fresh = self.st.lock().fresh_paths(id, link, &paths);
            let whole = |p: &str| -> Vec<(String, EnvRemote)> {
                remote.get(p).map(|m| m.iter().filter(|(_, r)| !r.deleted).map(|(k, r)| (k.clone(), r.clone())).collect()).unwrap_or_default()
            };
            for p in &fresh {
                batch.insert(p.clone(), whole(p));
            }
            // A file that came back: its batch is the server's whole copy (like a new file), not what changed since the cursor.
            for p in back.get(link.root.as_str()).into_iter().flatten() {
                if paths.contains(p) && !fresh.contains(p) {
                    batch.insert(p.clone(), whole(p));
                }
            }
            let ikey = key2(id, &link.root);
            let initial = self.st.lock().pending_initial.get(&ikey).cloned().unwrap_or_default();
            if self.reconcile(id, &share, &link.root, batch, &fresh, Some(&initial), &HashSet::new()) {
                held_any = true;
            }
            // The link window's choices are kept until every new file of the link has been dealt with (one may wait for its folder).
            let mut st = self.st.lock();
            let p = format!("{ikey}{SEP}");
            if !st.is_taken(&link.root) && !st.waiting.iter().any(|w| w.starts_with(&p)) && !st.editing_new.iter().any(|w| w.starts_with(&p)) {
                st.pending_initial.remove(&ikey);
            }
        }
        {
            let mut st = self.st.lock();
            if st.epoch != epoch {
                return;
            }
            if !held_any {
                let me = st.account_id.clone();
                let mut news = vars.iter().filter(|v| v.2.seq > cursor).peekable();
                let own = news.peek().is_some() && news.all(|v| v.2.by == me);
                if let Some(s) = st.store.shares.get_mut(id) {
                    s.cursor = s.cursor.max(seq);
                    if own || (since == 0 && cursor == 0) {
                        s.seen = s.seen.max(s.cursor);
                    }
                }
            }
            self.persist(&st);
            st.bump();
        }
        self.notify();
    }

    // MARK: reconciling one link

    /// Remote changes into the link's files, then local changes out. Returns true when something was held back (an editor with
    /// unsaved edits, or a file that can't be written or is missing): the cursor then stays, so the changes come again.
    /// `initial` is for the files that are new to this link; `allow_danger` the dangerous names (path, name) the user said Apply to.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reconcile(
        self: &Arc<Self>,
        id: &str,
        share: &EnvShare,
        root: &str,
        mut batch: BTreeMap<String, Vec<(String, EnvRemote)>>,
        fresh: &HashSet<String>,
        initial: Option<&EnvInitial>,
        allow_danger: &HashSet<String>,
    ) -> bool {
        let (epoch, paths) = {
            let st = self.st.lock();
            if st.is_taken(root) {
                return true;
            }
            let Some(link) = st.link(id, root) else { return false };
            let paths: BTreeSet<String> = link.files.keys().chain(fresh.iter()).filter(|p| share.has_path(p) && !link.ignores(p)).cloned().collect();
            (st.epoch, paths)
        };
        let mut pushes: Vec<Push> = Vec::new();
        let mut any_held = false;
        let mut notes: Vec<String> = Vec::new();
        for path in paths {
            if self.stopped() {
                return true;
            }
            // What is known of the file now: the user may have pressed "Only me" while the file before it was written.
            let (original, known_ino, missing, server) = {
                let st = self.st.lock();
                let Some(link) = st.link(id, root).filter(|l| st.epoch == epoch && !l.ignores(&path)) else { continue };
                (
                    link.files.get(&path).cloned(),
                    link.inodes.as_ref().and_then(|i| i.get(&path)).and_then(|s| s.parse::<u64>().ok()),
                    link.missing.iter().flatten().any(|p| *p == path),
                    st.remote.get(id).and_then(|m| m.get(&path)).cloned().unwrap_or_default(),
                )
            };
            let is_new = original.is_none();
            let mut changes = batch.remove(&path).unwrap_or_default();
            changes.sort_by_key(|c| c.1.seq);
            let original = original.unwrap_or_default();
            let mut state = original.clone();
            let job = Job { share, root, path: &path, changes, is_new, initial: if is_new { initial } else { None }, allow_danger, reappeared: missing, known_ino, server };
            let pass = self.process_file(&job, &mut state);
            any_held |= self.commit(id, root, &path, epoch, is_new, &original, state, pass, &mut pushes, &mut notes);
        }
        self.notify();
        // Local changes out, 200 at a time.
        let mut failed = false;
        while !pushes.is_empty() {
            let mut chunk: Vec<Push> = pushes.drain(..pushes.len().min(200)).collect();
            {
                // Asked at the last moment: a name made "Only me" or a file left out meanwhile must not go.
                let st = self.st.lock();
                let Some(link) = st.link(id, root).filter(|_| st.epoch == epoch && !st.is_taken(root)) else { return any_held };
                chunk.retain(|p| !link.ignores(&p.path) && !link.files.get(&p.path).and_then(|f| f.get(&p.name)).is_some_and(|s| s.local));
            }
            if chunk.is_empty() {
                continue;
            }
            let changes: Vec<Value> = chunk
                .iter()
                .map(|c| {
                    let mut d = json!({"path": c.path, "name": c.name, "op": c.op, "base": c.base});
                    if c.op == "set" {
                        d["value"] = json!(c.value.as_deref().unwrap_or_default());
                        d["enabled"] = json!(c.enabled);
                    }
                    d
                })
                .collect();
            let r = self.call("POST", &format!("v1/env/shares/{id}/changes"), Some(json!({"changes": changes})));
            if let Some(e) = &r.error {
                if e == "not_found" {
                    self.end_share(id, Some(Msg::with("env.share.ended.removed", &[("title", streamer::shown(&share.title))])));
                } else if e != "offline" {
                    self.fail(id, e);
                }
                failed = true;
                break;
            }
            let results = r.json.get("results").and_then(Value::as_array).cloned().unwrap_or_default();
            self.apply_results(id, root, epoch, &chunk, &results, notes.is_empty());
        }
        // A clean pass takes an old message away (a "save first" or an undo note must not stay for ever).
        if !failed && notes.is_empty() {
            let mut st = self.st.lock();
            if st.error_at.get(id).is_some_and(|t| t.elapsed() > Duration::from_secs(5)) {
                st.clear_error(id);
                st.bump();
            }
        }
        self.expire_errors();
        any_held
    }

    /// Puts back what a pass over one file did. The user may have pressed something while the file was read and written: "Only me"
    /// keeps what they said, and a file they left out keeps no state. Returns true when something was held back.
    #[allow(clippy::too_many_arguments)]
    fn commit(
        self: &Arc<Self>,
        id: &str,
        root: &str,
        path: &str,
        epoch: u64,
        is_new: bool,
        original: &BTreeMap<String, EnvVarState>,
        mut state: BTreeMap<String, EnvVarState>,
        pass: FilePass,
        pushes: &mut Vec<Push>,
        notes: &mut Vec<String>,
    ) -> bool {
        let wkey = key3(id, root, path);
        let file = || path.rsplit('/').next().unwrap_or(path).to_owned();
        let held = {
            let mut guard = self.st.lock();
            let st = &mut *guard;
            if st.epoch != epoch {
                return false;
            }
            if let Some(sig) = &pass.sig {
                st.sigs.insert(key2(root, path), Seen { sig: sig.clone(), at: Instant::now(), changed: false });
            }
            if st.link(id, root).is_none_or(|l| l.ignores(path)) {
                return false;
            }
            if pass.held > 0 {
                st.held.insert(wkey.clone(), pass.held);
            } else {
                st.held.remove(&wkey);
            }
            if pass.editing {
                st.editing_new.insert(wkey);
                return true;
            }
            st.editing_new.remove(&wkey);
            if pass.locked {
                st.locked_files.insert(wkey.clone());
            }
            if pass.odd {
                st.set_error(id, Msg::with("env.share.err.verify", &[("file", file())]));
            }
            let mut held = pass.held > 0;
            if pass.skipped {
                // A file that is not there holds nothing back: the cursor goes on, and the server's whole copy comes when it is back.
                if pass.missing {
                    if let Some(l) = st.link_mut(id, root)
                        && !l.missing.iter().flatten().any(|p| p == path) {
                            let m = l.missing.get_or_insert_default();
                            m.push(path.to_owned());
                            m.sort();
                        }
                } else if is_new {
                    st.waiting.insert(wkey);
                } else {
                    held = true;
                }
            } else {
                st.waiting.remove(&wkey);
                st.locked_files.remove(&wkey);
                if let Some(l) = st.link_mut(id, root) {
                    if let Some(now) = l.files.get(path) {
                        for (name, s) in now {
                            let was = original.get(name).map(|o| o.local);
                            if was != Some(s.local) {
                                state.entry(name.clone()).or_insert_with(|| s.clone()).local = s.local;
                            }
                        }
                    }
                    pushes.extend(pass.pushes.into_iter().filter(|p| !state.get(&p.name).is_some_and(|s| s.local)));
                    l.files.insert(path.to_owned(), state);
                    if let Some(m) = &mut l.missing {
                        m.retain(|p| p != path);
                        if m.is_empty() {
                            l.missing = None;
                        }
                    }
                    if pass.ino != 0 {
                        l.inodes.get_or_insert_default().insert(path.to_owned(), pass.ino.to_string());
                    }
                }
                if let Some(n) = pass.notes.first().filter(|_| notes.is_empty()) {
                    st.set_error(id, Msg::with("env.share.err.badVar", &[("key", n.clone())]));
                }
                notes.extend(pass.notes);
                if !pass.items.is_empty() && !is_new {
                    st.applied = Some(EnvApplied { root: root.to_owned(), path: path.to_owned(), who: pass.who, items: pass.items });
                    // The editor's status line, with Undo, for 8 seconds.
                    self.after((self.me, "applied"), Duration::from_secs(8), |s| s.with_bump(|st| st.applied = None));
                }
            }
            self.persist(st);
            st.bump();
            held
        };
        if pass.wrote {
            self.sync_written(root, path);
        }
        held
    }

    fn apply_results(self: &Arc<Self>, id: &str, root: &str, epoch: u64, chunk: &[Push], results: &[Value], clean: bool) {
        // Hashed before the lock.
        let hashes: Vec<String> = chunk.iter().map(|c| c.value.as_deref().map(|v| self.hash_of(v)).unwrap_or_default()).collect();
        {
            let mut st = self.st.lock();
            if st.epoch != epoch {
                return;
            }
            if clean {
                st.clear_error(id);
            }
            let mut remote_updates: Vec<(String, String, EnvRemote)> = Vec::new();
            if let Some(link) = st.link_mut(id, root) {
                for (i, c) in chunk.iter().enumerate() {
                    let Some(r) = results.get(i) else { continue };
                    let version = r.get("version").and_then(Value::as_i64).unwrap_or(0);
                    let now = link.files.get(&c.path).and_then(|f| f.get(&c.name)).cloned();
                    // "Only me" pressed while this was on its way: what went is what the server has, and it stays "Only me".
                    let local = now.as_ref().is_some_and(|s| s.local);
                    let agreed = || EnvVarState::new(version, hashes[i].clone(), c.enabled, local);
                    match r.get("status").and_then(Value::as_str) {
                        Some("applied" | "same") => {
                            if c.op != "delete" {
                                link.files.entry(c.path.clone()).or_default().insert(c.name.clone(), agreed());
                            } else if !local && let Some(f) = link.files.get_mut(&c.path) {
                                f.remove(&c.name);
                            }
                        }
                        Some("conflict") => {
                            let cur = r.get("current").cloned().unwrap_or(json!({}));
                            let deleted = cur.get("deleted").and_then(Value::as_bool).unwrap_or(false);
                            let value = cur.get("value").and_then(Value::as_str).map(str::to_owned);
                            let enabled = cur.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                            if c.op == "set" && !deleted && same(value.as_deref(), c.value.as_deref()) && enabled == c.enabled {
                                link.files.entry(c.path.clone()).or_default().insert(c.name.clone(), agreed());
                                continue;
                            }
                            if !local {
                                let mut s = now.unwrap_or_else(EnvVarState::blank);
                                s.conflict = Some(Conflict { v: version });
                                link.files.entry(c.path.clone()).or_default().insert(c.name.clone(), s);
                            }
                            let text = |k: &str| cur.get(k).and_then(Value::as_str).map(str::to_owned);
                            remote_updates.push((c.path.clone(), c.name.clone(), EnvRemote { value, enabled, version, seq: 0, deleted, by: text("by"), at: text("at"), undo: false }));
                        }
                        _ => {}
                    }
                }
            }
            for (p, n, r) in remote_updates {
                st.remote.entry(id.to_owned()).or_default().entry(p).or_default().insert(n, r);
            }
            self.persist(&st);
            st.bump();
        }
        self.notify();
    }

    /// One file: the remote changes first (rules 1 to 4 of the contract), then what changed here. Written once.
    /// A file that is not there is created only when it is new to this link; one this link synced before is paused (never
    /// recreated and never taken for "every name deleted"). A file that came back (`reappeared`) is compared with the server first:
    /// names it lacks come back from the server's copy, and values that differ from the last sync are conflicts, not pushes.
    /// A file replaced while the app was away (another inode, or most of the synced names changed or gone at once: a template
    /// copied over it) is treated the same way.
    /// Reads and writes the file: the state lock is taken only for a moment at a time.
    fn process_file(&self, job: &Job, state: &mut BTreeMap<String, EnvVarState>) -> FilePass {
        let Job { share, root, path, is_new, initial, allow_danger, .. } = *job;
        let hasher = self.hasher();
        let original = state.clone();
        let server_file = &job.server;
        let skipped = |state: &mut BTreeMap<String, EnvVarState>| {
            *state = original.clone();
            FilePass { skipped: true, ..Default::default() }
        };
        let is_held = || self.st.lock().is_held(root, path);
        // The editor has unsaved edits of this file and the sync would write the file (a first link, or the file is back): wait for it.
        if (is_new || job.reappeared) && is_held() {
            return FilePass { editing: true, held: job.changes.len().max(1), ..Default::default() };
        }
        let initial_link = initial.is_some_and(|i| i.link);
        // Tried again when another program writes the file at the same moment.
        for _ in 0..3 {
            *state = original.clone();
            let mut reappeared = job.reappeared;
            let mut created = false;
            let read = match read_settled(path, root) {
                Ok(Some(c)) => c,
                // Still being written: the watch comes back to it.
                Ok(None) => return skipped(state),
                Err(Failure::NotAllowed) => {
                    let there = std::fs::symlink_metadata(std::path::Path::new(root).join(path)).is_ok();
                    if there {
                        return skipped(state);
                    }
                    // Not there. A file this link synced before is paused: recreating it would push "every other name deleted".
                    if !is_new {
                        let mut p = skipped(state);
                        p.missing = true;
                        return p;
                    }
                    let wants = initial_link || job.changes.iter().any(|c| !c.1.deleted);
                    let made = wants && files::create(path, root).is_ok();
                    let Some(c) = made.then(|| files::read(path, root).ok()).flatten() else { return skipped(state) };
                    created = true;
                    c
                }
                Err(_) => return FilePass { locked: true, ..skipped(state) },
            };
            let mut pass = FilePass { ino: read.ino, sig: Some(read.sig.clone()), ..Default::default() };
            let mut lines = files::parse(&read.text);
            // Another file under the same name (rm and made again, a copy, but also an editor's or an AI tool's safe save, which
            // writes a new file and renames it over): on its own that is an ordinary save, so it only makes the check below stricter.
            let ino_changed = !is_new && !created && job.known_ino.is_some_and(|k| read.ino != 0 && read.ino != k) && !read.ours;
            let crlf = lines.first().is_some_and(|l| l.eol == "\r\n");
            let final_newline = read.text.is_empty() || read.text.ends_with('\n');
            let memo = Memo::new(hasher);
            let synced_of = |state: &BTreeMap<String, EnvVarState>| -> HashMap<String, String> {
                state.iter().filter(|(_, v)| !v.h.is_empty()).map(|(k, v)| (k.clone(), v.h.clone())).collect()
            };
            let mut eff: Eff = effective(&lines, Some(&synced_of(state)), Some(&memo));
            // Most of the synced names changed or gone at once (`cp .env.example .env` while the app was closed): the file was replaced.
            // With another inode a third is enough.
            if !reappeared && !is_new && !created && !initial_link {
                let synced: Vec<(&String, &EnvVarState)> = original.iter().filter(|(_, v)| v.v > 0 && !v.local && v.conflict.is_none()).collect();
                if synced.len() >= 3 {
                    let mut diff = 0;
                    for (name, s) in &synced {
                        let Some(e) = eff.get(*name) else {
                            diff += 1;
                            continue;
                        };
                        if !e.ambiguous && (s.h != memo.h(&e.value) || s.e != e.enabled) {
                            diff += 1;
                        }
                    }
                    if diff >= 3 && diff * (if ino_changed { 3 } else { 2 }) > synced.len() {
                        reappeared = true;
                    }
                }
            }
            let mut edited = false;
            let mut unwritable = false;
            // Names whose lines go when the pass ends (taking them out at once would move the index of every line after them).
            let mut removed: HashSet<String> = HashSet::new();
            let mut remote_changes: &[(String, EnvRemote)] = &job.changes;
            if !remote_changes.is_empty() && !initial_link && is_held() {
                pass.held = remote_changes.len();
                remote_changes = &[];
            }
            if reappeared {
                // The file is back (made again, maybe from a template): names of the last sync it lacks come back as the server has them.
                for (name, s) in &original {
                    if !(s.v > 0 && !s.local && !eff.contains_key(name)) {
                        continue;
                    }
                    match server_file.get(name).filter(|r| !r.deleted).and_then(|r| r.value.as_ref().map(|v| (r, v))) {
                        Some((r, value)) => {
                            let mut l = Line::pair(name);
                            if files::set_value(&mut l, value, r.enabled) {
                                lines.push(l);
                                edited = true;
                                state.insert(name.clone(), EnvVarState::new(r.version, memo.h(value), r.enabled, false));
                            } else {
                                let mut v = EnvVarState::new(r.version, String::new(), r.enabled, false);
                                v.conflict = Some(Conflict { v: r.version });
                                v.bad = Some(true);
                                state.insert(name.clone(), v);
                            }
                        }
                        None => {
                            state.remove(name);
                        }
                    }
                }
                eff = effective(&lines, Some(&synced_of(state)), Some(&memo));
            }
            for (name, c) in remote_changes {
                if !files::valid_key(name) {
                    continue;
                }
                let key = format!("{path}{SEP}{name}");
                let cur = eff.get(name).cloned();
                let s = state.get(name).cloned();
                pass.who = self.st.lock().member_name(Some(share), c.by.as_deref());
                let conflict = |state: &mut BTreeMap<String, EnvVarState>, bad: bool| {
                    let mut v = s.clone().unwrap_or_else(EnvVarState::blank);
                    v.conflict = Some(Conflict { v: c.version });
                    v.bad = if bad { Some(true) } else { None };
                    state.insert(name.clone(), v);
                };
                if s.as_ref().is_some_and(|s| s.local) {
                    if let Some(x) = state.get_mut(name) {
                        x.v = c.version;
                    }
                    continue;
                }
                let same_as_cur = cur.as_ref().is_some_and(|cur| same(Some(&cur.value), c.value.as_deref()) && cur.enabled == c.enabled);
                let dangerous = !c.deleted && is_dangerous(name) && !same_as_cur;
                match initial.filter(|i| !i.auto) {
                    Some(initial) => {
                        // The link window: the user's own choices. A name it never showed (it differs only since) is asked about.
                        let differs = cur.is_some() && !c.deleted && !same_as_cur;
                        if (dangerous || differs) && !initial.seen.contains(&key) {
                            conflict(state, false);
                            continue;
                        }
                        if dangerous && !initial.danger.contains(&key) {
                            state.insert(name.clone(), EnvVarState::new(c.version, String::new(), true, true));
                            continue;
                        }
                        if differs && initial.mine.contains(&key) {
                            state.insert(name.clone(), EnvVarState::new(c.version, String::new(), true, true));
                            continue;
                        }
                    }
                    None => {
                        if dangerous && !allow_danger.contains(&key) {
                            conflict(state, false);
                            continue;
                        }
                    }
                }
                // Switched off here with no line holding the synced value: nothing of the server's is written over some other commented line.
                if cur.as_ref().is_some_and(|c| c.ambiguous) {
                    conflict(state, false);
                    continue;
                }
                if c.deleted {
                    let Some(cur) = cur else {
                        state.remove(name);
                        continue;
                    };
                    if s.as_ref().is_some_and(|s| s.h == memo.h(&cur.value) && s.e == cur.enabled) {
                        removed.insert(name.clone());
                        eff.remove(name);
                        edited = true;
                        state.remove(name);
                        pass.items.push(AppliedItem { name: name.clone(), kind: AppliedKind::Removed, version: c.version });
                    } else {
                        conflict(state, false);
                    }
                    continue;
                }
                let Some(value) = c.value.clone() else { continue };
                if s.as_ref().is_some_and(|s| s.conflict.is_none() && c.version <= s.v && s.v > 0) && !initial_link {
                    continue;
                }
                let Some(cur) = cur else {
                    if removed.contains(name) {
                        flush_removed(&mut lines, &mut removed, &mut eff, state, &memo);
                    }
                    let mut l = Line::pair(name);
                    if !files::set_value(&mut l, &value, c.enabled) {
                        conflict(state, true);
                        continue;
                    }
                    let canon = files::canonical(&l);
                    lines.push(l);
                    eff.insert(name.clone(), EffItem { value: canon, enabled: c.enabled, index: lines.len() - 1, ambiguous: false });
                    edited = true;
                    state.insert(name.clone(), EnvVarState::new(c.version, memo.h(&value), c.enabled, false));
                    pass.items.push(AppliedItem { name: name.clone(), kind: AppliedKind::Added, version: c.version });
                    continue;
                };
                if same(Some(&cur.value), Some(&value)) && cur.enabled == c.enabled {
                    state.insert(name.clone(), EnvVarState::new(c.version, memo.h(&value), c.enabled, false));
                } else if initial.is_some_and(|i| !i.auto) {
                    // "Use theirs" in the link window.
                    if apply(&mut lines, &mut eff, &mut edited, &mut unwritable, cur.index, &value, c.enabled, name, &memo) {
                        state.insert(name.clone(), EnvVarState::new(c.version, memo.h(&value), c.enabled, false));
                    } else {
                        conflict(state, unwritable);
                    }
                } else if s.as_ref().is_some_and(|s| s.conflict.is_none() && s.h == memo.h(&cur.value) && s.e == cur.enabled) {
                    if apply(&mut lines, &mut eff, &mut edited, &mut unwritable, cur.index, &value, c.enabled, name, &memo) {
                        state.insert(name.clone(), EnvVarState::new(c.version, memo.h(&value), c.enabled, false));
                        pass.items.push(AppliedItem { name: name.clone(), kind: AppliedKind::Changed, version: c.version });
                    } else {
                        conflict(state, unwritable);
                    }
                } else {
                    conflict(state, false);
                }
            }
            // A first link: names only this computer has stay here.
            if initial_link {
                for name in eff.keys() {
                    if !state.contains_key(name) {
                        state.insert(name.clone(), EnvVarState::new(0, String::new(), true, true));
                    }
                }
            }
            // What changed here, to go out.
            for (name, cur) in &eff {
                let s = state.get(name).cloned();
                if s.as_ref().is_some_and(|s| s.local) {
                    continue;
                }
                if let Some(c) = s.as_ref().and_then(|s| s.conflict.as_ref()) {
                    // Both sides came to the same value (`git stash` and `pop`, or typed by hand): nothing left to decide.
                    if let Some(r) = server_file.get(name)
                        && !cur.ambiguous && !r.deleted && r.version >= c.v && r.enabled == cur.enabled && same(r.value.as_deref(), Some(&cur.value)) {
                            state.insert(name.clone(), EnvVarState::new(r.version, memo.h(&cur.value), cur.enabled, false));
                        }
                    continue;
                }
                if cur.ambiguous {
                    // Switched off here: the server's own value goes out as switched off, never another commented line's.
                    if let Some(s) = &s
                        && let Some(t) = server_file.get(name).filter(|t| !t.deleted)
                            && s.v > 0 && s.e && t.version == s.v
                                && let Some(tv) = &t.value
                                    && sendable(name, tv) && memo.h(tv) == s.h {
                                        pass.pushes.push(Push { path: path.to_owned(), name: name.clone(), op: "set", value: Some(tv.clone()), enabled: false, base: s.v });
                                    }
                    continue;
                }
                if !sendable(name, &cur.value) {
                    // A name or value the API would refuse stays on this computer (one bad variable never blocks the others).
                    state.insert(name.clone(), EnvVarState::new(s.as_ref().map_or(0, |s| s.v), s.as_ref().map_or(String::new(), |s| s.h.clone()), s.as_ref().is_none_or(|s| s.e), true));
                    pass.notes.push(name.clone());
                    continue;
                }
                match &s {
                    Some(s) if s.v > 0 => {
                        if s.h != memo.h(&cur.value) || s.e != cur.enabled {
                            if reappeared {
                                // Not a decision: the file came back (from a template, say). The user picks, nothing silently overwrites the shared value.
                                let mut v = s.clone();
                                v.conflict = Some(Conflict { v: server_file.get(name).map_or(s.v, |r| r.version) });
                                state.insert(name.clone(), v);
                            } else {
                                pass.pushes.push(Push { path: path.to_owned(), name: name.clone(), op: "set", value: Some(cur.value.clone()), enabled: cur.enabled, base: s.v });
                            }
                        }
                    }
                    _ => {
                        // s is nil, or version 0
                        if let Some(t) = server_file.get(name).filter(|t| reappeared && t.deleted) {
                            // A name someone deleted, back in a file that came back: the user decides, it is not pushed over the deletion.
                            let mut v = EnvVarState::new(t.version, String::new(), cur.enabled, false);
                            v.conflict = Some(Conflict { v: t.version });
                            state.insert(name.clone(), v);
                        } else if reappeared && s.is_none() {
                            // Not part of the last sync (a template's placeholders, say): stays here until the user shares it.
                            state.insert(name.clone(), EnvVarState::new(0, String::new(), true, true));
                        } else {
                            pass.pushes.push(Push { path: path.to_owned(), name: name.clone(), op: "set", value: Some(cur.value.clone()), enabled: cur.enabled, base: 0 });
                        }
                    }
                }
            }
            if !created && !reappeared && !initial_link {
                for (name, s) in state.iter() {
                    if s.v > 0 && !eff.contains_key(name) && !s.local && s.conflict.is_none() {
                        pass.pushes.push(Push { path: path.to_owned(), name: name.clone(), op: "delete", value: None, enabled: true, base: s.v });
                    }
                }
            }
            if !edited {
                return pass;
            }
            flush_removed(&mut lines, &mut removed, &mut eff, state, &memo);
            let out = files::text_of(&lines, crlf, final_newline);
            // A received value never makes a second entry (or loses one): what was written is read again and must hold the very names and values.
            let want: Vec<&Line> = lines.iter().filter(|l| l.kind == LineKind::Pair).collect();
            let got_lines = files::parse(&out);
            let got: Vec<&Line> = got_lines.iter().filter(|l| l.kind == LineKind::Pair).collect();
            let ok = want.len() == got.len() && want.iter().zip(&got).all(|(a, b)| a.key == b.key && a.enabled == b.enabled && files::canonical(a).as_bytes() == files::canonical(b).as_bytes());
            if !ok {
                return FilePass { odd: true, ..skipped(state) };
            }
            // Typed in since this pass began: the editor's text comes first.
            if !initial_link && is_held() {
                continue;
            }
            match files::write(&out, read.bom, path, root, Some(read.mtime)) {
                Ok(w) => {
                    pass.wrote = true;
                    if w.ino != 0 {
                        pass.ino = w.ino;
                    }
                    pass.sig = Some(w.sig);
                    return pass;
                }
                Err(Failure::Conflict) => continue,
                Err(_) => return FilePass { locked: true, ..skipped(state) },
            }
        }
        skipped(state)
    }

    // MARK: watching the linked files

    /// Looks at the linked files after `wait`, unless a look comes sooner.
    pub(crate) fn look_in(self: &Arc<Self>, wait: Duration) {
        if !self.started.load(Ordering::Acquire) || self.stopped() {
            return;
        }
        let me = Arc::downgrade(self);
        let look = move || {
            if let Some(s) = me.upgrade() {
                s.look();
            }
        };
        self.clock.set_sooner((self.me, "look"), wait, look);
    }

    /// Runs on the env thread when a watched file or folder changed (`clock.rs`), never on a beat: a linked file that changed and
    /// then stayed the same for a while is reconciled. A file that vanished, or one that was missing and is back, is reconciled at
    /// once. Open editors look at their file too.
    fn look(self: &Arc<Self>) {
        let others_changed = self.look_around();
        // (share, root, path, missing)
        let (items, editors, active, linked) = {
            let mut st = self.st.lock();
            st.editors.retain(|w| w.strong_count() > 0);
            let mut v: Vec<(String, String, String, bool)> = Vec::new();
            if st.account_id.is_some() {
                for (id, ss) in &st.store.shares {
                    if st.share(id).is_some_and(EnvShare::is_pending) {
                        continue;
                    }
                    for l in ss.links.iter().filter(|l| !st.is_taken(&l.root)) {
                        v.extend(l.files.keys().map(|p| (id.clone(), l.root.clone(), p.clone(), l.missing.iter().flatten().any(|m| m == p))));
                    }
                }
            }
            let linked: Vec<String> = st.store.shares.iter().filter(|(_, s)| !s.links.is_empty()).map(|(id, _)| id.clone()).collect();
            (v, st.editors.iter().filter_map(Weak::upgrade).collect::<Vec<_>>(), st.active, linked)
        };
        let open: Vec<(String, String)> = editors.iter().filter_map(|m| m.shown_file()).collect();
        // Watched first, then looked at: a change in between is heard.
        let (mut watch_files, mut dirs) = (BTreeSet::new(), BTreeSet::new());
        for (root, path) in items.iter().map(|i| (&i.1, &i.2)).chain(open.iter().map(|o| (&o.0, &o.1))) {
            let (file, near) = files::watch_paths(path, root);
            watch_files.extend(file);
            dirs.extend(near);
        }
        if !linked.is_empty() && self.beside.load(Ordering::Acquire) {
            dirs.extend(self.installed.watched());
        }
        let nothing = watch_files.is_empty() && dirs.is_empty();
        let all = self.clock.watch(&watch_files.into_iter().collect::<Vec<_>>(), &dirs.into_iter().collect::<Vec<_>>());
        let found: Vec<Option<String>> = items.iter().map(|(_, root, path, _)| files::signature(path, root)).collect();
        let mut unsettled = false;
        let mut due: BTreeSet<String> = {
            let mut st = self.st.lock();
            let now = Instant::now();
            let mut due = BTreeSet::new();
            for ((id, root, path, missing), sig) in items.into_iter().zip(found) {
                let key = key2(&root, &path);
                if st.link(&id, &root).is_none() {
                    continue;
                }
                let Some(sig) = sig else {
                    if st.sigs.remove(&key).is_some() {
                        due.insert(id);
                    }
                    continue;
                };
                match st.sigs.get_mut(&key) {
                    None => {
                        st.sigs.insert(key, Seen { sig, at: now, changed: false });
                        if missing {
                            due.insert(id);
                        }
                    }
                    Some(old) if old.sig != sig => {
                        *old = Seen { sig, at: now, changed: true };
                        unsettled = true;
                    }
                    Some(old) if old.changed => {
                        if now.duration_since(old.at) + Duration::from_millis(50) >= QUIET {
                            old.changed = false;
                            due.insert(id);
                        } else {
                            unsettled = true;
                        }
                    }
                    Some(_) => {}
                }
            }
            due
        };
        // A folder the installed app let go of is synced here again.
        due.extend(linked.into_iter().filter(|_| others_changed));
        for id in due {
            self.sync(&id);
        }
        for m in editors {
            m.look();
        }
        if unsettled {
            self.look_in(QUIET);
        } else if !all && !nothing {
            // Something can't be watched (too many folders, a disk that tells of nothing): asked, seldom while nobody looks.
            self.look_in(Duration::from_secs(if active { 2 } else { 15 }));
        }
    }

    // MARK: editors

    pub(crate) fn register_editor(&self, m: &Arc<EditorModel>) {
        let mut st = self.st.lock();
        st.editors.retain(|w| w.strong_count() > 0);
        st.editors.push(Arc::downgrade(m));
    }

    /// What a sync wrote into this file: every editor showing it shows it again (unless something there isn't saved).
    pub(crate) fn sync_written(self: &Arc<Self>, root: &str, path: &str) {
        let editors: Vec<Arc<EditorModel>> = self.st.lock().editors.iter().filter_map(Weak::upgrade).collect();
        for m in editors {
            m.sync_written(root, path);
        }
    }

    /// The file's signature after this app wrote it outside a pass (an editor's save), so the watch doesn't take that for a change
    /// made elsewhere.
    pub(crate) fn remember(&self, root: &str, path: &str, sig: String) {
        self.st.lock().sigs.insert(key2(root, path), Seen { sig, at: Instant::now(), changed: false });
    }
}

/// A folder's own name.
pub(crate) fn name_of(root: &str) -> String {
    std::path::Path::new(root).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Reads a file once nobody writes to it: a program that empties a file and then fills it leaves half of it for a moment, and
/// the other half would go to the friends as deleted. None: written to all the time.
fn read_settled(path: &str, root: &str) -> Result<Option<files::Content>, Failure> {
    const STILL: f64 = 0.5;
    for _ in 0..6 {
        let c = files::read(path, root)?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        let age = now - c.mtime;
        if c.ours || !(0.0..STILL).contains(&age) {
            return Ok(Some(c));
        }
        std::thread::sleep(Duration::from_secs_f64(STILL - age + 0.01));
    }
    Ok(None)
}

/// Sets a line to the server's value, then looks at the file again: it must be that line that stands for the name now (a
/// switched-off line with another enabled one before it would hand the name that other value). A line that is commented out is
/// never rewritten into a live one: the comment stays and a new line follows.
#[allow(clippy::too_many_arguments)]
fn apply(lines: &mut Vec<Line>, eff: &mut Eff, edited: &mut bool, unwritable: &mut bool, idx: usize, value: &str, enabled: bool, name: &str, memo: &Memo) -> bool {
    *unwritable = false;
    let mut target = idx;
    let mut added = false;
    let backup = lines[idx].clone();
    if enabled && !lines[idx].enabled {
        let mut l = Line::pair(name);
        if !files::set_value(&mut l, value, true) {
            *unwritable = true;
            return false;
        }
        lines.push(l);
        target = lines.len() - 1;
        added = true;
    } else if !files::set_value(&mut lines[idx], value, enabled) {
        *unwritable = true;
        return false;
    }
    let h = memo.h(value);
    if let Some(x) = effective_one(lines, name, Some(&h), memo)
        && x.index == target && !x.ambiguous && same(Some(&x.value), Some(value)) && x.enabled == enabled {
            eff.insert(name.to_owned(), x);
            *edited = true;
            return true;
        }
    if added {
        lines.pop();
    } else {
        lines[idx] = backup;
    }
    false
}

fn flush_removed(lines: &mut Vec<Line>, removed: &mut HashSet<String>, eff: &mut Eff, state: &BTreeMap<String, EnvVarState>, memo: &Memo) {
    if removed.is_empty() {
        return;
    }
    lines.retain(|l| !(l.kind == LineKind::Pair && removed.contains(&l.key)));
    removed.clear();
    let synced: HashMap<String, String> = state.iter().filter(|(_, v)| !v.h.is_empty()).map(|(k, v)| (k.clone(), v.h.clone())).collect();
    *eff = effective(lines, Some(&synced), Some(memo));
}

/// The share root of a folder: the git top level, or the folder itself when it is no repo.
pub fn root_of(folder: &str) -> String {
    let key = files::real(folder);
    if let Some(top) = git::read(&key, &["rev-parse", "--show-toplevel"]).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
        return files::real(&top);
    }
    key
}

/// The remote keys of the repo at `root` (at most 10 remotes, origin first): `host/owner/repo`, lower case.
pub fn remote_keys(root: &str) -> Vec<String> {
    let Some(list) = git::read(root, &["remote"]) else { return Vec::new() };
    let mut names: Vec<String> = list.lines().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
    if let Some(i) = names.iter().position(|n| n == "origin") {
        let o = names.remove(i);
        names.insert(0, o);
    }
    let mut out: Vec<String> = Vec::new();
    for n in names.iter().take(10) {
        let Some(url) = git::read(root, &["remote", "get-url", n]).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) else { continue };
        let r = git::parse_remote(&url);
        if r.host.is_empty() {
            continue;
        }
        let key = format!("{}/{}/{}", r.host, r.owner, r.repo).to_lowercase();
        // The API's own rule for a remote (it drops others without a word): the same here, so both sides compare the same keys.
        if key.chars().count() > 300 || !remote_rule(&key) {
            continue;
        }
        if !out.contains(&key) {
            out.push(key);
        }
        if out.len() == 5 {
            break;
        }
    }
    out
}

/// `^[a-z0-9][a-z0-9.-]*(/[^\s/\\]+)+$`
fn remote_rule(key: &str) -> bool {
    static R: OnceLock<regex::Regex> = OnceLock::new();
    R.get_or_init(|| regex::Regex::new(r"^[a-z0-9][a-z0-9.\-]*(/[^\s/\\]+)+$").expect("a fixed pattern")).is_match(key)
}
