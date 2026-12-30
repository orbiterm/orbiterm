//! The people pane of a share (mac `ManageModel`): who is in it, what this account may do to each, the confirms, adding friends,
//! the names kept only on this computer, and stopping or leaving. The calls run on other threads.

use crate::api::Msg;
use crate::clock;
use crate::kit::{self, Role};
use crate::streamer;
use crate::sync::EnvSync;
use crate::types::{EnvLogEntry, EnvMember, EnvPerson, EnvShare, OnlyMeFile};
use chrono::{Datelike, Local, TimeZone};
use orbiterm_base::i18n::t;
use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

/// An inline confirm that is open: under a person's row, or the danger card's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Remove(String),
    Cancel(String),
    Demote(String),
    Stop,
    Leave,
}

impl Ask {
    pub fn row(&self) -> Option<&str> {
        match self {
            Ask::Remove(i) | Ask::Cancel(i) | Ask::Demote(i) => Some(i),
            Ask::Stop | Ask::Leave => None,
        }
    }
}

/// The words of an open confirm.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirm {
    pub ask: Ask,
    pub title: Msg,
    pub text: Msg,
    pub button: Msg,
    /// What it does now, and why it did not work the last time.
    pub busy: Option<Msg>,
    pub error: Option<Msg>,
}

/// What a row's call does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Remove,
    Cancel,
    MakeAdmin,
    Demote,
}

impl Act {
    /// The words shown while it runs.
    fn busy(self) -> Msg {
        Msg::new(match self {
            Act::Remove => "env.people.busy.remove",
            Act::Cancel => "env.people.busy.cancel",
            Act::MakeAdmin | Act::Demote => "env.people.busy.admin",
        })
    }
}

/// A person of the share with their role and what this account may do to them.
#[derive(Clone, Debug, PartialEq)]
pub struct Who {
    pub person: EnvPerson,
    pub role: Role,
    pub me: bool,
    /// The last thing they did, from the history; on this account's own row the folder of this computer.
    pub detail: Option<Msg>,
    /// "Make admin" (`make_admin`).
    pub can_make_admin: bool,
    /// "Stop being an admin" (me) or "Remove as admin" (`set_ask`, `Demote`).
    pub can_demote: bool,
    /// `set_ask`, `Remove`; for a waiting one "Take back" (`Cancel`).
    pub can_remove: bool,
    pub busy: Option<Msg>,
    /// Why the last action failed, with "Try again" (`retry`).
    pub error: Option<Msg>,
    pub confirm: Option<Confirm>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AddStage {
    #[default]
    Idle,
    Busy,
    /// Shown a moment, then the card closes.
    Added,
    Failed,
}

/// The "Add people" card.
#[derive(Clone, Debug, PartialEq)]
pub struct AddCard {
    /// The friends that can be added, those the search leaves; `pool`: all of them.
    pub shown: Vec<EnvPerson>,
    pub pool: usize,
    /// This account has no friends at all (another sentence than "all of them are in").
    pub no_friends: bool,
    pub query: String,
    pub picked: HashSet<String>,
    pub stage: AddStage,
    pub error: Option<Msg>,
    pub can_add: bool,
}

/// "Stop sharing" (the owner) or "Leave" (everyone else).
#[derive(Clone, Debug, PartialEq)]
pub struct Danger {
    pub owner: bool,
    pub label: Msg,
    pub text: Msg,
    pub confirm: Option<Confirm>,
}

#[derive(Clone, Debug)]
pub struct PeopleState {
    pub inside: Vec<Who>,
    pub waiting: Vec<Who>,
    /// The owner or an admin: "Add people" is there. Else a line says who may.
    pub manager: bool,
    pub owner_name: String,
    pub adding: Option<AddCard>,
    /// Real names and paths; the screen shows them through `streamer::alias_name` and `alias_path`.
    pub only_me: Vec<OnlyMeFile>,
    pub danger: Danger,
}

#[derive(Default)]
struct Inner {
    ask: Option<Ask>,
    ask_busy: bool,
    ask_error: Option<Msg>,
    row_busy: HashMap<String, Msg>,
    row_error: HashMap<String, (Msg, Act)>,
    /// Each person's newest line, without its values; said in words when it is drawn (the streamer mode, the day).
    acts: HashMap<String, EnvLogEntry>,
    /// Who invited each waiting person (None: the account is gone), and when.
    invited_by: HashMap<String, (Option<EnvPerson>, f64)>,
    /// The share as it was when the history was last read (an invite or a role changes only its people).
    loaded: Option<(i64, Vec<EnvMember>)>,
    adding: bool,
    query: String,
    pick: HashSet<String>,
    stage: AddStage,
    add_error: Option<Msg>,
}

pub struct PeopleModel {
    sync: Arc<EnvSync>,
    me: u64,
    pub id: String,
    st: Mutex<Inner>,
}

impl PeopleModel {
    pub fn new(sync: &Arc<EnvSync>, id: &str) -> Arc<PeopleModel> {
        Arc::new(PeopleModel { sync: sync.clone(), me: clock::owner(), id: id.to_owned(), st: Mutex::new(Inner::default()) })
    }

