//! What the screens ask of the shared env (mac `EnvSync.swift`, "what the editor shows" to the end): the rows and bands of an
//! editor, the buttons on them, and sharing, managing and answering invites. The answers are state and `Msg`s; the screens say
//! them in words. Everything public here returns at once; what asks the server and waits is the crate's own, called by the
//! screens' models on threads of their own.

use crate::api::Msg;
use crate::files;
use crate::merge::{effective, is_dangerous, is_uuid, iso_secs, sendable};
use crate::streamer;
use crate::sync::{EnvSync, key3};
use crate::types::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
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

pub(crate) struct Accepted {
    pub share: Option<EnvShare>,
    pub snapshot: Option<Snapshot>,
    pub error: Option<Msg>,
}

/// What the shared env says of one file of a folder, all of it read in one go.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileView {
    /// The folder is in a share.
    pub linked: bool,
    /// The file is in it and synced here.
    pub shared: bool,
    /// It is in the share, and this folder was told to stop syncing it.
    pub ignored: bool,
    /// Friends' changes that wait until the editor's edits are saved or dropped, and who made them.
    pub held: usize,
    /// It can't be written here, so it isn't syncing.
    pub locked: bool,
    /// "Share too": shared nowhere yet, and a file the share can carry.
    pub can_share: bool,
    /// The owner, or whoever added the file, may take it out of the share.
    pub can_unshare: bool,
    pub rows: HashMap<String, EnvRowInfo>,
    /// What can still be brought back (14 days), newest first.
    pub deleted: Vec<EnvDeleted>,
    /// What a friend's change did a moment ago (with Undo).
    pub applied: Option<Msg>,
}

/// What the Share button does.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
pub enum ShareOpen {
    /// The installed Orbiterm syncs this folder: it is shared and managed there.
    OtherApp,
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

    fn mutate(self: &Arc<Self>, id: &str, root: &str, change: impl FnOnce(&mut EnvLink)) {
        let mut st = self.st.lock();
        let Some(l) = st.link_mut(id, root) else { return };
        change(l);
        self.persist(&st);
    }

    // MARK: the editor's view of a folder

