//! "Where do the files go?" (mac `LinkModel`): the folder of this computer a share is tied to, a preview of what adding does to
//! each file (names and counts only, never values), and the final link. Git, the disk and the server are asked on other threads.

use crate::api::Msg;
use crate::files;
use crate::kit::{self, Role};
use crate::merge::{effective, is_dangerous, same};
use crate::sync::{EnvSync, root_of};
use crate::types::{EnvInitial, EnvPerson, EnvRemote, EnvShare, Known, Snapshot};
use parking_lot::Mutex;
use std::collections::HashSet;
use std::sync::Arc;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Preview {
    pub path: String,
    pub creates: bool,
    /// The folder the file would go in, when it isn't there: the file is left out.
    pub no_folder: Option<String>,
    pub total: usize,
    pub same: usize,
    /// Names whose value differs here: "Theirs" or "Mine" each (`set_keep`).
    pub different: Vec<String>,
    /// Names only here: they stay here.
    pub mine: Vec<String>,
    /// Names that make programs run code: added only when ticked (`set_add`).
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

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub known: Known,
    /// The same repo (a remote in common); false: only the same name.
    pub same: bool,
    /// A worktree of it: its `.git` is a file that points at the main repository.
    pub worktree: bool,
}

#[derive(Clone, Debug)]
pub struct LinkState {
    pub share: EnvShare,
    /// Who the invite is from (else the owner).
    pub from: EnvPerson,
    /// As the screen shows it (made up in streamer mode).
    pub title: String,
    pub candidates: Vec<Candidate>,
    /// The chosen folder; `picked`: it is none of the candidates.
    pub root: Option<String>,
    pub picked: bool,
    pub previews: Vec<Preview>,
    /// The chosen folder is being looked at.
    pub checking: bool,
    /// The names set to "Mine" and the dangerous ones to add, as `path\u{1}name` (`keeps`, `adds`).
    pub keep_mine: HashSet<String>,
    pub danger: HashSet<String>,
    /// The folder belongs to another share, or the installed Orbiterm syncs it.
    pub linked_elsewhere: bool,
    pub searched: bool,
    pub phase: Phase,
    pub can_add: bool,
    /// Some names differ (or would run code) that weren't on the screen before: a second "Add" adds.
    pub asking: bool,
    pub error: Option<Msg>,
    pub outcome: Option<Outcome>,
    /// What this account is in the share; None before it is in.
    pub role: Option<Role>,
    /// The share's values are here (an invite: only after "Add").
    pub accepted: bool,
    pub joined: bool,
    pub can_leave: bool,
    /// "I don't want this" asks to be sure.
    pub leaving: bool,
    pub leave_busy: bool,
    pub leave_error: Option<Msg>,
    /// The step is over: its window closes.
    pub closed: bool,
}

impl LinkState {
    pub fn keeps(&self, path: &str, n: &str) -> bool {
        self.keep_mine.contains(&key(path, n))
    }
    pub fn adds(&self, path: &str, n: &str) -> bool {
        self.danger.contains(&key(path, n))
    }
}

struct Inner {
    share: EnvShare,
    snapshot: Option<Snapshot>,
    joined: bool,
    candidates: Vec<Candidate>,
    root: Option<String>,
    previews: Vec<Preview>,
    checking: bool,
    /// Names that differ or run code and were on the screen as such: what "Add" was pressed on.
    seen: HashSet<String>,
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
    closed: bool,
    /// The newest choice wins: its number, and the folder as it was given.
    run: u64,
    want: Option<String>,
}

/// Hears how the step ended: added, or closed without adding.
type End = Box<dyn Fn(Option<Outcome>) + Send + Sync>;

pub struct LinkModel {
    sync: Arc<EnvSync>,
    preselect: Option<String>,
    /// Opened by an invite: only then may "I don't want this" leave the share.
    pub invite: bool,
    end: Mutex<Option<End>>,
    st: Mutex<Inner>,
}

fn key(path: &str, n: &str) -> String {
    format!("{path}\u{1}{n}")
}

/// The names of the previews that ask for an answer.
fn questions(previews: &[Preview]) -> HashSet<String> {
    previews.iter().flat_map(|p| p.different.iter().chain(&p.danger).map(|n| key(&p.path, n))).collect()
}