    fn change(&self, f: impl FnOnce(&mut Inner)) {
        f(&mut self.st.lock());
        self.sync.notify();
    }

    fn work(self: &Arc<Self>, f: impl FnOnce(&Arc<Self>) + Send + 'static) -> bool {
        let me = self.clone();
        self.sync.work("env-people", move |_| f(&me))
    }

    /// Opens an inline confirm, or closes the one that is open.
    pub fn set_ask(&self, a: Option<Ask>) {
        self.change(|s| {
            if !s.ask_busy {
                s.ask = a;
                s.ask_error = None;
            }
        });
    }

    /// The owner first, then this account, then admins, then members (the server's order within each).
    fn ordered(&self, s: &EnvShare, me: Option<&str>) -> Vec<(EnvPerson, Role)> {
        let rank = |m: &EnvMember| if Some(m.id.as_str()) == me { 0 } else if m.admin == Some(true) { 1 } else { 2 };
        let mut acc: Vec<&EnvMember> = s.members.iter().filter(|m| m.invited != Some(true) && m.owner != Some(true) && m.id != s.owner.id).collect();
        acc.sort_by_key(|m| rank(m));
        std::iter::once((s.owner.clone(), Role::Owner)).chain(acc.into_iter().map(|m| (m.person(), if m.admin == Some(true) { Role::Admin } else { Role::Member }))).collect()
    }

    fn addable(&self, s: &EnvShare) -> Vec<EnvPerson> {
        self.sync.friends().into_iter().filter(|f| f.id != s.owner.id && !s.members.iter().any(|m| m.id == f.id)).collect()
    }

