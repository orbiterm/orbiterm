//! The shared env (mac `EnvSync.swift`, windows `envsync.js`): the env files of a project, shared with friends and kept the
//! same on every computer. What a variable holds lives in the user's own env file and in this process's memory only: it is
//! never logged, never written to this app's state files (only a salted hash, to tell "changed since the last sync"), and
//! never handed to anything but the screen that asks for it.
//!
//! Everything goes through the API with `EnvClient`. One thread runs a share at a time (`sync`); a short mutex guards the
//! state and is never held while waiting for the network.

use crate::api::{ApiReply, EnvClient, EnvEvent, Msg};
use crate::editor::EditorModel;
use crate::files::{self, Bom, Content, Failure, Line, LineKind};
use crate::git;
use crate::merge::{Eff, EffItem, Hasher, Memo, effective, effective_one, is_dangerous, same, sendable};
use crate::streamer;
use crate::types::*;
use parking_lot::Mutex;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};

const SEP: char = '\u{1}';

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
    /// A new file (or one that came back) the editor has unsaved edits of: left alone, untouched, until the editor is clean.
    editing: bool,
    pushes: Vec<Push>,
    items: Vec<AppliedItem>,
    notes: Vec<String>,
    who: String,
    /// The file's inode after this pass (0: not known).
    ino: u64,
}

pub(crate) struct CallResult {
    pub json: Value,
    pub error: Option<String>,
}

impl CallResult {
}

pub(crate) struct State {
    pub rev: u64,
    pub shares: Vec<EnvShare>,
    pub online: bool,
    pub syncing: bool,
    pub applied: Option<EnvApplied>,
    pub(crate) applied_gen: u64,
    /// A message for the env view of a share that ended (removed, stopped), shown once.
    pub ended: Option<Msg>,
    /// A folder that was linked without asking (a new computer): its env view says so once.
    pub linked_note: Option<(String, String)>,
    /// The last error a sync met (a limit, a bad name) for the share it concerns.
    pub error_text: HashMap<String, Msg>,
    pub(crate) error_at: HashMap<String, Instant>,
    pub(crate) error_timer: bool,
    pub signed_in: Option<bool>,
    pub account_id: Option<String>,
    pub friends: Vec<EnvPerson>,
    pub my_avatar: Option<String>,
    my_avatar_for: Option<String>,
    pub store: EnvStore,
    store_loaded: String,
    /// The server's variables, by share, path, name. Only in memory; complete once a pull from 0 came.
    pub remote: HashMap<String, Snapshot>,
    pub complete: HashSet<String>,
    pub(crate) busy: HashSet<String>,
    pub(crate) again: HashSet<String>,
    pub full_next: HashSet<String>,
    pub(crate) last_full: HashMap<String, Instant>,
    pub(crate) actions: HashMap<String, VecDeque<Action>>,
    pub(crate) waiting: HashSet<String>,
    pub held: HashMap<String, usize>,
    pub locked_files: HashSet<String>,
    /// New files (or ones that came back) held back because the editor has unsaved edits of them.
    pub(crate) editing_new: HashSet<String>,
    /// Shares this account is ending itself (leave, stop sharing): the live event that comes before the HTTP answer ends them silently.
    pub ending_by_me: HashSet<String>,
    pending_initial: HashMap<String, EnvInitial>,
    root_cache: HashMap<String, String>,
    resolving: HashSet<String>,
    known: Option<(Instant, Vec<Known>)>,
    pub sigs: HashMap<String, (String, Instant, bool)>,
    loading: bool,
    offer_keys: HashMap<String, Vec<String>>,
    pub(crate) opened_waiting: HashSet<String>,
    editors: Vec<Weak<EditorModel>>,
    real_cache: HashMap<String, String>,
    watch_busy: bool,
}

impl State {
    fn new() -> State {
        State {
            rev: 0,
            shares: Vec::new(),
            online: true,
            syncing: false,
            applied: None,
            applied_gen: 0,
            ended: None,
            linked_note: None,
            error_text: HashMap::new(),
            error_at: HashMap::new(),
            error_timer: false,
            signed_in: None,
            account_id: None,
            friends: Vec::new(),
            my_avatar: None,
            my_avatar_for: None,
            store: EnvStore::default(),
            store_loaded: String::new(),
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
            root_cache: HashMap::new(),
            resolving: HashSet::new(),
            known: None,
            sigs: HashMap::new(),
            loading: false,
            offer_keys: HashMap::new(),
            opened_waiting: HashSet::new(),
            editors: Vec::new(),
            real_cache: HashMap::new(),
            watch_busy: false,
        }
    }

