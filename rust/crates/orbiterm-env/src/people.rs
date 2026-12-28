//! The people pane of a share (mac `ManageModel`): who is in it, what this account may do to each, the confirms and the calls.

use crate::api::Msg;
use crate::kit::{Role, role_of};
use crate::sync::EnvSync;
use crate::types::{EnvMember, EnvPerson, EnvShare};
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Remove,
    Cancel,
    MakeAdmin,
    Demote,
    Stop,
    Leave,
}

impl Act {
    /// The words shown while it runs: `env.people.busy.<this>`.
    pub fn busy_key(self) -> &'static str {
        match self {
            Act::Remove => "env.people.busy.remove",
            Act::Cancel => "env.people.busy.cancel",
            Act::MakeAdmin | Act::Demote => "env.people.busy.admin",
            Act::Stop => "env.people.busy.stop",
            Act::Leave => "env.people.busy.leave",
        }
    }
}

/// A person of the share with their role and what this account may do to them.
#[derive(Clone, Debug)]
pub struct Who {
    pub person: EnvPerson,
    pub role: Role,
    pub me: bool,
    pub can_make_admin: bool,
    /// "Stop being an admin" (me) or "Remove as admin".
    pub can_demote: bool,
    pub can_remove: bool,
    pub busy: Option<Msg>,
    pub error: Option<Msg>,
    /// The last thing they did, from the history.
    pub act: Option<Msg>,
}

#[derive(Clone, Debug)]
pub struct PeopleState {
    pub inside: Vec<Who>,
    pub waiting: Vec<Waiting>,
    pub manager: bool,
    pub owner_name: String,
    pub ask: Option<Ask>,
    pub ask_busy: bool,
    pub ask_error: Option<Msg>,
    pub is_owner: bool,
}

#[derive(Clone, Debug)]
pub struct Waiting {
    pub person: EnvPerson,
    pub invited_by: Option<Msg>,
    pub busy: Option<Msg>,
    pub error: Option<Msg>,
    pub can_take_back: bool,
}

#[derive(Default)]
struct Inner {
    ask: Option<Ask>,
    ask_busy: bool,
    ask_error: Option<Msg>,
    row_busy: HashMap<String, Msg>,
    row_error: HashMap<String, Msg>,
    acts: HashMap<String, Msg>,
    invited_by: HashMap<String, Msg>,
    loaded_seq: Option<i64>,
}

pub struct PeopleModel {
    sync: Arc<EnvSync>,
    pub id: String,
    st: Mutex<Inner>,
}

impl PeopleModel {
    pub fn new(sync: &Arc<EnvSync>, id: &str) -> Arc<PeopleModel> {
        Arc::new(PeopleModel { sync: sync.clone(), id: id.to_owned(), st: Mutex::new(Inner::default()) })
    }

    pub fn set_ask(&self, a: Option<Ask>) {
        let mut s = self.st.lock();
        s.ask = a;
        s.ask_error = None;
        drop(s);
        self.sync.notify();
    }

    /// The owner first, then this account, then admins, then members (the server's order within each).
    fn ordered(&self, s: &EnvShare) -> Vec<(EnvPerson, Role, Option<EnvMember>)> {
        let me = self.sync.account_id();
        let rank = |m: &EnvMember| if Some(&m.id) == me.as_ref() { 0 } else if m.admin == Some(true) { 1 } else { 2 };
        let mut acc: Vec<(usize, &EnvMember)> = s.members.iter().filter(|m| m.invited != Some(true) && m.owner != Some(true) && m.id != s.owner.id).enumerate().collect();
        acc.sort_by_key(|(i, m)| (rank(m), *i));
        let mut v = vec![(s.owner.clone(), Role::Owner, None)];
        v.extend(acc.into_iter().map(|(_, m)| (m.person(), if m.admin == Some(true) { Role::Admin } else { Role::Member }, Some(m.clone()))));
        v
    }

    pub fn state(&self) -> Option<PeopleState> {
        let s = self.sync.share(&self.id)?;
        let me = self.sync.account_id();
        let i_own = self.sync.is_owner(&s);
        let manager = self.sync.can_manage(&s);
        let st = self.st.lock();
        let inside = self
            .ordered(&s)
            .into_iter()
            .map(|(person, role, _)| {
                let id = person.id.clone();
                let owner_row = id == s.owner.id;
                let their_admin = role == Role::Admin;
                let mine = Some(&id) == me.as_ref();
                Who {
                    can_make_admin: manager && !owner_row && !their_admin,
                    can_demote: !owner_row && their_admin && (i_own || mine),
                    can_remove: !owner_row && !mine && (i_own || (manager && !their_admin)),
                    busy: st.row_busy.get(&id).cloned(),
                    error: st.row_error.get(&id).cloned(),
                    act: if mine { None } else { st.acts.get(&id).cloned() },
                    me: mine,
                    person,
                    role,
                }
            })
            .collect();
        let waiting = s
            .members
            .iter()
            .filter(|m| m.invited == Some(true) && m.owner != Some(true) && m.id != s.owner.id)
            .map(|m| Waiting {
                person: m.person(),
                invited_by: st.invited_by.get(&m.id).cloned(),
                busy: st.row_busy.get(&m.id).cloned(),
                error: st.row_error.get(&m.id).cloned(),
                can_take_back: manager,
            })
            .collect();
        Some(PeopleState { inside, waiting, manager, owner_name: s.owner.name.clone(), ask: st.ask.clone(), ask_busy: st.ask_busy, ask_error: st.ask_error.clone(), is_owner: i_own })
    }

