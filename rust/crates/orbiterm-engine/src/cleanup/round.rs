//! One look at the processes: which belong to a chat, which to nobody, and what each group uses.
use super::*;

pub(super) struct Root {
    pub(super) pid: Pid,
    pub(super) started: u64,
    /// Its processes (the user's own), the root first.
    pub(super) members: Vec<Pid>,
    pub(super) bytes: u64,
    /// An AI running outside this build's sessions (iTerm2...): measured for its card, never listed.
    pub(super) external: bool,
}

#[derive(Default)]
pub(super) struct Scan {
    pub(super) roots: Vec<Root>,
    /// Process -> the index of the session root it runs in (this build's sessions only).
    pub(super) owner: HashMap<Pid, usize>,
    pub(super) snap: Snapshot,
}

#[derive(Clone, Copy)]
pub(super) struct CpuSeen {
    pub(super) cpu: u64,
    pub(super) at: f64,
    pub(super) pct: f64,
    pub(super) active: f64,
    pub(super) first: f64,
}

/// The named programs of each session, with their memory.
type Named = HashMap<usize, Vec<(String, u64)>>;

/// Leftovers and runaways: what no session has any more. `trees`: each one's root, processes and memory; `all`: all of them.
struct Loose {
    left: Vec<Leftover>,
    found: Vec<RunawayItem>,
    trees: Vec<(Pid, Vec<Pid>, u64)>,
    all: HashSet<Pid>,
}

impl Cleanup {
    pub(super) fn memo(fp: &mut HashMap<Pid, u64>, pid: Pid) -> u64 {
        *fp.entry(pid).or_insert_with(|| proc::footprint(pid).unwrap_or(0))
    }

    pub(super) fn subtree(snap: &Snapshot, pid: Pid) -> Vec<Pid> {
        let mut out = vec![pid];
        let mut i = 0;
        while i < out.len() && out.len() < 400 {
            if let Some(c) = snap.children.get(&out[i]) {
                out.extend(c);
            }
            i += 1;
        }
        out
    }

    pub(super) fn ports_of(inner: &mut Inner, sub: &[Pid], snap: &Snapshot) -> Vec<u16> {
        let mut all: std::collections::BTreeSet<u16> = std::collections::BTreeSet::new();
        for pid in sub {
            let Some(started) = snap.infos.get(pid).map(|i| i.started) else { continue };
            if let Some((s, ports, at)) = inner.port_cache.get(pid)
                && *s == started && (snap.wall - at) / 1000.0 < 15.0 {
                    all.extend(ports);
                    continue;
                }
            let p = proc::listening_ports(*pid);
            inner.port_cache.insert(*pid, (started, p.clone(), snap.wall));
            all.extend(p);
        }
        all.into_iter().collect()
    }

    /// CPU of a subtree, the way Runaways measures it (CPU time's change over the wall clock): busy now, and since when it
    /// was last busy. Returns (percent now, recent percent, quiet since ms).
    pub(super) fn cpu_state(inner: &mut Inner, key: &str, sub: &[Pid], snap: &Snapshot) -> (f64, f64, f64) {
        let ns = sub.iter().fold(0u64, |a, p| a.wrapping_add(snap.infos.get(p).map_or(0, |i| i.cpu_time)));
        let prev = inner.cpu_seen.get(key).copied();
        let mut s = prev.unwrap_or(CpuSeen { cpu: ns, at: snap.wall, pct: 0.0, active: 0.0, first: snap.wall });
        let mut pct = 0.0;
        if let Some(p) = prev
            && snap.wall > p.at && ns >= p.cpu {
                pct = (ns - p.cpu) as f64 / (((snap.wall - p.at) / 1000.0) * 1e9) * 100.0;
            }
        let recent = pct.max(s.pct);
        if pct >= 5.0 {
            s.active = snap.wall;
        }
        s.cpu = ns;
        s.at = snap.wall;
        s.pct = pct;
        inner.cpu_seen.insert(key.to_owned(), s);
        (pct, recent, if s.active > 0.0 { s.active } else { s.first })
    }

    pub(super) fn args_of(inner: &mut Inner, pid: Pid, snap: &Snapshot) -> ProcText {
        let started = snap.infos.get(&pid).map_or(0, |i| i.started);
        if let Some((s, args, name, path)) = inner.arg_cache.get(&pid)
            && *s == started {
                return ProcText { args: args.clone(), name: name.clone(), path: path.clone() };
            }
        let args = proc::arguments(pid).unwrap_or_default();
        let name = proc::name(pid).unwrap_or_default();
        let path = proc::path(pid).unwrap_or_default();
        inner.arg_cache.insert(pid, (started, args.clone(), name.clone(), path.clone()));
        ProcText { args, name, path }
    }

