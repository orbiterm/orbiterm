//! Talking to the server: who this is, the shares it lists, and what it says while the app runs.
use super::*;

pub(crate) struct CallResult {
    pub json: Value,
    pub error: Option<String>,
}

impl EnvSync {
    /// The key behind the hashes in the state file: random, in a file of this app's own (no keychain).
    pub(crate) fn hasher(&self) -> &Hasher {
        self.hasher.get_or_init(|| {
            let dir = orbiterm_base::paths::data().join("Keys");
            orbiterm_base::paths::make_private(&dir);
            let file = dir.join(format!("env-sync-salt-{}", self.host));
            let read = || std::fs::read(&file).ok().and_then(|d| <[u8; 32]>::try_from(d).ok());
            if let Some(k) = read() {
                return Hasher::new(k);
            }
            let mut fresh = [0u8; 32];
            fresh[..16].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
            fresh[16..].copy_from_slice(uuid::Uuid::new_v4().as_bytes());
            // Written whole beside it, then given the name only while nothing has it: two copies of the app starting at once keep
            // one key, not two. A file that is no key (cut short by a crash) is replaced: kept, every start would make another key
            // and take every synced value for a changed one.
            let part = dir.join(format!("env-sync-salt-{}.{}", self.host, uuid::Uuid::new_v4().simple()));
            let made = orbiterm_base::paths::write_private(&part, &fresh).and_then(|()| {
                if file.exists() { std::fs::rename(&part, &file) } else { std::fs::hard_link(&part, &file).or_else(|_| if file.exists() { Ok(()) } else { std::fs::rename(&part, &file) }) }
            });
            if let Err(e) = made {
                tracing::error!("cannot keep the env sync key: {e}");
            }
            let _ = std::fs::remove_file(&part);
            Hasher::new(read().unwrap_or(fresh))
        })
    }

    pub fn hash_of(&self, value: &str) -> String {
        self.hasher().hash(value)
    }

    /// One call to the API: the body as JSON, the answer's JSON and, when it failed, the error's code. Sets whether we are online.
    pub(crate) fn call(&self, method: &str, path: &str, body: Option<Value>) -> CallResult {
        let r: ApiReply = self.client.request(method, path, body.as_ref());
        if r.status == 0 {
            self.set_online(false);
            return CallResult { json: json!({}), error: Some("offline".into()) };
        }
        let obj = if r.json.is_object() { r.json } else { json!({}) };
        let error = obj.get("error").and_then(Value::as_str).map(str::to_owned).or_else(|| (r.status >= 400).then(|| format!("http_{}", r.status)));
        match error {
            Some(e) => {
                self.set_online(e != "offline");
                let e = if r.status == 429 || e == "Too Many Requests" { "rate_limited".to_owned() } else { e };
                CallResult { json: obj, error: Some(e) }
            }
            None => {
                self.set_online(true);
                CallResult { json: obj, error: None }
            }
        }
    }

    pub(super) fn set_online(&self, v: bool) {
        let changed = {
            let mut st = self.st.lock();
            let c = st.online != v;
            if c {
                st.online = v;
                st.bump();
            }
            c
        };
        if changed {
            self.notify();
        }
    }

    /// An API error code as words (the code never reaches the screen).
    pub(crate) fn error_message(e: &str) -> Msg {
        const KNOWN: [&str; 22] = [
            "offline", "not_friends", "too_many_members", "too_many_files", "too_many_vars", "too_big", "too_many_shares", "file_exists",
            "already_member", "owner_cannot_leave", "not_owner", "not_shared_file", "bad_change", "self", "members_required", "rate_limited",
            "bad_name", "bad_path", "duplicate", "not_allowed", "not_member", "owner",
        ];
        if e == "sign_in" {
            return Msg::new("env.share.signIn");
        }
        if KNOWN.contains(&e) { Msg::new(&format!("env.share.err.{e}")) } else { Msg::new("env.share.err.failed") }
    }

    pub(crate) fn fail(self: &Arc<Self>, id: &str, code: &str) {
        self.say_error(id, Self::error_message(code));
    }

    /// A message for a share's env view. It goes away after a while, and after a clean pass.
    pub(crate) fn say_error(self: &Arc<Self>, id: &str, m: Msg) {
        self.with_bump(|st| st.set_error(id, m));
        self.expire_errors();
    }

    pub(super) fn expire_errors(self: &Arc<Self>) {
        let key = (self.me, "errors");
        if self.clock.waits(key) || self.st.lock().error_text.is_empty() {
            return;
        }
        self.after(key, Duration::from_secs(12), |s| {
            s.with_bump(|st| {
                let old: Vec<String> = st.error_at.iter().filter(|(_, t)| t.elapsed() >= Duration::from_secs(10)).map(|(k, _)| k.clone()).collect();
                for id in old {
                    st.clear_error(&id);
                }
            });
            s.expire_errors();
        });
    }

