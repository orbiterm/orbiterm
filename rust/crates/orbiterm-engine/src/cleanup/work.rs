//! Ending what the user ticked, one after the other, each looked at again right before.
use super::*;
use orbiterm_base::folders::tildify;

/// One ticked item of the summary: its kind (program, chat or worktree) and its id.
#[derive(Clone, Debug)]
pub struct RunItem {
    pub kind: String,
    pub id: String,
}

/// What a run did, for its last line and the log.
#[derive(Default)]
struct Tally {
    ok: i64,
    bad: i64,
    freed: u64,
    trashed: u64,
}

/// A chat that is being ended: what was there, to see that it is gone.
struct Ending {
    row: ChatRow,
    bytes: u64,
    root: Pid,
    root_started: u64,
}

impl Cleanup {
    /// Stop After This One: what runs finishes, what comes next doesn't start.
    pub fn halt(&self) {
        self.halted.store(true, Ordering::SeqCst);
    }

    /// The app quits while it cleans: what runs finishes, nothing more starts.
    pub fn quit(&self) {
        if !self.running() {
            return;
        }
        self.quitting.store(true, Ordering::SeqCst);
        self.halted.store(true, Ordering::SeqCst);
        logs(&["aborted: app quit"]);
    }

    fn step(&self, id: &str, kind: &'static str, state: &'static str, text: &str, freed: u64, trashed: u64) {
        self.host.tell(News::Step(Step { id: id.into(), kind, state, text: text.into(), freed: freed as f64, trashed: trashed as f64 }));
    }

    /// The footprint of a process and everything under it, now.
    pub(super) fn tree_bytes(root: Pid) -> u64 {
        let mut total = 0;
        let mut stack = vec![root];
        let mut n = 0;
        while let Some(p) = stack.pop() {
            if n >= 600 {
                break;
            }
            n += 1;
            total += proc::footprint(p).unwrap_or(0);
            stack.extend(proc::children(p));
        }
        total
    }

    /// Whether the process is one of Orbiterm's to end: it runs under one of this build's sessions, or it is a leftover or
    /// runaway Runaways found. Anything else is refused, whatever the page said.
    pub(super) fn is_ours(&self, inner: &Inner, pid: Pid, started: u64) -> bool {
        let Some(info) = proc::info(pid).filter(|i| i.mine && i.started == started) else { return false };
        let _: &Info = &info;
        if windows_refused(pid) || self.host.own_pids().contains(&pid) {
            return false;
        }
        // Never a session's own root (a pty's shell, a screen daemon), shell or AI: those are chats, ended as chats.
        let daemons = self.host.daemons();
        let ai_pids: HashSet<Pid> = self.host.ai_pids().into_iter().collect();
        if daemons.contains(&pid) || ai_pids.contains(&pid) || is_ai_process(pid) {
            return false;
        }
        // A runaway or a closed terminal's leftover is ended as one, whatever it is (a script runner too).
        // On Windows a shell that waits for the user never is.
        if !(cfg!(windows) && is_interactive_shell(pid))
            && (self.host.leftovers().iter().any(|l| l.pid == pid) && self.loose_is_ours(pid, started, true)
                || self.host.runaways().iter().any(|r| r.pid == pid) && self.loose_is_ours(pid, started, false))
        {
            return true;
        }
        // The session's own shell (the one under the daemon, `zsh -ilc "...; exec zsh -il"`), a shell typed inside it, and
        // anything the AI runs under: those are the chat's.
        if let Some(idx) = inner.scan.owner.get(&pid)
            && inner.scan.roots[*idx].members.iter().find(|m| is_shell_name(&proc::name(**m).unwrap_or_default())) == Some(&pid) {
                return false;
            }
        if is_interactive_shell(pid) {
            return false;
        }
        let mut ais = ai_pids;
        if let Some(idx) = inner.scan.owner.get(&pid) {
            for m in &inner.scan.roots[*idx].members {
                if is_ai_process(*m) {
                    ais.insert(*m);
                }
            }
        }
        for a in ais {
            let mut up = proc::parent(a).unwrap_or(0);
            for _ in 0..14 {
                if up <= 1 {
                    break;
                }
                if up == pid {
                    return false;
                }
                up = proc::parent(up).unwrap_or(0);
            }
        }
        let mut cur = pid;
        for _ in 0..20 {
            if daemons.contains(&cur) {
                return true;
            }
            match proc::parent(cur) {
                Some(parent) if parent > 1 => cur = parent,
                _ => return false,
            }
        }
        false
    }

