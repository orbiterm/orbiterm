//! The minute's beat: what it sends, what comes back, and the token counts.
use super::*;

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct BeatReply {
    pub(super) hacker_name: Option<String>,
    pub(super) tag: Option<i64>,
    pub(super) online: Option<i64>,
    pub(super) working: Option<i64>,
    pub(super) update: Option<Release>,
    pub(super) xp: Option<Xp>,
    pub(super) xp_paused: bool,
    pub(super) orb: Option<Orb>,
}

impl Cloud {
    pub(super) fn beat(&self) {
        let c = &self.0.client;
        c.keep_token();
        self.look_beside();
        if c.beside() {
            return self.beat_beside();
        }
        let known = c.has_token() || takeover::run(c);
        let Some(token) = c.token() else {
            return if known { self.identify() } else { self.update(|s| s.link = Link::Unreachable) };
        };
        match c.request_quiet("POST", "v1/heartbeat", Some(&self.beat_body()), Some(&token)).and_then(|r| decode::<BeatReply>(r.json)) {
            Ok(r) => self.take_beat(&token, r),
            Err(e) => self.refused(&token, e),
        }
    }

    pub(super) fn beat_body(&self) -> Value {
        let h = &self.0.host;
        let mut m = self.about_body();
        m["active"] = json!(activity::active(platform::idle_seconds()));
        m["tz"] = json!(chrono::Local::now().offset().local_minus_utc() / 60);
        if let Some(t) = h.theme().filter(|t| (1..=40).contains(&t.len()) && t.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')) {
            m["theme"] = json!(t);
        }
        if let Some(l) = h.layout() {
            m["layout"] = l;
        }
        // -1: she is off, else her Mischief level; a profile shows it.
        m["mascot"] = json!(h.mascot().filter(|x| (0..=3).contains(x)).unwrap_or(-1));
        m["tools"] = json!(activity::tools());
        m
    }

    /// The API didn't take the call of `token`.
    pub(super) fn refused(&self, token: &str, e: ApiError) {
        if e.status == 401 && e.code == "unauthorized" {
            // Signed out from another computer, or by the old app: its token then, else start over.
            // One that came from the old app's file is still there.
            let theirs = takeover::old_token(&self.0.client.api_name()).is_ok_and(|t| t.as_deref() == Some(token));
            self.0.client.drop_token(token, !theirs);
            if self.take_old_token(Some(token)) {
                return self.kick();
            }
            if self.0.client.beside() {
                return self.update(|s| s.registered = Some(false));
            }
            return self.identify();
        }
        if e.status == 403 && e.code == "account_suspended" {
            // A suspended account may still take an update.
            let offer = e.body.get("update").filter(|u| u.is_object()).and_then(|u| decode::<Release>(u.clone()).ok());
            self.update(|s| {
                s.link = Link::Suspended;
                s.registered = Some(true);
                s.suspension = Some(e.body);
            });
            if let Some(rel) = offer.filter(|_| !cfg!(windows)) {
                self.offer(rel);
            }
            return;
        }
        self.update(|s| s.link = Link::Unreachable);
    }

    pub(super) fn take_beat(&self, token: &str, r: BeatReply) {
        // No name (nor tag) yet: a token from `begin`, before signing in or picking one.
        let (mut name, mut tag, mut name_error) = (r.hacker_name.clone(), r.tag, None);
        if let Some(wanted) = prefs::string("pendingHackerName") {
            let sent = self.send_name(&wanted, token);
            // Another name chosen meanwhile stays, for the next beat.
            if !matches!(sent, Sent::Later) && prefs::string("pendingHackerName").as_deref() == Some(&wanted) {
                prefs::remove("pendingHackerName");
            }
            match sent {
                Sent::Saved(n, t) => (name, tag) = (n, t),
                Sent::Refused(code) => name_error = Some(code),
                Sent::Later => {
                    name = Some(wanted);
                    tag = self.0.state.lock().tag.or(tag);
                }
            }
        }
        // Another account came to this computer while the beat was on its way (signed in, out): the next one speaks for it.
        if self.0.client.token().as_deref() != Some(token) {
            return self.kick();
        }
        let orb = r.orb.map(|o| {
            let mut kept = self.0.orb.lock();
            kept.set(&o, true);
            kept.get().cloned()
        });
        self.update(|s| {
            s.link = Link::Online;
            s.registered = Some(true);
            s.suspension = None;
            s.hacker_name = name;
            s.tag = tag;
            if name_error.is_some() {
                s.name_error = name_error;
            }
            s.online = r.online;
            s.working = r.working;
            if r.xp.is_some() {
                s.xp = r.xp;
            }
            s.xp_paused = r.xp_paused;
            if let Some(o) = orb {
                s.orb = o;
            }
        });
        // Without a name the API takes no usage yet: it waits here for the account it signs in to.
        if r.hacker_name.is_some() {
            self.send_usage(token);
        }
        // The Mac's offers; Windows has its own feed (`look`).
        if !cfg!(windows) {
            match r.update {
                Some(u) => self.offer(u),
                None => self.no_offer(),
            }
        }
    }