    /// Who this account is (its id names the state file) and its friends; whether it is signed in with GitHub or e-mail.
    pub(crate) fn identify(self: &Arc<Self>) -> bool {
        let r = self.call("GET", "v1/social", None);
        let me = r.error.is_none().then(|| r.json.pointer("/me/id").and_then(Value::as_str).map(str::to_owned)).flatten();
        let Some(me) = me else { return false };
        let friends: Vec<EnvPerson> = r
            .json
            .get("friends")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|f| {
                        let id = f.get("id")?.as_str()?.to_owned();
                        let nick = f.get("nick").and_then(Value::as_str).filter(|s| !s.is_empty());
                        let name = nick.or_else(|| f.get("name").and_then(Value::as_str))?.to_owned();
                        Some(EnvPerson { id, name, tag: f.get("tag").and_then(Value::as_i64), avatar: f.get("avatar").and_then(Value::as_str).map(str::to_owned) })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let a = self.call("GET", "v1/account", None);
        self.look_around();
        let new = self.st.lock().account_id.as_deref() != Some(me.as_str());
        // Read before the lock; what waits to be written of this very account goes first.
        let store = if new {
            self.save_now();
            // Not read: nothing is synced now (an empty state would be saved over it), and it is tried again at the next refresh.
            let Some(store) = self.read_store(&me) else { return false };
            Some(store)
        } else {
            None
        };
        let want_avatar = {
            let mut st = self.st.lock();
            st.friends = friends;
            if a.error.is_none() {
                st.signed_in = a.json.get("signedIn").and_then(Value::as_bool);
            }
            // The account and its state change together: a state saved in between would go into the other account's file.
            if let Some(store) = store.filter(|_| st.account_id.as_deref() != Some(me.as_str())) {
                st.account_id = Some(me.clone());
                st.store = store;
                st.epoch += 1;
                st.shares.clear();
                st.list_rev += 1;
                st.remote.clear();
                st.complete.clear();
                st.full_next.clear();
                st.last_full.clear();
                st.actions.clear();
                st.waiting.clear();
                st.held.clear();
                st.locked_files.clear();
                st.editing_new.clear();
                st.ending_by_me.clear();
                st.pending_initial.clear();
                st.sigs.clear();
                st.error_text.clear();
                st.error_at.clear();
                st.applied = None;
            }
            let want = st.my_avatar_for.as_deref() != Some(me.as_str());
            if want {
                st.my_avatar_for = Some(me.clone());
                st.my_avatar = None;
            }
            st.bump();
            want
        };
        self.notify();
        if want_avatar && !self.work("env-avatar", move |s| s.load_my_avatar(&me)) {
            self.st.lock().my_avatar_for = None;
        }
        true
    }

    /// Once per account; a failed fetch is tried again on the next identify.
    pub(super) fn load_my_avatar(&self, me: &str) {
        let r = self.call("GET", "v1/social/profile/me", None);
        if r.error.is_some() {
            let mut st = self.st.lock();
            if st.my_avatar_for.as_deref() == Some(me) {
                st.my_avatar_for = None;
            }
            return;
        }
        self.with_bump(|st| {
            if st.account_id.as_deref() == Some(me) {
                st.my_avatar = r.json.get("avatar").and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
            }
        });
    }

    pub fn refresh_all(self: &Arc<Self>) {
        {
            let mut st = self.st.lock();
            if st.loading {
                return;
            }
            st.loading = true;
            st.waiting.clear();
        }
        let started = self.work("env-refresh", |s| {
            if s.identify() {
                s.load_shares();
                s.auto_link_all();
                let ids: Vec<String> = s.st.lock().store.shares.keys().cloned().collect();
                for id in ids {
                    s.sync(&id);
                }
            }
            s.st.lock().loading = false;
            s.look_in(Duration::ZERO);
        });
        if !started {
            self.st.lock().loading = false;
        }
    }

    pub(crate) fn load_shares(self: &Arc<Self>) {
        for _ in 0..4 {
            let (rev, epoch) = {
                let st = self.st.lock();
                (st.list_rev, st.epoch)
            };
            let r = self.call("GET", "v1/env/shares", None);
            let Some(list) = r.json.get("shares").and_then(Value::as_array).filter(|_| r.error.is_none()) else { return };
            let ids: HashSet<&str> = list.iter().filter_map(|s| s.get("id").and_then(Value::as_str)).collect();
            let gone: Vec<(String, String)> = {
                let mut st = self.st.lock();
                if st.epoch != epoch {
                    return;
                }
                // A share made, ended or answered while the list was on its way: the list may not know it, and a new share's state
                // would go as "over". Asked again.
                if st.list_rev != rev {
                    continue;
                }
                let previous = std::mem::take(&mut st.shares);
                // A share that fails to decode keeps what this Mac knew of it (if anything): only the server's list says a share is over.
                st.shares = list
                    .iter()
                    .filter_map(|raw| match serde_json::from_value::<EnvShare>(raw.clone()) {
                        Ok(s) => Some(s),
                        Err(_) => raw.get("id").and_then(Value::as_str).and_then(|id| previous.iter().find(|p| p.id == id).cloned()),
                    })
                    .collect();
                // A share this account is no longer in (removed or stopped while this computer was off): its state goes.
                st.store
                    .shares
                    .keys()
                    .filter(|id| !ids.contains(id.as_str()))
                    .map(|id| (id.clone(), previous.iter().find(|p| &p.id == id).map(|p| p.title.clone()).unwrap_or_default()))
                    .collect()
            };
            for (id, title) in gone {
                let silent = title.is_empty() || self.st.lock().ending_by_me.contains(&id);
                self.end_share(&id, if silent { None } else { Some(Msg::with("env.share.ended.removed", &[("title", streamer::shown(&title))])) });
            }
            self.bump();
            return;
        }
    }

    /// A live event from the API's line (the app's social socket passes each message here). None of them carries a value or a
    /// variable's name. Never blocks.
    pub fn handle_live(self: &Arc<Self>, json: &str) {
        let Ok(o) = serde_json::from_str::<Value>(json) else { return };
        let Some(kind) = o.get("type").and_then(Value::as_str) else { return };
        let id = o.get("id").and_then(Value::as_str).map(str::to_owned);
        match kind {
            "hello" => self.refresh_all(),
            "env.changed" => {
                let (Some(id), Some(seq)) = (id, o.get("seq").and_then(Value::as_i64)) else { return };
                let go = self.st.lock().store.shares.get(&id).is_some_and(|st| seq > st.cursor);
                if go {
                    self.sync(&id);
                }
            }
            "env.members" => {
                let Some(id) = id else { return };
                let Some(m) = o.get("members").and_then(|m| serde_json::from_value::<Vec<EnvMember>>(m.clone()).ok()) else { return };
                self.with_bump(|st| {
                    if let Some(s) = st.shares.iter_mut().find(|s| s.id == id) {
                        s.members = m;
                        st.list_changed();
                    }
                });
            }
            "env.invite" | "env.added" => {
                if let Some(s) = o.get("share").and_then(|s| serde_json::from_value::<EnvShare>(s.clone()).ok()) {
                    self.with_bump(|st| {
                        st.upsert(s);
                        st.list_changed();
                    });
                }
                if kind == "env.added" {
                    self.work("env-link", |s| s.auto_link_all());
                }
            }
            "env.invite_gone" => {
                if let Some(id) = id {
                    self.with_bump(|st| {
                        st.shares.retain(|s| s.id != id);
                        st.list_changed();
                    });
                }
            }
            "env.removed" | "env.unshared" => {
                let Some(id) = id else { return };
                // After this Mac's own leave or removal the share is already gone here: nothing to say.
                let (known, mine, share) = {
                    let st = self.st.lock();
                    (st.store.shares.contains_key(&id) || st.share(&id).is_some(), st.ending_by_me.contains(&id), st.share(&id).cloned())
                };
                if !known {
                    return;
                }
                if mine {
                    self.end_share(&id, None);
                    return;
                }
                let title = share.as_ref().map(|s| s.title.clone()).unwrap_or_default();
                let text = if kind == "env.removed" {
                    Msg::with("env.share.ended.removed", &[("title", streamer::shown(&title))])
                } else {
                    Msg::with("env.share.ended.unshared", &[("name", share.map(|s| s.owner.name).unwrap_or_default()), ("title", streamer::shown(&title))])
                };
                self.end_share(&id, Some(text));
            }
            _ => {}
        }
    }

    /// The share is over for this account: its state and links are dropped, watching stops, no file is touched.
    pub(crate) fn end_share(self: &Arc<Self>, id: &str, text: Option<Msg>) {
        {
            let mut st = self.st.lock();
            let had = st.store.shares.contains_key(id) || st.share(id).is_some_and(|s| !s.is_pending());
            let roots: Vec<String> = st.store.shares.get(id).map(|s| s.links.iter().map(|l| l.root.clone()).collect()).unwrap_or_default();
            st.store.shares.remove(id);
            st.remote.remove(id);
            st.complete.remove(id);
            st.shares.retain(|s| s.id != id);
            st.list_changed();
            // Everything this Mac kept about the share and its folders goes with it.
            let mine = format!("{id}{SEP}");
            st.pending_initial.retain(|k, _| !k.starts_with(&mine));
            st.held.retain(|k, _| !k.starts_with(&mine));
            st.waiting.retain(|k| !k.starts_with(&mine));
            st.locked_files.retain(|k| !k.starts_with(&mine));
            st.editing_new.retain(|k| !k.starts_with(&mine));
            st.ending_by_me.remove(id);
            for r in &roots {
                let p = format!("{r}{SEP}");
                st.sigs.retain(|k, _| !k.starts_with(&p));
                st.offer_keys.remove(r);
                if st.applied.as_ref().is_some_and(|a| a.root == *r) {
                    st.applied = None;
                }
            }
            st.clear_error(id);
            st.full_next.remove(id);
            st.again.remove(id);
            st.actions.remove(id);
            st.last_full.remove(id);
            st.known = None;
            self.persist(&st);
            if had
                && let Some(t) = text {
                    st.ended = Some(t);
                }
            st.bump();
        }
        self.notify();
        self.look_in(NOTICE);
    }
}
