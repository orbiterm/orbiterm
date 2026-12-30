//! The app's updates: looking, downloading, and putting the new version in place.
use super::*;

/// The first look for a new build after the launch, and the ones after it.
pub(super) const LOOK_FIRST: Duration = if cfg!(windows) { Duration::from_secs(10) } else { updates::WATCH_FIRST };

pub(super) const LOOK_EVERY: Duration = if cfg!(windows) { updates::FEED_EVERY } else { updates::WATCH_EVERY };

/// A build that couldn't be taken in: how often, when, and whether the same one may come through later.
pub(super) struct Failed {
    pub(super) build: i64,
    pub(super) count: usize,
    pub(super) at: Since,
    pub(super) may_pass: bool,
}

impl Failed {
    /// Tried again after a minute, 5, 15, 30 when the network or the disk failed; a build that isn't right only when it is
    /// forced, every half hour (it may have been published again).
    pub(super) fn due(&self, forced: bool) -> bool {
        let last = updates::RETRY_STEPS[updates::RETRY_STEPS.len() - 1];
        let wait = if self.may_pass { *updates::RETRY_STEPS.get(self.count - 1).unwrap_or(&last) } else { last };
        (self.may_pass || forced) && self.at.elapsed() >= wait
    }
}

#[derive(Default)]
pub(super) struct Updater {
    pub(super) staged: Option<Staged>,
    /// The forced build on offer and since when, and the one the user was warned of.
    pub(super) forced: Option<(i64, Since)>,
    pub(super) warned: Option<(i64, Since)>,
    pub(super) failed: Option<Failed>,
    pub(super) downloading: bool,
    /// The user asked for it while it wasn't here yet.
    pub(super) restart_when_ready: bool,
    /// The app is on its way out for a build.
    pub(super) quitting: bool,
    /// The quit doesn't wait for anything: the user was warned and the hour is over.
    pub(super) overdue: bool,
    /// Handed to the swap or the installer.
    pub(super) applied: bool,
    #[cfg(windows)]
    pub(super) feed_read: Option<Since>,
}

impl Cloud {
    pub(super) fn updates_on(&self) -> bool {
        self.build() > 0 && self.0.host.takes_updates() && !self.0.client.beside()
    }

    /// A build an earlier run took in and never restarted into.
    pub(super) fn leftover(&self) {
        #[cfg(target_os = "macos")]
        if self.updates_on() {
            self.0.updater.lock().staged = updates::mac::leftover();
        }
    }

    /// The same as the switch of Settings, for this run only.
    pub fn update_at_once(&self) {
        self.0.at_once.store(true, Ordering::Relaxed);
        self.ask(|a| a.policy = true);
    }

    pub fn set_update_right_away(&self, on: bool) {
        prefs::set("updateRightAway", on);
        self.update(|s| s.update_right_away = on);
        self.ask(|a| a.policy = true);
    }

    /// The open look at the newest build: no key, no token, so an app whose key or heartbeat has died still finds it.
    #[cfg(not(windows))]
    pub(super) fn look(&self) {
        if !self.updates_on() {
            return;
        }
        match self.0.client.open_get("v1/releases/latest").and_then(decode::<Release>) {
            // One the heartbeat named already may be newer than what this address still answers.
            Ok(r) if self.0.state.lock().update.as_ref().is_none_or(|o| o.build <= r.build) => self.offer(r),
            Ok(_) => {}
            Err(e) => tracing::debug!("update: cannot look for a new build: {e}"),
        }
    }

    /// Windows: the API's word on the current release (its version, its feed, whether it is forced), and the feed itself,
    /// `latest.yml`, when that word names a newer version, when there is no word, and every half hour.
    #[cfg(windows)]
    pub(super) fn look(&self) {
        if !self.updates_on() {
            return;
        }
        let c = &self.0.client;
        let mine = c.about().app_version.clone();
        let word = updates::windows_release(c).ok().filter(updates::WindowsRelease::version_ok);
        let named = word.as_ref().filter(|w| updates::newer_version(&w.version, &mine));
        let forced = |version: &str| match &word {
            Some(w) => Some(w.force && w.version == version),
            // No word: what was known stays.
            None => self.0.state.lock().update.as_ref().filter(|o| o.version == version).and_then(|o| o.force),
        };
        let known = self.0.state.lock().update.clone();
        if let (Some(w), Some(o)) = (named, &known)
            && o.version == w.version {
                return self.offer(Release { force: Some(w.force), ..o.clone() });
            }
        if word.is_some() && named.is_none() && self.0.updater.lock().feed_read.is_some_and(|t| t.elapsed() < updates::WATCH_EVERY) {
            return;
        }
        let feeds = named.map(|w| w.feed.as_str()).filter(|f| updates::feed_allowed(f)).into_iter().chain([updates::OWN_FEED]);
        for feed in feeds {
            match updates::feed_latest(feed) {
                Ok(l) => {
                    self.0.updater.lock().feed_read = Some(Since::now());
                    if updates::newer_version(&l.version, &mine) && known.as_ref().is_none_or(|o| !updates::newer_version(&o.version, &l.version)) {
                        let force = forced(&l.version);
                        return self.offer(Release { build: updates::version_build(&l.version), version: l.version, url: feed.to_owned(), notes: l.notes, force, ..Release::default() });
                    }
                }
                Err(e) => tracing::debug!("update: {e}"),
            }
        }
    }