    /// The env view of a folder opened: this share's cursor is seen, and the server's copy is looked at again (what can be undone).
    pub fn view_opened(self: &Arc<Self>, folder: &str) {
        self.prepare(folder);
        let l = {
            let mut st = self.st.lock();
            let Some(l) = st.link_for(folder) else {
                // Known and in no share: nothing to do. Else again once its root is worked out.
                if st.root_of(folder).is_none() {
                    st.opened_waiting.insert(folder.to_owned());
                }
                return;
            };
            if let Some(s) = st.store.shares.get_mut(&l.share.id) {
                s.seen = s.cursor;
            }
            self.persist(&st);
            if st.last_full.get(&l.share.id).is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(30)) {
                st.full_next.insert(l.share.id.clone());
            }
            l
        };
        self.sync(&l.share.id);
        self.bump();
    }

    /// The editor saved or dropped its changes: what was held back applies now, and what was saved goes out.
    pub fn editor_settled(self: &Arc<Self>, folder: &str) {
        let l = self.st.lock().link_for(folder);
        if let Some(l) = l {
            self.sync(&l.share.id);
        }
    }

    /// The dot on a terminal's env button. Cheap: every head asks on every draw. False while the folder's root is worked out.
    pub fn has_unseen(self: &Arc<Self>, folder: &str) -> bool {
        let known = self.st.lock().unseen(folder);
        if known.is_none() {
            self.prepare(folder);
        }
        known == Some(true)
    }

    /// "Sync here again" on a file that was left out: it counts as new here again and is merged by the safe rules.
    pub fn sync_here_again(self: &Arc<Self>, folder: &str, rel: &str) {
        let Some(c) = self.context(folder, rel) else { return };
        {
            let mut st = self.st.lock();
            if let Some(l) = st.link_mut(&c.id, &c.root) {
                l.set_ignored(&c.path, false);
            }
            self.persist(&st);
            st.full_next.insert(c.id.clone());
        }
        self.sync(&c.id);
        self.bump();
    }

    /// What the shared env says of file `rel` of `folder`, for the editor's rows and bands and the file list. `names`: the file's
    /// variables to ask about (empty in the list).
    pub fn file_view(&self, folder: &str, rel: &str, kind: files::Kind, names: &[String]) -> FileView {
        let st = self.st.lock();
        let Some(l) = st.link_for(folder) else { return FileView::default() };
        let (id, path) = (l.share.id.as_str(), l.share_path(rel));
        let in_share = l.share.has_path(&path);
        let link = st.link(id, &l.root);
        let ignored = in_share && link.is_some_and(|k| k.ignores(&path));
        let key = key3(id, &l.root, &path);
        let mut v = FileView {
            linked: true,
            shared: in_share && !ignored,
            ignored,
            can_share: !in_share && kind == files::Kind::Env && files::can_share(&path),
            can_unshare: st.account_id.is_some()
                && l.share.files.iter().any(|f| f.path == path && (st.account_id.as_deref() == Some(l.share.owner.id.as_str()) || f.added_by == st.account_id)),
            ..Default::default()
        };
        if !v.shared {
            return v;
        }
        v.held = st.held.get(&key).copied().unwrap_or(0);
        v.locked = st.locked_files.contains(&key);
        v.applied = st.applied.as_ref().filter(|a| a.root == l.root && a.path == path).map(Self::words);
        let states = link.and_then(|k| k.files.get(&path));
        let remote = st.remote.get(id).and_then(|m| m.get(&path));
        let row = |name: &str| -> EnvRowInfo {
            let s = states.and_then(|f| f.get(name));
            let r = remote.and_then(|m| m.get(name));
            let conflict = s.is_some_and(|s| s.conflict.is_some());
            let bad = s.and_then(|s| s.bad) == Some(true);
            let deleted = r.is_some_and(|r| r.deleted);
            let danger = conflict && !bad && is_dangerous(name) && !deleted;
            // The last 4 characters of the value a friend set, enough to tell two keys apart; never while the streamer hides values.
            let tail = r.filter(|r| conflict && !bad && !danger && !r.deleted && !streamer::is_on()).and_then(|r| r.value.as_ref()).and_then(|v| {
                let n = v.chars().count();
                (n >= 12).then(|| v.chars().skip(n - 4).collect())
            });
            EnvRowInfo {
                version: r.map(|r| r.version).or(s.map(|s| s.v)).unwrap_or(0),
                local: s.is_some_and(|s| s.local),
                conflict,
                conflict_deleted: conflict && deleted,
                danger,
                by: st.member_name(Some(&l.share), r.and_then(|r| r.by.as_deref())),
                undo: r.is_some_and(|r| r.undo),
                unwritable: conflict && bad,
                tail,
            }
        };
        v.rows = names.iter().map(|n| (n.clone(), row(n))).collect();
        v.deleted = remote
            .into_iter()
            .flatten()
            .filter(|(_, r)| r.deleted && r.undo)
            .map(|(n, r)| EnvDeleted { name: n.clone(), by: st.member_name(Some(&l.share), r.by.as_deref()), at: r.at.as_deref().and_then(iso_secs), version: r.version })
            .collect();
        v.deleted.sort_by(|a, b| b.at.unwrap_or(f64::MIN).total_cmp(&a.at.unwrap_or(f64::MIN)));
        v
    }

    /// Names a friend set that are held back and not in the file, so no row shows them: dangerous ones and ones this file can't
    /// hold. The name, who set it, and whether it can't be written.
    pub fn held_names(&self, folder: &str, rel: &str, in_file: &[String]) -> Vec<(String, String, bool)> {
        let st = self.st.lock();
        let Some(l) = st.link_for(folder) else { return Vec::new() };
        let path = l.share_path(rel);
        let remote = st.remote.get(&l.share.id).and_then(|m| m.get(&path));
        let states = st.link(&l.share.id, &l.root).filter(|k| !k.ignores(&path)).and_then(|k| k.files.get(&path));
        states
            .into_iter()
            .flatten()
            .filter(|(n, s)| s.conflict.is_some() && !in_file.contains(n) && (s.bad == Some(true) || is_dangerous(n)))
            .filter_map(|(n, s)| {
                let r = remote?.get(n).filter(|r| !r.deleted)?;
                Some((n.clone(), st.member_name(Some(&l.share), r.by.as_deref()), s.bad == Some(true)))
            })
            .collect()
    }

    /// Files of the share this folder lost (deleted here): paused until they are back.
    pub fn missing_files(self: &Arc<Self>, folder: &str) -> Vec<String> {
        let Some(l) = self.link_for(folder) else { return Vec::new() };
        self.st.lock().link(&l.share.id, &l.root).and_then(|k| k.missing.clone()).unwrap_or_default()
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
        let found = self.with_bump(|st| {
            let a = st.applied.take()?;
            let sid = st.linked_roots().get(&a.root).cloned()?;
            Some((a, sid))
        });
        let Some((a, sid)) = found else { return };
        self.enqueue(
            &sid.clone(),
            Box::new(move |s| {
                for i in &a.items {
                    if i.kind != AppliedKind::Added {
                        s.restore_now(&sid, &a.root, &a.path, &i.name, i.version);
                        continue;
                    }
                    if s.st.lock().is_held(&a.root, &a.path) {
                        s.say_error(&sid, Msg::new("env.share.err.saveFirst"));
                        continue;
                    }
                    let r = s.call("POST", &format!("v1/env/shares/{sid}/changes"), Some(json!({"changes": [{"path": a.path, "name": i.name, "op": "delete", "base": i.version}]})));
                    // Only an accepted delete takes the line away: a conflict (the name changed again) or an error leaves everything as it is.
                    let status = r.json.pointer("/results/0/status").and_then(Value::as_str);
                    if r.error.is_some() || !matches!(status, Some("applied" | "same")) {
                        match &r.error {
                            Some(e) if e == "offline" => {}
                            Some(e) => s.fail(&sid, e),
                            None => s.say_error(&sid, Msg::new("env.share.err.undoConflict")),
                        }
                        continue;
                    }
                    s.drop_line(&sid, &a.root, &a.path, &i.name);
                }
            }),
        );
    }

    /// A name that is gone from the server goes from the file and from the state. A line that can't be taken out stays, and stays
    /// only here: it must not go to the friends again as a new name.
    fn drop_line(self: &Arc<Self>, id: &str, root: &str, path: &str, name: &str) {
        let gone = self.remove_line(root, path, name);
        self.mutate(id, root, |l| {
            let Some(m) = l.files.get_mut(path) else { return };
            m.remove(name);
            if !gone {
                m.insert(name.to_owned(), EnvVarState::new(0, String::new(), true, true));
            }
        });
    }

    fn remove_line(self: &Arc<Self>, root: &str, path: &str, name: &str) -> bool {
        // Tried again when another program writes the file at the same moment.
        for _ in 0..3 {
            let Ok(c) = files::read(path, root) else { return !std::path::Path::new(root).join(path).exists() };
            let mut lines = files::parse(&c.text);
            let all = lines.len();
            lines.retain(|l| !(l.kind == files::LineKind::Pair && l.key == name));
            if lines.len() == all {
                return true;
            }
            let crlf = lines.first().is_some_and(|l| l.eol == "\r\n");
            let text = files::text_of(&lines, crlf, c.text.is_empty() || c.text.ends_with('\n'));
            match files::write(&text, c.bom, path, root, Some(c.mtime)) {
                Ok(w) => {
                    self.remember(root, path, w.sig);
                    self.sync_written(root, path);
                    return true;
                }
                Err(files::Failure::Conflict) => {}
                Err(_) => return false,
            }
        }
        false
    }

    // MARK: editor actions

    /// "Only me" and "Share again" on a row.
    pub fn set_local(self: &Arc<Self>, folder: &str, rel: &str, name: &str, local: bool) {
        let Some(c) = self.context(folder, rel) else { return };
        self.keep_here(&c.id, &c.root, &c.path, name, local);
    }

    fn keep_here(self: &Arc<Self>, id: &str, root: &str, path: &str, name: &str, local: bool) {
        self.mutate(id, root, |l| {
            l.files.entry(path.to_owned()).or_default().entry(name.to_owned()).or_insert_with(EnvVarState::blank).local = local;
        });
        self.bump();
        if !local {
            self.sync(id);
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
        let Some(root) = self.root_with(id, path) else { return };
        self.keep_here(id, &root, path, name, local);
    }

    /// The folder of a share that syncs this file here.
    fn root_with(&self, id: &str, path: &str) -> Option<String> {
        let st = self.st.lock();
        st.store.shares.get(id)?.links.iter().find(|l| l.files.contains_key(path) && !st.is_taken(&l.root)).map(|l| l.root.clone())
    }

    /// The version a variable can still be brought back from (the API says so for 14 days), None when it can't.
    pub fn restorable_version(&self, id: &str, path: &str, name: &str) -> Option<i64> {
        self.root_with(id, path)?;
        let st = self.st.lock();
        st.remote.get(id)?.get(path)?.get(name).filter(|r| r.undo).map(|r| r.version)
    }

    /// Brings a variable back (from the history), written like any remote change.
    pub fn restore_in_share(self: &Arc<Self>, id: &str, path: &str, name: &str, base: i64) {
        let Some(root) = self.root_with(id, path) else { return };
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
                    s.mutate(&c.id, &c.root, |l| {
                        let Some(st) = l.files.get_mut(&c.path).and_then(|f| f.get_mut(&name)) else { return };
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
                    s.say_error(&c.id, Msg::new("env.share.err.saveFirst"));
                    return;
                }
                let (mut server, complete) = {
                    let st = s.st.lock();
                    (st.remote.get(&c.id).and_then(|m| m.get(&c.path)).and_then(|m| m.get(&name)).cloned(), st.complete.contains(&c.id))
                };
                if server.is_none() || !complete {
                    match s.pull_snapshot(&c.id) {
                        Ok(snap) => server = snap.get(&c.path).and_then(|m| m.get(&name)).cloned(),
                        // Not known what theirs is: the band stays.
                        Err(m) => return s.say_error(&c.id, m),
                    }
                }
                let Some(server) = server else {
                    // The deletion is gone from the server (purged): nothing to bring back, so the state and the line go.
                    s.drop_line(&c.id, &c.root, &c.path, &name);
                    s.bump();
                    return;
                };
                // The server's copy wins: the name is made "unchanged since sync" first, so the ordinary rules write it.
                let cur = files::read(&c.path, &c.root).ok().and_then(|f| effective(&files::parse(&f.text), None, None).remove(&name));
                let hash = cur.as_ref().map(|x| s.hash_of(&x.value));
                let theirs = server.version;
                s.mutate(&c.id, &c.root, |l| {
                    let st = l.files.entry(c.path.clone()).or_default().entry(name.clone()).or_insert_with(EnvVarState::blank);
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
                    s.reconcile(&c.id, &sh, &c.root, batch, &HashSet::new(), None, &HashSet::from([key]));
                }
                // The file couldn't be written: the choice wasn't carried out, so it is still open.
                s.mutate(&c.id, &c.root, |l| {
                    if let Some(st) = l.files.get_mut(&c.path).and_then(|f| f.get_mut(&name)).filter(|st| st.v < theirs && st.conflict.is_none() && !st.local) {
                        st.conflict = Some(Conflict { v: theirs });
                    }
                });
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
            if let Some(e) = &r.error
                && e != "offline" {
                    self.fail(id, e);
                }
            return;
        };
        let status = result.get("status").and_then(Value::as_str);
        let (Some("applied"), Some(value), Some(version)) = (status, result.get("value").and_then(Value::as_str), result.get("version").and_then(Value::as_i64)) else {
            if status == Some("gone") {
                self.say_error(id, Msg::new("env.share.undo.gone"));
            }
            if status == Some("conflict") {
                self.say_error(id, Msg::new("env.share.err.undoConflict"));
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
        {
            let mut st = self.st.lock();
            if !st.store.shares.contains_key(id) {
                return;
            }
            st.remote.entry(id.to_owned()).or_default().entry(path.to_owned()).or_default().insert(name.to_owned(), c.clone());
        }
        // Written like any remote change; a name this computer changed meanwhile becomes a conflict instead.
        if let Some(sh) = self.share(id) {
            let batch = BTreeMap::from([(path.to_owned(), vec![(name.to_owned(), c)])]);
            self.reconcile(id, &sh, root, batch, &HashSet::new(), None, &HashSet::new());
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
                    if let Some(mut sh) = st.share(&c.id).cloned()
                        && !sh.has_path(&c.path) {
                            sh.files.push(EnvFile { path: c.path.clone(), added_by: me });
                            st.upsert(sh);
                        }
                });
                let mut m = BTreeMap::new();
                for (n, v) in &eff {
                    if sendable(n, &v.value) {
                        m.insert(n.clone(), EnvVarState::new(1, s.hash_of(&v.value), v.enabled, false));
                    }
                }
                s.mutate(&c.id, &c.root, |l| {
                    l.files.insert(c.path.clone(), m);
                    l.set_ignored(&c.path, false);
                });
                s.st.lock().full_next.insert(c.id.clone());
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
                s.mutate(&c.id, &c.root, |l| {
                    l.files.remove(&c.path);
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
        let Some(l) = self.link_for(folder) else { return };
        let id = l.share.id;
        self.with_bump(|st| {
            if let Some(k) = st.link_mut(&id, &l.root) {
                k.files.remove(path);
                let m: Vec<String> = k.missing.iter().flatten().filter(|p| *p != path).cloned().collect();
                k.missing = (!m.is_empty()).then_some(m);
                k.set_ignored(path, true);
            }
            st.forget_file(&id, &l.root, path);
            self.persist(st);
        });
    }

    // MARK: sharing, managing, answering invites

    /// Creates a share (call 1) and ties this root to it, with every sent variable at version 1. The variables are in memory
    /// only here. None when it worked, else why not. Waits for the server.
    pub(crate) fn create(self: &Arc<Self>, title: &str, remotes: &[String], members: &[String], root: &str, send: &[SendFile]) -> Option<Msg> {
        self.look_around();
        if self.not_free(root, None) {
            return Some(Msg::new("env.invite.folder.linked"));
        }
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
        let id = self.with_bump(|st| {
            let id = s.id.clone();
            let seq = s.seq;
            st.upsert(s);
            st.list_changed();
            st.store.shares.insert(id.clone(), EnvShareState { cursor: seq, seen: seq, not_here: Vec::new(), links: vec![EnvLink::new(root, states)], later: None });
            st.complete.remove(&id);
            st.full_next.insert(id.clone());
            self.persist(st);
            id
        });
        // What changed in the files since they were read goes out, and their watch begins.
        self.sync(&id);
        None
    }

    pub(crate) fn add_member(self: &Arc<Self>, id: &str, friend: &str) -> Option<Msg> {
        let r = self.call("POST", &format!("v1/env/shares/{id}/members"), Some(json!({"id": friend})));
        if let Some(e) = r.error {
            return Some(Self::error_message(&e));
        }
        self.load_shares();
        None
    }

    pub(crate) fn remove_member(self: &Arc<Self>, id: &str, member: &str) -> Option<Msg> {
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

    pub(crate) fn set_admin(self: &Arc<Self>, id: &str, member: &str, admin: bool) -> Option<Msg> {
        let r = self.call("POST", &format!("v1/env/shares/{id}/admins/{member}"), Some(json!({"admin": admin})));
        if let Some(e) = r.error {
            return Some(Self::error_message(&e));
        }
        self.load_shares();
        None
    }

    /// A page of the share's history, newest first. `before`: the id of the oldest line already shown.
    pub(crate) fn log(&self, id: &str, before: Option<&str>, limit: usize) -> LogPage {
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

    pub(crate) fn stop_sharing(self: &Arc<Self>, id: &str) -> Option<Msg> {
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

    /// The invite of that id, when this account really has it waiting (the list is asked for again when it isn't known yet).
    pub(crate) fn waiting_invite(self: &Arc<Self>, raw_id: &str) -> Option<EnvShare> {
        let id = raw_id.to_lowercase();
        if !is_uuid(&id) {
            return None;
        }
        if self.account_id().is_none() {
            self.identify();
        }
        self.account_id()?;
        if !self.is_waiting_invite(&id) {
            self.load_shares();
        }
        self.share(&id).filter(EnvShare::is_pending)
    }

    /// The answer to an invite in a notification: "Open" (`then` hears the invite, on another thread, for `HubModel::open_invite`;
    /// nothing is accepted yet) or "Decline" (`then` hears why it did not work). Nothing is heard when it no longer waits.
    pub fn invite(self: &Arc<Self>, id: &str, open: bool, then: impl FnOnce(Result<EnvShare, Msg>) + Send + 'static) {
        let id = id.to_owned();
        self.work("env-invite", move |s| {
            let Some(share) = s.waiting_invite(&id) else { return };
            if open {
                then(Ok(share));
            } else if let Some(e) = s.decline_invite(&id) {
                then(Err(e));
            }
        });
    }

    /// Says no to a waiting invite; the error text when it did not work, None when it is gone. Only a waiting one: for a share this
    /// account accepted (on another computer, a moment ago) the same call would leave it everywhere.
    pub(crate) fn decline_invite(self: &Arc<Self>, raw_id: &str) -> Option<Msg> {
        let id = raw_id.to_lowercase();
        let waiting = self.waiting_invite(raw_id);
        let failed = Some(Msg::new("env.share.err.failed"));
        let Some(me) = self.account_id().filter(|_| is_uuid(&id)) else { return failed };
        if waiting.is_none() {
            return if self.share(&id).is_some() || !self.online() { failed } else { None };
        }
        let r = self.call("DELETE", &format!("v1/env/shares/{id}/members/{me}"), None);
        if let Some(e) = r.error {
            return Some(Self::error_message(&e));
        }
        self.with_bump(|st| {
            st.shares.retain(|s| s.id != id);
            st.list_changed();
        });
        None
    }

    /// "Add to my project" on an invite: accepted here, then the whole share pulled once (in memory) for the window's preview. This
    /// computer holds a state for the share from the accept on (made before the call, so the live event that follows it can't link
    /// a folder on its own), and only the link window or an offer ever ties a folder to it. Asked again after a failed pull, an
    /// invite already accepted only pulls.
    pub(crate) fn accept_invite(self: &Arc<Self>, raw_id: &str) -> Accepted {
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
                self.persist(&st);
            }
            let a = self.call("POST", &format!("v1/env/shares/{id}/accept"), Some(json!({})));
            if let Some(e) = a.error {
                if fresh {
                    let mut st = self.st.lock();
                    st.store.shares.remove(&id);
                    self.persist(&st);
                }
                return fail(Self::error_message(&e));
            }
            let Some(s) = a.json.get("share").and_then(|s| serde_json::from_value::<EnvShare>(s.clone()).ok()) else { return fail(Msg::new("env.share.err.failed")) };
            self.with_bump(|st| {
                st.upsert(s);
                st.list_changed();
            });
        }
        let Some(s) = self.share(&id) else { return fail(Msg::new("env.share.err.failed")) };
        match self.pull_snapshot(&id) {
            Ok(snap) => Accepted { share: Some(s), snapshot: Some(snap), error: None },
            Err(m) => Accepted { share: Some(s), snapshot: None, error: Some(m) },
        }
    }

    /// The whole share pulled once into memory (what the link window previews).
    pub(crate) fn pull_snapshot(&self, id: &str) -> Result<Snapshot, Msg> {
        let c = self.call("GET", &format!("v1/env/shares/{id}/changes?since=0"), None);
        if let Some(e) = c.error {
            return Err(Self::error_message(&e));
        }
        let mut snap = Snapshot::new();
        for (p, n, v) in Self::parse_vars(&c.json) {
            snap.entry(p).or_default().insert(n, v);
        }
        let mut st = self.st.lock();
        if st.share(id).is_some() {
            st.remote.insert(id.to_owned(), snap.clone());
            st.complete.insert(id.to_owned());
        }
        Ok(snap)
    }

    /// The Share button: `then` hears, on another thread, whether the sheet or the people pane opens, or why neither does.
    pub fn open_share(self: &Arc<Self>, folder: &str, then: impl FnOnce(ShareOpen) + Send + 'static) {
        let folder = folder.to_owned();
        self.work("env-share", move |s| {
            let need = {
                let st = s.st.lock();
                st.signed_in.is_none() || st.account_id.is_none()
            };
            if need {
                s.identify();
            }
            s.look_around();
            let root = s.share_root_blocking(&folder);
            let link = s.st.lock().link_for(&folder);
            then(match link {
                _ if s.signed_in() != Some(true) => ShareOpen::NeedSignIn,
                _ if s.st.lock().is_taken(&root) => ShareOpen::OtherApp,
                Some(l) => ShareOpen::Manage(l.share),
                None => ShareOpen::Sheet,
            });
        });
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
            if let Some(m) = s.members.iter().find(|m| m.id == me)
                && (m.person().avatar.is_some() || avatar.is_none()) {
                    return Some(m.person());
                }
        }
        let (name, tag) = self.client.own_name();
        Some(EnvPerson { id: me, name: name.unwrap_or_else(|| "?".into()), tag, avatar })
    }

    pub fn shared_with(&self, s: &EnvShare) -> Vec<EnvPerson> {
        let me = self.account_id();
        std::iter::once(s.owner.clone()).chain(s.members.iter().filter(|m| m.owner != Some(true)).map(EnvMember::person)).filter(|p| Some(&p.id) != me.as_ref()).collect()
    }

}