    /// What a process tree is, by the first rule that holds (matched on argv and paths, over every process of the tree).
    pub(super) fn describe(inner: &mut Inner, sub: &[Pid], snap: &Snapshot) -> Described {
        let procs: Vec<ProcText> = sub.iter().take(60).map(|p| Self::args_of(inner, *p, snap)).collect();
        describe_procs(&procs)
    }

    /// One round (from MemoryWatch): the sessions' trees, what the cards show, the chats and programs Clean Up would list,
    /// and how much of it would be ticked by itself. `snap` is the round's process snapshot; `want_others` measures the
    /// other apps too.
    pub fn round(&self, snap: Snapshot, want_others: bool) {
        let ai_set: HashSet<Pid> = self.host.ai_pids().into_iter().collect();
        let mut inner = self.inner.lock();
        let mut s = Scan::default();
        let mut fp: HashMap<Pid, u64> = HashMap::new();
        let owned = self.find_trees(&snap, &ai_set, &mut fp, &mut s);
        let loose = self.find_loose(&snap, &s, &mut fp);
        if want_others {
            Self::measure_others(&mut inner, &snap, &s, &loose);
        }
        inner.orb = s.roots.iter().take(owned).map(|r| r.bytes).sum::<u64>() + loose.trees.iter().map(|l| l.2).sum::<u64>();

        let own_pids = self.host.own_pids();
        let jobs = Self::find_jobs(&mut inner, &snap, &s, &ai_set, &own_pids, &mut fp);
        let named = self.show_on_cards(&mut inner, &snap, &s, &jobs, &ai_set, &mut fp);
        let now = now_ms();
        let rows = self.chat_rows(&snap, &s, &own_pids, &named, now, &mut fp);
        let mut out = self.program_rows(&mut inner, &snap, &s, &jobs, &rows, now);
        out.extend(self.loose_rows(&mut inner, &snap, &loose));
        out.sort_by(|a, b| {
            let (la, lb) = (a.line.found.is_some(), b.line.found.is_some());
            if la != lb { lb.cmp(&la) } else { b.bytes.cmp(&a.bytes) }
        });
        if inner.view_open {
            for p in &out {
                inner.seen_progs.insert(p.id.clone(), p.clone());
            }
        }
        let pre_chats: HashSet<&str> = rows.iter().filter(|r| r.pre).map(|r| r.sid.as_str()).collect();
        inner.reclaimable = rows.iter().filter(|r| r.pre).map(|r| r.bytes).sum::<u64>()
            + out.iter().filter(|p| p.pre && !p.chat.as_deref().is_some_and(|c| pre_chats.contains(c))).map(|p| p.bytes).sum::<u64>();
        // What a round no longer sees isn't remembered.
        let mut live: HashSet<String> = out.iter().map(|p| p.id.clone()).collect();
        live.extend(jobs.iter().map(|j| format!("{}:{}", j.pid, j.started)));
        inner.cpu_seen.retain(|k, _| live.contains(k));
        let same = |cache_started: u64, pid: &Pid| snap.infos.get(pid).is_some_and(|i| i.started == cache_started);
        if inner.port_cache.len() > 300 {
            inner.port_cache.retain(|k, v| same(v.0, k));
        }
        if inner.arg_cache.len() > 600 {
            inner.arg_cache.retain(|k, v| same(v.0, k));
        }
        inner.chats = rows;
        inner.progs = out;
        s.snap = snap;
        inner.scan = s;
    }

