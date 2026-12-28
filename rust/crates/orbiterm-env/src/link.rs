//! "Where do the files go?" (mac `LinkModel`): the folder of this computer a share is tied to, a preview of what adding does to
//! each file (names and counts only, never values), and the final link.

use crate::api::Msg;
use crate::files;
use crate::merge::{effective, is_dangerous, same};
use crate::sync::{EnvSync, root_of};
use crate::types::{EnvInitial, EnvShare, Known, Snapshot};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub path: String,
    pub creates: bool,
    /// The folder the file would go in, when it isn't there.
    pub no_folder: Option<String>,
    pub total: usize,
    pub same: usize,
    pub different: Vec<String>,
    pub mine: Vec<String>,
    pub danger: Vec<String>,
    /// An invite not accepted yet: the share's values aren't here, so only whether the file is here is known.
    pub blind: bool,
}

/// What adding did, for the band that says so.
#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub root: String,
    pub updated: Vec<String>,
    pub created: Vec<String>,
    pub kept: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Choosing,
    Adding,
    Done,
}

#[derive(Clone, Debug)]
pub struct Candidate {
    pub known: Known,
    /// The same repo (a remote in common); false: only the same name.
    pub same: bool,
}

#[derive(Clone, Debug)]
pub struct LinkState {
    pub share: EnvShare,
    pub candidates: Vec<Candidate>,
    pub root: Option<String>,
    pub previews: Vec<Preview>,
    pub keep_mine: HashSet<String>,
    pub danger: HashSet<String>,
    pub linked_elsewhere: bool,
    pub searched: bool,
    pub phase: Phase,
    /// Accepted, and some names differ (or would run code): the choices are shown, a second "Add" adds.
    pub asking: bool,
    pub error: Option<Msg>,
    pub outcome: Option<Outcome>,
    pub accepted: bool,
    pub can_leave: bool,
    pub leaving: bool,
    pub leave_busy: bool,
    pub leave_error: Option<Msg>,
}

struct Inner {
    share: EnvShare,
    snapshot: Option<Snapshot>,
    joined: bool,
    candidates: Vec<Candidate>,
    root: Option<String>,
    previews: Vec<Preview>,
    keep_mine: HashSet<String>,
    danger: HashSet<String>,
    linked_elsewhere: bool,
    searched: bool,
    phase: Phase,
    asking: bool,
    error: Option<Msg>,
    outcome: Option<Outcome>,
    leaving: bool,
    leave_busy: bool,
    leave_error: Option<Msg>,
    run: u64,
}

pub struct LinkModel {
    sync: Arc<EnvSync>,
    preselect: Option<String>,
    /// Opened by an invite: only then may "I don't want this" leave the share.
    pub invite: bool,
    st: Mutex<Inner>,
}

fn key(path: &str, n: &str) -> String {
    format!("{path}\u{1}{n}")
}

impl LinkModel {
    fn make(sync: &Arc<EnvSync>, share: EnvShare, snapshot: Option<Snapshot>, joined: bool, preselect: Option<String>, invite: bool) -> Arc<LinkModel> {
        Arc::new(LinkModel {
            sync: sync.clone(),
            preselect,
            invite,
            st: Mutex::new(Inner {
                share,
                snapshot,
                joined,
                candidates: Vec::new(),
                root: None,
                previews: Vec::new(),
                keep_mine: HashSet::new(),
                danger: HashSet::new(),
                linked_elsewhere: false,
                searched: false,
                phase: Phase::Choosing,
                asking: false,
                error: None,
                outcome: None,
                leaving: false,
                leave_busy: false,
                leave_error: None,
                run: 0,
            }),
        })
    }

    /// An accepted share (an invite accepted elsewhere, or an offer's "Add here"), with its variables pulled.
    pub fn accepted(sync: &Arc<EnvSync>, share: EnvShare, snapshot: Snapshot, preselect: Option<String>, invite: bool) -> Arc<LinkModel> {
        Self::make(sync, share, Some(snapshot), true, preselect, invite)
    }

    /// A waiting invite: nothing accepted, nothing pulled.
    pub fn for_invite(sync: &Arc<EnvSync>, share: EnvShare) -> Arc<LinkModel> {
        let joined = !share.is_pending();
        Self::make(sync, share, None, joined, None, true)
    }

    pub fn state(&self) -> LinkState {
        let s = self.st.lock();
        LinkState {
            share: s.share.clone(),
            candidates: s.candidates.clone(),
            root: s.root.clone(),
            previews: s.previews.clone(),
            keep_mine: s.keep_mine.clone(),
            danger: s.danger.clone(),
            linked_elsewhere: s.linked_elsewhere,
            searched: s.searched,
            phase: s.phase,
            asking: s.asking,
            error: s.error.clone(),
            outcome: s.outcome.clone(),
            accepted: s.snapshot.is_some(),
            can_leave: self.invite && Some(&s.share.owner.id) != self.sync.account_id().as_ref(),
            leaving: s.leaving,
            leave_busy: s.leave_busy,
            leave_error: s.leave_error.clone(),
        }
    }

