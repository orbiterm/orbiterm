//! Which Claude runs right now, in every account.
use super::*;

impl State {
    /// A live process of this user's: Claude runs as the user, so one of someone else's isn't a chat of theirs, and a
    /// session file naming one (launchd's pid 1, say) would otherwise be a chat forever.
    pub(crate) fn alive(pid: i32) -> bool {
        orbiterm_base::proc::info(pid).is_some_and(|i| i.mine)
    }

    /// Every Claude account's registry (the default's `~/.claude/sessions`, the others' under ~/.claude-accounts/<id>), a
    /// session knowing which one it was found in.
    pub(crate) fn poll_registry(&mut self) {
        // With two or more accounts, each one's status line must write its own limits file.
        if !self.host.read_only() {
            let accounts = self.host.claude_accounts();
            if accounts.len() > 1 {
                orbiterm_usage::limits::ensure_script(&crate::engine::limits_accounts(&accounts));
            }
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut present: HashSet<String> = HashSet::new();
        // Each real registry folder once: two accounts whose folders lead to one place (a link) are not read twice.
        let mut registries: HashSet<std::path::PathBuf> = HashSet::new();
        let dirs = self.account_dirs();
        orbiterm_base::ais::set_account_dirs(dirs.iter().map(|d| d.1.clone()).collect());
        let mut readable = false;
        for (account, dir) in dirs {
            let registry = Path::new(&dir).join("sessions");
            readable |= cfg!(windows) && registry.is_dir();
            let real = std::fs::canonicalize(&registry).unwrap_or_else(|_| registry.clone());
            if !registries.insert(real) {
                continue;
            }
            self.poll_registry_of(&account, &registry, &mut seen, &mut present);
        }
        self.reg_cache.retain(|n, _| present.contains(n));
        self.live_hint = (cfg!(windows) && seen.is_empty()).then(|| {
            let running = |chat: bool| self.reg_cache.values().any(|r| r.3 == chat && State::alive(r.2));
            match () {
                _ if !readable => Some("noFolder"),
                _ if present.is_empty() => Some("noEntries"),
                _ if running(false) => Some("notInteractive"),
                // A chat that runs and isn't matched yet is no reason.
                _ if !running(true) && self.reg_cache.values().any(|r| r.3) => Some("notRunning"),
                _ => None,
            }
        }).flatten();
        let now = now_ms();
        let mut changed = false;
        for s in self.sessions.values_mut().filter(|s| s.live && !seen.contains(&s.id)) {
            s.live = false;
            s.reg = None;
            s.ppid = None;
            s.host_tab = None;
            s.ended_at = now;
            changed = true;
        }
        if changed {
            self.state_dirty = true;
        }
    }

    /// (account id, Claude's folder for it), the default's first.
    pub(crate) fn account_dirs(&self) -> Vec<(String, String)> {
        let accounts = self.host.claude_accounts();
        if accounts.is_empty() {
            return vec![("default".into(), claude_dir().to_owned())];
        }
        accounts.into_iter().map(|a| (a.id, a.dir.unwrap_or_else(|| claude_dir().to_owned()))).collect()
    }

    pub(super) fn poll_registry_of(&mut self, account: &str, registry: &Path, seen: &mut HashSet<String>, present: &mut HashSet<String>) {
        let names: Vec<String> = std::fs::read_dir(registry).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        for file in names {
            let Some(stem) = file.strip_suffix(".json") else { continue };
            if stem.is_empty() || !stem.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let n = format!("{account}/{file}");
            present.insert(n.clone());
            let path = registry.join(&file).to_string_lossy().into_owned();
            let Some((_, mtime)) = file_stat(&path) else { continue };
            if let Some((cm, csid, cpid, cchat)) = self.reg_cache.get(&n).cloned()
                && cm == mtime {
                    if !cchat || !State::alive(cpid) {
                        continue;
                    }
                    seen.insert(csid.clone());
                    let owner = self.sessions.get(&csid).and_then(|s| s.pid);
                    if owner == Some(cpid) || owner.is_some_and(State::alive) {
                        if let Some(s) = self.sessions.get_mut(&csid)
                            && matches!(s.reg.as_deref(), Some("idle" | "shell")) && !s.t.pending.is_empty() {
                                s.t.pending.clear();
                                self.state_dirty = true;
                            }
                        continue;
                    }
                    // The process that carried this chat is gone; this one holds the same conversation: read it again.
                }
            let Some(j) = std::fs::read(&path).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) else {
                // Caught half written: the chat is still what it said last (unseen, its planet would blow up and come back).
                if let Some((_, csid, cpid, true)) = self.reg_cache.get(&n)
                    && State::alive(*cpid) {
                        seen.insert(csid.clone());
                    }
                continue;
            };
            let (Some(sid), Some(pid)) = (j.get("sessionId").and_then(Value::as_str), j.get("pid").and_then(Value::as_i64)) else {
                if let Some((_, csid, cpid, true)) = self.reg_cache.get(&n)
                    && State::alive(*cpid) {
                        seen.insert(csid.clone());
                    }
                continue;
            };
            let pid = pid as i32;
            // Only the user's chats: Claude Code also registers background jobs and daemons (`kind`), pre-started spare
            // processes and sessions hosted inside another session.
            let chat = j.get("kind").and_then(Value::as_str).unwrap_or("interactive") == "interactive"
                && j.get("spare").and_then(Value::as_bool) != Some(true)
                && j.get("hostSessionId").and_then(Value::as_str).unwrap_or("").is_empty();
            // Same process, new session id: Claude moved this chat on (e.g. after compacting), not a new chat.
            if let Some((_, osid, opid, _)) = self.reg_cache.get(&n).cloned()
                && opid == pid && osid != sid && chat
                    && let Some(s) = self.sessions.get_mut(&osid) {
                        s.superseded_by = Some(sid.to_owned());
                    }
            self.reg_cache.insert(n, (mtime, sid.to_owned(), pid, chat));
            if !chat || !State::alive(pid) {
                continue;
            }
            seen.insert(sid.to_owned());
            // A second live process on this conversation that was updated earlier doesn't take the card over.
            let updated = j.get("updatedAt").and_then(Value::as_f64).unwrap_or(0.0);
            {
                let s = self.session(sid);
                if s.live && s.pid.is_some_and(|cur| cur != pid && State::alive(cur)) && s.reg_updated > updated {
                    continue;
                }
                s.reg_updated = updated;
                s.account = account.to_owned();
                s.live = true;
                s.ended_at = 0.0;
                s.pid = Some(pid);
                if let Some(name) = j.get("name").and_then(Value::as_str) {
                    s.name = name.to_owned();
                }
                // A file without a status says nothing about work: idle until Claude says busy (its transcript still shows
                // real work as it comes).
                s.reg = Some(j.get("status").and_then(Value::as_str).unwrap_or("idle").to_owned());
                s.waiting_for = j.get("waitingFor").and_then(Value::as_str).map(str::to_owned);
                s.status_since = j.get("statusUpdatedAt").and_then(Value::as_f64).or(j.get("updatedAt").and_then(Value::as_f64)).unwrap_or(s.status_since);
                s.kind = j.get("kind").and_then(Value::as_str).unwrap_or("").to_owned();
                s.entry = j.get("entrypoint").and_then(Value::as_str).unwrap_or("").to_owned();
                if s.cwd.is_empty()
                    && let Some(cwd) = j.get("cwd").and_then(Value::as_str) {
                        s.cwd = cwd.to_owned();
                    }
                if s.t.first_ts == 0.0 {
                    s.t.first_ts = j.get("startedAt").and_then(Value::as_f64).unwrap_or(0.0);
                }
                s.proc_started_at = j.get("startedAt").and_then(Value::as_f64).unwrap_or(0.0);
                if matches!(s.reg.as_deref(), Some("idle" | "shell")) {
                    s.t.pending.clear();
                }
            }
            self.state_dirty = true;
            let (cwd, id) = {
                let s = &self.sessions[sid];
                (s.cwd.clone(), s.id.clone())
            };
            let fp = self.transcript_for(&cwd, &id);
            if !self.cursors.contains_key(&fp) && Path::new(&fp).exists() {
                self.pump(&fp);
            }
        }
    }
}