    /// The chat is over: its AI is gone, and what is left of its session is nothing but its shell (a pane's chat leaves the shell).
    pub(super) fn chat_gone(row: &ChatRow, root: Pid, root_started: u64) -> bool {
        if proc::info(row.pid).is_some_and(|i| i.started == row.started) {
            return false;
        }
        if proc::info(root).is_none_or(|r| r.started != root_started) {
            return true;
        }
        let mut left = 0;
        let mut stack = vec![root];
        while let Some(p) = stack.pop() {
            for c in proc::children(p) {
                stack.push(c);
                if let Some(n) = proc::name(c)
                    && !is_shell_name(&n) && proc::info(c).is_some_and(|i| i.mine) {
                        left += 1;
                    }
            }
        }
        left == 0
    }

    /// Ends what the user ticked in the summary: programs together, then chats together, then worktrees one by one. Blocks
    /// until it is done (about 15 s at most for the chats): call it from a thread of its own. Returns when nothing runs.
    pub fn run(self: &Arc<Self>, items: &[RunItem]) {
        let ids = |kind: &str| -> Vec<String> { items.iter().filter(|i| i.kind == kind).map(|i| i.id.clone()).collect() };
        let (pids, sids, tops) = (ids("program"), ids("chat"), ids("worktree"));
        if pids.len() + sids.len() + tops.len() == 0 {
            return;
        }
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        self.halted.store(false, Ordering::SeqCst);
        let mem = self.host.memory();
        logs(&[
            "run",
            &format!("{} items", pids.len() + sids.len() + tops.len()),
            &format!("ticked: {} chats, {} programs, {} worktrees", sids.len(), pids.len(), tops.len()),
            &format!("pressure={} swap={}", mem.pressure, gib(mem.swap)),
        ]);
        let mut sum = Tally::default();
        self.end_programs(&pids, &mut sum);
        self.end_chats(&sids, &mut sum);
        self.trash_worktrees(&tops, &mut sum);
        let Tally { ok, bad, freed, trashed } = sum;
        logs(&["done", &format!("{ok} ok, {bad} failed"), &format!("freed={}", gib(freed)), &format!("trash={}", gb(trashed))]);
        self.running.store(false, Ordering::SeqCst);
        self.host.tell(News::Done { freed: freed as f64, trashed: trashed as f64 });
        self.host.refresh_memory();
        // What is left of the worktrees (their sizes, their work) is looked at again.
        self.refresh_worktrees();
    }