    /// A switch kept with your XP was saved (`show`, `board`): here now, not at the next heartbeat.
    pub fn change_xp(&self, change: impl FnOnce(&mut Xp)) {
        self.update(|s| _ = s.xp.as_mut().map(change));
    }

    /// Your ORB, the live copy of it.
    pub fn orb(&self) -> Option<Orb> {
        self.0.orb.lock().get().cloned()
    }

    /// The answer of a fire or a cancel carries your ORB too.
    pub fn take_orb(&self, o: &Orb) {
        let now = {
            let mut kept = self.0.orb.lock();
            kept.set(o, false);
            kept.get().cloned()
        };
        self.update(|s| s.orb = now);
    }

    /// Takes a live event into the state. On the line's own thread: what calls the API goes to another.
    pub(super) fn on_live(&self, ev: &Value) {
        match ev.get("type").and_then(Value::as_str) {
            Some("xp") => {
                if let Some(x) = ev.get("xp").and_then(|x| decode::<Xp>(x.clone()).ok()) {
                    self.update(|s| s.xp = Some(x));
                }
            }
            Some("orb" | "orb_settings") => {
                let (reload, now) = {
                    let mut o = self.0.orb.lock();
                    (o.event(ev), o.get().cloned())
                };
                self.update(|s| s.orb = now);
                if reload {
                    let me = self.clone();
                    spawn("orbiterm-orb", move || {
                        if let Ok(orbs::OrbMe { orb: Some(o), .. }) = orbs::orb_me(&me.0.client) {
                            me.take_orb(&o);
                        }
                    });
                }
            }
            // Signed in, joined with another account, renamed: who this is comes with the heartbeat.
            Some("account") => {
                *self.0.beside_read.lock() = None;
                self.kick();
            }
            Some("hello") if !self.0.client.beside() => {
                let me = self.clone();
                spawn("orbiterm-hello", move || {
                    let caps = me.0.host.caps();
                    if !caps.is_empty()
                        && let Err(e) = social::announce_caps(&me.0.client, &caps) {
                            tracing::debug!("live: cannot say what this app shows: {e}");
                        }
                    unseal::run(&me.0.client);
                });
            }
            _ => {}
        }
    }

    /// Whether the user shares token counts (`shareTokens`, on by default).
    pub fn share_tokens() -> bool {
        prefs::bool("shareTokens", true) && takeover::settings_known()
    }

    /// Back on after being off, only the days after today go out from now on: today, the days it was off and any day not
    /// sent before stay on this computer, since it was off on all or part of them.
    pub fn set_share_tokens(&self, on: bool) {
        if on && !Self::share_tokens() {
            let from = (chrono::Local::now().date_naive() + chrono::Days::new(1)).format("%Y-%m-%d").to_string();
            if prefs::string("shareTokensFrom").is_none_or(|was| from > was) {
                prefs::set("shareTokensFrom", from);
            }
        }
        prefs::set("shareTokens", on);
        self.update(|s| s.share_tokens = on);
    }

    /// The usage that changed, at most every five minutes, a few hundred rows a call. On its own thread: the first read of
    /// every transcript takes minutes, and the beat must stay free meanwhile.
    pub(super) fn send_usage(&self, token: &str) {
        if !Self::share_tokens() || self.0.usage_at.lock().is_some_and(|t| t.elapsed() < USAGE_EVERY) || self.0.sending_usage.swap(true, Ordering::AcqRel) {
            return;
        }
        *self.0.usage_at.lock() = Some(Instant::now());
        let (me, token) = (self.clone(), token.to_owned());
        let started = spawn("orbiterm-usage", move || {
            // Free again however the pass ends.
            struct Done(Cloud);
            impl Drop for Done {
                fn drop(&mut self) {
                    self.0.0.sending_usage.store(false, Ordering::Release);
                }
            }
            let me = Done(me);
            me.0.usage_pass(&token);
        });
        if !started {
            self.0.sending_usage.store(false, Ordering::Release);
        }
    }

    pub(super) fn usage_pass(&self, token: &str) {
        for _ in 0..USAGE_BATCHES {
            let from = prefs::string("shareTokensFrom");
            let Some(b) = self.0.host.usage_batch(from.as_deref()) else { return };
            // Asked again right before each call: making a batch takes a while, and the switch may have been turned off
            // meanwhile (or off and on again, which moves the first day), or the account changed.
            let c = &self.0.client;
            if !Self::share_tokens() || prefs::string("shareTokensFrom") != from || c.beside() || c.token().as_deref() != Some(token) {
                return;
            }
            match c.request("POST", "v1/usage", Some(&json!({ "source": b.source, "days": b.days })), Some(token)) {
                Ok(r) => {
                    if let Some(n) = r.json.get("rejected").and_then(Value::as_array).map(Vec::len).filter(|n| *n > 0) {
                        tracing::warn!("usage: the API left out {n} rows of {}", b.days.len());
                    }
                    self.0.host.usage_sent(&b);
                }
                // A call it refuses whole isn't made again (it never would take it), or it would hold up the rest forever.
                Err(e) if e.status == 400 => self.0.host.usage_sent(&b),
                Err(_) => return,
            }
        }
    }
}