    /// Runs one action (a confirm's button, "Make admin", "Add"): the row shows what happens, an error stays on the row with a retry.
    pub fn run(self: &Arc<Self>, act: Act, member: Option<&str>) {
        let key = member.unwrap_or("").to_owned();
        let on_row = member.is_some();
        {
            let mut s = self.st.lock();
            if on_row {
                s.row_busy.insert(key.clone(), Msg::new(act.busy_key()));
                s.row_error.remove(&key);
            } else {
                s.ask_busy = true;
                s.ask_error = None;
            }
        }
        self.sync.notify();
        let me = self.clone();
        std::thread::spawn(move || {
            let r: Option<Msg> = match (act, key.as_str()) {
                (Act::Remove | Act::Cancel, k) => me.sync.remove_member(&me.id, k),
                (Act::MakeAdmin, k) => me.sync.set_admin(&me.id, k, true),
                (Act::Demote, k) => me.sync.set_admin(&me.id, k, false),
                (Act::Stop, _) => me.sync.stop_sharing(&me.id),
                (Act::Leave, _) => {
                    let id = me.sync.account_id().unwrap_or_default();
                    me.sync.remove_member(&me.id, &id)
                }
            };
            {
                let mut s = me.st.lock();
                if on_row {
                    s.row_busy.remove(&key);
                    if let Some(e) = &r {
                        s.row_error.insert(key.clone(), e.clone());
                    }
                } else {
                    s.ask_busy = false;
                    s.ask_error = r.clone();
                }
                if r.is_none() {
                    s.ask = None;
                }
            }
            me.sync.notify();
        });
    }

    /// Reads the newest page of the history again when the share changed (what each person did last, who invited whom).
    pub fn load_acts(self: &Arc<Self>) {
        let Some(sh) = self.sync.share(&self.id) else { return };
        {
            let mut s = self.st.lock();
            if s.loaded_seq == Some(sh.seq) {
                return;
            }
            s.loaded_seq = Some(sh.seq);
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let r = me.sync.log(&me.id, None, 60);
            if r.error.is_some() {
                me.st.lock().loaded_seq = None;
                return;
            }
            let mine = me.sync.account_id();
            let (mut acts, mut by) = (HashMap::new(), HashMap::new());
            for e in &r.entries {
                let when = crate::merge::iso_secs(&e.at);
                if e.kind == "invited" {
                    if let (Some(t), Some(w)) = (e.target.as_ref(), when) {
                        by.entry(t.id.clone()).or_insert_with(|| {
                            let when = crate::kit::when_text(w as i64);
                            if e.actor.as_ref().map(|a| a.id.clone()) == mine {
                                Msg::with("env.people.invitedByYou", &[("when", when)])
                            } else {
                                let name = e.actor.as_ref().map_or_else(|| orbiterm_base::i18n::t("env.history.deleted"), |a| a.name.clone());
                                Msg::with("env.people.invitedBy", &[("name", name), ("when", when)])
                            }
                        });
                    }
                }
                let Some(a) = e.actor.as_ref().map(|a| a.id.clone()) else { continue };
                if acts.contains_key(&a) {
                    continue;
                }
                if let Some(l) = act_line(e) {
                    acts.insert(a, l);
                }
            }
            {
                let mut s = me.st.lock();
                s.acts = acts;
                s.invited_by = by;
            }
            me.sync.notify();
        });
    }
}

/// A history line as the last thing someone did; None for kinds that don't say it (an invite, a role change). The message
/// carries the time as words ("Today 13:05") and the name or path.
pub fn act_line(e: &crate::types::EnvLogEntry) -> Option<Msg> {
    let secs = crate::merge::iso_secs(&e.at)? as i64;
    let name = crate::streamer::alias_name(e.name.as_deref().unwrap_or(""));
    let path = e.path.as_deref().map(crate::streamer::alias_path).unwrap_or_default();
    let w = ("when", crate::kit::when_text(secs));
    let m = |k: &str, extra: &[(&str, String)]| {
        let mut a = vec![w.clone()];
        a.extend(extra.iter().cloned());
        Msg::with(k, &a)
    };
    match e.kind.as_str() {
        "created" => Some(m("env.people.started", &[])),
        "joined" => Some(m("env.people.act.joined", &[])),
        "var_added" => Some(m("env.people.act.var_added", &[("name", name)])),
        "var_deleted" => Some(m("env.people.act.var_deleted", &[("name", name)])),
        "var_restored" => Some(m("env.people.act.var_restored", &[("name", name)])),
        "var_changed" | "var_on" | "var_off" => Some(m("env.people.act.var_changed", &[("name", name)])),
        "file_added" => Some(m("env.people.act.file_added", &[("path", path)])),
        "file_removed" => Some(m("env.people.act.file_removed", &[("path", path)])),
        _ => None,
    }
}

pub fn role_in_share(s: &EnvShare, id: &str) -> Role {
    role_of(s, id)
}