    /// The trees of this app's sessions, then those of the AIs that run outside (`s.roots`, in that order). Says how many are
    /// the app's own.
    fn find_trees(&self, snap: &Snapshot, ai_set: &HashSet<Pid>, fp: &mut HashMap<Pid, u64>, s: &mut Scan) -> usize {
        // This build's sessions: a pty session's shell is the root (the app's own child); for a screen session an older
        // build left it is the screen daemon, and login(1) between it and the shell runs as root, so the walk goes through
        // the live process table and keeps only the user's processes.
        for r in self.host.session_roots(&snap.pids) {
            let mut root = Root { pid: r.pid, started: r.started, members: vec![r.pid], bytes: 0, external: false };
            let mut stack: Vec<(Pid, usize)> = vec![(r.pid, 0)];
            while let Some((p, depth)) = stack.pop() {
                for c in proc::children(p) {
                    if snap.infos.contains_key(&c) {
                        root.members.push(c);
                    }
                    if depth < 16 {
                        stack.push((c, depth + 1));
                    }
                }
            }
            root.bytes = root.members.iter().map(|m| Self::memo(fp, *m)).sum();
            let idx = s.roots.len();
            for m in &root.members {
                s.owner.insert(*m, idx);
            }
            s.roots.push(root);
        }
        runaways::saw_ours(s.owner.keys().copied(), snap);
        let owned = s.roots.len();
        // An AI that runs outside (iTerm2): its own tree, for its card.
        let mut externals: Vec<Pid> = ai_set.iter().copied().filter(|p| !s.owner.contains_key(p) && snap.infos.contains_key(p)).collect();
        externals.sort_unstable();
        for pid in externals {
            let members = Self::subtree(snap, pid);
            let bytes = members.iter().map(|m| Self::memo(fp, *m)).sum();
            s.roots.push(Root { pid, started: snap.infos.get(&pid).map_or(0, |i| i.started), members, bytes, external: true });
        }
        owned
    }

    fn find_loose(&self, snap: &Snapshot, s: &Scan, fp: &mut HashMap<Pid, u64>) -> Loose {
        // Leftovers and runaways: not in any session, listed as programs. Only what is Orbiterm's: a leftover of one of this
        // build's terminals, a runaway that was part of a terminal's session. A service started by launchd (its own session
        // leader), or a job from iTerm2, is another app's.
        let ours = |pid: Pid, left: bool| snap.infos.get(&pid).is_some_and(|i| self.loose_is_ours(pid, i.started, left));
        let left: Vec<Leftover> = self.host.leftovers().into_iter().filter(|l| ours(l.pid, true)).collect();
        let found: Vec<RunawayItem> = self.host.runaways().into_iter().filter(|r| ours(r.pid, false)).collect();
        let mut all: HashSet<Pid> = HashSet::new();
        let mut trees: Vec<(Pid, Vec<Pid>, u64)> = Vec::new();
        let mut order: Vec<Pid> = left.iter().map(|l| l.pid).collect();
        order.extend(found.iter().map(|f| f.pid));
        for pid in order {
            if !snap.infos.contains_key(&pid) || s.owner.contains_key(&pid) || trees.iter().any(|l| l.0 == pid) {
                continue;
            }
            let sub = Self::subtree(snap, pid);
            all.extend(&sub);
            let bytes = sub.iter().map(|m| Self::memo(fp, *m)).sum();
            trees.push((pid, sub, bytes));
        }
        Loose { left, found, trees, all }
    }

    /// The memory of everything that isn't this app's, and the three apps that use most of it.
    fn measure_others(inner: &mut Inner, snap: &Snapshot, s: &Scan, loose: &Loose) {
        let mut groups: HashMap<String, u64> = HashMap::new();
        let mut oth = 0u64;
        for pid in snap.infos.keys() {
            if s.owner.contains_key(pid) || loose.all.contains(pid) {
                continue;
            }
            let Some(b) = proc::footprint(*pid) else { continue };
            oth += b;
            *groups.entry(app_name(*pid)).or_default() += b;
        }
        let mut g: Vec<(String, u64)> = groups.into_iter().collect();
        g.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        g.truncate(3);
        inner.others_top = g;
        inner.others_total = oth;
    }