    pub fn bump(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// A path with its links resolved, remembered (the editor asks for every row of every redraw).
    pub fn real(&mut self, p: &str) -> String {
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

    pub fn linked_roots(&self) -> HashMap<String, String> {
        let mut m = HashMap::new();
        for (id, st) in &self.store.shares {
            for l in &st.links {
                m.insert(l.root.clone(), id.clone());
            }
        }
        m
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

    pub fn set_error(&mut self, id: &str, m: Msg) {
        self.error_text.insert(id.to_owned(), m);
        self.error_at.insert(id.to_owned(), Instant::now());
    }

    pub fn clear_error(&mut self, id: &str) {
        self.error_text.remove(id);
        self.error_at.remove(id);
    }

    /// The editor of this root and path has unsaved edits (a sync would write over them).
    pub fn is_held(&mut self, root: &str, path: &str) -> bool {
        let r = self.real(root);
        let editors: Vec<Arc<EditorModel>> = self.editors.iter().filter_map(Weak::upgrade).collect();
        for m in editors {
            let Some((mroot, rel)) = m.dirty_file() else { continue };
            let mr = self.real(&mroot);
            let Some(top) = self.root_cache.get(&mr).cloned() else { continue };
            if self.real(&top) != r {
                continue;
            }
            let p = prefix_of(self, &mroot, &top);
            let full = if p.is_empty() { rel } else { format!("{p}/{rel}") };
            if full == path {
                return true;
            }
        }
        false
    }

    /// The link a folder is in: share, root and the folder's place below the root.
    pub fn link_for(&mut self, folder: &str) -> Option<LinkFor> {
        let key = self.real(folder);
        let root = self.root_cache.get(&key)?.clone();
        for (id, st) in &self.store.shares {
            if st.links.iter().any(|l| l.root == root) {
                if let Some(s) = self.share(id).cloned() {
                    let prefix = prefix_of(self, folder, &root);
                    return Some(LinkFor { share: s, root, prefix });
                }
            }
        }
        None
    }

    fn link_state(&self, id: &str, root: &str) -> Option<&EnvLink> {
        self.store.shares.get(id)?.links.iter().find(|l| l.root == root)
    }

    fn link_state_mut(&mut self, id: &str, root: &str) -> Option<&mut EnvLink> {
        self.store.shares.get_mut(id)?.links.iter_mut().find(|l| l.root == root)
    }
}

fn prefix_of(st: &mut State, folder: &str, root: &str) -> String {
    let f = st.real(folder);
    let r = st.real(root);
    if f == r {
        return String::new();
    }
    match f.strip_prefix(&format!("{r}/")) {
        Some(rest) => rest.to_owned(),
        None => String::new(),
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
}

impl EnvSync {
    /// The shared env over `client`. `events` hears `Changed` whenever a screen has something new to draw.
    pub fn new(client: Arc<dyn EnvClient>) -> (Arc<EnvSync>, async_channel::Receiver<EnvEvent>) {
        let (tx, rx) = async_channel::unbounded();
        let host: String = client.host_key().chars().map(|c| if c.is_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
        let s = EnvSync { client, st: Mutex::new(State::new()), tx, hasher: OnceLock::new(), host, stop: AtomicBool::new(false), started: AtomicBool::new(false) };
        (Arc::new(s), rx)
    }

    /// The app started (or the line said hello): the list, then a pull and a reconcile for every link. Starts the watch (every
    /// 2 s a linked file is looked at) and the five-minute pull.
    pub fn start(self: &Arc<Self>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = Arc::downgrade(self);
        std::thread::Builder::new().name("env-watch".into()).spawn({
            let me = me.clone();
            move || {
                let mut n = 0u32;
                loop {
                    std::thread::sleep(Duration::from_secs(2));
                    let Some(s) = me.upgrade() else { return };
                    if s.stop.load(Ordering::Relaxed) {
                        return;
                    }
                    s.watch();
                    n += 1;
                    // The network came back, the Mac woke, or five minutes passed: pull everything.
                    if n % 150 == 0 {
                        s.kick();
                    }
                }
            }
        }).ok();
        self.refresh_all();
    }

    /// Stops the watch and the pull (the app is closing).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// The network came back, the computer woke, or five minutes passed: pull everything.
    pub fn kick(self: &Arc<Self>) {
        self.refresh_all();
    }

    pub(crate) fn notify(&self) {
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

    pub(crate) fn hasher(&self) -> &Hasher {
        self.hasher.get_or_init(|| {
            let dir = orbiterm_base::paths::data().join("Keys");
            orbiterm_base::paths::make_private(&dir);
            let file = dir.join(format!("env-sync-salt-{}", self.host));
            let read = || std::fs::read(&file).ok().filter(|d| d.len() == 32).and_then(|d| <[u8; 32]>::try_from(d).ok());
            if let Some(k) = read() {
                return Hasher::new(k);
            }
            let mut fresh = [0u8; 32];
            fresh[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
            fresh[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
            // `create_new`: two copies of the app starting at once keep one key, not two.
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                o.mode(0o600);
            }
            if let Ok(mut f) = o.open(&file) {
                use std::io::Write;
                let _ = f.write_all(&fresh);
            }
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
                let e = if e == "http_429" || e == "Too Many Requests" { "rate_limited".to_owned() } else { e };
                CallResult { json: obj, error: Some(e) }
            }
            None => {
                self.set_online(true);
                CallResult { json: obj, error: None }
            }
        }
    }

    pub(crate) fn set_online(&self, v: bool) {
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
        self.with_bump(|st| st.set_error(id, Self::error_message(code)));
        self.schedule_error_expiry();
    }

    /// A message goes away after a while and after the next clean pass, not only after a push.
    pub(crate) fn schedule_error_expiry(self: &Arc<Self>) {
        {
            let mut st = self.st.lock();
            if st.error_timer || st.error_text.is_empty() {
                return;
            }
            st.error_timer = true;
        }
        let me = Arc::downgrade(self);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(12));
            let Some(s) = me.upgrade() else { return };
            let again = {
                let mut st = s.st.lock();
                st.error_timer = false;
                let old: Vec<String> = st.error_at.iter().filter(|(_, t)| t.elapsed() >= Duration::from_secs(10)).map(|(k, _)| k.clone()).collect();
                for id in old {
                    st.clear_error(&id);
                }
                st.bump();
                !st.error_text.is_empty()
            };
            s.notify();
            if again {
                s.schedule_error_expiry();
            }
        });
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
        self.st.lock().friends = friends;
        let a = self.call("GET", "v1/account", None);
        if a.error.is_none() {
            self.st.lock().signed_in = a.json.get("signedIn").and_then(Value::as_bool);
        }
        let (changed_account, want_avatar) = {
            let mut st = self.st.lock();
            let changed = st.account_id.as_deref() != Some(me.as_str());
            if changed {
                st.account_id = Some(me.clone());
            }
            let want = st.my_avatar_for.as_deref() != Some(me.as_str());
            if want {
                st.my_avatar_for = Some(me.clone());
                st.my_avatar = None;
            }
            (changed, want)
        };
        if changed_account {
            self.load_store(&me);
        }
        if want_avatar {
            let s = self.clone();
            let me2 = me.clone();
            std::thread::spawn(move || s.load_my_avatar(&me2));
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
        let s = self.clone();
        std::thread::Builder::new()
            .name("env-refresh".into())
            .spawn(move || {
                if s.identify() {
                    s.load_shares();
                    s.auto_link_all();
                    let ids: Vec<String> = s.st.lock().store.shares.keys().cloned().collect();
                    for id in ids {
                        s.sync(&id);
                    }
                }
                s.st.lock().loading = false;
            })
            .ok();
    }

    pub(crate) fn load_shares(self: &Arc<Self>) {
        let r = self.call("GET", "v1/env/shares", None);
        let Some(list) = r.json.get("shares").and_then(Value::as_array).filter(|_| r.error.is_none()) else { return };
        let ids: HashSet<String> = list.iter().filter_map(|s| s.get("id").and_then(Value::as_str).map(str::to_owned)).collect();
        let (gone, previous): (Vec<(String, String)>, ()) = {
            let mut st = self.st.lock();
            let previous = st.shares.clone();
            // A share that fails to decode keeps what this Mac knew of it (if anything): only the server's list says a share is over.
            let now: Vec<EnvShare> = list
                .iter()
                .filter_map(|raw| match serde_json::from_value::<EnvShare>(raw.clone()) {
                    Ok(s) => Some(s),
                    Err(_) => raw.get("id").and_then(Value::as_str).and_then(|id| previous.iter().find(|p| p.id == id).cloned()),
                })
                .collect();
            st.shares = now;
            // A share this account is no longer in (removed or stopped while this computer was off): its state goes.
            let gone = st
                .store
                .shares
                .keys()
                .filter(|id| !ids.contains(*id))
                .map(|id| (id.clone(), previous.iter().find(|p| &p.id == id).map(|p| p.title.clone()).unwrap_or_default()))
                .collect();
            (gone, ())
        };
        let _ = previous;
        for (id, title) in gone {
            let silent = title.is_empty() || self.st.lock().ending_by_me.contains(&id);
            self.end_share(&id, if silent { None } else { Some(Msg::with("env.share.ended.removed", &[("title", streamer::shown(&title))])) });
        }
        self.bump();
    }

    // MARK: live events

    /// A live event from the API's line (the app's social socket passes each message here). None of them carries a value or a
    /// variable's name.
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
                    }
                });
            }
            "env.invite" | "env.added" => {
                if let Some(s) = o.get("share").and_then(|s| serde_json::from_value::<EnvShare>(s.clone()).ok()) {
                    self.with_bump(|st| st.upsert(s));
                }
                if kind == "env.added" {
                    let s = self.clone();
                    std::thread::spawn(move || s.auto_link_all());
                }
            }
            "env.invite_gone" => {
                if let Some(id) = id {
                    self.with_bump(|st| st.shares.retain(|s| s.id != id));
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
    pub(crate) fn end_share(&self, id: &str, text: Option<Msg>) {
        {
            let mut st = self.st.lock();
            let had = st.store.shares.contains_key(id) || st.share(id).is_some_and(|s| !s.is_pending());
            let roots: Vec<String> = st.store.shares.get(id).map(|s| s.links.iter().map(|l| l.root.clone()).collect()).unwrap_or_default();
            st.store.shares.remove(id);
            st.remote.remove(id);
            st.complete.remove(id);
            st.shares.retain(|s| s.id != id);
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
            }
            st.clear_error(id);
            st.full_next.remove(id);
            st.again.remove(id);
            st.actions.remove(id);
            st.last_full.remove(id);
            st.known = None;
            self.persist_locked(&st);
            if had {
                if let Some(t) = text {
                    st.ended = Some(t);
                }
            }
            st.bump();
        }
        self.notify();
    }

    // MARK: the state file

    fn state_path(&self, st: &State) -> Option<std::path::PathBuf> {
        let a = st.account_id.as_ref()?;
        let safe: String = a.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
        Some(orbiterm_base::paths::data().join("EnvSync").join(&self.host).join(format!("{safe}.json")))
    }

    fn load_store(&self, account: &str) {
        let mut st = self.st.lock();
        if st.store_loaded == account {
            return;
        }
        st.store_loaded = account.to_owned();
        st.remote.clear();
        st.complete.clear();
        st.shares.clear();
        st.store = EnvStore::default();
        if let Some(p) = self.state_path(&st) {
            if let Some(s) = std::fs::read(&p).ok().and_then(|d| serde_json::from_slice::<EnvStore>(&d).ok()).filter(|s| s.v == 1) {
                st.store = s;
            }
        }
        st.bump();
        drop(st);
        self.notify();
    }

    /// Saves the state whole and atomically (a new file renamed over it, mode 0600); a failure is logged, never fatal: the next
    /// pull rebuilds it.
    pub(crate) fn persist_locked(&self, st: &State) {
        let Some(path) = self.state_path(st) else { return };
        let Ok(data) = serde_json::to_vec(&st.store) else { return };
        if let Some(dir) = path.parent() {
            orbiterm_base::paths::make_private(dir);
        }
        for i in 0..5 {
            match orbiterm_base::paths::write_private(&path, &data) {
                Ok(()) => return,
                // Another program (an antivirus, the indexer) holding the file a moment: tried again.
                Err(_) if i < 4 && cfg!(windows) => std::thread::sleep(Duration::from_millis(30)),
                Err(e) => {
                    tracing::warn!("cannot save the env sync state: {e}");
                    return;
                }
            }
        }
    }

    // MARK: roots (the git top level of a folder)

    /// The share root of a folder: the git top level, or the folder itself when it is no repo. Cached; the first ask works it
    /// out on another thread and the screens redraw when it is known.
    pub fn share_root(self: &Arc<Self>, folder: &str) -> Option<String> {
        let key = {
            let mut st = self.st.lock();
            let key = st.real(folder);
            if let Some(r) = st.root_cache.get(&key) {
                return Some(r.clone());
            }
            key
        };
        self.prepare(folder);
        let _ = key;
        None
    }

    pub fn prepare(self: &Arc<Self>, folder: &str) {
        let key = {
            let mut st = self.st.lock();
            let key = st.real(folder);
            if st.root_cache.contains_key(&key) || st.resolving.contains(&key) {
                return;
            }
            st.resolving.insert(key.clone());
            key
        };
        let s = self.clone();
        std::thread::spawn(move || {
            let r = root_of(&key);
            let opened = {
                let mut st = s.st.lock();
                st.resolving.remove(&key);
                st.root_cache.insert(key.clone(), r);
                let o = st.opened_waiting.remove(&key);
                st.bump();
                o
            };
            if opened {
                s.view_opened(&key);
            }
            s.notify();
        });
    }

    /// The share root of a folder, worked out here and now (runs git: never on a thread that draws).
    pub fn share_root_blocking(&self, folder: &str) -> String {
        let key = self.st.lock().real(folder);
        if let Some(r) = self.st.lock().root_cache.get(&key) {
            return r.clone();
        }
        let r = root_of(&key);
        self.st.lock().root_cache.insert(key, r.clone());
        r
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
            if let Some((at, roots)) = &st.known {
                if at.elapsed() < Duration::from_secs(60) {
                    return roots.clone();
                }
            }
            st.store.shares.values().flat_map(|s| s.links.iter().map(|l| l.root.clone())).collect()
        };
        let mut folders = self.client.open_folders();
        folders.extend(linked);
        folders.extend(self.client.recent_folders(200));
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for f in folders {
            if !std::path::Path::new(&f).is_dir() {
                continue;
            }
            let root = root_of(&f);
            if git::broad(&root) || !seen.insert(root.clone()) {
                continue;
            }
            let name = std::path::Path::new(&root).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            out.push(Known { keys: remote_keys(&root).into_iter().collect(), name, root });
        }
        self.st.lock().known = Some((Instant::now(), out.clone()));
        out
    }

    /// Roots that match a share: the same repo (a remote in common), and ones that only share its name.
    pub fn matches(&self, s: &EnvShare, among: &[Known]) -> (Vec<Known>, Vec<Known>) {
        let linked = self.st.lock().linked_roots();
        let keys: HashSet<&String> = s.remotes.iter().flatten().collect();
        let free: Vec<&Known> = among.iter().filter(|k| linked.get(&k.root).is_none_or(|l| *l == s.id)).collect();
        let same: Vec<Known> = free.iter().filter(|k| k.keys.iter().any(|x| keys.contains(x))).map(|k| (*k).clone()).collect();
        let hint: Vec<Known> =
            free.iter().filter(|k| !k.keys.iter().any(|x| keys.contains(x)) && k.name.to_lowercase() == s.title.to_lowercase()).map(|k| (*k).clone()).collect();
        (same, hint)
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
            if self.st.lock().store.shares.contains_key(&s.id) {
                continue;
            }
            let m = self.matches(&s, &roots).0;
            if m.len() != 1 {
                continue;
            }
            self.link(&s.id, &m[0].root, EnvInitial::default(), true);
        }
    }

