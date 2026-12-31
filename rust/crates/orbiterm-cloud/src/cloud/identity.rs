//! The account: made, named, signed out of, deleted, and the old app's account beside it.
use super::*;

/// How choosing a name (or `begin`) went.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Done,
    /// The API can't be reached: the name shows at once and goes with the next heartbeat.
    Queued,
    /// An `errors.` code.
    Failed(String),
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Identity {
    pub(super) known: bool,
    pub(super) hacker_name: Option<String>,
    pub(super) tag: Option<i64>,
    pub(super) token: Option<String>,
}

pub(super) enum Sent {
    Saved(Option<String>, Option<i64>),
    Refused(String),
    Later,
}

impl Cloud {
    pub(super) fn device_hash() -> String {
        let mut id = crate::platform::machine_id();
        if id.is_empty() {
            id = prefs::string("fallbackDeviceID").unwrap_or_else(|| {
                let id = uuid::Uuid::new_v4().to_string().to_uppercase();
                prefs::set("fallbackDeviceID", id.clone());
                id
            });
        }
        crate::client::sha256_hex(format!("atalay-terminal/device/v1:{id}").as_bytes())
    }

    /// The app and the system, as every identity call and heartbeat says them. `build` is the Mac releases' number: Windows
    /// has none, and the API takes one from there for a program that isn't the app.
    pub(super) fn about_body(&self) -> Value {
        let a = self.0.client.about();
        let mut m = json!({ "appVersion": a.app_version });
        if !cfg!(windows) {
            m["build"] = json!(a.build);
        }
        m["osVersion"] = json!(a.os_version);
        m
    }

    pub(super) fn refused_beside(&self) -> ApiResult<()> {
        if self.0.client.beside() { Err(ApiError::new("old_app_running")) } else { Ok(()) }
    }

    /// The welcome screen's name for a guest, or the name of a new account after `begin`. Blocks.
    pub fn register(&self, name: &str) -> Outcome {
        let o = self.register_once(Some(name.trim()));
        if o == Outcome::Done {
            // Online under it at once.
            self.kick();
        }
        o
    }

    /// The welcome screen's sign-in: it needs a token, so this computer gets one without a name. The account signed in to
    /// brings its name, XP and friends; a new one picks its name after (`register`). Blocks.
    pub fn begin(&self) -> Outcome {
        self.register_once(None)
    }

    /// One at a time: a second click, or a name typed while a `begin` is on its way, waits for it and then goes on its
    /// token, instead of making another device (which would take this computer's hash from the first).
    pub(super) fn register_once(&self, name: Option<&str>) -> Outcome {
        let _one = self.0.registering.lock();
        if self.0.client.has_token() {
            return name.map_or(Outcome::Done, |n| self.rename_now(n));
        }
        if let Err(e) = self.refused_beside() {
            return Outcome::Failed(e.code);
        }
        self.create(name)
    }

    pub(super) fn create(&self, name: Option<&str>) -> Outcome {
        let mut body = self.about_body();
        body["deviceHash"] = json!(Self::device_hash());
        if let Some(n) = name {
            body["hackerName"] = json!(n);
        }
        let mut tries = 0;
        let made: Identity = loop {
            tries += 1;
            match self.0.client.request("POST", "v1/devices", Some(&body), None).and_then(|r| decode(r.json)) {
                Ok(i) => break i,
                // Another copy of the app registering this computer at the same moment: once more (the API frees the hash).
                Err(e) if e.code == "device_exists" && tries == 1 => {}
                // Still taken: the name waits here and goes with the next heartbeat.
                Err(e) if e.code == "device_exists" => return name.map_or(Outcome::Failed(e.code), |n| self.keep_name(n)),
                Err(e) if e.is_offline() => {
                    self.update(|s| s.link = Link::Unreachable);
                    return name.map_or(Outcome::Failed(e.code), |n| self.keep_name(n));
                }
                Err(e) => return Outcome::Failed(e.code),
            }
        };
        let Some(token) = made.token.filter(|t| !t.is_empty()) else { return Outcome::Failed("bad_answer".into()) };
        self.0.client.set_token(Some(&token));
        if name.is_some() && prefs::string("pendingHackerName").as_deref() == name {
            prefs::remove("pendingHackerName");
        }
        self.update(|s| {
            s.link = Link::Online;
            s.registered = Some(true);
            s.hacker_name = made.hacker_name;
            s.tag = made.tag;
            s.name_error = None;
        });
        Outcome::Done
    }