impl LinkModel {
    fn make(sync: &Arc<EnvSync>, share: EnvShare, preselect: Option<String>, invite: bool, end: Option<End>) -> Arc<LinkModel> {
        let m = Arc::new(LinkModel {
            sync: sync.clone(),
            preselect,
            invite,
            end: Mutex::new(end),
            st: Mutex::new(Inner {
                joined: !share.is_pending(),
                share,
                snapshot: None,
                candidates: Vec::new(),
                root: None,
                previews: Vec::new(),
                checking: false,
                seen: HashSet::new(),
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
                closed: false,
                run: 0,
                want: None,
            }),
        });
        m.load();
        m
    }

    /// A share this account is in: an offer's "Add here" (its folder is `preselect`), or "Choose folder" in the hub. Its variables
    /// are pulled here.
    pub fn for_share(sync: &Arc<EnvSync>, share: EnvShare, preselect: Option<String>) -> Arc<LinkModel> {
        Self::make(sync, share, preselect, false, None)
    }

    /// An invite's "Open": nothing is accepted, and nothing pulled, before `add`.
    pub fn for_invite(sync: &Arc<EnvSync>, share: EnvShare) -> Arc<LinkModel> {
        Self::make(sync, share, None, true, None)
    }

    /// The same inside the hub, which takes over when it ends.
    pub(crate) fn in_hub(sync: &Arc<EnvSync>, share: EnvShare, preselect: Option<String>, invite: bool, end: End) -> Arc<LinkModel> {
        Self::make(sync, share, preselect, invite, Some(end))
    }

    pub fn state(&self) -> LinkState {
        let me = self.sync.account_id();
        let s = self.st.lock();
        LinkState {
            from: s.share.invited_by.clone().unwrap_or_else(|| s.share.owner.clone()),
            title: crate::streamer::shown(&s.share.title),
            share: s.share.clone(),
            candidates: s.candidates.clone(),
            picked: s.root.as_ref().is_some_and(|r| !s.candidates.iter().any(|c| c.known.root == *r)),
            root: s.root.clone(),
            previews: s.previews.clone(),
            checking: s.checking,
            keep_mine: s.keep_mine.clone(),
            danger: s.danger.clone(),
            linked_elsewhere: s.linked_elsewhere,
            searched: s.searched,
            phase: s.phase,
            can_add: s.phase == Phase::Choosing && s.root.is_some() && !s.linked_elsewhere && !s.checking && !s.closed,
            asking: s.asking,
            error: s.error.clone(),
            outcome: s.outcome.clone(),
            role: me.as_deref().filter(|me| s.joined && (s.share.owner.id == *me || s.share.members.iter().any(|m| m.id == *me))).map(|me| kit::role_of(&s.share, me)),
            accepted: s.snapshot.is_some(),
            joined: s.joined,
            can_leave: self.invite && Some(&s.share.owner.id) != me.as_ref(),
            leaving: s.leaving,
            leave_busy: s.leave_busy,
            leave_error: s.leave_error.clone(),
            closed: s.closed,
        }
    }

    fn change(&self, f: impl FnOnce(&mut Inner)) {
        f(&mut self.st.lock());
        self.sync.notify();
    }

    fn work(self: &Arc<Self>, f: impl FnOnce(&Arc<Self>) + Send + 'static) -> bool {
        let me = self.clone();
        self.sync.work("env-link", move |_| f(&me))
    }

    /// Looks for the folders that fit and picks the one the offer named, or the first of the same repo.
    fn load(self: &Arc<Self>) {
        let started = self.work(|m| {
            let roots = m.sync.known_roots();
            let share = m.st.lock().share.clone();
            let (same, hint) = m.sync.matches(&share, &roots);
            let first = m.preselect.clone().or_else(|| same.first().map(|k| k.root.clone()));
            let found = |v: Vec<Known>, same| v.into_iter().map(move |known| Candidate { worktree: std::path::Path::new(&known.root).join(".git").is_file(), known, same });
            let candidates = found(same, true).chain(found(hint, false)).collect();
            m.change(|s| {
                s.candidates = candidates;
                s.searched = true;
            });
            // A share this account is in: what adding would do can be said right away.
            let ask = {
                let s = m.st.lock();
                s.joined && s.snapshot.is_none()
            };
            let mut pulled = false;
            if ask {
                match m.sync.pull_snapshot(&share.id) {
                    Ok(snap) => {
                        let mut s = m.st.lock();
                        pulled = s.snapshot.is_none();
                        s.snapshot.get_or_insert(snap);
                    }
                    // "Add" asks again.
                    Err(e) => m.st.lock().error = Some(e),
                }
            }
            // A folder the user chose meanwhile stays as it is on the screen, unless there is now more to say about it.
            let look = {
                let s = m.st.lock();
                if s.run == 0 { first } else { s.want.clone().filter(|_| pulled) }
            };
            if let Some(p) = look {
                m.look_at(&p);
            }
            m.sync.notify();
        });
        if !started {
            self.change(|s| s.searched = true);
        }
    }

