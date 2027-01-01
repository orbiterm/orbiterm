//! The worktrees nobody works in any more.
use super::*;

pub(super) struct Wt {
    pub(super) top: String,
    pub(super) main: String,
    pub(super) branch: String,
    pub(super) locked: bool,
    pub(super) prunable: bool,
}

#[derive(Default)]
pub(super) struct Owners {
    pub(super) chats: Vec<String>,
    pub(super) blocker: Option<String>,
}

/// The newest change among a folder's top-level entries (seconds), what tells that its size must be measured again.
pub(super) fn newest_top_level(top: &str) -> f64 {
    let Ok(rd) = std::fs::read_dir(top) else { return 0.0 };
    rd.flatten()
        .filter_map(|e| e.metadata().ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .fold(0.0, f64::max)
}

/// The size a folder takes on the disk (allocated, as Finder counts), without following links or leaving the disk.
pub(super) fn folder_size(top: &str) -> u64 {
    #[cfg(unix)]
    fn dev(m: &std::fs::Metadata) -> u64 {
        use std::os::unix::fs::MetadataExt;
        m.dev()
    }
    #[cfg(not(unix))]
    fn dev(_m: &std::fs::Metadata) -> u64 {
        0
    }
    #[cfg(unix)]
    fn allocated(m: &std::fs::Metadata) -> u64 {
        use std::os::unix::fs::MetadataExt;
        m.blocks() * 512
    }
    #[cfg(not(unix))]
    fn allocated(m: &std::fs::Metadata) -> u64 {
        m.len()
    }
    let Ok(root) = std::fs::metadata(top) else { return 0 };
    let root_dev = dev(&root);
    let mut total = 0u64;
    let mut stack = vec![PathBuf::from(top)];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let Ok(m) = std::fs::symlink_metadata(e.path()) else { continue };
            if m.file_type().is_symlink() {
                continue;
            }
            if m.is_dir() {
                if dev(&m) == root_dev {
                    stack.push(e.path());
                }
                continue;
            }
            total += allocated(&m);
        }
    }
    total
}

impl Cleanup {
    /// Looks at the worktrees of the chats' repos on a thread of its own: the list, each one's size and last change, and
    /// what is known of its work. Pushes the list as it learns.
    pub fn refresh_worktrees(self: &Arc<Self>) {
        let (sizes, proofs) = {
            let mut inner = self.inner.lock();
            if inner.wt_busy {
                return;
            }
            inner.wt_busy = true;
            inner.wt_asked = true;
            (inner.wt_size.clone(), inner.wt_proof.iter().map(|(k, v)| (k.clone(), (v.0.key.clone(), v.1))).collect::<HashMap<_, _>>())
        };
        let me = Arc::clone(self);
        let spawned = std::thread::Builder::new().name("cleanup-worktrees".into()).spawn(move || {
            let host = &me.host;
            let mut mains: Vec<String> = Vec::new();
            for f in host.worktree_folders() {
                if let Some(i) = host.worktree_info(&f)
                    && !mains.contains(&i.main) {
                        mains.push(i.main);
                    }
            }
            mains.sort();
            let mut list: Vec<Wt> = Vec::new();
            for main in &mains {
                let real_main = host.real_path(main);
                for e in host.worktree_list(main) {
                    if host.real_path(&e.path) == real_main {
                        continue;
                    }
                    let branch = e.branch.clone().or_else(|| host.worktree_info(&e.path).map(|i| i.branch)).unwrap_or_default();
                    let gone = !Path::new(&e.path).exists();
                    list.push(Wt { top: e.path, main: main.clone(), branch, locked: e.locked, prunable: e.prunable || gone });
                }
            }
            let tops: Vec<(String, bool)> = list.iter().map(|w| (w.top.clone(), w.prunable)).collect();
            me.inner.lock().wt_list = list;
            me.push_list(false);
            for (top, prunable) in tops.into_iter().filter(|(_, p)| !*p) {
                let _ = prunable;
                let key = newest_top_level(&top);
                let mut size = sizes.get(&top).filter(|s| s.0 == key).map(|s| s.1);
                if size.is_none() {
                    size = Some(folder_size(&top));
                }
                let last = host.worktree_last_change(&top);
                {
                    let mut inner = me.inner.lock();
                    inner.wt_size.insert(top.clone(), (key, size.unwrap_or(0)));
                    inner.wt_last.insert(top.clone(), last);
                }
                me.push_list(false);
                let nowd = now_ms() / 1000.0;
                if let Some((pk, at)) = proofs.get(&top)
                    && nowd - at < 600.0 && host.worktree_proof_key(&top) == *pk {
                        continue;
                    }
                let proof = host.worktree_proof(&top);
                me.inner.lock().wt_proof.insert(top.clone(), (proof, now_ms() / 1000.0));
                me.push_list(false);
            }
            me.inner.lock().wt_busy = false;
            me.push_list(false);
        });
        if let Err(e) = spawned {
            tracing::warn!("cleanup: cannot start the worktree look: {e}");
            self.inner.lock().wt_busy = false;
        }
    }

