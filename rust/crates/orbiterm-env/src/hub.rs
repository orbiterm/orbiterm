//! The hub window's rules (mac `EnvHubGroups`, `EnvShareFacts`, `EnvHubFeed`): which shares are listed in which group, what each
//! row's pill says, and the counts for the sidebar.

use crate::api::Msg;
use crate::files;
use crate::kit::{Role, role_of};
use crate::streamer;
use crate::sync::EnvSync;
use crate::types::EnvShare;
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub struct HubGroups {
    pub waiting: Vec<EnvShare>,
    pub mine: Vec<EnvShare>,
    pub with_me: Vec<EnvShare>,
}

impl HubGroups {
    pub fn all(&self) -> Vec<EnvShare> {
        self.waiting.iter().chain(&self.mine).chain(&self.with_me).cloned().collect()
    }
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty() && self.mine.is_empty() && self.with_me.is_empty()
    }
}

/// Waiting invites (newest first), the shares of this account and the shares of friends (each by title).
pub fn groups(sync: &EnvSync) -> HubGroups {
    let by_title = |a: &EnvShare, b: &EnvShare| files::natural_cmp(&a.title, &b.title);
    let mut waiting: Vec<EnvShare> = sync.shares().into_iter().filter(EnvShare::is_pending).collect();
    waiting.sort_by(|a, b| b.updated_at.clone().unwrap_or_default().cmp(&a.updated_at.clone().unwrap_or_default()));
    let acc = sync.accepted();
    let mut mine: Vec<EnvShare> = acc.iter().filter(|s| sync.is_owner(s)).cloned().collect();
    let mut with_me: Vec<EnvShare> = acc.iter().filter(|s| !sync.is_owner(s)).cloned().collect();
    mine.sort_by(by_title);
    with_me.sort_by(by_title);
    HubGroups { waiting, mine, with_me }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PillKind {
    Ok,
    Warn,
    Off,
    Bad,
    Syncing,
}

/// The pill: a kind and the message key with its arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub kind: PillKind,
    pub msg: Msg,
}

#[derive(Clone, Debug)]
pub struct ShareFacts {
    /// The folder on this computer the share is linked to.
    pub root: Option<String>,
    pub role: Role,
    pub conflicts: usize,
    pub failed: Option<Msg>,
}

pub fn facts(s: &EnvShare, sync: &EnvSync) -> ShareFacts {
    let root = sync.linked_roots().into_iter().find(|(_, id)| *id == s.id).map(|(r, _)| r);
    let me = sync.account_id().unwrap_or_default();
    let role = if sync.is_owner(s) {
        Role::Owner
    } else if sync.is_admin(s, &me) {
        Role::Admin
    } else {
        Role::Member
    };
    let conflicts = root
        .as_ref()
        .map(|r| sync.local_state(&s.id, r).values().map(|f| f.values().filter(|v| v.conflict.is_some()).count()).sum())
        .unwrap_or(0);
    ShareFacts { root, role, conflicts, failed: sync.error_text(&s.id) }
}

impl ShareFacts {
    /// The list row's state ("In sync", "1 conflict", "not linked", offline); `long`: the header's wording.
    pub fn status(&self, sync: &EnvSync, long: bool) -> Option<Status> {
        let st = |kind, key: &str| Some(Status { kind, msg: Msg::new(key) });
        if self.root.is_none() {
            return if long { None } else { st(PillKind::Off, "env.hub.status.off") };
        }
        if self.conflicts > 0 {
            return Some(Status { kind: PillKind::Warn, msg: Msg::with("env.hub.status.conflicts", &[("count", self.conflicts.to_string())]) });
        }
        if self.failed.is_some() {
            return st(PillKind::Warn, "env.hub.status.error");
        }
        if !sync.online() {
            return st(PillKind::Bad, "env.hub.status.offline");
        }
        if sync.syncing() {
            return st(PillKind::Syncing, "env.share.syncing");
        }
        st(PillKind::Ok, if long { "env.share.synced" } else { "env.hub.status.ok" })
    }
}

/// What the sidebar shows: the shared projects' count, waiting invites and their names.
#[derive(Clone, Debug, Default)]
pub struct Feed {
    pub projects: usize,
    pub invites: usize,
    pub waiting_names: Vec<String>,
}

pub fn feed(sync: &EnvSync) -> Feed {
    let g = groups(sync);
    Feed {
        projects: g.mine.len() + g.with_me.len(),
        invites: g.waiting.len(),
        waiting_names: g.waiting.iter().map(|s| streamer::alias_name(&s.owner.name)).collect(),
    }
}

/// "{name} wants to share with you" for a waiting invite.
pub fn invite_line(s: &EnvShare) -> Msg {
    Msg::with("env.hub.row.wants", &[("name", s.owner.name.clone())])
}

pub fn role_in(s: &EnvShare, id: &str) -> Role {
    role_of(s, id)
}

/// "Open" on an invite: the invite's accept happens in the link step; this is the whole share pulled and the folders that fit.
pub fn open_invite(sync: &Arc<EnvSync>, id: &str) -> crate::actions::Accepted {
    sync.accept_invite(id)
}