    /// A folder was chosen (a candidate, or one picked with the system's folder dialog).
    pub fn choose(self: &Arc<Self>, path: &str) {
        {
            let mut s = self.st.lock();
            if s.phase != Phase::Choosing {
                return;
            }
            s.checking = true;
            s.run += 1;
            s.want = Some(path.to_owned());
        }
        self.sync.notify();
        let p = path.to_owned();
        if !self.work(move |m| m.look_at(&p)) {
            self.change(|s| s.checking = false);
        }
    }

    /// Makes `path` the chosen folder and says what adding would do there.
    fn look_at(self: &Arc<Self>, path: &str) {
        let run = {
            let mut s = self.st.lock();
            if s.phase != Phase::Choosing {
                return;
            }
            s.run += 1;
            s.checking = true;
            s.run
        };
        let r = root_of(path);
        self.sync.look_around();
        let id = self.st.lock().share.id.clone();
        let not_free = self.sync.not_free(&r, Some(&id));
        {
            let mut s = self.st.lock();
            if s.run != run {
                return;
            }
            s.linked_elsewhere = not_free;
            if not_free {
                s.checking = false;
                drop(s);
                return self.sync.notify();
            }
            if s.root.as_deref() != Some(r.as_str()) {
                s.keep_mine.clear();
                s.danger.clear();
            }
            s.root = Some(r.clone());
            s.previews.clear();
            s.seen.clear();
            s.asking = false;
            if s.joined && s.snapshot.is_some() {
                s.error = None;
            }
        }
        let previews = self.compute(&r);
        self.change(|s| {
            if s.run == run {
                s.seen = questions(&previews);
                s.previews = previews;
                s.checking = false;
            }
        });
    }

    /// What adding would do to each file of the share in `root`. Names and counts only.
    fn compute(&self, root: &str) -> Vec<Preview> {
        let (paths, snap) = {
            let s = self.st.lock();
            (s.share.paths(), s.snapshot.clone())
        };
        let one = |path: String| {
            let mut p = Preview::default();
            let theirs: Vec<(&String, &EnvRemote)> = snap.as_ref().and_then(|s| s.get(&path)).map(|m| m.iter().filter(|(_, r)| !r.deleted).collect()).unwrap_or_default();
            p.total = theirs.len();
            match files::read(&path, root) {
                Ok(_) if snap.is_none() => p.blind = true,
                Ok(c) => {
                    let eff = effective(&files::parse(&c.text), None, None);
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
                }
                Err(_) => {
                    p.creates = true;
                    p.no_folder = path.rsplit_once('/').map(|(dir, _)| dir.to_owned()).filter(|dir| !std::path::Path::new(root).join(dir).is_dir());
                    p.danger = theirs.iter().filter(|(n, _)| is_dangerous(n)).map(|(n, _)| (*n).clone()).collect();
                }
            }
            p.path = path;
            p
        };
        paths.into_iter().map(one).collect()
    }

    /// "Mine" (on) or "Theirs" for a name that differs.
    pub fn set_keep(&self, path: &str, n: &str, on: bool) {
        self.change(|s| {
            if s.phase == Phase::Choosing {
                if on { s.keep_mine.insert(key(path, n)) } else { s.keep_mine.remove(&key(path, n)) };
            }
        });
    }

    /// The tick of a name that makes programs run code.
    pub fn set_add(&self, path: &str, n: &str, on: bool) {
        self.change(|s| {
            if s.phase == Phase::Choosing {
                if on { s.danger.insert(key(path, n)) } else { s.danger.remove(&key(path, n)) };
            }
        });
    }

