//! What the screens ask of the shared env (mac `EnvSync.swift`, "what the editor shows" to the end): the rows and bands of an
//! editor, the buttons on them, and sharing, managing and answering invites. The answers are state and `Msg`s; the screens say
//! them in words.

use crate::api::Msg;
use crate::files;
use crate::merge::{self, effective, is_dangerous, is_uuid, iso_secs, same, sendable};
use crate::streamer;
use crate::sync::{EnvSync, LinkFor, State, key2, key3};
use crate::types::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

/// A file the Share sheet sends: its path, the variables that go, and the names that stay only here.
pub struct SendFile {
    pub path: String,
    pub vars: Vec<SendVar>,
    pub only_me: Vec<String>,
}

pub struct SendVar {
    pub name: String,
    pub value: String,
    pub enabled: bool,
}

/// A page of a share's history.
pub struct LogPage {
    pub entries: Vec<EnvLogEntry>,
    pub more: bool,
    pub error: Option<Msg>,
    pub gone: bool,
}

pub struct Accepted {
    pub share: Option<EnvShare>,
    pub snapshot: Option<Snapshot>,
    pub error: Option<Msg>,
}

/// What the Share button does.
pub enum ShareOpen {
    /// Not signed in with GitHub or an e-mail: say so.
    NeedSignIn,
    /// The folder is in a share already: its people.
    Manage(EnvShare),
    /// The Share sheet for the folder.
    Sheet,
}

struct Ctx {
    id: String,
    root: String,
    path: String,
}

impl EnvSync {
    // MARK: plain reads for the screens

    pub fn shares(&self) -> Vec<EnvShare> {
        self.st.lock().shares.clone()
    }
    pub fn accepted(&self) -> Vec<EnvShare> {
        self.st.lock().accepted()
    }
    pub fn share(&self, id: &str) -> Option<EnvShare> {
        self.st.lock().share(id).cloned()
    }
    pub fn account_id(&self) -> Option<String> {
        self.st.lock().account_id.clone()
    }
    pub fn friends(&self) -> Vec<EnvPerson> {
        self.st.lock().friends.clone()
    }
    pub fn my_avatar(&self) -> Option<String> {
        self.st.lock().my_avatar.clone()
    }
    pub fn online(&self) -> bool {
        self.st.lock().online
    }
    pub fn syncing(&self) -> bool {
        self.st.lock().syncing
    }
    pub fn signed_in(&self) -> Option<bool> {
        self.st.lock().signed_in
    }
    pub fn error_text(&self, id: &str) -> Option<Msg> {
        self.st.lock().error_text.get(id).cloned()
    }
    pub fn linked_roots(&self) -> std::collections::HashMap<String, String> {
        self.st.lock().linked_roots()
    }
    pub fn is_owner(&self, s: &EnvShare) -> bool {
        self.st.lock().is_owner(s)
    }
    pub fn is_admin(&self, s: &EnvShare, id: &str) -> bool {
        self.st.lock().is_admin(s, id)
    }
    pub fn can_manage(&self, s: &EnvShare) -> bool {
        self.st.lock().can_manage(s)
    }
    /// A message for the env view of a share that ended, shown once (`dismiss_ended` takes it away).
    pub fn ended(&self) -> Option<Msg> {
        self.st.lock().ended.clone()
    }
    pub fn dismiss_ended(&self) {
        self.with_bump(|st| st.ended = None);
    }
    /// A folder that was linked without asking (a new computer): its env view says so once.
    pub fn linked_note(&self) -> Option<(String, String)> {
        self.st.lock().linked_note.clone()
    }
    pub fn dismiss_linked_note(&self) {
        self.with_bump(|st| st.linked_note = None);
    }
    pub fn applied(&self) -> Option<EnvApplied> {
        self.st.lock().applied.clone()
    }
    /// Project names in texts go through the streamer's made-up names.
    pub fn shown(&self, title: &str) -> String {
        streamer::shown(title)
    }
    pub fn remote_snapshot(&self, id: &str) -> Snapshot {
        self.st.lock().remote.get(id).cloned().unwrap_or_default()
    }
    pub fn local_state(&self, id: &str, root: &str) -> FileStates {
        self.st.lock().store.shares.get(id).and_then(|s| s.links.iter().find(|l| l.root == root)).map(|l| l.files.clone()).unwrap_or_default()
    }
    pub fn member_name(&self, share: Option<&EnvShare>, id: Option<&str>) -> String {
        self.st.lock().member_name(share, id)
    }

    fn context(&self, folder: &str, rel: &str) -> Option<Ctx> {
        let l = self.st.lock().link_for(folder)?;
        let path = l.share_path(rel);
        Some(Ctx { id: l.share.id, root: l.root, path })
    }

    pub(crate) fn mutate(&self, id: &str, root: &str, change: impl FnOnce(&mut FileStates)) {
        let mut st = self.st.lock();
        let Some(l) = st.store.shares.get_mut(id).and_then(|s| s.links.iter_mut().find(|l| l.root == root)) else { return };
        change(&mut l.files);
        self.persist_locked(&st);
    }

    // MARK: the editor's view of a folder

