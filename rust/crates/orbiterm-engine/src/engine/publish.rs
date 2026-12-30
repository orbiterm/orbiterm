//! What goes out: the state, the events, the limits of the other AIs.
use super::*;

pub(crate) fn limits_accounts(accounts: &[crate::ClaudeAccountInfo]) -> limits::Accounts {
    limits::Accounts {
        root: paths::home().join(".claude-accounts"),
        default_id: accounts.iter().find(|a| a.dir.is_none()).map_or_else(|| "default".to_owned(), |a| a.id.clone()),
        dirs: accounts.iter().map(|a| (a.id.clone(), a.dir.clone().map_or_else(|| paths::claude().to_path_buf(), PathBuf::from))).collect(),
    }
}

impl State {
    pub(super) fn refresh_status_of(&mut self, ids: Vec<String>, read: impl Fn(&mut State, &mut crate::model::OtherAI)) {
        let ms = now_ms();
        for id in ids {
            self.with_other(&id, |st, o| {
                read(st, o);
                let shown = st.other_status(o, ms).0;
                if shown != o.shown {
                    o.shown = shown;
                    o.status_since = ms;
                    st.state_dirty = true;
                }
            });
        }
        self.publish_state();
    }

    pub(super) fn agy_changed(&mut self) {
        let ids: Vec<String> = self.live_others("Antigravity").into_iter().filter(|id| self.others.get(id).is_some_and(|o| !o.cwd.is_empty())).collect();
        self.refresh_status_of(ids, |st, o| {
            let cwd = o.cwd.clone();
            st.read_antigravity(o, &cwd);
        });
    }

    pub(super) fn codex_changed(&mut self) {
        let ids = self.live_others("Codex");
        let ms = now_ms();
        self.refresh_status_of(ids, move |st, o| {
            let (cwd, since) = (o.cwd.clone(), o.t.first_ts / 1000.0);
            st.read_codex_log(o, &cwd, since, ms);
        });
    }

    /// Cursor's hook wrote an event: its planet's turn, calls and subagents are read again at once.
    pub(super) fn cursor_changed(&mut self) {
        let ids = self.live_others("Cursor");
        self.refresh_status_of(ids, |st, o| st.read_cursor_events(o));
    }

    /// A Codex asked for an approval, or its answer came: its planet waits, or works again, now.
    pub(super) fn codex_wait_changed(&mut self) {
        self.refresh_codex_waits();
        let ms = now_ms();
        for id in self.live_others("Codex") {
            if let Some(o) = self.others.get(&id) {
                let shown = self.other_status(o, ms).0;
                if shown != o.shown {
                    if let Some(o) = self.others.get_mut(&id) {
                        o.shown = shown;
                        o.status_since = ms;
                    }
                    self.state_dirty = true;
                }
            }
        }
        self.publish_state();
    }

    /// Codex app-server reads the authenticated account's current server-side rate limits. Kept off the engine's thread:
    /// starting the local app-server and waiting for its response can take a moment. Only while a Codex runs, as each read
    /// starts Codex itself; in between the last one read shows, with its time.
    pub(crate) fn refresh_codex_usage(&mut self) {
        if self.usage.codex_pending || !self.codex_running() || self.host.read_only() {
            return;
        }
        self.usage.codex_pending = true;
        let tx = self.cmd.clone();
        spawn_low("codex usage", Priority::Utility, move || {
            let _ = tx.send(Cmd::CodexUsage(usage_glue::read_codex()));
        });
    }

    /// Antigravity's limits, the same way: only while an Antigravity chat runs, each read a run of its CLI (~3 s).
    pub(crate) fn refresh_agy_usage(&mut self) {
        // Not while an Antigravity turn works: each `agy -p /usage` writes the conversation's summary back as idle.
        let working = self.others.values().any(|o| o.tool == "Antigravity" && o.ended_at == 0.0 && o.turn_open == Some(true));
        if self.usage.agy_pending || !self.agy_running() || working || self.host.read_only() {
            return;
        }
        self.usage.agy_pending = true;
        let tx = self.cmd.clone();
        spawn_low("agy usage", Priority::Utility, move || {
            let _ = tx.send(Cmd::AgyUsage(usage_glue::read_agy()));
        });
    }

    /// Cursor's usage limit, from its server: every 5 minutes while a Cursor runs, every 30 otherwise; only with a login,
    /// and after a failure not before its wait is over. No login or a refusal clears it.
    pub(crate) fn refresh_cursor_usage(&mut self) {
        if self.usage.cursor_pending || now_ms() < self.usage.cursor_next || self.host.read_only() {
            return;
        }
        self.usage.cursor_pending = true;
        let tx = self.cmd.clone();
        spawn_low("cursor usage", Priority::Utility, move || {
            let _ = tx.send(Cmd::CursorUsage(usage_glue::read_cursor()));
        });
    }

