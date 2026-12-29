//! One pass over a share: what the server has, what the files have, and what goes which way.
use super::*;

/// A pending change to push: path, name, op ("set" or "delete"), value, enabled, the version it was made on.
#[derive(Clone)]
pub(super) struct Push {
    pub(super) path: String,
    pub(super) name: String,
    pub(super) op: &'static str,
    pub(super) value: Option<String>,
    pub(super) enabled: bool,
    pub(super) base: i64,
}

impl EnvSync {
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

    pub(super) fn parse_remote(d: &Value) -> Option<(String, String, EnvRemote)> {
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

    pub(super) fn run_share(self: &Arc<Self>, id: &str) {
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
        let Some((share, st_now, remote)) = self.keep_answer(id, epoch, since, seq, &vars, new_files, &paths) else { return };
        let cursor = st_now.cursor;
        let mut held_any = false;
        for link in &st_now.links {
            let mut batch = batch_of(link, &vars, &remote, if api_reset { None } else { Some(cursor) }, absent_is_gone.then_some(seq));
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

    /// The server's answer into what is kept here. None: the share ended, or the account changed, while it was on its way.
    #[allow(clippy::too_many_arguments)]
    fn keep_answer(&self, id: &str, epoch: u64, since: i64, seq: i64, vars: &[(String, String, EnvRemote)], new_files: Vec<EnvFile>, paths: &[String]) -> Option<(EnvShare, EnvShareState, Snapshot)> {
        let mut st = self.st.lock();
        // It ended, or the account changed, while the answer was on its way: nothing of it is kept.
        if st.epoch != epoch || st.share(id).is_none() || !st.store.shares.contains_key(id) {
            return None;
        }
        // The memory copy of the server's variables.
        if since == 0 {
            st.remote.insert(id.to_owned(), Snapshot::new());
            st.complete.insert(id.to_owned());
            st.last_full.insert(id.to_owned(), Instant::now());
        }
        let copy = st.remote.entry(id.to_owned()).or_default();
        for (p, n, v) in vars {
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
        let (Some(share), Some(now)) = (st.share(id).cloned(), st.store.shares.get(id).cloned()) else { return None };
        Some((share, now, remote))
    }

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
    pub(super) fn commit(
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

    pub(super) fn apply_results(self: &Arc<Self>, id: &str, root: &str, epoch: u64, chunk: &[Push], results: &[Value], clean: bool) {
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
}

/// What a link's files get: the changes after `since` (all of them without one). `whole`: the answer was the whole share as it is
/// at that number, so what it lacks is gone.
fn batch_of(link: &EnvLink, vars: &[(String, String, EnvRemote)], remote: &Snapshot, since: Option<i64>, whole: Option<i64>) -> BTreeMap<String, Vec<(String, EnvRemote)>> {
    let mut batch: BTreeMap<String, Vec<(String, EnvRemote)>> = BTreeMap::new();
    // What changed since this computer last dealt with the share (the whole share after a reset).
    for (p, n, v) in vars {
        if since.is_none_or(|cursor| v.seq > cursor) {
            batch.entry(p.clone()).or_default().push((n.clone(), v.clone()));
        }
    }
    // A name the whole answer lacks was deleted for good while this computer was away (one only this computer has stays).
    if let Some(seq) = whole {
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
    batch
}