    /// Changes the hacker name; one chosen while the API is out of reach shows at once and goes with the next heartbeat.
    /// Blocks.
    pub fn rename(&self, name: &str) -> Outcome {
        if self.0.client.has_token() { self.rename_now(name.trim()) } else { self.register(name) }
    }

    pub(super) fn rename_now(&self, name: &str) -> Outcome {
        let Some(token) = self.0.client.token() else { return self.keep_name(name) };
        if self.0.state.lock().link == Link::Unreachable {
            return self.keep_name(name);
        }
        match self.send_name(name, &token) {
            Sent::Saved(n, t) => {
                prefs::remove("pendingHackerName");
                self.update(|s| {
                    s.hacker_name = n;
                    s.tag = t;
                    s.name_error = None;
                });
                Outcome::Done
            }
            Sent::Refused(code) => Outcome::Failed(code),
            Sent::Later => self.keep_name(name),
        }
    }

    pub(super) fn send_name(&self, name: &str, token: &str) -> Sent {
        match self.0.client.request("PATCH", "v1/me", Some(&json!({ "hackerName": name })), Some(token)).and_then(|r| decode::<Identity>(r.json)) {
            Ok(i) => Sent::Saved(i.hacker_name.or_else(|| Some(name.to_owned())), i.tag),
            // Offline, signed out or too old a build: it goes later. Anything else is about the name.
            Err(e) if e.status == 0 || e.status >= 500 || matches!(e.status, 200..=299 | 401 | 426) => Sent::Later,
            Err(e) => Sent::Refused(e.code),
        }
    }

    pub(super) fn keep_name(&self, name: &str) -> Outcome {
        // The heartbeat that would send it is the other app's now.
        if self.0.client.beside() {
            return Outcome::Failed("offline".into());
        }
        prefs::set("pendingHackerName", name);
        self.update(|s| {
            s.hacker_name = Some(name.to_owned());
            s.name_error = None;
        });
        Outcome::Queued
    }

    /// Without a token (a first launch, a lost token): the API recognises no computer by its hash any more, so this says
    /// whether it answers; a name chosen offline registers now, else the user picks one.
    pub(super) fn identify(&self) {
        let mut body = self.about_body();
        body["deviceHash"] = json!(Self::device_hash());
        let found = self.0.client.request("POST", "v1/devices/identify", Some(&body), None).and_then(|r| decode::<Identity>(r.json));
        let Ok(found) = found else { return self.update(|s| s.link = Link::Unreachable) };
        let _one = self.0.registering.lock();
        if self.0.client.has_token() {
            // Registered from the welcome screen meanwhile.
            return self.kick();
        }
        if let (true, Some(t)) = (found.known, found.token.as_deref()) {
            self.0.client.set_token(Some(t));
            return self.kick();
        }
        let mut name_error = None;
        if let Some(name) = prefs::string("pendingHackerName") {
            prefs::remove("pendingHackerName");
            match self.create(Some(&name)) {
                Outcome::Done => return self.kick(),
                Outcome::Queued => return,
                Outcome::Failed(code) => name_error = Some(code),
            }
        }
        self.update(|s| {
            s.link = Link::Online;
            s.registered = Some(false);
            s.hacker_name = None;
            s.tag = None;
            if name_error.is_some() {
                s.name_error = name_error;
            }
        });
    }