    /// The programs, all together.
    fn end_programs(&self, pids: &[String], sum: &mut Tally) {
        let names: HashMap<String, String> = {
            let inner = self.inner.lock();
            inner.seen_progs.values().chain(inner.progs.iter()).map(|p| (p.id.clone(), p.line.name.clone())).collect()
        };
        let mut work: Vec<(String, Pid, u64)> = Vec::new();
        for id in pids {
            let f: Vec<&str> = id.split(':').collect();
            let (Some(pid), Some(started)) = (f.first().and_then(|p| p.parse::<Pid>().ok()), f.get(1).and_then(|s| s.parse::<u64>().ok())) else { continue };
            if f.len() != 2 {
                continue;
            }
            if proc::info(pid).is_none_or(|i| i.started != started) {
                self.step(id, "program", "gone", "", 0, 0);
                logs(&["stop", "program", &format!("pid={pid}"), "already gone"]);
                continue;
            }
            let known = {
                let inner = self.inner.lock();
                (inner.progs.iter().any(|p| p.id == *id) || inner.seen_progs.contains_key(id)) && self.is_ours(&inner, pid, started)
            };
            if !known {
                self.step(id, "program", "skip", "", 0, 0);
                logs(&["stop", "program", &format!("pid={pid}"), "refused", "not one of Orbiterm's"]);
                continue;
            }
            if self.tree_refused(pid) {
                self.step(id, "program", "skip", "", 0, 0);
                logs(&["stop", "program", &format!("pid={pid}"), "refused", "its tree holds what Orbiterm never stops"]);
                continue;
            }
            self.step(id, "program", "now", "", 0, 0);
            work.push((id.clone(), pid, started));
        }
        let results: Vec<(String, Pid, u64, Ended, u64)> = std::thread::scope(|sc| {
            let handles: Vec<_> = work
                .iter()
                .map(|(id, pid, started)| {
                    let (id, pid, started) = (id.clone(), *pid, *started);
                    sc.spawn(move || {
                        let bytes = Self::tree_bytes(pid);
                        let r = proc::end_tree(pid, started, Duration::from_secs(5), |p| self.never_ended()(p));
                        (id, pid, started, r, bytes)
                    })
                })
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });
        for (id, pid, started, r, bytes) in results {
            let name = names.get(&id).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| t("cleanupNative.name.program"));
            match r {
                Ended::Stopped => {
                    sum.ok += 1;
                    sum.freed += bytes;
                    self.step(&id, "program", "done", "", bytes, 0);
                    logs(&["stop", "program", &format!("\"{name}\""), &format!("pid={pid} started={}", stamp_us(started)), "ok", &format!("freed={}", gib(bytes))]);
                }
                Ended::Gone => {
                    self.step(&id, "program", "gone", "", 0, 0);
                    logs(&["stop", "program", &format!("\"{name}\""), &format!("pid={pid}"), "already gone"]);
                }
                Ended::Refused => {
                    self.step(&id, "program", "skip", "", 0, 0);
                    logs(&["stop", "program", &format!("\"{name}\""), &format!("pid={pid}"), "refused", "its tree holds what Orbiterm never stops"]);
                }
                Ended::Failed => {
                    sum.bad += 1;
                    self.step(&id, "program", "bad", &tp("cleanupNative.step.stopFail", &[("name", &name)]), 0, 0);
                    logs(&["stop", "program", &format!("\"{name}\""), &format!("pid={pid} started={}", stamp_us(started)), "fail", "still running"]);
                }
            }
        }
    }

    /// The chats, all together, after a fresh look: still there, still idle.
    fn end_chats(&self, sids: &[String], sum: &mut Tally) {
        let mut ending: Vec<Ending> = Vec::new();
        // Each with its terminal's root, read together: a round in between numbers the roots anew.
        let current: Vec<(ChatRow, Pid, u64)> = {
            let inner = self.inner.lock();
            inner.chats.iter().filter_map(|c| inner.scan.roots.get(c.root).map(|r| (c.clone(), r.pid, r.started))).collect()
        };
        for sid in sids {
            let Some((row, root_pid, root_started)) = current.iter().find(|c| c.0.sid == *sid) else {
                self.step(sid, "chat", "gone", "", 0, 0);
                continue;
            };
            let (root_pid, root_started) = (*root_pid, *root_started);
            if self.halted.load(Ordering::SeqCst) || self.quitting.load(Ordering::SeqCst) {
                self.step(sid, "chat", "skip", "", 0, 0);
                continue;
            }
            let idle_now = self.host.brief(sid).is_some_and(|b| b.status == "idle" && b.pid == Some(row.pid));
            if !idle_now {
                self.step(sid, "chat", "skip", &tp("cleanupNative.step.startedWorking", &[("title", &row.line.title)]), 0, 0);
                logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "skipped", "not idle any more"]);
                continue;
            }
            if let Some(bl) = &row.line.blocker {
                self.step(sid, "chat", "skip", &tp("cleanupNative.step.leftAlone", &[("title", &row.line.title), ("why", &lower(bl))]), 0, 0);
                logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "skipped", "would end more than listed"]);
                continue;
            }
            // Orbiterm itself in that terminal (started from its shell since the list was made): ending it would end the app.
            if runaways::holds_orbiterm(root_pid) || self.host.own_pids().contains(&root_pid) {
                let why = lower(&t("cleanupNative.blocker.orbitermItself"));
                self.step(sid, "chat", "skip", &tp("cleanupNative.step.leftAlone", &[("title", &row.line.title), ("why", &why)]), 0, 0);
                logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "refused", "Orbiterm itself runs in its terminal"]);
                continue;
            }
            // Another chat in the same terminal, started since the list was made (not one this chat's AI runs itself).
            let (all, its) = (proc::descendants(root_pid, 30), proc::descendants(row.pid, 30));
            if self.host.live_briefs().iter().filter(|b| b.id != *sid).filter_map(|b| b.pid).any(|p| p != row.pid && all.contains(&p) && !its.contains(&p)) {
                let why = lower(&t("cleanupNative.blocker.otherChat"));
                self.step(sid, "chat", "skip", &tp("cleanupNative.step.leftAlone", &[("title", &row.line.title), ("why", &why)]), 0, 0);
                logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "skipped", "would end more than listed"]);
                continue;
            }
            let bytes = Self::tree_bytes(root_pid);
            self.step(sid, "chat", "now", "", 0, 0);
            match self.host.end_chat(sid) {
                EndChat::Ended => ending.push(Ending { row: row.clone(), bytes, root: root_pid, root_started }),
                EndChat::EnvUnsaved => {
                    let why = t("cleanupNative.blocker.envUnsaved");
                    self.step(sid, "chat", "skip", &tp("cleanupNative.step.leftAlone", &[("title", &row.line.title), ("why", &why)]), 0, 0);
                    logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "skipped", "env changes not saved"]);
                }
                EndChat::NoWindow => {
                    sum.bad += 1;
                    self.step(sid, "chat", "bad", &tp("cleanupNative.step.stopFail", &[("name", &row.ai_name)]), 0, 0);
                    logs(&["end", "chat", &row.ai, &format!("\"{}\"", row.title), &format!("sid={sid}"), "fail", "no window to end it"]);
                }
            }
        }
        let mut pending = ending;
        let deadline = Instant::now() + Duration::from_secs(8);
        while !pending.is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(250));
            pending.retain(|p| {
                if !Self::chat_gone(&p.row, p.root, p.root_started) {
                    return true;
                }
                sum.ok += 1;
                sum.freed += p.bytes;
                self.step(&p.row.sid, "chat", "done", "", p.bytes, 0);
                logs(&["end", "chat", &p.row.ai, &format!("\"{}\"", p.row.title), &format!("sid={}", p.row.sid), &format!("pid={}", p.row.pid), "ok", &format!("freed={}", gib(p.bytes))]);
                false
            });
        }
        for p in &pending {
            sum.bad += 1;
            self.step(&p.row.sid, "chat", "bad", &tp("cleanupNative.step.stopFail", &[("name", &p.row.ai_name)]), 0, 0);
            logs(&["end", "chat", &p.row.ai, &format!("\"{}\"", p.row.title), &format!("sid={}", p.row.sid), &format!("pid={}", p.row.pid), "fail", "still running after 8s"]);
        }
    }

    /// The worktrees, one by one (git's locks), each looked at again right before.
    fn trash_worktrees(&self, tops: &[String], sum: &mut Tally) {
        for top in tops {
            if self.halted.load(Ordering::SeqCst) || self.quitting.load(Ordering::SeqCst) {
                self.step(top, "worktree", "skip", "", 0, 0);
                continue;
            }
            let found = {
                let inner = self.inner.lock();
                inner.wt_list.iter().find(|w| w.top == *top).map(|w| (w.main.clone(), w.branch.clone(), w.locked, w.prunable, self.branch_name(w)))
            };
            let Some((main, branch, locked, prunable, shown)) = found else {
                self.step(top, "worktree", "gone", "", 0, 0);
                continue;
            };
            // Only one the page could have ticked: git doesn't hold it, and what is in it is known (or its folder is gone).
            let unknown = self.inner.lock().wt_proof.get(top).is_none_or(|p| p.0.unknown);
            if locked || (!prunable && unknown) {
                self.step(top, "worktree", "skip", "", 0, 0);
                logs(&["trash", "worktree", top, "refused", "locked or not checked"]);
                continue;
            }
            let name = if branch.is_empty() { base_of(top) } else { branch.clone() };
            let o = {
                let mut inner = self.inner.lock();
                let (cwds, sc) = self.process_cwds(&mut inner, true);
                let sc = sc.unwrap_or_default();
                let mut sids_by: HashMap<usize, Vec<String>> = HashMap::new();
                for c in &inner.chats {
                    if let Some(idx) = sc.owner.get(&c.pid) {
                        sids_by.entry(*idx).or_default().push(c.sid.clone());
                    }
                }
                self.owners_of(top, &cwds, &sc, &sids_by)
            };
            if !o.chats.is_empty() || o.blocker.is_some() {
                let why = o.blocker.unwrap_or_else(|| t("cleanupNative.blocker.chat"));
                self.step(top, "worktree", "use", &tp("cleanupNative.step.inUse", &[("shown", &shown), ("why", &why)]), 0, 0);
                logs(&["trash", "worktree", &name, top, "skipped", &format!("in use: {why}")]);
                continue;
            }
            self.step(top, "worktree", "now", "", 0, 0);
            let size = self.inner.lock().wt_size.get(top).map_or(0, |s| s.1);
            let r = self.host.worktree_trash(top, &main, &branch);
            let shown_top = tildify(top);
            if r.ok {
                sum.ok += 1;
                sum.trashed += size;
                self.step(top, "worktree", "done", "", 0, size);
                logs(&["trash", "worktree", &name, &shown_top, &format!("branch={branch}@{} kept", r.sha), "ok", &format!("size={}", gb(size))]);
                self.inner.lock().wt_list.retain(|w| w.top != *top);
            } else {
                sum.bad += 1;
                let title = if r.title.is_empty() { t("cleanupNative.step.couldntMove") } else { r.title.clone() };
                // Git's sentences name the real branch and folder: in streamer mode only the plain verdict is shown.
                let text = if self.host.streamer_on() { t("cleanupNative.step.couldntMove") } else { [title.as_str(), r.text.as_str()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(" ") };
                self.step(top, "worktree", "bad", &text, 0, 0);
                logs(&["trash", "worktree", &name, &shown_top, "fail", &title]);
            }
        }
    }
}