    /// A build on offer; one that isn't newer than this one is none.
    pub(super) fn offer(&self, rel: Release) {
        let newer = if cfg!(windows) { updates::newer_version(&rel.version, &self.0.client.about().app_version) } else { rel.build > i64::from(self.build()) };
        if !newer || !self.updates_on() {
            return;
        }
        let over = {
            let mut u = self.0.updater.lock();
            if !rel.is_forced() {
                u.forced = None;
            } else if u.forced.is_none_or(|(b, _)| b != rel.build) {
                u.forced = Some((rel.build, Since::now()));
            }
            // A warning is about one build: it goes when that one isn't forced any more or a newer one came.
            u.warned.take_if(|(b, _)| !rel.is_forced() || *b != rel.build).is_some()
        };
        let ready = self.0.updater.lock().staged.as_ref().is_some_and(|s| s.build == rel.build);
        self.update(|s| {
            s.update = Some(rel);
            s.update_ready = ready;
        });
        if over {
            let _ = self.0.events.try_send(CloudEvent::ForceOver);
        }
    }

    /// The API offers nothing (any more).
    pub(super) fn no_offer(&self) {
        let over = {
            let mut u = self.0.updater.lock();
            u.forced = None;
            u.warned.take().is_some()
        };
        self.update(|s| {
            s.update = None;
            s.update_ready = false;
            s.update_error = None;
        });
        if over {
            let _ = self.0.events.try_send(CloudEvent::ForceOver);
        }
    }

    /// Fetches, checks and unpacks the build on offer in the background: nothing changes yet.
    pub(super) fn prepare_update(&self) {
        let Some(rel) = self.0.state.lock().update.clone() else { return };
        if !self.updates_on() {
            return;
        }
        {
            let mut u = self.0.updater.lock();
            let here = u.staged.as_ref().is_some_and(|s| s.build == rel.build);
            let not_now = u.failed.as_ref().is_some_and(|f| f.build == rel.build && !f.due(rel.is_forced()));
            if u.downloading || u.quitting || here || not_now {
                return;
            }
            u.downloading = true;
            // An older one waiting makes room for it: a quit in the middle must not put a half-copied one in place.
            u.staged = None;
        }
        let me = self.clone();
        if !spawn("orbiterm-update", move || me.download(&rel)) {
            self.0.updater.lock().downloading = false;
        }
    }

    pub(super) fn download(&self, rel: &Release) {
        let result = self.fetch(rel);
        let now = {
            let mut u = self.0.updater.lock();
            u.downloading = false;
            match &result {
                Ok(s) => {
                    u.staged = Some(s.clone());
                    u.failed = None;
                    std::mem::take(&mut u.restart_when_ready)
                }
                Err(f) => {
                    let count = u.failed.as_ref().filter(|x| x.build == rel.build).map_or(1, |x| x.count + 1);
                    u.failed = Some(Failed { build: rel.build, count, at: Since::now(), may_pass: f.may_pass() });
                    u.restart_when_ready = false;
                    false
                }
            }
        };
        if let Err(f) = &result {
            tracing::warn!("update: build {} couldn't be taken in: {f}", rel.version);
        }
        self.update(|s| {
            s.update_progress = None;
            s.update_ready = result.is_ok() && s.update.as_ref().is_some_and(|u| u.build == rel.build);
            match &result {
                Ok(_) => s.update_error = None,
                Err(f) => {
                    s.updating = None;
                    s.update_error = Some(f.code().to_owned());
                }
            }
        });
        if let Ok(s) = result {
            if now {
                return self.install(&s, false);
            }
            let _ = self.0.events.try_send(CloudEvent::UpdateReady { version: s.version, forced: rel.is_forced() });
            self.ask(|a| a.policy = true);
        }
    }

    pub(super) fn fetch(&self, rel: &Release) -> Result<Staged, updates::Failure> {
        let mut progress = |f: f64| self.update(|s| s.update_progress = Some(f));
        #[cfg(windows)]
        {
            let latest = updates::feed_latest(&rel.url).map_err(|e| updates::Failure::Other(e.to_string()))?;
            if latest.version != rel.version {
                // A newer one went out meanwhile: the next look offers it.
                return Err(updates::Failure::Other("the feed holds another version".into()));
            }
            updates::prepare(&self.0.client, rel, Some((&rel.url, &latest)), &mut progress)
        }
        #[cfg(not(windows))]
        {
            updates::prepare(&self.0.client, rel, None, &mut progress)
        }
    }