    /// The days before today the ledger doesn't have yet, read from the transcripts on a thread of their own (the first
    /// time all of them, gigabytes, in the background), then frozen.
    pub(crate) fn read_ledger(&mut self) {
        if now_ms() - self.day0 < 10.0 * MIN {
            return;
        }
        let Some((from, to)) = self.usage.ledger.begin_reading(self.day0) else { return };
        let projects = PathBuf::from(&self.projects);
        let tx = self.cmd.clone();
        spawn_low("spend ledger", Priority::Background, move || {
            let t0 = Instant::now();
            let days = Ledger::scan(&projects, from, to);
            let _ = tx.send(Cmd::LedgerDone(days, to, t0.elapsed().as_secs_f64()));
        });
    }

    pub(crate) fn send_init(&mut self) {
        let (state, briefs) = self.take_snapshot();
        let _ = self.out.try_send(EngineEvent::Init { state: state.clone(), log: self.log.clone() });
        let _ = self.out.try_send(EngineEvent::State { state: state.clone(), briefs: briefs.clone() });
        self.sent = Some((state, briefs));
    }

    pub(super) fn take_snapshot(&mut self) -> (Arc<StateView>, Vec<SessionBrief>) {
        self.state_dirty = false;
        self.last_state_at = Some(Instant::now());
        let snap = self.snapshot();
        (Arc::new(snap.state), snap.briefs)
    }

    /// Builds and sends the state when something changed (and every few seconds for the time-based figures), and sends
    /// nothing at all when the result is identical.
    pub(crate) fn publish_state(&mut self) {
        if !self.booted || !self.state_dirty && self.last_state_at.is_some_and(|at| at.elapsed() < QUIET) {
            return;
        }
        let (state, briefs) = self.take_snapshot();
        if self.sent.as_ref().is_some_and(|(s, b)| *s == state && *b == briefs) {
            return;
        }
        let _ = self.out.try_send(EngineEvent::State { state: state.clone(), briefs: briefs.clone() });
        self.sent = Some((state, briefs));
    }

    pub(crate) fn flush_events(&mut self) {
        if self.outbox.is_empty() {
            return;
        }
        let batch = std::mem::take(&mut self.outbox);
        let native: Vec<NativeEvent> = batch
            .iter()
            .filter(|e| ["tool", "result", "prompt", "say", "sys", "usage"].contains(&e.k.as_str()) && e.a.is_none())
            .map(|e| NativeEvent {
                sid: e.s.clone(),
                id: e.id.clone(),
                kind: e.k.clone(),
                cat: match &e.c {
                    Some(crate::view::EventC::Cat(c)) => Some(c.clone()),
                    _ => None,
                },
                name: e.n.clone(),
                label: if e.k == "usage" { format!("+{} out", e.out.unwrap_or(0)) } else { e.l.clone().unwrap_or_default() },
                ok: e.ok,
                dur: e.d,
                meta: e.m.clone().unwrap_or_default(),
            })
            .collect();
        let _ = self.out.try_send(EngineEvent::Events { events: batch });
        if !native.is_empty() {
            let _ = self.out.try_send(EngineEvent::NativeEvents(native));
        }
    }

    /// Folders where Claude chats ran, newest first.
    pub(crate) fn git_sources(&self) -> GitSources {
        let mut sessions: Vec<GitSession> = self
            .sessions
            .values()
            .filter(|s| !s.cwd.is_empty() && (s.live || s.t.last_ts >= self.day0))
            .map(|s| GitSession {
                id: s.id.clone(),
                name: if s.name.is_empty() { orbiterm_base::text::clip(&format!("{}-{}", orbiterm_base::folders::last_part(&s.cwd), s.id.chars().take(2).collect::<String>()), 24) } else { s.name.clone() },
                title: self.host.chat_title(&s.id, None, &s.title),
                status: Self::status_of(s, now_ms()).to_owned(),
                live: s.live,
                cwd: s.cwd.clone(),
            })
            .collect();
        // Cursor's too: its hooks name the files it writes, so its repo shows with its chip and its files carry its mark.
        let now = now_ms();
        for o in self.others.values().filter(|o| o.tool == "Cursor" && !o.cwd.is_empty() && (o.ended_at == 0.0 || o.t.last_ts >= self.day0)) {
            let fallback = if o.title.is_empty() { &o.prompt } else { &o.title };
            sessions.push(GitSession {
                id: o.id.clone(),
                name: o.tool.clone(),
                title: self.host.chat_title(&o.id, o.conv_id.as_deref(), fallback),
                status: self.other_status(o, now).0,
                live: o.ended_at == 0.0,
                cwd: o.cwd.clone(),
            });
        }
        let mut written: HashMap<String, Vec<String>> = HashMap::new();
        for (path, f) in self.g.files.iter().filter(|(_, f)| f.w > 0) {
            let mut ids: Vec<String> = Vec::new();
            for e in &f.editors {
                if !ids.contains(&e.sid) {
                    ids.push(e.sid.clone());
                }
            }
            written.insert(path.clone(), ids);
        }
        GitSources { sessions, written, shell_files: self.g.shell_files.clone() }
    }
}