    /// Looks for the folders that fit (runs git, on another thread) and picks the one the offer named or the first same repo.
    pub fn load(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || {
            let roots = me.sync.known_roots();
            let share = me.st.lock().share.clone();
            let (same, hint) = me.sync.matches(&share, &roots);
            let first = same.first().map(|k| k.root.clone());
            {
                let mut s = me.st.lock();
                s.candidates = same.into_iter().map(|k| Candidate { known: k, same: true }).chain(hint.into_iter().map(|k| Candidate { known: k, same: false })).collect();
                s.searched = true;
            }
            me.sync.notify();
            if let Some(p) = me.preselect.clone().or(first) {
                me.choose(&p);
            }
        });
    }

    /// A folder was chosen (a candidate, or one picked with the system's folder dialog).
    pub fn choose(self: &Arc<Self>, path: &str) {
        if self.st.lock().phase != Phase::Choosing {
            return;
        }
        let r = root_of(path);
        let other = self.sync.linked_roots().get(&r).cloned();
        {
            let mut s = self.st.lock();
            if other.as_ref().is_some_and(|o| *o != s.share.id) {
                s.linked_elsewhere = true;
                drop(s);
                self.sync.notify();
                return;
            }
            s.linked_elsewhere = false;
            s.root = Some(r.clone());
            s.keep_mine.clear();
            s.danger.clear();
            s.error = None;
            s.asking = false;
        }
        self.sync.notify();
        let me = self.clone();
        std::thread::spawn(move || me.compute(&r));
    }

    /// What adding would do to each file of the share in `root`. Names and counts only.
    fn compute(&self, root: &str) {
        let (mine, paths, snap) = {
            let mut s = self.st.lock();
            s.run += 1;
            (s.run, s.share.paths(), s.snapshot.clone())
        };
        let mut out = Vec::new();
        for path in paths {
            let mut p = Preview { path: path.clone(), ..Default::default() };
            let theirs: Vec<(&String, &crate::types::EnvRemote)> = snap.as_ref().and_then(|s| s.get(&path)).map(|m| m.iter().filter(|(_, r)| !r.deleted).collect()).unwrap_or_default();
            p.total = theirs.len();
            match files::read(&path, root) {
                Ok(c) => {
                    let eff = effective(&files::parse(&c.text), None, None);
                    if snap.is_none() {
                        p.blind = true;
                    } else {
                        for (n, r) in &theirs {
                            let l = eff.get(*n);
                            let same_ = l.is_some_and(|l| same(Some(&l.value), r.value.as_deref()) && l.enabled == r.enabled);
                            if same_ {
                                p.same += 1;
                            } else if l.is_some() {
                                p.different.push((*n).clone());
                            }
                            if !same_ && is_dangerous(n) {
                                p.danger.push((*n).clone());
                            }
                        }
                        let names: HashSet<&String> = theirs.iter().map(|(n, _)| *n).collect();
                        p.mine = eff.keys().filter(|k| !names.contains(k)).cloned().collect();
                        p.mine.sort();
                    }
                }
                Err(_) => {
                    p.creates = true;
                    if let Some((dir, _)) = path.rsplit_once('/') {
                        if !std::path::Path::new(root).join(dir).is_dir() {
                            p.no_folder = Some(dir.to_owned());
                        }
                    }
                    p.danger = theirs.iter().filter(|(n, _)| is_dangerous(n)).map(|(n, _)| (*n).clone()).collect();
                    p.danger.sort();
                }
            }
            out.push(p);
        }
        {
            let mut s = self.st.lock();
            if s.run != mine || s.root.as_deref() != Some(root) {
                return;
            }
            s.previews = out;
        }
        self.sync.notify();
    }

    pub fn keeps(&self, path: &str, n: &str) -> bool {
        self.st.lock().keep_mine.contains(&key(path, n))
    }
    pub fn set_keep(&self, path: &str, n: &str, on: bool) {
        let mut s = self.st.lock();
        if on { s.keep_mine.insert(key(path, n)) } else { s.keep_mine.remove(&key(path, n)) };
        drop(s);
        self.sync.notify();
    }
    pub fn adds(&self, path: &str, n: &str) -> bool {
        self.st.lock().danger.contains(&key(path, n))
    }
    pub fn set_add(&self, path: &str, n: &str, on: bool) {
        let mut s = self.st.lock();
        if on { s.danger.insert(key(path, n)) } else { s.danger.remove(&key(path, n)) };
        drop(s);
        self.sync.notify();
    }

    /// "Add to my project". An invite is accepted here (this is what says yes), its variables pulled once; when names differ
    /// from this folder's (or would run code) the choices are shown first and a second press adds. Then the folder is linked.
    pub fn add(self: &Arc<Self>) -> Option<Outcome> {
        let (root, accepted) = {
            let mut s = self.st.lock();
            let Some(root) = s.root.clone() else { return None };
            if s.phase != Phase::Choosing {
                return None;
            }
            s.error = None;
            (root, s.snapshot.is_some())
        };
        if accepted {
            return self.finish(&root);
        }
        self.st.lock().phase = Phase::Adding;
        self.sync.notify();
        let id = self.st.lock().share.id.clone();
        let me = self.clone();
        std::thread::spawn(move || {
            let r = me.sync.accept_invite(&id);
            {
                let mut s = me.st.lock();
                if let Some(sh) = r.share {
                    s.share = sh;
                    s.joined = true;
                }
                let Some(snap) = r.snapshot else {
                    s.phase = Phase::Choosing;
                    s.error = Some(r.error.unwrap_or_else(|| Msg::new("env.share.err.failed")));
                    drop(s);
                    me.sync.notify();
                    return;
                };
                s.snapshot = Some(snap);
            }
            me.compute(&root);
            let still = me.st.lock().root.as_deref() == Some(root.as_str());
            if !still {
                me.st.lock().phase = Phase::Choosing;
                me.sync.notify();
                return;
            }
            let ask = me.st.lock().previews.iter().any(|p| !p.different.is_empty() || !p.danger.is_empty());
            if ask {
                let mut s = me.st.lock();
                s.phase = Phase::Choosing;
                s.asking = true;
                drop(s);
                me.sync.notify();
            } else {
                me.finish(&root);
            }
        });
        None
    }

    fn finish(&self, root: &str) -> Option<Outcome> {
        let (id, previews, keep, danger) = {
            let s = self.st.lock();
            (s.share.id.clone(), s.previews.clone(), s.keep_mine.clone(), s.danger.clone())
        };
        let mut mine = HashSet::new();
        let mut kept: Vec<String> = Vec::new();
        for p in &previews {
            for n in &p.different {
                if keep.contains(&key(&p.path, n)) {
                    mine.insert(key(&p.path, n));
                    kept.push(n.clone());
                }
            }
            kept.extend(p.mine.iter().cloned());
        }
        self.sync.link(&id, root, EnvInitial { auto: false, link: true, mine, danger }, false);
        let ok: Vec<&Preview> = previews.iter().filter(|p| p.no_folder.is_none()).collect();
        let mut dedup: Vec<String> = Vec::new();
        for k in kept {
            if !dedup.contains(&k) {
                dedup.push(k);
            }
        }
        let done = Outcome {
            root: root.to_owned(),
            updated: ok.iter().filter(|p| !p.creates).map(|p| p.path.clone()).collect(),
            created: ok.iter().filter(|p| p.creates).map(|p| p.path.clone()).collect(),
            kept: dedup,
        };
        {
            let mut s = self.st.lock();
            s.outcome = Some(done.clone());
            s.phase = Phase::Done;
        }
        self.sync.notify();
        Some(done)
    }

    pub fn ask_leave(&self, on: bool) {
        self.st.lock().leaving = on;
        self.sync.notify();
    }

    /// "I don't want this", once sure: a waiting invite is declined; an accepted one is left (for every computer of this
    /// account). True when the window may close.
    pub fn leave(self: &Arc<Self>) -> bool {
        let (can, joined, id, busy) = {
            let s = self.st.lock();
            (self.invite && Some(&s.share.owner.id) != self.sync.account_id().as_ref(), s.joined, s.share.id.clone(), s.leave_busy)
        };
        if !can || busy {
            return false;
        }
        if !joined {
            let _ = self.sync.invite(&id, "decline");
            return true;
        }
        {
            let mut s = self.st.lock();
            s.leave_busy = true;
            s.leave_error = None;
        }
        let me = self.sync.account_id().unwrap_or_default();
        let r = self.sync.remove_member(&id, &me);
        let mut s = self.st.lock();
        s.leave_busy = false;
        s.leave_error = r.clone();
        drop(s);
        self.sync.notify();
        r.is_none()
    }

    /// "Not here": this folder only; the share stays everywhere else and the offer for this folder is not made again.
    pub fn not_here(&self) {
        let (root, id) = {
            let s = self.st.lock();
            (s.root.clone(), s.share.id.clone())
        };
        if let Some(r) = root {
            self.sync.dismiss_offer(&id, &r);
        }
    }
}