    /// None when the share is gone: the pane closes. What each person did last is asked for when the share changed.
    pub fn state(self: &Arc<Self>) -> Option<PeopleState> {
        let share = self.sync.share(&self.id)?;
        self.load_acts(&share);
        let me = self.sync.account_id();
        let i_own = self.sync.is_owner(&share);
        let manager = self.sync.can_manage(&share);
        let root = self.sync.linked_roots().into_iter().find(|(_, id)| *id == share.id).map(|(r, _)| r);
        let only_me = self.sync.only_me_files(&share.id);
        let friends = self.sync.friends().len();
        let pool = self.addable(&share);
        let st = self.st.lock();
        let confirm = |person: &EnvPerson, mine: bool| {
            let ask = st.ask.clone().filter(|a| a.row() == Some(person.id.as_str()))?;
            let words = |title: &str, text: &str, button: &str| Confirm {
                ask: ask.clone(),
                title: Msg::with(title, &[("name", person.name.clone())]),
                text: Msg::new(text),
                button: Msg::new(button),
                busy: st.row_busy.get(&person.id).cloned(),
                error: st.ask_error.clone(),
            };
            Some(match &ask {
                Ask::Cancel(_) => words("env.share.cancelInvite.title", "env.share.cancelInvite.text", "env.share.manage.cancelInvite"),
                Ask::Demote(_) if mine => words("env.share.stopAdmin.title", "env.share.stopAdmin.text", "env.share.manage.stopAdmin"),
                Ask::Demote(_) => words("env.share.removeAdmin.title", "env.share.removeAdmin.text", "env.share.manage.removeAdmin"),
                _ => words("env.share.remove.title", "env.share.keepNote", "env.share.manage.remove"),
            })
        };
        let who = |person: EnvPerson, role: Role| {
            let id = person.id.as_str();
            let mine = Some(id) == me.as_deref();
            let owner_row = role == Role::Owner;
            let their_admin = role == Role::Admin;
            let waits = role == Role::Invited;
            Who {
                detail: match (&root, mine) {
                    _ if waits => st.invited_by.get(id).map(|(by, at)| invited_line(by.as_ref(), *at, me.as_deref())),
                    (_, false) => st.acts.get(id).and_then(act_line),
                    (Some(r), true) => Some(Msg::with(&kit::os_key("env.people.thisMac"), &[("path", streamer::folder_text(r))])),
                    (None, true) => Some(Msg::new(&kit::os_key("env.people.thisMac.none"))),
                },
                can_make_admin: manager && !owner_row && !their_admin && !waits,
                can_demote: their_admin && (i_own || mine),
                can_remove: if waits { manager } else { !owner_row && !mine && (i_own || (manager && !their_admin)) },
                busy: st.row_busy.get(id).cloned(),
                error: st.row_error.get(id).map(|e| e.0.clone()),
                confirm: confirm(&person, mine),
                me: mine,
                person,
                role,
            }
        };
        let inside = self.ordered(&share, me.as_deref()).into_iter().map(|(p, r)| who(p, r)).collect();
        let waiting = share.members.iter().filter(|m| m.invited == Some(true) && m.owner != Some(true) && m.id != share.owner.id).map(|m| who(m.person(), Role::Invited)).collect();
        let adding = (st.adding && manager).then(|| {
            let q = st.query.trim().to_lowercase();
            AddCard {
                pool: pool.len(),
                no_friends: friends == 0,
                shown: pool.into_iter().filter(|f| q.is_empty() || f.name.to_lowercase().contains(&q)).collect(),
                query: st.query.clone(),
                can_add: !st.pick.is_empty() && matches!(st.stage, AddStage::Idle | AddStage::Failed),
                picked: st.pick.clone(),
                stage: st.stage,
                error: st.add_error.clone(),
            }
        });
        let others = share.members.iter().filter(|m| Some(m.id.as_str()) != me.as_deref() && m.id != share.owner.id).count() + usize::from(!i_own);
        let end = |a: &str, b: &str| Msg::new(if i_own { a } else { b });
        let label = end("env.share.manage.stop", "env.share.manage.leave");
        let danger = Danger {
            owner: i_own,
            text: end("env.share.stop.text", "env.share.leave.text"),
            confirm: st.ask.clone().filter(|a| *a == if i_own { Ask::Stop } else { Ask::Leave }).map(|ask| Confirm {
                ask,
                title: Msg::with(if i_own { "env.share.stop.title" } else { "env.share.leave.title" }, &[("title", streamer::shown(&share.title))]),
                text: if i_own { Msg::with("env.people.stop.text", &[("count", others.to_string())]) } else { Msg::new("env.share.leave.text") },
                button: label.clone(),
                busy: st.ask_busy.then(|| end("env.people.busy.stop", "env.people.busy.leave")),
                error: st.ask_error.clone(),
            }),
            label,
        };
        drop(st);
        Some(PeopleState { inside, waiting, manager, owner_name: share.owner.name.clone(), adding, only_me, danger })
    }

    /// The open confirm's button. A person's closes on the Mac and their row shows what happens; else it stays, busy, and says why
    /// it did not work.
    pub fn confirm(self: &Arc<Self>) {
        let ask = self.st.lock().ask.clone();
        match ask {
            Some(Ask::Remove(id)) => self.run(Act::Remove, &id),
            Some(Ask::Cancel(id)) => self.run(Act::Cancel, &id),
            Some(Ask::Demote(id)) => self.run(Act::Demote, &id),
            Some(Ask::Stop) => self.end(true),
            Some(Ask::Leave) => self.end(false),
            None => {}
        }
    }

    pub fn make_admin(self: &Arc<Self>, member: &str) {
        self.run(Act::MakeAdmin, member);
    }

