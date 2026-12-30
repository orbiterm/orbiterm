//! What the screens ask of the shared env (mac `EnvSync.swift`, "what the editor shows" to the end): the rows and bands of an
//! editor, the buttons on them, and sharing, managing and answering invites. The answers are state and `Msg`s; the screens say
//! them in words. Everything public here returns at once; what asks the server and waits is the crate's own, called by the
//! screens' models on threads of their own.

mod choices;
mod people;

pub use people::{LogPage, SendFile, SendVar, ShareOpen};

use crate::api::Msg;
use crate::files;
use crate::merge::{effective, is_dangerous, iso_secs, sendable};
use orbiterm_base::text::is_uuid;
use crate::streamer;
use crate::sync::{EnvSync, key3};
use crate::types::*;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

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

    // MARK: editor actions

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
}