    /// Whether the restart that is under way was announced and its hour is over: the quit then asks about nothing.
    pub fn overdue_forced_update(&self) -> bool {
        let u = self.0.updater.lock();
        u.quitting && u.overdue
    }

    /// A build that is in place goes in when it interrupts nothing: the user has been away 10 minutes (or wants updates right
    /// away) and the app may restart. A forced one doesn't wait for that when no session is open, and goes in an hour after
    /// it came whatever runs, never sooner than 5 minutes after the user was told when.
    pub(super) fn restart_policy(&self) {
        let (offer, right_away) = {
            let s = self.0.state.lock();
            (s.update.clone(), s.update_right_away || self.0.at_once.load(Ordering::Relaxed))
        };
        let staged = {
            let u = self.0.updater.lock();
            u.staged.clone().filter(|_| !u.quitting && !u.downloading)
        };
        let (Some(offer), Some(staged)) = (offer, staged) else { return };
        if staged.build != offer.build || !self.updates_on() {
            return;
        }
        let h = &self.0.host;
        let quiet = right_away || platform::idle_seconds() >= updates::AWAY_BEFORE_INSTALL;
        if h.can_restart() && (quiet || (offer.is_forced() && !h.has_live_sessions())) {
            return self.install(&staged, false);
        }
        if !offer.is_forced() {
            return;
        }
        let (warn, over) = {
            let mut u = self.0.updater.lock();
            let Some(waited) = u.forced.filter(|(b, _)| *b == offer.build).map(|(_, at)| at.elapsed()) else { return };
            let warn = u.warned.is_none() && waited + updates::FORCE_WARN >= updates::FORCE_AFTER;
            if warn {
                u.warned = Some((offer.build, Since::now()));
            }
            let left = updates::FORCE_AFTER.saturating_sub(waited).max(updates::FORCE_WARN);
            (warn.then(|| now_ms() + left.as_millis() as f64), waited >= updates::FORCE_AFTER && u.warned.is_some_and(|(_, at)| at.elapsed() >= updates::FORCE_WARN))
        };
        if let Some(at_ms) = warn {
            let _ = self.0.events.try_send(CloudEvent::ForceWarning { version: offer.version, at_ms });
        }
        if over {
            self.install(&staged, true);
        }
    }

    /// "Update now": at once, downloading first if it isn't here yet.
    pub fn install_update(&self) {
        let Some(offer) = self.0.state.lock().update.clone() else { return };
        let ready = {
            let mut u = self.0.updater.lock();
            if u.quitting {
                return;
            }
            let ready = u.staged.clone().filter(|s| s.build == offer.build);
            if ready.is_none() {
                u.restart_when_ready = true;
                u.failed = None;
            }
            ready
        };
        self.update(|s| {
            s.update_error = None;
            if ready.is_none() {
                s.updating = Some(Updating::Downloading(offer.version));
            }
        });
        let me = self.clone();
        match ready {
            // The app's quit may wait for the UI, whose thread this may be.
            Some(staged) => _ = spawn("orbiterm-update", move || me.install(&staged, false)),
            None => self.prepare_update(),
        }
    }

    pub(super) fn install(&self, staged: &Staged, overdue: bool) {
        {
            let mut u = self.0.updater.lock();
            if u.quitting {
                return;
            }
            u.quitting = true;
            u.overdue = overdue;
            u.restart_when_ready = false;
        }
        self.update(|s| s.updating = Some(Updating::Restarting(staged.version.clone())));
        if !self.0.host.quit_for_update() {
            self.quit_cancelled();
        }
    }

    /// The quit for an update was called off (the user answered Cancel to what it would stop): this build stays for now.
    pub fn quit_cancelled(&self) {
        {
            let mut u = self.0.updater.lock();
            u.quitting = false;
            u.overdue = false;
        }
        self.update(|s| s.updating = None);
    }

    /// The app's last step, whatever it quits for: a build that is in place takes over once this process is gone, and starts
    /// when the quit was for it. After this the app must end.
    pub fn install_on_quit(&self) {
        let (staged, relaunch) = {
            let mut u = self.0.updater.lock();
            if std::mem::replace(&mut u.applied, true) {
                return;
            }
            (u.staged.clone(), u.quitting)
        };
        if let Some(s) = staged
            && let Err(e) = updates::apply(&s, relaunch) {
                tracing::warn!("update: cannot put build {} in place: {e}", s.version);
            }
    }
}