    /// "Try again" on a row whose action failed.
    pub fn retry(self: &Arc<Self>, member: &str) {
        let act = self.st.lock().row_error.get(member).map(|e| e.1);
        if let Some(a) = act {
            self.run(a, member);
        }
    }

    fn run(self: &Arc<Self>, act: Act, member: &str) {
        let of = |s: &Inner, member: &str| s.ask.as_ref().and_then(Ask::row) == Some(member);
        let end = move |s: &mut Inner, member: String, e: Option<Msg>| {
            s.row_busy.remove(&member);
            let asked = cfg!(windows) && of(s, &member);
            match e {
                Some(e) if asked => s.ask_error = Some(e),
                Some(e) => _ = s.row_error.insert(member, (e, act)),
                None if asked => s.ask = None,
                None => {}
            }
        };
        {
            let mut s = self.st.lock();
            if s.row_busy.contains_key(member) {
                return;
            }
            if of(&s, member) {
                s.ask_error = None;
                if !cfg!(windows) {
                    s.ask = None;
                }
            }
            s.row_busy.insert(member.to_owned(), act.busy());
            s.row_error.remove(member);
        }
        self.sync.notify();
        let row = member.to_owned();
        let started = self.work(move |m| {
            let e = match act {
                Act::Remove | Act::Cancel => m.sync.remove_member(&m.id, &row),
                Act::MakeAdmin => m.sync.set_admin(&m.id, &row, true),
                Act::Demote => m.sync.set_admin(&m.id, &row, false),
            };
            m.change(|s| end(s, row, e));
        });
        if !started {
            self.change(|s| end(s, member.to_owned(), Some(Msg::new("env.share.err.failed"))));
        }
    }

    /// Ends the share (the owner) or leaves it. Its confirm stays open, busy, and says why when it failed; when it worked the share
    /// is gone and `state` is None.
    fn end(self: &Arc<Self>, owner: bool) {
        let me = self.sync.account_id();
        {
            let mut s = self.st.lock();
            if s.ask_busy || me.is_none() {
                return;
            }
            s.ask_busy = true;
            s.ask_error = None;
        }
        self.sync.notify();
        let started = self.work(move |m| {
            let e = match me {
                Some(me) if !owner => m.sync.remove_member(&m.id, &me),
                _ => m.sync.stop_sharing(&m.id),
            };
            m.change(|s| {
                s.ask_busy = false;
                if e.is_none() {
                    s.ask = None;
                }
                s.ask_error = e;
            });
        });
        if !started {
            self.change(|s| {
                s.ask_busy = false;
                s.ask_error = Some(Msg::new("env.share.err.failed"));
            });
        }
    }

    // MARK: adding people

    fn close_card(s: &mut Inner) {
        s.adding = false;
        s.stage = AddStage::Idle;
        s.pick.clear();
        s.query.clear();
        s.add_error = None;
    }

    /// Opens or closes the "Add people" card. It stays while its call runs.
    pub fn set_adding(&self, on: bool) {
        self.change(|s| {
            if !matches!(s.stage, AddStage::Busy | AddStage::Added) {
                Self::close_card(s);
                s.adding = on;
            }
        });
    }

    pub fn set_query(&self, q: &str) {
        self.change(|s| s.query = q.to_owned());
    }

    pub fn toggle_pick(&self, id: &str) {
        self.change(|s| {
            if !matches!(s.stage, AddStage::Busy | AddStage::Added) && !s.pick.remove(id) {
                s.pick.insert(id.to_owned());
            }
        });
    }