    /// What holds a worktree: the chats of this build's sessions that run in it, or the one thing that blocks it (a
    /// terminal, a program, an AI in another app). Looked at from the processes' working folders.
    pub(super) fn owners_of(&self, top: &str, cwds: &[(Pid, String)], scan: &Scan, chat_sids: &HashMap<usize, Vec<String>>) -> Owners {
        let host = &self.host;
        let tr = host.real_path(top);
        let inside = |p: &str| p == tr || p.strip_prefix(&tr).is_some_and(|r| r.starts_with('/') || r.starts_with('\\'));
        let mut o = Owners::default();
        let briefs = host.live_briefs();
        let by_pid: HashMap<Pid, &ChatBrief> = briefs.iter().rev().filter_map(|b| b.pid.map(|p| (p, b))).collect();
        let me = std::process::id() as Pid;
        for (pid, cwd) in cwds {
            if !inside(cwd) || *pid == me {
                continue;
            }
            if let Some(idx) = scan.owner.get(pid) {
                match chat_sids.get(idx).filter(|s| !s.is_empty()) {
                    Some(sids) => {
                        for s in sids {
                            if !o.chats.contains(s) {
                                o.chats.push(s.clone());
                            }
                        }
                    }
                    None => {
                        if o.blocker.is_none() {
                            o.blocker = Some(t("cleanupNative.blocker.terminal"));
                        }
                    }
                }
            } else if let Some(b) = by_pid.get(pid) {
                if o.blocker.is_none() {
                    o.blocker = Some(tp("cleanupNative.blocker.ai", &[("name", &b.display_name)]));
                }
            } else if o.blocker.is_none() {
                let name = proc::name(*pid).unwrap_or_else(|| t("cleanupNative.name.aProgram"));
                o.blocker = Some(tp("cleanupNative.blocker.program", &[("name", &name)]));
            }
        }
        // A live AI whose own folder is in it holds it too, wherever its process was started from (`codex --cd <worktree>`).
        for b in briefs.iter().filter(|b| !b.cwd.is_empty()) {
            if !inside(&host.real_path(&b.cwd)) {
                continue;
            }
            if let Some(sids) = b.pid.and_then(|p| scan.owner.get(&p)).and_then(|idx| chat_sids.get(idx)).filter(|s| !s.is_empty()) {
                for s in sids {
                    if !o.chats.contains(s) {
                        o.chats.push(s.clone());
                    }
                }
            } else if o.blocker.is_none() {
                o.blocker = Some(tp("cleanupNative.blocker.ai", &[("name", &b.display_name)]));
            }
        }
        o
    }

    /// The name a worktree shows by: its branch, else its folder's name (a detached HEAD has no branch); made up in streamer mode.
    pub(super) fn branch_name(&self, w: &Wt) -> String {
        let real = if w.branch.is_empty() { base_of(&w.top) } else { w.branch.clone() };
        if self.host.streamer_on() { self.host.streamer_fake("branch", &real) } else { real }
    }