    /// Settings → Account: this computer leaves the account and goes on as a guest, under the same name with a new tag; the
    /// account stays on the server, to sign in to again. The new token comes straight here, never to a page. Blocks.
    pub fn sign_out(&self) -> ApiResult<()> {
        self.refused_beside()?;
        let v = self.0.client.call("POST", "v1/account/signout", Some(&json!({})))?;
        let guest: Identity = decode(v)?;
        let Some(token) = guest.token.filter(|t| !t.is_empty()) else {
            // Signed out all the same: the heartbeat finds that out and starts over.
            self.kick();
            return Err(ApiError::new("bad_answer"));
        };
        self.0.client.set_token(Some(&token));
        *self.0.orb.lock() = OrbState::default();
        self.update(|s| {
            s.hacker_name = guest.hacker_name;
            s.tag = guest.tag;
            s.xp = None;
            s.orb = None;
            s.suspension = None;
        });
        self.kick();
        self.0.live.kick();
        Ok(())
    }

    /// Settings → Account: the account is deleted on the server (hidden at once, signed out on all its computers, erased
    /// after the days the API keeps it); this computer starts over with the welcome screen. `reason` (40 characters) and
    /// `text` (1000): why they're leaving, if they said. Blocks.
    pub fn delete_account(&self, reason: &str, text: &str) -> ApiResult<()> {
        self.refused_beside()?;
        let mut why = serde_json::Map::new();
        for (key, s, max) in [("reason", reason, 40), ("text", text, 1000)] {
            if !s.trim().is_empty() {
                why.insert(key.into(), json!(orbiterm_base::text::cut_utf16(s.trim(), max)));
            }
        }
        let why = Value::Object(why);
        self.0.client.call("DELETE", "v1/account", Some(&why).filter(|w| w.as_object().is_some_and(|o| !o.is_empty())))?;
        self.0.client.set_token(None);
        prefs::remove("pendingHackerName");
        *self.0.orb.lock() = OrbState::default();
        self.update(|s| {
            s.registered = Some(false);
            s.hacker_name = None;
            s.tag = None;
            s.name_error = None;
            s.xp = None;
            s.xp_paused = false;
            s.orb = None;
            s.suspension = None;
        });
        self.kick();
        Ok(())
    }

    /// The old app's token when it isn't `used` (one the API refused): it signed in or out meanwhile, and both apps go on
    /// under the same one.
    pub(super) fn take_old_token(&self, used: Option<&str>) -> bool {
        match takeover::old_token(&self.0.client.api_name()) {
            Ok(Some(t)) if Some(t.as_str()) != used => {
                self.0.client.set_token(Some(&t));
                true
            }
            _ => false,
        }
    }

    /// Whether the app this one replaces runs beside it. The API keeps one row per computer: what both would say of it (its
    /// version, whether it works, its usage, what it can show) only one may.
    pub(super) fn look_beside(&self) {
        let c = &self.0.client;
        let staging = c.base().as_str().trim_end_matches('/') != crate::client::PRODUCTION_API;
        let now = takeover::old_app_running(staging);
        let was = c.beside();
        if was == now {
            return;
        }
        c.set_beside(now);
        self.update(|s| s.beside = now);
        if now {
            *self.0.beside_read.lock() = None;
            self.no_offer();
        } else {
            // This app speaks for the computer from here on: a new line says again what it can show, and updates are its own.
            self.0.live.kick();
            self.ask(|a| a.look = true);
        }
    }

    /// Beside the old app: only who the account is and whether the API answers.
    pub(super) fn beat_beside(&self) {
        let c = &self.0.client;
        if !c.has_token() && !self.take_old_token(None) {
            return self.update(|s| s.registered = Some(false));
        }
        let offline = self.0.state.lock().link != Link::Online;
        if !offline && self.0.beside_read.lock().is_some_and(|t| t.elapsed() < BESIDE_EVERY) {
            return;
        }
        let Some(token) = c.token() else { return };
        let got = c.request_quiet("GET", "v1/account", None, Some(&token)).and_then(|r| decode::<account::AccountInfo>(r.json));
        match got {
            Ok(a) => {
                *self.0.beside_read.lock() = Some(Instant::now());
                self.update(|s| {
                    s.link = Link::Online;
                    s.registered = Some(true);
                    s.suspension = None;
                    s.hacker_name = a.name;
                    s.tag = a.tag;
                });
            }
            Err(e) => self.refused(&token, e),
        }
    }
}