    /// Invites the picked friends one by one. The first that fails stops it: that one and the rest stay picked.
    pub fn add(self: &Arc<Self>) {
        let friends = self.sync.friends();
        let ids: Vec<String> = {
            let mut s = self.st.lock();
            let ids: Vec<String> = friends.into_iter().map(|f| f.id).filter(|id| s.pick.contains(id)).collect();
            if ids.is_empty() || matches!(s.stage, AddStage::Busy | AddStage::Added) {
                return;
            }
            s.stage = AddStage::Busy;
            s.add_error = None;
            ids
        };
        self.sync.notify();
        let started = self.work(move |m| {
            for f in ids {
                if let Some(e) = m.sync.add_member(&m.id, &f) {
                    return m.change(|s| {
                        s.stage = AddStage::Failed;
                        s.add_error = Some(e);
                    });
                }
                m.st.lock().pick.remove(&f);
            }
            m.change(|s| s.stage = AddStage::Added);
            let me = Arc::downgrade(m);
            m.sync.after((m.me, "added"), Duration::from_millis(900), move |_| {
                if let Some(m) = me.upgrade() {
                    m.change(Self::close_card);
                }
            });
        });
        if !started {
            self.change(|s| {
                s.stage = AddStage::Failed;
                s.add_error = Some(Msg::new("env.share.err.failed"));
            });
        }
    }

    /// Keeps a name of a file only on this computer, or shares it again.
    pub fn set_only_me(&self, path: &str, name: &str, on: bool) {
        self.sync.set_local_in_share(&self.id, path, name, on);
    }

    // MARK: what each person did last

    /// Reads the newest page of the history when the share changed since the last time.
    fn load_acts(self: &Arc<Self>, share: &EnvShare) {
        {
            let mut s = self.st.lock();
            if s.loaded.as_ref().is_some_and(|(seq, m)| *seq == share.seq && *m == share.members) {
                return;
            }
            s.loaded = Some((share.seq, share.members.clone()));
        }
        self.work(|m| {
            let r = m.sync.log(&m.id, None, 60);
            if r.error.is_some() {
                // Asked again in a while, and only when the pane is drawn.
                let me = Arc::downgrade(m);
                m.sync.after((m.me, "acts"), Duration::from_secs(30), move |_| {
                    if let Some(m) = me.upgrade() {
                        m.change(|s| s.loaded = None);
                    }
                });
                return;
            }
            let (mut acts, mut by) = (HashMap::new(), HashMap::new());
            for e in r.entries {
                if e.kind == "invited"
                    && let (Some(to), Some(at)) = (e.target.as_ref(), crate::merge::iso_secs(&e.at)) {
                        by.entry(to.id.clone()).or_insert_with(|| (e.actor.clone(), at));
                    }
                if let Some(a) = e.actor.as_ref().map(|a| a.id.clone()).filter(|a| !acts.contains_key(a) && act_line(&e).is_some()) {
                    acts.insert(a, EnvLogEntry { old: None, new: None, ..e });
                }
            }
            m.change(|s| {
                s.acts = acts;
                s.invited_by = by;
            });
        });
    }
}

fn invited_line(by: Option<&EnvPerson>, at: f64, me: Option<&str>) -> Msg {
    let when = ("when", kit::when_text(at as i64));
    match by {
        Some(p) if Some(p.id.as_str()) == me => Msg::with("env.people.invitedByYou", &[when]),
        _ => Msg::with("env.people.invitedBy", &[("name", by.map_or_else(|| t("env.history.deleted"), |p| p.name.clone())), when]),
    }
}

/// A history line as the last thing someone did; None for kinds that don't say it (an invite, a role change). The message
/// carries the time as words ("Today 13:05") and the name or path.
pub fn act_line(e: &EnvLogEntry) -> Option<Msg> {
    let secs = crate::merge::iso_secs(&e.at)? as i64;
    let when = ("when", kit::when_text(secs));
    let name = ("name", streamer::alias_name(e.name.as_deref().unwrap_or("")));
    let path = ("path", streamer::alias_path(e.path.as_deref().unwrap_or("")));
    Some(match e.kind.as_str() {
        "created" => {
            let d = Local.timestamp_opt(secs, 0).single()?;
            Msg::with("env.people.started", &[("date", kit::day_text(d.day(), d.month(), None))])
        }
        "joined" => Msg::with("env.people.act.joined", &[when]),
        "var_added" | "var_deleted" | "var_restored" => Msg::with(&format!("env.people.act.{}", e.kind), &[when, name]),
        "var_changed" | "var_on" | "var_off" => Msg::with("env.people.act.var_changed", &[when, name]),
        "file_added" | "file_removed" => Msg::with(&format!("env.people.act.{}", e.kind), &[when, path]),
        _ => return None,
    })
}