    /// An accepted share that matches the folder's root (same repo), has no link here, and was not turned down for this root.
    pub fn offer_for(self: &Arc<Self>, folder: &str) -> Option<EnvShare> {
        let root = self.share_root(folder)?;
        let load = {
            let mut st = self.st.lock();
            if st.linked_roots().contains_key(&root) {
                return None;
            }
            let have = st.offer_keys.contains_key(&root);
            if !have {
                st.offer_keys.insert(root.clone(), Vec::new());
            }
            !have
        };
        if load {
            let s = self.clone();
            let r = root.clone();
            std::thread::spawn(move || {
                let k = remote_keys(&r);
                s.with_bump(|st| {
                    st.offer_keys.insert(r, k);
                });
            });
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

    pub fn dismiss_offer(&self, id: &str, root: &str) {
        self.with_bump(|st| {
            st.store.shares.entry(id.to_owned()).or_default().not_here.push(root.to_owned());
            self.persist_locked(st);
        });
    }

    // MARK: links

    /// Ties a root to a share and starts syncing it. A share's first state on this computer comes from one pull from 0.
    pub fn link(self: &Arc<Self>, id: &str, root: &str, initial: EnvInitial, announce: bool) {
        {
            let mut st = self.st.lock();
            let linked = st.linked_roots();
            if !(linked.get(root).is_none_or(|l| l == id) && st.share(id).is_some()) {
                return;
            }
            let mut s = st.store.shares.get(id).cloned().unwrap_or_default();
            if !s.links.iter().any(|l| l.root == root) {
                s.links.push(EnvLink::new(root, BTreeMap::new()));
            }
            s.not_here.retain(|x| x != root);
            s.later = None;
            st.store.shares.insert(id.to_owned(), s);
            self.persist_locked(&st);
            st.pending_initial.insert(key2(id, root), initial);
            if announce {
                let name = std::path::Path::new(root).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                st.linked_note = Some((root.to_owned(), name));
            }
            st.full_next.insert(id.to_owned());
        }
        self.sync(id);
        self.bump();
    }

    // MARK: running a share (one at a time)

    pub fn sync(self: &Arc<Self>, id: &str) {
        {
            let mut st = self.st.lock();
            if st.busy.contains(id) {
                st.again.insert(id.to_owned());
                return;
            }
            st.busy.insert(id.to_owned());
            st.syncing = true;
        }
        self.notify();
        let s = self.clone();
        let id = id.to_owned();
        std::thread::Builder::new()
            .name("env-sync".into())
            .spawn(move || {
                loop {
                    s.st.lock().again.remove(&id);
                    loop {
                        let next = s.st.lock().actions.get_mut(&id).and_then(VecDeque::pop_front);
                        match next {
                            Some(a) => a(&s),
                            None => break,
                        }
                    }
                    s.run_share(&id);
                    let st = s.st.lock();
                    if !(st.again.contains(&id) || st.actions.get(&id).is_some_and(|q| !q.is_empty())) {
                        break;
                    }
                }
                let mut st = s.st.lock();
                st.busy.remove(&id);
                st.syncing = !st.busy.is_empty();
                st.bump();
                drop(st);
                s.notify();
            })
            .ok();
    }

    pub(crate) fn enqueue(self: &Arc<Self>, id: &str, work: Action) {
        self.st.lock().actions.entry(id.to_owned()).or_default().push_back(work);
        self.sync(id);
    }

    fn parse_remote(d: &Value) -> Option<(String, String, EnvRemote)> {
        let path = d.get("path")?.as_str()?.to_owned();
        let name = d.get("name")?.as_str()?.to_owned();
        let int = |k: &str| d.get(k).and_then(Value::as_i64).unwrap_or(0);
        let r = EnvRemote {
            value: d.get("value").and_then(Value::as_str).map(str::to_owned),
            enabled: d.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            version: int("version"),
            seq: int("seq"),
            deleted: d.get("deleted").and_then(Value::as_bool).unwrap_or(false),
            by: d.get("by").and_then(Value::as_str).map(str::to_owned),
            at: d.get("at").and_then(Value::as_str).map(str::to_owned),
            undo: d.get("undo").and_then(Value::as_bool).unwrap_or(false),
        };
        Some((path, name, r))
    }

    pub(crate) fn parse_vars(json: &Value) -> Vec<(String, String, EnvRemote)> {
        json.get("vars").and_then(Value::as_array).map(|a| a.iter().filter_map(Self::parse_remote).collect()).unwrap_or_default()
    }

    fn run_share(self: &Arc<Self>, id: &str) {
        let (sh0, st0) = {
            let st = self.st.lock();
            let (Some(_), Some(sh0), Some(st0)) = (st.account_id.as_ref(), st.share(id), st.store.shares.get(id)) else { return };
            if sh0.is_pending() || st0.links.is_empty() {
                return;
            }
            (sh0.clone(), st0.clone())
        };
        // Files of the share a link has no state for yet are new on this computer (created, or merged by the safe rules).
        let fresh_paths = |st: &State, link: &EnvLink, files: &[String]| -> HashSet<String> {
            let waiting_prefix = key3(id, &link.root, "");
            let waiting: HashSet<&str> = st.waiting.iter().filter(|w| w.starts_with(&waiting_prefix)).filter_map(|w| w.rsplit(SEP).next()).collect();
            let ignored: HashSet<&String> = link.ignored.iter().flatten().collect();
            files.iter().filter(|f| !link.files.contains_key(*f) && !ignored.contains(f) && !waiting.contains(f.as_str())).cloned().collect()
        };
        // A file that is back after it was missing is compared with the whole share (its batch is the server's full copy).
        let reappearing = |link: &EnvLink| -> Vec<String> { link.missing.iter().flatten().filter(|p| files::signature(p, &link.root).is_some()).cloned().collect() };
        let need_full = {
            let mut st = self.st.lock();
            let forced = st.full_next.remove(id);
            let paths = sh0.paths();
            forced || st0.links.iter().any(|l| !fresh_paths(&st, l, &paths).is_empty() || !reappearing(l).is_empty()) || st0.cursor == 0 || !st.complete.contains(id)
        };
        let since = if need_full { 0 } else { st0.cursor };
        let r = self.call("GET", &format!("v1/env/shares/{id}/changes?since={since}"), None);
        if let Some(e) = r.error {
            if e == "not_found" {
                self.end_share(id, Some(Msg::with("env.share.ended.removed", &[("title", streamer::shown(&sh0.title))])));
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
        let (share, st_now) = {
            let mut st = self.st.lock();
            // The memory copy of the server's variables.
            if since == 0 {
                st.remote.insert(id.to_owned(), Snapshot::new());
                st.complete.insert(id.to_owned());
            }
            for (p, n, v) in &vars {
                st.remote.entry(id.to_owned()).or_default().entry(p.clone()).or_default().insert(n.clone(), v.clone());
            }
            if need_full {
                st.last_full.insert(id.to_owned(), Instant::now());
            }
            if let Some(mut s) = st.share(id).cloned() {
                if s.files != new_files || s.seq != seq {
                    s.files = new_files;
                    s.seq = s.seq.max(seq);
                    st.upsert(s);
                }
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
            let (Some(share), Some(stn)) = (st.share(id).cloned(), st.store.shares.get(id).cloned()) else { return };
            (share, stn)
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
            let (fresh, reappeared) = {
                let st = self.st.lock();
                // A name the whole answer lacks was deleted for good while this computer was away (one only this computer has stays).
                if absent_is_gone {
                    for (p, names) in &link.files {
                        for (n, s) in names {
                            let in_remote = st.remote.get(id).and_then(|m| m.get(p)).is_some_and(|m| m.contains_key(n));
                            let in_batch = batch.get(p).is_some_and(|b| b.iter().any(|x| &x.0 == n));
                            if !s.local && s.v > 0 && !in_remote && !in_batch {
                                batch.entry(p.clone()).or_default().push((
                                    n.clone(),
                                    EnvRemote { value: None, enabled: true, version: s.v + 1, seq, deleted: true, by: None, at: None, undo: false },
                                ));
                            }
                        }
                    }
                }
                let fresh = fresh_paths(&st, link, &paths);
                let whole = |p: &String| -> Vec<(String, EnvRemote)> {
                    let mut v: Vec<(String, EnvRemote)> =
                        st.remote.get(id).and_then(|m| m.get(p)).map(|m| m.iter().filter(|(_, r)| !r.deleted).map(|(k, r)| (k.clone(), r.clone())).collect()).unwrap_or_default();
                    v.sort_by_key(|(_, r)| r.seq);
                    v
                };
                for p in &fresh {
                    batch.insert(p.clone(), whole(p));
                }
                // A file that came back: its batch is the server's whole copy (like a new file), not what changed since the cursor.
                let reappeared = reappearing(link);
                for p in &reappeared {
                    if paths.contains(p) && !fresh.contains(p) {
                        batch.insert(p.clone(), whole(p));
                    }
                }
                (fresh, reappeared)
            };
            let _ = reappeared;
            let ikey = key2(id, &link.root);
            let initial = self.st.lock().pending_initial.get(&ikey).cloned().unwrap_or_default();
            if self.reconcile(id, &share, &link.root, &batch, &fresh, Some(&initial), &HashSet::new()) {
                held_any = true;
            }
            // The link window's choices are kept until every new file of the link has been dealt with (one may wait for its folder).
            let mut st = self.st.lock();
            let p = format!("{ikey}{SEP}");
            if !st.waiting.iter().any(|w| w.starts_with(&p)) && !st.editing_new.iter().any(|w| w.starts_with(&p)) {
                st.pending_initial.remove(&ikey);
            }
        }
        {
            let mut st = self.st.lock();
            if !held_any {
                let me = st.account_id.clone();
                let news: Vec<&(String, String, EnvRemote)> = vars.iter().filter(|v| v.2.seq > cursor).collect();
                let own = !news.is_empty() && news.iter().all(|v| v.2.by == me);
                if let Some(s) = st.store.shares.get_mut(id) {
                    s.cursor = s.cursor.max(seq);
                    if own || (since == 0 && cursor == 0) {
                        s.seen = s.seen.max(s.cursor);
                    }
                }
            }
            self.persist_locked(&st);
            st.bump();
        }
        self.notify();
    }

    // MARK: reconciling one link

    /// Remote changes into the link's files, then local changes out. Returns true when something was held back (an editor with
    /// unsaved edits, or a file that can't be written or is missing): the cursor then stays, so the changes come again.
    /// `initial` is for the files that are new to this link; `allow_danger` the dangerous names (path, name) the user said Apply to.
    pub(crate) fn reconcile(
        self: &Arc<Self>,
        id: &str,
        share: &EnvShare,
        root: &str,
        batch: &BTreeMap<String, Vec<(String, EnvRemote)>>,
        fresh: &HashSet<String>,
        initial: Option<&EnvInitial>,
        allow_danger: &HashSet<String>,
    ) -> bool {
        // The files are read and parsed once, before anything of the link is looked at.
        let to_read: Vec<String> = {
            let st = self.st.lock();
            let Some(link0) = st.link_state(id, root) else { return false };
            let ignored: HashSet<&String> = link0.ignored.iter().flatten().collect();
            let share_paths: HashSet<String> = share.paths().into_iter().collect();
            let mut v: Vec<String> = link0.files.keys().cloned().chain(fresh.iter().cloned()).filter(|p| share_paths.contains(p) && !ignored.contains(p)).collect();
            v.sort();
            v.dedup();
            v
        };
        let mut pre: HashMap<String, (Content, Vec<Line>)> = HashMap::new();
        for p in &to_read {
            if let Ok(c) = files::read(p, root) {
                let lines = files::parse(&c.text);
                pre.insert(p.clone(), (c, lines));
            }
        }
        let hasher = self.hasher();
        let mut pushes: Vec<Push> = Vec::new();
        let mut any_held = false;
        let mut notes: Vec<String> = Vec::new();
        let mut wrote_paths: Vec<String> = Vec::new();
        {
            let mut st = self.st.lock();
            let Some(link1) = st.link_state(id, root).cloned() else { return false };
            let mut file_states = link1.files.clone();
            let mut inodes = link1.inodes.clone().unwrap_or_default();
            let missing_before: HashSet<String> = link1.missing.iter().flatten().cloned().collect();
            let mut missing = missing_before.clone();
            let mut applied_by: BTreeMap<String, EnvApplied> = BTreeMap::new();
            let ignored: HashSet<String> = link1.ignored.iter().flatten().cloned().collect();
            let share_paths: HashSet<String> = share.paths().into_iter().collect();
            let mut paths: Vec<String> = file_states.keys().cloned().chain(fresh.iter().cloned()).filter(|p| share_paths.contains(p) && !ignored.contains(p)).collect();
            paths.sort();
            paths.dedup();
            for path in paths {
                let is_new = fresh.contains(&path) && !file_states.contains_key(&path);
                let mut state = file_states.get(&path).cloned().unwrap_or_default();
                let mut changes: Vec<(String, EnvRemote)> = batch.get(&path).cloned().unwrap_or_default();
                changes.sort_by_key(|c| c.1.seq);
                let wkey = key3(id, root, &path);
                let pass = self.process_file(
                    &mut st, hasher, id, share, root, &path, &changes, is_new, if is_new { initial } else { None }, allow_danger,
                    missing_before.contains(&path), inodes.get(&path).and_then(|s| s.parse::<u64>().ok()), pre.remove(&path), &mut state,
                );
                if pass.editing {
                    any_held = true;
                    st.held.insert(wkey.clone(), pass.held);
                    st.editing_new.insert(wkey);
                    continue;
                }
                st.editing_new.remove(&wkey);
                if pass.held > 0 {
                    any_held = true;
                    st.held.insert(wkey.clone(), pass.held);
                } else {
                    st.held.remove(&wkey);
                }
                if pass.missing {
                    missing.insert(path.clone());
                }
                if pass.skipped {
                    // A file that is not there holds nothing back: the cursor goes on, and the server's whole copy comes when it is back.
                    if pass.missing {
                        continue;
                    }
                    if is_new {
                        st.waiting.insert(wkey);
                    } else {
                        any_held = true;
                    }
                    continue;
                }
                missing.remove(&path);
                st.waiting.remove(&wkey);
                st.locked_files.remove(&wkey);
                file_states.insert(path.clone(), state);
                if pass.ino != 0 {
                    inodes.insert(path.clone(), pass.ino.to_string());
                }
                pushes.extend(pass.pushes);
                notes.extend(pass.notes);
                if !pass.items.is_empty() && !is_new {
                    let a = applied_by.entry(path.clone()).or_insert_with(|| EnvApplied { root: root.to_owned(), path: path.clone(), who: pass.who.clone(), items: Vec::new() });
                    a.items.extend(pass.items);
                    a.who = pass.who;
                }
                if pass.wrote {
                    wrote_paths.push(path.clone());
                }
            }
            if let Some(l) = st.link_state_mut(id, root) {
                l.files = file_states;
                l.inodes = if inodes.is_empty() { None } else { Some(inodes) };
                let list: Option<Vec<String>> = if missing.is_empty() { None } else { Some(missing.iter().cloned().collect::<std::collections::BTreeSet<_>>().into_iter().collect()) };
                l.missing = list;
            }
            self.persist_locked(&st);
            for (_, a) in applied_by {
                self.show_applied(&mut st, a);
            }
            if let Some(n) = notes.first() {
                st.set_error(id, Msg::with("env.share.err.badVar", &[("key", n.clone())]));
                st.bump();
            }
        }
        for p in &wrote_paths {
            self.sync_written(root, p);
        }
        self.notify();
        // Local changes out, 200 at a time.
        let mut failed = false;
        for chunk in pushes.chunks(200) {
            let changes: Vec<Value> = chunk
                .iter()
                .map(|c| {
                    let mut d = json!({"path": c.path, "name": c.name, "op": c.op, "base": c.base});
                    if c.op == "set" {
                        d["value"] = json!(c.value.clone().unwrap_or_default());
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
            if notes.is_empty() {
                self.with_bump(|st| st.clear_error(id));
            }
            let results = r.json.get("results").and_then(Value::as_array).cloned().unwrap_or_default();
            self.apply_results(id, root, chunk, &results);
        }
        // A clean pass takes an old message away (a "save first" or an undo note must not stay for ever).
        if !failed && notes.is_empty() {
            let mut st = self.st.lock();
            if st.error_at.get(id).is_some_and(|t| t.elapsed() > Duration::from_secs(5)) {
                st.clear_error(id);
            }
        }
        self.schedule_error_expiry();
        any_held
    }

    fn apply_results(&self, id: &str, root: &str, chunk: &[Push], results: &[Value]) {
        let hasher = self.hasher();
        let mut st = self.st.lock();
        let mut remote_updates: Vec<(String, String, EnvRemote)> = Vec::new();
        if let Some(link) = st.link_state_mut(id, root) {
            for (i, c) in chunk.iter().enumerate() {
                let Some(r) = results.get(i) else { continue };
                let version = r.get("version").and_then(Value::as_i64).unwrap_or(0);
                match r.get("status").and_then(Value::as_str) {
                    Some("applied" | "same") => {
                        if c.op == "delete" {
                            if let Some(f) = link.files.get_mut(&c.path) {
                                f.remove(&c.name);
                            }
                        } else {
                            link.files.entry(c.path.clone()).or_default().insert(c.name.clone(), EnvVarState::new(version, hasher.hash(c.value.as_deref().unwrap_or("")), c.enabled, false));
                        }
                    }
                    Some("conflict") => {
                        let cur = r.get("current").cloned().unwrap_or(json!({}));
                        let deleted = cur.get("deleted").and_then(Value::as_bool).unwrap_or(false);
                        let value = cur.get("value").and_then(Value::as_str).map(str::to_owned);
                        let enabled = cur.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                        if c.op == "set" && !deleted && same(value.as_deref(), c.value.as_deref()) && enabled == c.enabled {
                            link.files.entry(c.path.clone()).or_default().insert(c.name.clone(), EnvVarState::new(version, hasher.hash(c.value.as_deref().unwrap_or("")), c.enabled, false));
                        } else {
                            let mut s = link.files.get(&c.path).and_then(|f| f.get(&c.name)).cloned().unwrap_or_else(EnvVarState::blank);
                            s.conflict = Some(Conflict { v: version });
                            link.files.entry(c.path.clone()).or_default().insert(c.name.clone(), s);
                            remote_updates.push((
                                c.path.clone(),
                                c.name.clone(),
                                EnvRemote {
                                    value,
                                    enabled,
                                    version,
                                    seq: 0,
                                    deleted,
                                    by: cur.get("by").and_then(Value::as_str).map(str::to_owned),
                                    at: cur.get("at").and_then(Value::as_str).map(str::to_owned),
                                    undo: false,
                                },
                            ));
                        }
                    }
                    _ => {}
                }
            }
        }
        for (p, n, r) in remote_updates {
            st.remote.entry(id.to_owned()).or_default().entry(p).or_default().insert(n, r);
        }
        self.persist_locked(&st);
        st.bump();
        drop(st);
        self.notify();
    }

    /// One file: the remote changes first (rules 1 to 4 of the contract), then what changed here. Written once.
    /// A file that is not there is created only when it is new to this link; one this link synced before is paused (never
    /// recreated and never taken for "every name deleted"). A file that came back (`reappeared`) is compared with the server first:
    /// names it lacks come back from the server's copy, and values that differ from the last sync are conflicts, not pushes.
    /// A file replaced while the app was away (another inode, or most of the synced names changed or gone at once: a template
    /// copied over it) is treated the same way.
    #[allow(clippy::too_many_arguments)]
    fn process_file(
        &self,
        st: &mut State,
        hasher: &Hasher,
        id: &str,
        share: &EnvShare,
        root: &str,
        path: &str,
        changes: &[(String, EnvRemote)],
        is_new: bool,
        initial: Option<&EnvInitial>,
        allow_danger: &HashSet<String>,
        reappeared_in: bool,
        known_ino: Option<u64>,
        mut prefetched: Option<(Content, Vec<Line>)>,
        state: &mut BTreeMap<String, EnvVarState>,
    ) -> FilePass {
        let original = state.clone();
        let wkey = key3(id, root, path);
        let server_file: BTreeMap<String, EnvRemote> = st.remote.get(id).and_then(|m| m.get(path)).cloned().unwrap_or_default();
        let skipped = |state: &mut BTreeMap<String, EnvVarState>| {
            *state = original.clone();
            FilePass { skipped: true, ..Default::default() }
        };
        // The editor has unsaved edits of this file and the sync would write the file (a first link, or the file is back): wait for it.
        if (is_new || reappeared_in) && st.is_held(root, path) {
            return FilePass { editing: true, held: changes.len().max(1), ..Default::default() };
        }
        let initial_link = initial.is_some_and(|i| i.link);
        for attempt in 0..3 {
            *state = original.clone();
            let mut pass = FilePass::default();
            let mut reappeared = reappeared_in;
            let mut created = false;
            let (text, bom, mtime, ino, ours, mut lines);
            let read = if attempt == 0 && prefetched.is_some() { prefetched.take().map(|(c, l)| Ok((c, Some(l)))) } else { None };
            let read: Result<(Content, Option<Vec<Line>>), Failure> = read.unwrap_or_else(|| files::read(path, root).map(|c| (c, None)));
            match read {
                Ok((c, parsed)) => {
                    lines = parsed.unwrap_or_else(|| files::parse(&c.text));
                    text = c.text;
                    bom = c.bom;
                    mtime = c.mtime;
                    ino = c.ino;
                    ours = c.ours;
                }
                Err(Failure::NotAllowed) => {
                    let there = std::fs::symlink_metadata(std::path::Path::new(&st.real(root)).join(path)).is_ok();
                    if there {
                        return skipped(state);
                    }
                    // Not there. A file this link synced before is paused: recreating it would push "every other name deleted".
                    if !is_new {
                        let mut p = skipped(state);
                        p.missing = true;
                        return p;
                    }
                    let wants = initial_link || changes.iter().any(|c| !c.1.deleted);
                    let made = wants && files::create(path, root).is_ok();
                    let Some(c) = made.then(|| files::read(path, root).ok()).flatten() else { return skipped(state) };
                    lines = files::parse(&c.text);
                    text = c.text;
                    bom = Bom::None;
                    mtime = c.mtime;
                    ino = c.ino;
                    ours = false;
                    created = true;
                }
                Err(_) => {
                    st.locked_files.insert(wkey);
                    st.bump();
                    return skipped(state);
                }
            }
            pass.ino = ino;
            // Another file under the same name (rm and made again, a copy, but also an editor's or an AI tool's safe save, which
            // writes a new file and renames it over): on its own that is an ordinary save, so it only makes the check below stricter.
            let ino_changed = !is_new && !created && known_ino.is_some() && ino != 0 && Some(ino) != known_ino && !ours;
            let crlf = lines.first().is_some_and(|l| l.eol == "\r\n");
            let final_newline = text.is_empty() || text.ends_with('\n');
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
            let mut remote_changes: Vec<(String, EnvRemote)> = changes.to_vec();
            if !remote_changes.is_empty() && !initial_link && st.is_held(root, path) {
                pass.held = remote_changes.len();
                remote_changes.clear();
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
            for (name, c) in &remote_changes {
                if !files::valid_key(name) {
                    continue;
                }
                let key = format!("{path}{SEP}{name}");
                let cur = eff.get(name).cloned();
                let s = state.get(name).cloned();
                pass.who = st.member_name(Some(share), c.by.as_deref());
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
                        // The link window: the user's own choices.
                        if dangerous && !initial.danger.contains(&key) && !allow_danger.contains(&key) {
                            state.insert(name.clone(), EnvVarState::new(c.version, String::new(), true, true));
                            continue;
                        }
                        if cur.is_some() && !c.deleted && !same_as_cur && initial.mine.contains(&key) {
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
                } else if initial.is_some_and(|i| !i.auto && !i.mine.contains(&key)) {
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
                if s.as_ref().is_some_and(|s| s.local || s.conflict.is_some()) {
                    continue;
                }
                if cur.ambiguous {
                    // Switched off here: the server's own value goes out as switched off, never another commented line's.
                    if let Some(s) = &s {
                        if let Some(t) = server_file.get(name).filter(|t| !t.deleted) {
                            if s.v > 0 && s.e && t.version == s.v {
                                if let Some(tv) = &t.value {
                                    if sendable(name, tv) && memo.h(tv) == s.h {
                                        pass.pushes.push(Push { path: path.to_owned(), name: name.clone(), op: "set", value: Some(tv.clone()), enabled: false, base: s.v });
                                    }
                                }
                            }
                        }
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
                let file = path.rsplit('/').next().unwrap_or(path).to_owned();
                st.set_error(id, Msg::with("env.share.err.verify", &[("file", file)]));
                st.bump();
                return skipped(state);
            }
            match files::write(&out, bom, path, root, Some(mtime)) {
                Ok(new_mtime) => {
                    pass.wrote = true;
                    if let Some(n) = files::inode(path, root) {
                        pass.ino = n;
                    }
                    self.remember(st, root, path, new_mtime);
                    return pass;
                }
                Err(Failure::Conflict) => continue,
                Err(_) => {
                    st.locked_files.insert(wkey);
                    return skipped(state);
                }
            }
        }
        skipped(state)
    }

    /// The file's signature after this app wrote it, so the watcher doesn't take that for a change made elsewhere.
    pub(crate) fn remember(&self, st: &mut State, root: &str, path: &str, _mtime: f64) {
        if let Some(sig) = files::signature(path, root) {
            st.sigs.insert(key2(root, path), (sig, Instant::now(), false));
        }
    }

    /// Shows what a friend's change did (the editor's status line, with Undo for 8 s).
    fn show_applied(self: &Arc<Self>, st: &mut State, a: EnvApplied) {
        st.applied = Some(a);
        st.applied_gen += 1;
        let gen_now = st.applied_gen;
        let me = Arc::downgrade(self);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(8));
            if let Some(s) = me.upgrade() {
                {
                    let mut st = s.st.lock();
                    if st.applied_gen != gen_now {
                        return;
                    }
                    st.applied = None;
                    st.bump();
                }
                s.notify();
            }
        });
    }

    // MARK: watching the linked files

    /// Every 2 s: a linked file that changed and then stayed the same for a while (this tick against the last) is reconciled. A
    /// file that vanished, or one that was missing and is back, is reconciled at once.
    fn watch(self: &Arc<Self>) {
        let items: Vec<(String, String, String, bool)> = {
            let mut st = self.st.lock();
            if st.account_id.is_none() || st.watch_busy {
                return;
            }
            let mut v = Vec::new();
            for (id, ss) in &st.store.shares {
                if st.share(id).is_some_and(|s| s.is_pending()) {
                    continue;
                }
                for l in &ss.links {
                    for path in l.files.keys() {
                        v.push((id.clone(), l.root.clone(), path.clone(), false));
                    }
                    for path in l.missing.iter().flatten() {
                        if l.files.contains_key(path) {
                            v.push((id.clone(), l.root.clone(), path.clone(), true));
                        }
                    }
                }
            }
            if v.is_empty() {
                return;
            }
            st.watch_busy = true;
            v
        };
        let found: Vec<Option<String>> = items.iter().map(|(_, root, path, _)| files::signature(path, root)).collect();
        let due: HashSet<String> = {
            let mut st = self.st.lock();
            st.watch_busy = false;
            let now = Instant::now();
            let mut due = HashSet::new();
            for (n, it) in items.iter().enumerate() {
                let key = key2(&it.1, &it.2);
                if !st.store.shares.contains_key(&it.0) {
                    continue;
                }
                let Some(sig) = &found[n] else {
                    if st.sigs.remove(&key).is_some() {
                        due.insert(it.0.clone());
                    }
                    continue;
                };
                match st.sigs.get(&key).cloned() {
                    None => {
                        st.sigs.insert(key, (sig.clone(), now, false));
                        if it.3 {
                            due.insert(it.0.clone());
                        }
                    }
                    Some(old) => {
                        if &old.0 != sig {
                            st.sigs.insert(key, (sig.clone(), now, true));
                        } else if old.2 && now.duration_since(old.1) >= Duration::from_millis(800) {
                            st.sigs.insert(key, (sig.clone(), old.1, false));
                            due.insert(it.0.clone());
                        }
                    }
                }
            }
            due
        };
        for id in due {
            self.sync(&id);
        }
    }

    // MARK: editors

    pub(crate) fn register_editor(&self, m: &Arc<EditorModel>) {
        let mut st = self.st.lock();
        st.editors.retain(|w| w.strong_count() > 0);
        st.editors.push(Arc::downgrade(m));
    }

    /// What a sync wrote into this file: every editor showing it shows it again (unless something there isn't saved).
    pub(crate) fn sync_written(&self, root: &str, path: &str) {
        let editors: Vec<Arc<EditorModel>> = self.st.lock().editors.iter().filter_map(Weak::upgrade).collect();
        for m in editors {
            m.sync_written(root, path);
        }
    }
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
    if let Some(x) = effective_one(lines, name, Some(&h), memo) {
        if x.index == target && !x.ambiguous && same(Some(&x.value), Some(value)) && x.enabled == enabled {
            eff.insert(name.to_owned(), x);
            *edited = true;
            return true;
        }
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