    fn find_jobs(inner: &mut Inner, snap: &Snapshot, s: &Scan, ai_set: &HashSet<Pid>, own_pids: &HashSet<Pid>, fp: &mut HashMap<Pid, u64>) -> Vec<Job> {
        // The programs: what an AI or a shell started that is heavy or listens on a port.
        let mut jobs: Vec<Job> = Vec::new();
        for idx in 0..s.roots.len() {
            let (members, external) = (s.roots[idx].members.clone(), s.roots[idx].external);
            // An AI is any process that is one (the engine names only a launcher, the real binary is its child), never a
            // program's root.
            let ai: Vec<Pid> = members.iter().copied().filter(|m| ai_set.contains(m) || is_ai_process(*m)).collect();
            let mut bases = ai.clone();
            // The session's shell and any interactive shell typed inside it (`bash`, then `npm run dev`): programs are their children.
            if !external {
                bases.extend(members.iter().copied().filter(|m| !ai.contains(m) && is_interactive_shell(*m)));
                if cfg!(windows) && !ai.contains(&s.roots[idx].pid) && !bases.contains(&s.roots[idx].pid) {
                    bases.push(s.roots[idx].pid);
                }
            }
            let mut skip: HashSet<Pid> = bases.iter().copied().collect();
            for a in &ai {
                let mut cur = snap.infos.get(a).map_or(0, |i| i.ppid);
                for _ in 0..12 {
                    if cur <= 1 {
                        break;
                    }
                    skip.insert(cur);
                    cur = snap.infos.get(&cur).map_or(0, |i| i.ppid);
                }
            }
            let mut seen: HashSet<Pid> = HashSet::new();
            for b in bases {
                for c in snap.children.get(&b).cloned().unwrap_or_default() {
                    if skip.contains(&c) || !seen.insert(c) {
                        continue;
                    }
                    let Some(ci) = snap.infos.get(&c) else { continue };
                    let sub = Self::subtree(snap, c);
                    // Orbiterm itself (`npm start` typed in one of its terminals) is never a program to stop.
                    if sub.iter().any(|p| own_pids.contains(p)) {
                        continue;
                    }
                    let bytes: u64 = sub.iter().map(|m| Self::memo(fp, *m)).sum();
                    let ports = Self::ports_of(inner, &sub, snap);
                    if bytes >= BIG || !ports.is_empty() {
                        jobs.push(Job { root: idx, base: b, pid: c, started: ci.started, sub, bytes, ports });
                    }
                }
            }
        }
        jobs
    }

    fn show_on_cards(&self, inner: &mut Inner, snap: &Snapshot, s: &Scan, jobs: &[Job], ai_set: &HashSet<Pid>, fp: &mut HashMap<Pid, u64>) -> Named {
        // What each card shows (the whole session's tree, its heaviest parts) and what the engine reads.
        let mut named: Named = HashMap::new();
        for j in jobs.iter().filter(|j| j.bytes >= BIG) {
            let name = Self::describe(inner, &j.sub, snap).name;
            named.entry(j.root).or_default().push((name, j.bytes));
        }
        let mut trees: HashMap<Pid, Tree> = HashMap::new();
        for (idx, r) in s.roots.iter().enumerate() {
            for a in r.members.iter().filter(|a| ai_set.contains(a)) {
                let mut parts = named.get(&idx).cloned().unwrap_or_default();
                parts.push((ai_name(*a), Self::memo(fp, *a)));
                parts.sort_by(|x, y| y.1.cmp(&x.1));
                parts.truncate(3);
                trees.insert(*a, Tree { bytes: r.bytes, top: parts });
            }
        }
        self.host.publish_trees(trees);
        named
    }