    /// Every process of the user and its working folder; the round's table, looked at again after 15 s (`fresh`: now, with
    /// a scan of its own).
    pub(super) fn process_cwds(&self, inner: &mut Inner, fresh: bool) -> (Vec<(Pid, String)>, Option<Scan>) {
        if fresh {
            let snap = proc::snapshot();
            let mut s = Scan::default();
            for r in self.host.session_roots(&snap.pids) {
                let mut root = Root { pid: r.pid, started: r.started, members: vec![r.pid], bytes: 0, external: false };
                let mut stack = vec![r.pid];
                while let Some(p) = stack.pop() {
                    for c in proc::children(p) {
                        if snap.infos.contains_key(&c) {
                            root.members.push(c);
                        }
                        stack.push(c);
                    }
                }
                for m in &root.members {
                    s.owner.insert(*m, s.roots.len());
                }
                s.roots.push(root);
            }
            let list = snap.infos.keys().filter_map(|p| proc::cwd(*p).map(|c| (*p, c.to_string_lossy().into_owned()))).collect();
            s.snap = snap;
            return (list, Some(s));
        }
        let now = now_ms() / 1000.0;
        if now - inner.cwd_cache.0 > 15.0 {
            let list = inner.scan.snap.infos.keys().filter_map(|p| proc::cwd(*p).map(|c| (*p, c.to_string_lossy().into_owned()))).collect();
            inner.cwd_cache = (now, list);
        }
        (inner.cwd_cache.1.clone(), None)
    }

    pub(super) fn worktree_rows(&self, inner: &mut Inner) -> (Vec<Worktree>, bool) {
        if !(inner.view_open || inner.wt_asked) {
            return (Vec::new(), false);
        }
        let mut sids_by_root: HashMap<usize, Vec<String>> = HashMap::new();
        for c in &inner.chats {
            sids_by_root.entry(c.root).or_default().push(c.sid.clone());
        }
        let (cwds, _) = self.process_cwds(inner, false);
        let mut rows: Vec<Worktree> = Vec::new();
        let mut measuring = inner.wt_list.is_empty() && inner.wt_busy;
        let streamer = self.host.streamer_on();
        for w in &inner.wt_list {
            let repo = if streamer { self.host.streamer_project(&w.main) } else { base_of(&w.main) };
            let mut j = Worktree { id: w.top.clone(), branch: self.branch_name(w), repo, ..Default::default() };
            if let Some(l) = inner.wt_last.get(&w.top).filter(|l| **l > 0.0) {
                j.last_ms = Some(now_ms() - l);
            }
            if let Some(s) = inner.wt_size.get(&w.top) {
                j.size = Some(s.1 as f64);
            } else if !w.prunable {
                measuring = true;
            }
            if w.locked {
                j.state = "locked";
                j.said = t("cleanupNative.wt.locked");
                rows.push(j);
                continue;
            }
            if w.prunable {
                j.state = "gone";
                j.said = t("cleanupNative.wt.gone");
                j.pre = true;
                rows.push(j);
                continue;
            }
            let o = self.owners_of(&w.top, &cwds, &inner.scan, &sids_by_root);
            if let Some(b) = o.blocker {
                j.state = "use";
                j.detail = Some(b);
                rows.push(j);
                continue;
            }
            j.users = o.chats;
            let Some((p, _)) = inner.wt_proof.get(&w.top) else {
                j.state = "checking";
                j.said = t("cleanupNative.wt.checking");
                rows.push(j);
                continue;
            };
            j.said = p.text.clone();
            if p.unknown {
                j.state = "unknown";
            } else if !j.users.is_empty() {
                j.state = "use";
                j.warn = (!p.done).then_some(p.files);
            } else if p.done {
                j.state = "done";
                j.pre = true;
            } else {
                j.state = "work";
                j.files = Some(p.files);
            }
            if !j.users.is_empty() && p.done {
                j.pre = true;
            }
            rows.push(j);
        }
        let order = |s: &str| match s {
            "done" | "gone" => 0,
            "use" | "work" => 1,
            "locked" => 3,
            _ => 2,
        };
        rows.sort_by(|a, b| order(a.state).cmp(&order(b.state)).then_with(|| b.size.unwrap_or(0.0).total_cmp(&a.size.unwrap_or(0.0))));
        (rows, measuring)
    }
}