    /// The env view of a folder opened: this share's cursor is seen, and the server's copy is looked at again (what can be undone).
    pub fn view_opened(self: &Arc<Self>, folder: &str) {
        self.prepare(folder);
        let l = self.st.lock().link_for(folder);
        let Some(l) = l else {
            let mut st = self.st.lock();
            let k = st.real(folder);
            st.opened_waiting.insert(k);
            return;
        };
        {
            let mut st = self.st.lock();
            if let Some(s) = st.store.shares.get_mut(&l.share.id) {
                s.seen = s.cursor;
            }
            self.persist_locked(&st);
            if st.last_full.get(&l.share.id).is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(30)) {
                st.full_next.insert(l.share.id.clone());
            }
        }
        self.sync(&l.share.id);
        self.bump();
    }

    /// The editor saved or dropped its changes: what was held back applies now, and what was saved goes out.
    pub fn editor_settled(self: &Arc<Self>, folder: &str) {
        if let Some(l) = self.st.lock().link_for(folder) {
            self.sync(&l.share.id);
        }
    }

    pub fn has_held(&self, folder: &str, rel: &str) -> usize {
        let mut st = self.st.lock();
        let Some(l) = st.link_for(folder) else { return 0 };
        st.held.get(&key3(&l.share.id, &l.root, &l.share_path(rel))).copied().unwrap_or(0)
    }

    pub fn is_locked(&self, folder: &str, rel: &str) -> bool {
        let mut st = self.st.lock();
        let Some(l) = st.link_for(folder) else { return false };
        st.locked_files.contains(&key3(&l.share.id, &l.root, &l.share_path(rel)))
    }

    pub fn has_unseen(&self, folder: &str) -> bool {
        let mut st = self.st.lock();
        let Some(l) = st.link_for(folder) else { return false };
        st.store.shares.get(&l.share.id).is_some_and(|s| s.cursor > s.seen)
    }

    /// A file of the share this folder was told to stop syncing: it is in the share but never read, written or pushed here.
    pub fn is_ignored(&self, folder: &str, rel: &str) -> bool {
        let mut st = self.st.lock();
        let Some(l) = st.link_for(folder) else { return false };
        let p = l.share_path(rel);
        l.share.has_path(&p) && st.store.shares.get(&l.share.id).and_then(|s| s.links.iter().find(|x| x.root == l.root)).is_some_and(|x| x.ignored.iter().flatten().any(|i| *i == p))
    }

    /// "Sync here again" on a file that was left out: it counts as new here again and is merged by the safe rules.
    pub fn sync_here_again(self: &Arc<Self>, folder: &str, rel: &str) {
        let Some(c) = self.context(folder, rel) else { return };
        {
            let mut st = self.st.lock();
            if let Some(l) = st.store.shares.get_mut(&c.id).and_then(|s| s.links.iter_mut().find(|l| l.root == c.root)) {
                let ig: Vec<String> = l.ignored.iter().flatten().filter(|i| **i != c.path).cloned().collect();
                l.ignored = if ig.is_empty() { None } else { Some(ig) };
            }
            self.persist_locked(&st);
            st.full_next.insert(c.id.clone());
        }
        self.sync(&c.id);
        self.bump();
    }

    pub fn is_shared(&self, folder: &str, rel: &str) -> bool {
        let Some(l) = self.st.lock().link_for(folder) else { return false };
        l.share.has_path(&l.share_path(rel)) && !self.is_ignored(folder, rel)
    }

    /// What the editor draws on a row of a shared file; None when the file isn't shared here.
    pub fn row(&self, folder: &str, rel: &str, name: &str) -> Option<EnvRowInfo> {
        let ignored = self.is_ignored(folder, rel);
        let mut st = self.st.lock();
        let l = st.link_for(folder)?;
        let p = l.share_path(rel);
        if !l.share.has_path(&p) || ignored {
            return None;
        }
        let s = st.store.shares.get(&l.share.id).and_then(|x| x.links.iter().find(|k| k.root == l.root)).and_then(|k| k.files.get(&p)).and_then(|f| f.get(name)).cloned();
        let r = st.remote.get(&l.share.id).and_then(|m| m.get(&p)).and_then(|m| m.get(name)).cloned();
        let conflict = s.as_ref().is_some_and(|s| s.conflict.is_some());
        let r_deleted = r.as_ref().is_some_and(|r| r.deleted);
        Some(EnvRowInfo {
            version: r.as_ref().map(|r| r.version).or(s.as_ref().map(|s| s.v)).unwrap_or(0),
            local: s.as_ref().is_some_and(|s| s.local),
            conflict,
            conflict_deleted: conflict && r_deleted,
            danger: conflict && s.as_ref().and_then(|s| s.bad) != Some(true) && is_dangerous(name) && !r_deleted,
            by: st.member_name(Some(&l.share), r.as_ref().and_then(|r| r.by.as_deref())),
            undo: r.as_ref().is_some_and(|r| r.undo),
            unwritable: conflict && s.as_ref().and_then(|s| s.bad) == Some(true),
        })
    }

    /// The last 4 characters of the value a friend set (what the conflict band shows); None when there is none or the streamer
    /// hides values.
    pub fn their_tail(&self, folder: &str, rel: &str, name: &str) -> Option<String> {
        if streamer::is_on() {
            return None;
        }
        let mut st = self.st.lock();
        let l = st.link_for(folder)?;
        let v = st.remote.get(&l.share.id)?.get(&l.share_path(rel))?.get(name)?;
        let val = v.value.as_ref().filter(|_| !v.deleted)?;
        let n = val.chars().count();
        (n >= 12).then(|| val.chars().skip(n - 4).collect())
    }

    /// Dangerous names a friend set that are held and not in the file yet (so no row shows them): name and who.
    pub fn held_dangers(&self, folder: &str, rel: &str, in_file: &HashSet<String>) -> Vec<(String, String)> {
        let mut st = self.st.lock();
        let Some(l) = st.link_for(folder) else { return Vec::new() };
        let p = l.share_path(rel);
        let Some(state) = st.store.shares.get(&l.share.id).and_then(|s| s.links.iter().find(|k| k.root == l.root)).and_then(|k| k.files.get(&p)).cloned() else { return Vec::new() };
        let remote = st.remote.get(&l.share.id).and_then(|m| m.get(&p)).cloned().unwrap_or_default();
        state
            .iter()
            .filter(|(n, v)| v.conflict.is_some() && !in_file.contains(*n) && (v.bad == Some(true) || is_dangerous(n)) && remote.get(*n).is_some_and(|r| !r.deleted))
            .map(|(n, _)| (n.clone(), st.member_name(Some(&l.share), remote.get(n).and_then(|r| r.by.as_deref()))))
            .collect()
    }

    /// Files of the share this folder lost (deleted here): paused until they are back.
    pub fn missing_files(self: &Arc<Self>, folder: &str) -> Vec<String> {
        let Some(r) = self.share_root(folder) else { return Vec::new() };
        let st = self.st.lock();
        for s in st.store.shares.values() {
            if let Some(l) = s.links.iter().find(|l| l.root == r) {
                return l.missing.clone().unwrap_or_default();
            }
        }
        Vec::new()
    }

    /// What was deleted in the last 14 days (the API says what can still be brought back), newest first.
    pub fn deleted(&self, folder: &str, rel: &str) -> Vec<EnvDeleted> {
        let mut st = self.st.lock();
        let Some(l) = st.link_for(folder) else { return Vec::new() };
        let p = l.share_path(rel);
        let mut v: Vec<EnvDeleted> = st
            .remote
            .get(&l.share.id)
            .and_then(|m| m.get(&p))
            .map(|m| {
                m.iter()
                    .filter(|(_, r)| r.deleted && r.undo)
                    .map(|(n, r)| EnvDeleted { name: n.clone(), by: st.member_name(Some(&l.share), r.by.as_deref()), at: r.at.as_deref().and_then(iso_secs), version: r.version })
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| b.at.unwrap_or(f64::MIN).total_cmp(&a.at.unwrap_or(f64::MIN)));
        v
    }

    /// What a friend's change did to the open file, for the status line: the message and the Undo's presence.
    pub fn status_line(&self, folder: &str, rel: &str) -> Option<Msg> {
        let a = self.st.lock().applied.clone()?;
        let mut st = self.st.lock();
        let l = st.link_for(folder)?;
        (a.root == l.root && a.path == l.share_path(rel)).then(|| Self::words(&a))
    }

    pub fn words(a: &EnvApplied) -> Msg {
        if let [i] = a.items.as_slice() {
            let key = match i.kind {
                AppliedKind::Added => "env.share.status.added",
                AppliedKind::Removed => "env.share.status.removed",
                AppliedKind::Changed => "env.share.status.changed",
            };
            return Msg::with(key, &[("name", a.who.clone()), ("key", i.name.clone())]);
        }
        Msg::with("env.share.status.many", &[("name", a.who.clone()), ("count", a.items.len().to_string())])
    }

    /// Undo of what the status line says: an added name is deleted, a changed or deleted one is brought back.
    pub fn undo_applied(self: &Arc<Self>) {
        let (a, sid) = {
            let mut st = self.st.lock();
            let Some(a) = st.applied.take() else { return };
            st.applied_gen += 1;
            let sid = st.linked_roots().get(&a.root).cloned();
            st.bump();
            (a, sid)
        };
        let Some(sid) = sid else { return };
        let sid2 = sid.clone();
        self.enqueue(
            &sid,
            Box::new(move |s| {
                let sid = sid2;
                for i in &a.items {
                    match i.kind {
                        AppliedKind::Added => {
                            let r = s.call("POST", &format!("v1/env/shares/{sid}/changes"), Some(json!({"changes": [{"path": a.path, "name": i.name, "op": "delete", "base": i.version}]})));
                            // Only an accepted delete takes the line away: a conflict (the name changed again) or an error leaves everything as it is.
                            let status = r.json.pointer("/results/0/status").and_then(Value::as_str).map(str::to_owned);
                            if r.error.is_some() || !matches!(status.as_deref(), Some("applied" | "same")) {
                                match &r.error {
                                    Some(e) => {
                                        if e != "offline" {
                                            s.fail(&sid, e);
                                        }
                                    }
                                    None => s.with_bump(|st| st.set_error(&sid, Msg::new("env.share.err.undoConflict"))),
                                }
                                continue;
                            }
                            s.mutate(&sid, &a.root, |f| {
                                if let Some(m) = f.get_mut(&a.path) {
                                    m.remove(&i.name);
                                }
                            });
                            // The line goes with it.
                            s.remove_line(&a.root, &a.path, &i.name);
                        }
                        AppliedKind::Changed | AppliedKind::Removed => s.restore_now(&sid, &a.root, &a.path, &i.name, i.version),
                    }
                }
            }),
        );
    }

    fn remove_line(&self, root: &str, path: &str, name: &str) {
        let Ok(c) = files::read(path, root) else { return };
        let mut lines = files::parse(&c.text);
        lines.retain(|l| !(l.kind == files::LineKind::Pair && l.key == name));
        let crlf = lines.first().is_some_and(|l| l.eol == "\r\n");
        let text = files::text_of(&lines, crlf, c.text.is_empty() || c.text.ends_with('\n'));
        if let Ok(m) = files::write(&text, c.bom, path, root, Some(c.mtime)) {
            {
                let mut st = self.st.lock();
                self.remember(&mut st, root, path, m);
            }
            self.sync_written(root, path);
        }
    }

    // MARK: editor actions

    /// "Only me" and "Share again" on a row.
    pub fn set_local(self: &Arc<Self>, folder: &str, rel: &str, name: &str, local: bool) {
        let Some(c) = self.context(folder, rel) else { return };
        self.mutate(&c.id, &c.root, |files| {
            let s = files.entry(c.path.clone()).or_default().entry(name.to_owned()).or_insert_with(EnvVarState::blank);
            s.local = local;
        });
        self.bump();
        if !local {
            self.sync(&c.id);
        }
    }

    /// The files of a share on this computer, with the names kept only here and the others the share knows (the people pane).
    pub fn only_me_files(&self, id: &str) -> Vec<OnlyMeFile> {
        let st = self.st.lock();
        let (Some(ss), Some(s)) = (st.store.shares.get(id), st.share(id)) else { return Vec::new() };
        s.paths()
            .into_iter()
            .filter_map(|path| {
                let states = ss.links.iter().find_map(|l| l.files.get(&path))?;
                let mut known: BTreeSet<String> = states.keys().cloned().collect();
                if let Some(m) = st.remote.get(id).and_then(|m| m.get(&path)) {
                    known.extend(m.iter().filter(|(_, r)| !r.deleted).map(|(k, _)| k.clone()));
                }
                let mine: Vec<String> = states.iter().filter(|(_, v)| v.local).map(|(k, _)| k.clone()).collect();
                let others: Vec<String> = known.into_iter().filter(|n| !mine.contains(n)).collect();
                Some(OnlyMeFile { path, mine, others })
            })
            .collect()
    }

    /// "Only me" / "Share again" for a name of a file of the share, from the manage pane.
    pub fn set_local_in_share(self: &Arc<Self>, id: &str, path: &str, name: &str, local: bool) {
        let root = self.st.lock().store.shares.get(id).and_then(|s| s.links.iter().find(|l| l.files.contains_key(path))).map(|l| l.root.clone());
        let Some(root) = root else { return };
        self.mutate(id, &root, |files| {
            let s = files.entry(path.to_owned()).or_default().entry(name.to_owned()).or_insert_with(EnvVarState::blank);
            s.local = local;
        });
        self.bump();
        if !local {
            self.sync(id);
        }
    }

    /// The version a variable can still be brought back from (the API says so for 14 days), None when it can't.
    pub fn restorable_version(&self, id: &str, path: &str, name: &str) -> Option<i64> {
        let st = self.st.lock();
        if !st.store.shares.get(id)?.links.iter().any(|l| l.files.contains_key(path)) {
            return None;
        }
        st.remote.get(id)?.get(path)?.get(name).filter(|r| r.undo).map(|r| r.version)
    }

    /// Brings a variable back (from the history), written like any remote change.
    pub fn restore_in_share(self: &Arc<Self>, id: &str, path: &str, name: &str, base: i64) {
        let root = self.st.lock().store.shares.get(id).and_then(|s| s.links.iter().find(|l| l.files.contains_key(path))).map(|l| l.root.clone());
        let Some(root) = root else { return };
        let (id2, path2, name2) = (id.to_owned(), path.to_owned(), name.to_owned());
        self.enqueue(id, Box::new(move |s| s.restore_now(&id2, &root, &path2, &name2, base)));
    }

    /// "Bring back the previous value" on a row, and "Restore" on a deleted one.
    pub fn restore(self: &Arc<Self>, folder: &str, rel: &str, name: &str, base: i64) {
        let Some(c) = self.context(folder, rel) else { return };
        let name = name.to_owned();
        self.enqueue(&c.id.clone(), Box::new(move |s| s.restore_now(&c.id, &c.root, &c.path, &name, base)));
    }

    /// Conflict band: Theirs writes the server's value (or deletes), Mine pushes the local one. `apply` false: "Don't apply" on a
    /// danger band, the name stays on this computer.
    pub fn resolve(self: &Arc<Self>, folder: &str, rel: &str, name: &str, theirs: bool, apply: bool) {
        let Some(c) = self.context(folder, rel) else { return };
        let name = name.to_owned();
        self.enqueue(
            &c.id.clone(),
            Box::new(move |s| {
                if !theirs {
                    s.mutate(&c.id, &c.root, |files| {
                        let Some(st) = files.get_mut(&c.path).and_then(|f| f.get_mut(&name)) else { return };
                        if apply {
                            // Mine: the version the server has now is the base; a changed hash makes the push below send it. An
                            // empty hash differs from every value (a name with only commented lines stays unambiguous, and goes out).
                            st.v = st.conflict.map_or(st.v, |c| c.v);
                            st.h = String::new();
                        } else {
                            st.local = true;
                        }
                        st.conflict = None;
                        st.bad = None;
                    });
                    s.bump();
                    return;
                }
                // The editor has unsaved edits of this file: nothing changes (the band stays) until they are saved or dropped.
                if s.st.lock().is_held(&c.root, &c.path) {
                    s.with_bump(|st| st.set_error(&c.id, Msg::new("env.share.err.saveFirst")));
                    return;
                }
                let (mut server, complete) = {
                    let st = s.st.lock();
                    (st.remote.get(&c.id).and_then(|m| m.get(&c.path)).and_then(|m| m.get(&name)).cloned(), st.complete.contains(&c.id))
                };
                if server.is_none() || !complete {
                    let r = s.call("GET", &format!("v1/env/shares/{}/changes?since=0", c.id), None);
                    if r.error.is_none() {
                        let mut st = s.st.lock();
                        let mut snap = Snapshot::new();
                        for (p, n, v) in EnvSync::parse_vars(&r.json) {
                            snap.entry(p).or_default().insert(n, v);
                        }
                        server = snap.get(&c.path).and_then(|m| m.get(&name)).cloned();
                        st.remote.insert(c.id.clone(), snap);
                        st.complete.insert(c.id.clone());
                    }
                }
                let Some(server) = server else {
                    // The deletion is gone from the server (purged): nothing to bring back, so the state and the line go.
                    if s.st.lock().complete.contains(&c.id) {
                        s.mutate(&c.id, &c.root, |f| {
                            if let Some(m) = f.get_mut(&c.path) {
                                m.remove(&name);
                            }
                        });
                        s.remove_line(&c.root, &c.path, &name);
                        s.bump();
                    }
                    return;
                };
                // The server's copy wins: the name is made "unchanged since sync" first, so the ordinary rules write it.
                let cur = files::read(&c.path, &c.root).ok().and_then(|f| effective(&files::parse(&f.text), None, None).remove(&name));
                let hash = cur.as_ref().map(|x| s.hash_of(&x.value));
                s.mutate(&c.id, &c.root, |files| {
                    let st = files.entry(c.path.clone()).or_default().entry(name.clone()).or_insert_with(EnvVarState::blank);
                    st.conflict = None;
                    st.bad = None;
                    st.local = false;
                    st.v = (server.version - 1).max(0);
                    if let (Some(cur), Some(h)) = (&cur, hash) {
                        st.h = h;
                        st.e = cur.enabled;
                    }
                });
                let key = format!("{}\u{1}{}", c.path, name);
                if let Some(sh) = s.share(&c.id) {
                    let batch = BTreeMap::from([(c.path.clone(), vec![(name.clone(), server)])]);
                    s.reconcile(&c.id, &sh, &c.root, &batch, &HashSet::new(), None, &HashSet::from([key]));
                }
                s.bump();
            }),
        );
    }

    /// "Don't apply" on a danger band.
    pub fn skip_danger(self: &Arc<Self>, folder: &str, rel: &str, name: &str) {
        self.resolve(folder, rel, name, false, false);
    }

    pub(crate) fn restore_now(self: &Arc<Self>, id: &str, root: &str, path: &str, name: &str, base: i64) {
        let r = self.call("POST", &format!("v1/env/shares/{id}/restore"), Some(json!({"path": path, "name": name, "base": base})));
        let Some(result) = r.json.get("result").filter(|_| r.error.is_none()).cloned() else {
            if let Some(e) = &r.error {
                if e != "offline" {
                    self.fail(id, e);
                }
            }
            return;
        };
        let status = result.get("status").and_then(Value::as_str);
        let (Some("applied"), Some(value), Some(version)) = (status, result.get("value").and_then(Value::as_str), result.get("version").and_then(Value::as_i64)) else {
            if status == Some("gone") {
                self.with_bump(|st| st.set_error(id, Msg::new("env.share.undo.gone")));
            }
            if status == Some("conflict") {
                self.with_bump(|st| st.set_error(id, Msg::new("env.share.err.undoConflict")));
            }
            return;
        };
        let me = self.st.lock().account_id.clone();
        let c = EnvRemote {
            value: Some(value.to_owned()),
            enabled: result.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            version,
            seq: r.json.get("seq").and_then(Value::as_i64).unwrap_or(0),
            deleted: false,
            by: me,
            at: None,
            undo: true,
        };
        self.st.lock().remote.entry(id.to_owned()).or_default().entry(path.to_owned()).or_default().insert(name.to_owned(), c.clone());
        // Written like any remote change; a name this computer changed meanwhile becomes a conflict instead.
        if let Some(sh) = self.share(id) {
            let batch = BTreeMap::from([(path.to_owned(), vec![(name.to_owned(), c)])]);
            self.reconcile(id, &sh, root, &batch, &HashSet::new(), None, &HashSet::new());
        }
        self.st.lock().full_next.insert(id.to_owned());
        self.bump();
    }

    /// Under the file list: "Not shared" - "Share too" (call 9).
    pub fn share_file(self: &Arc<Self>, folder: &str, rel: &str) {
        let Some(c) = self.context(folder, rel) else { return };
        self.enqueue(
            &c.id.clone(),
            Box::new(move |s| {
                let Ok(f) = files::read(&c.path, &c.root) else { return };
                let eff = effective(&files::parse(&f.text), None, None);
                let vars: Vec<Value> = eff.iter().filter(|(k, v)| sendable(k, &v.value)).map(|(k, v)| json!({"name": k, "value": v.value, "enabled": v.enabled})).collect();
                let r = s.call("POST", &format!("v1/env/shares/{}/files", c.id), Some(json!({"path": c.path, "vars": vars})));
                if let Some(e) = &r.error {
                    if e != "offline" {
                        s.fail(&c.id, e);
                    }
                    return;
                }
                let me = s.account_id();
                s.with_bump(|st| {
                    if let Some(mut sh) = st.share(&c.id).cloned() {
                        if !sh.has_path(&c.path) {
                            sh.files.push(EnvFile { path: c.path.clone(), added_by: me });
                            st.upsert(sh);
                        }
                    }
                });
                let mut m = BTreeMap::new();
                for (n, v) in &eff {
                    if sendable(n, &v.value) {
                        m.insert(n.clone(), EnvVarState::new(1, s.hash_of(&v.value), v.enabled, false));
                    }
                }
                s.mutate(&c.id, &c.root, |files| {
                    files.insert(c.path.clone(), m);
                });
                {
                    let mut st = s.st.lock();
                    if let Some(l) = st.store.shares.get_mut(&c.id).and_then(|x| x.links.iter_mut().find(|l| l.root == c.root)) {
                        if l.ignored.iter().flatten().any(|i| *i == c.path) {
                            let ig: Vec<String> = l.ignored.iter().flatten().filter(|i| **i != c.path).cloned().collect();
                            l.ignored = if ig.is_empty() { None } else { Some(ig) };
                            s.persist_locked(&st);
                        }
                    }
                    st.full_next.insert(c.id.clone());
                }
            }),
        );
    }

    pub fn unshare_file(self: &Arc<Self>, folder: &str, rel: &str) {
        let Some(c) = self.context(folder, rel) else { return };
        self.enqueue(
            &c.id.clone(),
            Box::new(move |s| {
                let r = s.call("POST", &format!("v1/env/shares/{}/files/remove", c.id), Some(json!({"path": c.path})));
                if let Some(e) = &r.error {
                    if e != "offline" {
                        s.fail(&c.id, e);
                    }
                    return;
                }
                s.mutate(&c.id, &c.root, |f| {
                    f.remove(&c.path);
                });
                s.with_bump(|st| {
                    if let Some(mut sh) = st.share(&c.id).cloned() {
                        sh.files.retain(|f| f.path != c.path);
                        st.upsert(sh);
                    }
                });
            }),
        );
    }

    /// The file-missing band's "Stop syncing this file here": this folder only, the file stays in the share for everyone else.
    pub fn stop_syncing_here(self: &Arc<Self>, folder: &str, path: &str) {
        let Some(r) = self.share_root(folder) else { return };
        {
            let mut st = self.st.lock();
            let ids: Vec<String> = st.store.shares.iter().filter(|(_, s)| s.links.iter().any(|l| l.root == r)).map(|(k, _)| k.clone()).collect();
            let Some(id) = ids.into_iter().next() else { return };
            if let Some(l) = st.store.shares.get_mut(&id).and_then(|s| s.links.iter_mut().find(|l| l.root == r)) {
                l.files.remove(path);
                let m: Vec<String> = l.missing.iter().flatten().filter(|p| *p != path).cloned().collect();
                l.missing = if m.is_empty() { None } else { Some(m) };
                let mut ig = l.ignored.clone().unwrap_or_default();
                if !ig.iter().any(|p| p == path) {
                    ig.push(path.to_owned());
                }
                l.ignored = Some(ig);
            }
            let key = key3(&id, &r, path);
            st.held.remove(&key);
            st.waiting_remove(&key);
            st.locked_files.remove(&key);
            st.sigs.remove(&key2(&r, path));
            self.persist_locked(&st);
            st.bump();
        }
        self.notify();
    }

    /// May this account remove a file from the share: the owner, or whoever added the file (the API decides; this only offers it).
    pub fn can_unshare_file(&self, folder: &str, rel: &str) -> bool {
        let mut st = self.st.lock();
        let (Some(l), Some(me)) = (st.link_for(folder), st.account_id.clone()) else { return false };
        let p = l.share_path(rel);
        l.share.files.iter().find(|f| f.path == p).is_some_and(|f| l.share.owner.id == me || f.added_by.as_deref() == Some(me.as_str()))
    }

    /// Whether a file the folder shows can be offered "Share too": shared nowhere yet and a shareable name.
    pub fn can_share_too(&self, folder: &str, rel: &str, kind: files::Kind) -> bool {
        let Some(l) = self.st.lock().link_for(folder) else { return false };
        !self.is_shared(folder, rel) && !self.is_ignored(folder, rel) && kind == files::Kind::Env && files::can_share(&l.share_path(rel))
    }

    // MARK: sharing, managing, answering invites

    /// Creates a share (call 1) and ties this root to it, with every sent variable at version 1. The variables are in memory
    /// only here. None when it worked, else why not.
    pub fn create(self: &Arc<Self>, title: &str, remotes: &[String], members: &[String], root: &str, send: &[SendFile]) -> Option<Msg> {
        let mut body = json!({
            "title": title, "members": members,
            "files": send.iter().map(|f| json!({"path": f.path, "vars": f.vars.iter().map(|v| json!({"name": v.name, "value": v.value, "enabled": v.enabled})).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        });
        if !remotes.is_empty() {
            body["remotes"] = json!(remotes.iter().take(5).collect::<Vec<_>>());
        }
        let r = self.call("POST", "v1/env/shares", Some(body));
        if let Some(e) = r.error {
            return Some(Self::error_message(&e));
        }
        let Some(s) = r.json.get("share").and_then(|s| serde_json::from_value::<EnvShare>(s.clone()).ok()) else { return Some(Msg::new("env.share.err.failed")) };
        let mut states = FileStates::new();
        for f in send {
            let mut m = BTreeMap::new();
            for v in &f.vars {
                m.insert(v.name.clone(), EnvVarState::new(1, self.hash_of(&v.value), v.enabled, false));
            }
            for n in &f.only_me {
                m.insert(n.clone(), EnvVarState::new(0, String::new(), true, true));
            }
            states.insert(f.path.clone(), m);
        }
        self.with_bump(|st| {
            let id = s.id.clone();
            let seq = s.seq;
            st.upsert(s);
            st.store.shares.insert(id.clone(), EnvShareState { cursor: seq, seen: seq, not_here: Vec::new(), links: vec![EnvLink::new(root, states)], later: None });
            st.complete.remove(&id);
            st.full_next.insert(id);
            self.persist_locked(st);
        });
        None
    }

    pub fn add_member(self: &Arc<Self>, id: &str, friend: &str) -> Option<Msg> {
        let r = self.call("POST", &format!("v1/env/shares/{id}/members"), Some(json!({"id": friend})));
        if let Some(e) = r.error {
            return Some(Self::error_message(&e));
        }
        self.load_shares();
        None
    }

    pub fn remove_member(self: &Arc<Self>, id: &str, member: &str) -> Option<Msg> {
        let mine = self.st.lock().account_id.as_deref() == Some(member);
        if mine {
            self.st.lock().ending_by_me.insert(id.to_owned());
        }
        let r = self.call("DELETE", &format!("v1/env/shares/{id}/members/{member}"), None);
        if let Some(e) = r.error {
            if mine {
                self.st.lock().ending_by_me.remove(id);
            }
            return Some(Self::error_message(&e));
        }
        if mine {
            self.end_share(id, None);
        } else {
            self.load_shares();
        }
        None
    }

    pub fn set_admin(self: &Arc<Self>, id: &str, member: &str, admin: bool) -> Option<Msg> {
        let r = self.call("POST", &format!("v1/env/shares/{id}/admins/{member}"), Some(json!({"admin": admin})));
        if let Some(e) = r.error {
            return Some(Self::error_message(&e));
        }
        self.load_shares();
        None
    }

    /// A page of the share's history, newest first. `before`: the id of the oldest line already shown.
    pub fn log(&self, id: &str, before: Option<&str>, limit: usize) -> LogPage {
        if !is_uuid(id) {
            return LogPage { entries: Vec::new(), more: false, error: Some(Msg::new("env.share.err.failed")), gone: false };
        }
        let mut path = format!("v1/env/shares/{id}/log?limit={limit}");
        if let Some(b) = before.filter(|b| !b.is_empty() && b.chars().all(|c| c.is_ascii_digit())) {
            path.push_str(&format!("&before={b}"));
        }
        let r = self.call("GET", &path, None);
        if let Some(e) = r.error {
            return LogPage { entries: Vec::new(), more: false, error: Some(Self::error_message(&e)), gone: e == "not_found" };
        }
        let entries = r.json.get("entries").and_then(Value::as_array).map(|a| a.iter().filter_map(|e| serde_json::from_value::<EnvLogEntry>(e.clone()).ok()).collect()).unwrap_or_default();
        LogPage { entries, more: r.json.get("more").and_then(Value::as_bool).unwrap_or(false), error: None, gone: false }
    }

    pub fn stop_sharing(self: &Arc<Self>, id: &str) -> Option<Msg> {
        self.st.lock().ending_by_me.insert(id.to_owned());
        let r = self.call("DELETE", &format!("v1/env/shares/{id}"), None);
        if let Some(e) = r.error {
            self.st.lock().ending_by_me.remove(id);
            return Some(Self::error_message(&e));
        }
        self.end_share(id, None);
        None
    }

    pub fn is_waiting_invite(&self, id: &str) -> bool {
        self.st.lock().shares.iter().any(|s| s.id == id && s.is_pending())
    }

    /// The invite's buttons (the pages post `envInvite`): `open` gives the invite so the screen can show where its files would go
    /// (the invite is accepted only by "Add to my project" there, `accept_invite`), decline says no. The id must be a UUID of an
    /// invite this account really has waiting.
    pub fn invite(self: &Arc<Self>, raw_id: &str, act: &str) -> Option<EnvShare> {
        let id = raw_id.to_lowercase();
        if !is_uuid(&id) || !(act == "open" || act == "decline") {
            return None;
        }
        if self.account_id().is_none() {
            self.identify();
        }
        self.account_id()?;
        if !self.is_waiting_invite(&id) {
            self.load_shares();
        }
        if !self.is_waiting_invite(&id) {
            return None;
        }
        let s = self.share(&id)?;
        if act == "decline" {
            let _ = self.decline_invite(&id);
            return None;
        }
        Some(s)
    }

    /// Says no to a waiting invite; the error text when it did not work, None when it is gone.
    pub fn decline_invite(self: &Arc<Self>, raw_id: &str) -> Option<Msg> {
        let id = raw_id.to_lowercase();
        if !is_uuid(&id) {
            return Some(Msg::new("env.share.err.failed"));
        }
        if self.account_id().is_none() {
            self.identify();
        }
        let Some(me) = self.account_id() else { return Some(Msg::new("env.share.err.failed")) };
        let r = self.call("DELETE", &format!("v1/env/shares/{id}/members/{me}"), None);
        if let Some(e) = r.error {
            // The code itself, as the Mac shows it (the hub puts it under the invite).
            return Some(Msg::with("env.share.err.code", &[("code", e)]));
        }
        self.with_bump(|st| st.shares.retain(|s| s.id != id));
        None
    }

    /// "Add to my project" on an invite: accepted here, then the whole share pulled once (in memory) for the window's preview. This
    /// computer holds a state for the share from the accept on (made before the call, so the live event that follows it can't link
    /// a folder on its own), and only the link window or an offer ever ties a folder to it. Asked again after a failed pull, an
    /// invite already accepted only pulls.
    pub fn accept_invite(self: &Arc<Self>, raw_id: &str) -> Accepted {
        let id = raw_id.to_lowercase();
        let fail = |m: Msg| Accepted { share: None, snapshot: None, error: Some(m) };
        if !is_uuid(&id) {
            return fail(Msg::new("env.share.err.failed"));
        }
        if self.account_id().is_none() {
            self.identify();
        }
        if self.share(&id).is_none() {
            self.load_shares();
        }
        if self.is_waiting_invite(&id) {
            let fresh = !self.st.lock().store.shares.contains_key(&id);
            if fresh {
                let mut st = self.st.lock();
                st.store.shares.insert(id.clone(), EnvShareState { later: Some(true), ..Default::default() });
                self.persist_locked(&st);
            }
            let a = self.call("POST", &format!("v1/env/shares/{id}/accept"), Some(json!({})));
            if let Some(e) = a.error {
                if fresh {
                    let mut st = self.st.lock();
                    st.store.shares.remove(&id);
                    self.persist_locked(&st);
                }
                return fail(Self::error_message(&e));
            }
            let Some(s) = a.json.get("share").and_then(|s| serde_json::from_value::<EnvShare>(s.clone()).ok()) else { return fail(Msg::new("env.share.err.failed")) };
            self.with_bump(|st| st.upsert(s));
        }
        let Some(s) = self.share(&id) else { return fail(Msg::new("env.share.err.failed")) };
        match self.pull_snapshot(&id) {
            Ok((snap, _)) => Accepted { share: Some(s), snapshot: Some(snap), error: None },
            Err(m) => Accepted { share: Some(s), snapshot: None, error: Some(m) },
        }
    }

    /// The whole share pulled once into memory (what the link window previews); the server's seq with it.
    pub fn pull_snapshot(&self, id: &str) -> Result<(Snapshot, i64), Msg> {
        let c = self.call("GET", &format!("v1/env/shares/{id}/changes?since=0"), None);
        if let Some(e) = c.error {
            return Err(Self::error_message(&e));
        }
        let mut snap = Snapshot::new();
        for (p, n, v) in Self::parse_vars(&c.json) {
            snap.entry(p).or_default().insert(n, v);
        }
        let seq = c.json.get("seq").and_then(Value::as_i64).unwrap_or(0);
        let mut st = self.st.lock();
        st.remote.insert(id.to_owned(), snap.clone());
        st.complete.insert(id.to_owned());
        let seq = if seq == 0 { st.share(id).map_or(0, |s| s.seq) } else { seq };
        Ok((snap, seq))
    }

    /// The Share button: the sheet, or the manage view, or "sign in".
    pub fn open_share(self: &Arc<Self>, folder: &str) -> ShareOpen {
        let need = {
            let st = self.st.lock();
            st.signed_in.is_none() || st.account_id.is_none()
        };
        if need {
            self.identify();
        }
        if self.signed_in() != Some(true) {
            return ShareOpen::NeedSignIn;
        }
        self.prepare(folder);
        match self.st.lock().link_for(folder) {
            Some(l) => ShareOpen::Manage(l.share),
            None => ShareOpen::Sheet,
        }
    }

    /// What this account is as a person (its name and photo come from a share it is in; else the app's profile).
    pub fn me_person(&self) -> Option<EnvPerson> {
        let (me, avatar, shares) = {
            let st = self.st.lock();
            (st.account_id.clone()?, st.my_avatar.clone(), st.shares.clone())
        };
        for s in &shares {
            if s.owner.id == me && (s.owner.avatar.is_some() || avatar.is_none()) {
                return Some(s.owner.clone());
            }
            if let Some(m) = s.members.iter().find(|m| m.id == me) {
                if m.person().avatar.is_some() || avatar.is_none() {
                    return Some(m.person());
                }
            }
        }
        let (name, tag) = self.client.own_name();
        Some(EnvPerson { id: me, name: name.unwrap_or_else(|| "?".into()), tag, avatar })
    }

    pub fn same_value(a: Option<&str>, b: Option<&str>) -> bool {
        same(a, b)
    }

    pub fn shared_with(&self, s: &EnvShare) -> Vec<EnvPerson> {
        let me = self.account_id();
        std::iter::once(s.owner.clone()).chain(s.members.iter().filter(|m| m.owner != Some(true)).map(EnvMember::person)).filter(|p| Some(&p.id) != me.as_ref()).collect()
    }

    pub fn dangerous(name: &str) -> bool {
        merge::is_dangerous(name)
    }
}

impl State {
    pub(crate) fn waiting_remove(&mut self, key: &str) {
        self.waiting.remove(key);
        self.editing_new.remove(key);
    }
}

#[allow(dead_code)]
fn _unused(_: &LinkFor) {}