    fn chat_rows(&self, snap: &Snapshot, s: &Scan, own_pids: &HashSet<Pid>, named: &Named, now: f64, fp: &mut HashMap<Pid, u64>) -> Vec<ChatRow> {
        let host = &self.host;
        let idle_ms = idle_hours() * 3_600_000.0;
        let mut rows: Vec<ChatRow> = Vec::new();
        let found0 = host.chats();
        let mut per_root: HashMap<usize, usize> = HashMap::new();
        for c in &found0 {
            if let Some(idx) = c.brief.pid.and_then(|p| s.owner.get(&p)) {
                *per_root.entry(*idx).or_default() += 1;
            }
        }
        for c in &found0 {
            let b = &c.brief;
            let (Some(pid), true) = (b.pid, b.pid.is_some_and(|p| s.owner.contains_key(&p))) else { continue };
            let idx = s.owner[&pid];
            let Some(info) = snap.infos.get(&pid) else { continue };
            let status = if b.status == "busy" || b.status == "waiting" { b.status.clone() } else { "idle".to_owned() };
            let bytes = if per_root.get(&idx) == Some(&1) {
                s.roots[idx].bytes
            } else {
                Self::subtree(snap, pid).iter().map(|m| Self::memo(fp, *m)).sum()
            };
            let idle = if status == "idle" { (now - b.status_since.max(c.last_input)).max(0.0) } else { 0.0 };
            // Ending a chat ends its terminal: never one that holds another chat, nor one Orbiterm was started from.
            let blocker = c.blocker.clone().or_else(|| {
                if per_root.get(&idx).is_some_and(|n| *n > 1) {
                    Some(t("cleanupNative.blocker.otherChat"))
                } else {
                    s.roots[idx].members.iter().any(|m| own_pids.contains(m) || runaways::is_orbiterm(*m)).then(|| t("cleanupNative.blocker.orbitermItself"))
                }
            });
            let pre = status == "idle" && idle >= idle_ms && !c.in_front && blocker.is_none();
            let mut kids = named.get(&idx).cloned().unwrap_or_default();
            kids.push((c.ai_name.clone(), Self::memo(fp, pid)));
            kids.sort_by(|x, y| y.1.cmp(&x.1));
            kids.truncate(3);
            let wt = host.worktree_info(&b.cwd);
            let folder_path = wt.as_ref().map_or(b.cwd.clone(), |w| w.main.clone());
            let mut line = Chat {
                id: b.id.clone(),
                ai: c.ai_name.clone(),
                ai_key: c.ai.clone(),
                title: c.title.clone(),
                folder: base_of(&folder_path),
                status: status.clone(),
                idle_ms: idle,
                mem: bytes as f64,
                kids: sized(&kids),
                pre,
                wt: wt.as_ref().filter(|w| w.linked).map(|w| w.branch.clone()),
                blocker,
            };
            if host.streamer_on() {
                line.title = host.streamer_fake("title", &c.title);
                line.folder = host.streamer_project(&folder_path);
                line.wt = line.wt.map(|w| host.streamer_fake("branch", &w));
            }
            rows.push(ChatRow {
                sid: b.id.clone(),
                pid,
                started: info.started,
                root: idx,
                status,
                bytes,
                pre,
                ai: c.ai.clone(),
                ai_name: c.ai_name.clone(),
                title: c.title.clone(),
                line,
            });
        }
        rows.sort_by(|a, b| {
            let (fa, fb) = (a.status == "idle", b.status == "idle");
            if fa != fb { fb.cmp(&fa) } else { b.bytes.cmp(&a.bytes) }
        });
        rows
    }

    /// The rows of the programs found in the app's sessions, each with the chat it belongs to.
    fn program_rows(&self, inner: &mut Inner, snap: &Snapshot, s: &Scan, jobs: &[Job], rows: &[ChatRow], now: f64) -> Vec<ProgRow> {
        let chat_of_pid: HashMap<Pid, &ChatRow> = rows.iter().rev().map(|r| (r.pid, r)).collect();

        let host = &self.host;
        let mut out: Vec<ProgRow> = Vec::new();
        for j in jobs {
            let root = &s.roots[j.root];
            if root.external {
                continue;
            }
            let d = Self::describe(inner, &j.sub, snap);
            let owner: Option<&ChatRow> = chat_of_pid.get(&j.base).copied().or_else(|| rows.iter().find(|r| r.root == j.root));
            let id = format!("{}:{}", j.pid, j.started);
            let (pct, recent, quiet_since) = Self::cpu_state(inner, &id, &j.sub, snap);
            let mut note: Option<String> = None;
            if let Some(o) = owner {
                if o.status == "busy" {
                    note = Some(tp("cleanupNative.note.using", &[("ai", &o.ai_name)]));
                } else if let (Some(ai), Some(ci)) = (snap.infos.get(&o.pid), snap.infos.get(&j.pid))
                    && (ci.started as f64 - ai.started as f64).abs() < 10_000_000.0 && j.bytes >= BIG {
                        note = Some(tp("cleanupNative.note.mayNeed", &[("ai", &o.ai_name)]));
                    }
            }
            let quiet = (now - quiet_since).max(0.0);
            let watching = d.kind == "test" && d.watching;
            let pre = watching && quiet >= 3_600_000.0 && owner.is_none_or(|o| o.status != "busy") && note.is_none();
            let cwd = proc::cwd(j.pid).or_else(|| proc::cwd(root.pid)).map_or_else(|| paths::home().to_string_lossy().into_owned(), |p| p.to_string_lossy().into_owned());
            let folder = if host.streamer_on() {
                host.streamer_project(&cwd)
            } else {
                base_of(&host.worktree_info(&cwd).map_or(cwd.clone(), |w| w.main))
            };
            let line = Program {
                id: id.clone(),
                kind: d.kind.clone(),
                name: d.name.clone(),
                mem: j.bytes as f64,
                pre,
                cpu: pct.round(),
                busy: recent >= 10.0,
                quiet_ms: quiet,
                folder,
                chat: owner.map(|o| o.sid.clone()),
                ports: j.ports.clone(),
                note,
                extra: d.compose.then(|| t("cleanupNative.extra.containers")),
                ..Default::default()
            };
            out.push(ProgRow { id, bytes: j.bytes, pre, chat: owner.map(|o| o.sid.clone()), line });
        }
        out
    }

