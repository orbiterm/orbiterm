//! Sharing with people: making a share, its members, invites, its log.
use super::*;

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

impl EnvSync {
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