    /// "Add to my project". An invite is accepted here (this is what says yes) and its variables pulled once. The files are looked
    /// at once more; when a name differs (or would run code) that wasn't on the screen as such, it is shown first and a second
    /// press adds. Then the folder is linked.
    pub fn add(self: &Arc<Self>) {
        let root = {
            let mut s = self.st.lock();
            let Some(root) = s.root.clone().filter(|_| s.phase == Phase::Choosing && !s.linked_elsewhere && !s.checking && !s.closed) else { return };
            s.error = None;
            s.phase = Phase::Adding;
            root
        };
        self.sync.notify();
        let failed = |s: &mut Inner, e: Msg| {
            s.phase = Phase::Choosing;
            s.error = Some(e);
        };
        let started = self.work(move |m| {
            let (id, joined, pulled) = {
                let s = m.st.lock();
                (s.share.id.clone(), s.joined, s.snapshot.is_some())
            };
            if !pulled {
                let got = if joined {
                    m.sync.pull_snapshot(&id)
                } else {
                    let r = m.sync.accept_invite(&id);
                    if let Some(sh) = r.share {
                        let mut s = m.st.lock();
                        s.share = sh;
                        s.joined = true;
                    }
                    r.snapshot.ok_or_else(|| r.error.unwrap_or_else(|| Msg::new("env.share.err.failed")))
                };
                match got {
                    Ok(snap) => m.st.lock().snapshot = Some(snap),
                    Err(e) => return m.change(|s| failed(s, e)),
                }
            }
            let previews = m.compute(&root);
            let asks = questions(&previews);
            {
                let mut s = m.st.lock();
                let new = !asks.is_subset(&s.seen);
                s.previews = previews;
                s.seen = asks;
                if new {
                    s.phase = Phase::Choosing;
                    s.asking = true;
                    drop(s);
                    return m.sync.notify();
                }
            }
            m.finish(&id, &root);
        });
        if !started {
            self.change(|s| failed(s, Msg::new("env.share.err.failed")));
        }
    }

    fn finish(&self, id: &str, root: &str) {
        let (previews, keep, danger, seen) = {
            let s = self.st.lock();
            (s.previews.clone(), s.keep_mine.clone(), s.danger.clone(), s.seen.clone())
        };
        let mut mine = HashSet::new();
        let mut kept: Vec<String> = Vec::new();
        for p in &previews {
            let chosen: Vec<&String> = p.different.iter().filter(|n| keep.contains(&key(&p.path, n))).collect();
            mine.extend(chosen.iter().map(|n| key(&p.path, n)));
            for n in chosen.into_iter().chain(&p.mine) {
                if !kept.contains(n) {
                    kept.push(n.clone());
                }
            }
        }
        if !self.sync.link(id, root, EnvInitial { auto: false, link: true, mine, danger, seen }, false) {
            // Linked to something else since (or by the installed app), or the share is gone.
            let taken = self.sync.not_free(root, Some(id));
            return self.change(|s| {
                s.phase = Phase::Choosing;
                s.linked_elsewhere = taken;
                s.error = (!taken).then(|| Msg::new("env.share.err.failed"));
            });
        }
        let paths = |creates| previews.iter().filter(|p| p.no_folder.is_none() && p.creates == creates).map(|p| p.path.clone()).collect();
        let done = Outcome { root: root.to_owned(), updated: paths(false), created: paths(true), kept };
        self.change(|s| {
            s.outcome = Some(done.clone());
            s.phase = Phase::Done;
            // The values have done their work.
            s.snapshot = Some(Snapshot::new());
        });
        self.ended(Some(done));
    }

    fn ended(&self, how: Option<Outcome>) {
        let end = self.end.lock().take();
        if let Some(f) = end {
            f(how);
        }
    }

    /// "Later", or the window's close button: nothing changes.
    pub fn close(&self) {
        self.change(|s| s.closed = true);
        self.ended(None);
    }

    pub fn ask_leave(&self, on: bool) {
        self.change(|s| {
            s.leaving = on;
            s.leave_error = None;
        });
    }

    /// "I don't want this", once sure: a waiting invite is declined; an accepted one is left (for every computer of this
    /// account). The step closes when the server said yes.
    pub fn leave(self: &Arc<Self>) {
        let me = self.sync.account_id();
        let (joined, id) = {
            let mut s = self.st.lock();
            if !self.invite || me.is_none() || Some(&s.share.owner.id) == me.as_ref() || s.leave_busy || s.phase != Phase::Choosing {
                return;
            }
            s.leave_busy = true;
            s.leave_error = None;
            (s.joined, s.share.id.clone())
        };
        self.sync.notify();
        let started = self.work(move |m| {
            let e = match me {
                Some(me) if joined => m.sync.remove_member(&id, &me),
                _ => m.sync.decline_invite(&id),
            };
            m.change(|s| {
                s.leave_busy = false;
                s.leave_error = e.clone();
                s.leaving = e.is_some();
            });
            if e.is_none() {
                m.close();
            }
        });
        if !started {
            self.change(|s| {
                s.leave_busy = false;
                s.leave_error = Some(Msg::new("env.share.err.failed"));
            });
        }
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
        self.close();
    }
}