    /// The rows of the leftovers and runaways.
    fn loose_rows(&self, inner: &mut Inner, snap: &Snapshot, loose: &Loose) -> Vec<ProgRow> {
        let host = &self.host;
        let mut out: Vec<ProgRow> = Vec::new();
        for (pid, sub, bytes) in &loose.trees {
            let Some(info) = snap.infos.get(pid) else { continue };
            let is_left = loose.left.iter().find(|l| l.pid == *pid);
            let item = loose.found.iter().find(|f| f.pid == *pid);
            let id = format!("{pid}:{}", info.started);
            let (pct, _, _) = Self::cpu_state(inner, &id, sub, snap);
            let home = paths::home().to_string_lossy().into_owned();
            let cwd = match is_left {
                Some(l) => if l.cwd.is_empty() { home } else { l.cwd.clone() },
                None => proc::cwd(*pid).map_or_else(String::new, |p| p.to_string_lossy().into_owned()),
            };
            let mut line = Program {
                id: id.clone(),
                mem: *bytes as f64,
                pre: is_left.is_some(),
                cpu: pct.round(),
                pid: Some(*pid),
                left: is_left.map(|l| format!("left:{}:{}", l.pid, l.started as i64)),
                ..Default::default()
            };
            if let Some(item) = item.filter(|i| i.cpu > 0.0) {
                line.kind = "flame".into();
                line.name = proc::name(*pid).unwrap_or_else(|| item.name.clone());
                line.burn = true;
                line.found = Some(burning(item.cpu_time, item.cpu));
                line.folder = t("cleanupNative.folder.noTerminal");
                if is_left.is_some() || (cfg!(windows) && !cwd.is_empty()) {
                    line.folder = if host.streamer_on() { host.streamer_project(&cwd) } else { base_of(&cwd) };
                }
            } else {
                let d = Self::describe(inner, sub, snap);
                line.kind = d.kind;
                line.name = d.name;
                line.found = Some(t("cleanupNative.where.left"));
                line.folder = if host.streamer_on() { host.streamer_project(&cwd) } else { base_of(&cwd) };
                if d.compose {
                    line.extra = Some(t("cleanupNative.extra.containers"));
                }
            }
            if is_left.is_some() && item.is_some() {
                line.found = Some(t("cleanupNative.where.left"));
            }
            line.ports = Self::ports_of(inner, sub, snap);
            out.push(ProgRow { id, bytes: *bytes, pre: is_left.is_some(), chat: None, line });
        }
        out
    }

    /// Whether a leftover or runaway came out of one of this app's terminals. On the Mac a leftover says so itself, and a
    /// runaway was part of a terminal's session (its own session leader isn't it: a service of launchd's is another app's);
    /// Runaways already left out another Orbiterm's. Windows has neither: only what a round saw in a terminal of ours counts,
    /// and never an AI.
    pub(super) fn loose_is_ours(&self, pid: Pid, started: u64, left: bool) -> bool {
        #[cfg(unix)]
        {
            let _ = started;
            // SAFETY: getsid only reads the process table.
            let sid = unsafe { libc::getsid(pid) };
            if left { self.host.own_leftover(pid) } else { sid > 1 && sid != pid }
        }
        #[cfg(not(unix))]
        {
            let _ = left;
            runaways::was_ours(pid, started) && !is_ai_process(pid)
        }
    }

    /// Whether ending the tree under `pid` would end what Clean Up never does: Orbiterm itself (or the installed one beside
    /// it), a session's own shell or daemon; on Windows also a process of the system's or an AI.
    pub(super) fn tree_refused(&self, pid: Pid) -> bool {
        let refused = self.never_ended();
        refused(pid) || proc::descendants(pid, 30).into_iter().any(refused)
    }

    pub(super) fn never_ended(&self) -> impl Fn(Pid) -> bool {
        let (own, daemons) = (self.host.own_pids(), self.host.daemons());
        move |p| own.contains(&p) || daemons.contains(&p) || runaways::is_orbiterm(p) || windows_refused(p) || (cfg!(windows) && is_ai_process(p))
    }
}
