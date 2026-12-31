//! The other AI tools' processes: found, measured and let go.
use super::*;

impl State {
    /// The other AI tools running in terminals, each a session: busy while it, or anything it runs, works the
    /// CPU (its screen redrawing as it streams, its tools; Codex's npm launcher only waits while its own binary works),
    /// idle once it has been quiet for 10 seconds; one that quits leaves the dashboard at once and is kept two more minutes
    /// as ended, so its window turns back into a terminal.
    pub(super) fn poll_others(&mut self) {
        let now = uptime();
        let ms = now_ms();
        if self.codex_running() {
            self.refresh_codex_waits();
        } else {
            self.codex.waits.clear();
        }
        let found = running_ais();
        let family = Family::default();
        let mut seen: HashSet<String> = HashSet::new();
        let mut measured: HashSet<i32> = HashSet::new();
        // A launcher's child is the same session (Codex's Node script starts Codex's own binary).
        let mut order: Vec<(i32, &'static str, Info)> = found.iter().map(|(p, (t, i))| (*p, *t, i.clone())).collect();
        order.sort_by_key(|(_, _, i)| i.started);
        for (pid, tool, info) in order {
            if found.contains_key(&info.ppid) {
                continue;
            }
            let id = format!("ai:{pid}:{}", info.started);
            seen.insert(id.clone());
            let mut o = match self.others.remove(&id) {
                Some(mut known) => {
                    // Missed for one look, not gone: it is the same session again, not an ended one for good.
                    if known.ended_at != 0.0 {
                        known.ended_at = 0.0;
                        self.state_dirty = true;
                    }
                    known
                }
                None => self.new_other(&id, tool, pid, &info, ms),
            };
            self.look_at_other(&mut o, pid, &info, &family, now, ms, &mut measured);
            self.others.insert(id, o);
        }
        for o in self.others.values_mut().filter(|o| o.ended_at == 0.0 && !seen.contains(&o.id)) {
            o.ended_at = ms;
            o.busy = false;
            self.state_dirty = true;
        }
        self.others_usage();
        let before = self.others.len();
        self.others.retain(|_, o| o.ended_at == 0.0 || ms - o.ended_at < 120_000.0);
        let alive: HashSet<String> = self.others.keys().cloned().collect();
        self.agy.confirms.retain(|k, _| alive.contains(k));
        self.agy.turns.retain(|k, _| alive.contains(k));
        self.agy.log_looked.retain(|k, _| alive.contains(k));
        self.codex.output_at.retain(|k, _| alive.contains(k));
        if self.others.len() != before {
            self.state_dirty = true;
        }
        self.other_cpu.retain(|p, _| measured.contains(p));
    }

    /// What it does now: its CPU, its folder, its command and what its own records say.
    #[allow(clippy::too_many_arguments)]
    fn look_at_other(&mut self, o: &mut OtherAI, pid: i32, info: &Info, family: &Family, now: f64, ms: f64, measured: &mut HashSet<i32>) {
        self.measure_other(o, pid, info, family, now, ms, measured);
        // The screen alone draws 2-3 % all the time: more than that, with its servers and children counted whenever
        // they began, is a call at work (an MCP server, a web fetch in-process).
        if o.tool == "Cursor" && o.cpu >= 8.0 {
            o.cursor_work_at = ms;
        }
        o.mem = (info.rss / 1_048_576) as i64;
        if o.cpu >= 1.0 {
            o.busy_until = ms + 10_000.0;
        }
        let busy = ms < o.busy_until;
        if busy {
            o.t.last_ts = ms;
        }
        let cwd = proc::cwd(pid).map_or_else(|| o.cwd.clone(), |p| p.to_string_lossy().into_owned());
        let running = Self::running_command(pid, family);
        let command = running.as_ref().map(|r| r.0.clone());
        if command != o.command {
            o.command = command;
            o.command_since = ms;
            self.state_dirty = true;
        }
        o.command_started = running.map_or(0.0, |r| r.1);
        if o.tool == "Codex" && !cwd.is_empty() {
            self.read_codex_log(o, &cwd, info.started as f64 / 1_000_000.0, ms);
        }
        if o.tool == "Antigravity" && !cwd.is_empty() {
            self.read_antigravity(o, &cwd);
        }
        if o.tool == "Cursor" {
            if !cwd.is_empty() {
                o.cwd = cwd.clone();
            }
            self.read_cursor_events(o);
        }
        if busy != o.busy || cwd != o.cwd || o.tty != info.tty || o.ppid != info.ppid {
            o.busy = busy;
            o.cwd = cwd;
            o.tty = info.tty.clone();
            o.ppid = info.ppid;
            self.state_dirty = true;
        }
        // Since when it shows what it shows (your.call's clock), its records' turn included, not only its CPU.
        let shown = self.other_status(o, ms).0;
        if shown != o.shown {
            o.shown = shown;
            o.status_since = ms;
            self.state_dirty = true;
        }
    }

    /// One seen for the first time.
    fn new_other(&mut self, id: &str, tool: &'static str, pid: i32, info: &Info, ms: f64) -> OtherAI {
        let mut o = OtherAI::new(id, tool, pid);
        if tool == "Antigravity" {
            o.turn_open = Some(false);
        }
        o.codex_alone = tool == "Codex" && proc::arguments(pid).is_some_and(|a| a.iter().take_while(|w| *w != "--").any(|w| w == "--no-daemon"));
        // A Cursor's hooks go in when it is first seen too (it may be installed after Orbiterm started).
        if tool == "Cursor" {
            if !self.host.read_only() {
                cursor_hooks::install();
            }
            // With its hooks in, its turns are told exactly: idle until one begins (its CPU, 2-3 % always, says
            // nothing). Not for one that began before they went in: it never read them, and its CPU is all there is.
            if cursor_hooks::installed_at().is_some_and(|at| at < info.started as f64 / 1000.0) {
                o.turn_open = Some(false);
            }
            Self::cursor_resumed(&mut o, pid, info);
        }
        o.t.first_ts = info.started as f64 / 1000.0;
        o.t.last_ts = ms;
        o.status_since = ms;
        self.state_dirty = true;
        o
    }

    /// `--resume <id>` starts in that chat, and Cursor fires no sessionStart for it.
    fn cursor_resumed(o: &mut OtherAI, pid: i32, info: &Info) {
        if let Some(args) = proc::arguments(pid)
            && let Some(i) = args.iter().position(|a| a == "--resume" || a.starts_with("--resume=")) {
                let conv = match args[i].strip_prefix("--resume=") {
                    Some(v) => v.to_owned(),
                    None => args.get(i + 1).cloned().unwrap_or_default(),
                };
                if crate::chat_paths::is_session_id(&conv) {
                    let log = cursor_hooks::log(&conv);
                    // From this process's own start: a turn it is in the middle of still counts.
                    o.log_offset = cursor_hooks::offset(&log, info.started as f64 / 1000.0 - 2000.0);
                    o.log = Some(log.to_string_lossy().into_owned());
                    o.conv_id = Some(conv);
                }
            }
    }

    /// Its CPU and its descendants', each since the last look (one that started since counts from the next).
    #[allow(clippy::too_many_arguments)]
    fn measure_other(&mut self, o: &mut OtherAI, pid: i32, info: &Info, family: &Family, now: f64, ms: f64, measured: &mut HashSet<i32>) {
        let mut used = 0.0;
        let mut level = vec![pid];
        for _ in 0..5 {
            if level.is_empty() {
                break;
            }
            for &p in &level {
                let Some(i) = (if p == pid { Some(info.clone()) } else { proc::info(p) }) else { continue };
                if let Some(&(ns, at)) = self.other_cpu.get(&p)
                    && now > at && i.cpu_time >= ns {
                        let share = (i.cpu_time - ns) as f64 / ((now - at) * 1e9) * 100.0;
                        used += share;
                        // A command it started, past the helpers it starts with: its work counts after the turn too.
                        if p != pid && share >= 1.0 && i.started as f64 / 1000.0 >= o.t.first_ts + 5000.0 {
                            o.child_cpu_at = ms;
                        }
                    }
                self.other_cpu.insert(p, (i.cpu_time, now));
                measured.insert(p);
            }
            level = level.iter().flat_map(|p| family.children(*p)).collect();
        }
        o.cpu = used;
    }

    /// A Codex or an Antigravity just started has its limits at once, not at the next minute's read.
    fn others_usage(&mut self) {
        let codex_running = self.codex_running();
        if codex_running && !self.usage.codex_was_running {
            self.refresh_codex_usage();
        }
        self.usage.codex_was_running = codex_running;
        let model = self.others.values().filter(|o| o.tool == "Antigravity" && !o.t.model.is_empty()).max_by(|a, b| a.t.last_ts.total_cmp(&b.t.last_ts)).map(|o| o.t.model.clone());
        if let Some(model) = model.filter(|m| *m != self.usage.agy_model) {
            self.usage.agy_model = model;
            self.state_dirty = true;
        }
        let agy_running = self.agy_running();
        if agy_running && !self.usage.agy_was_running {
            self.refresh_agy_usage();
        }
        self.usage.agy_was_running = agy_running;
    }
}

/// The AI tools with a terminal: their name and their process, by pid.
fn running_ais() -> HashMap<i32, (&'static str, Info)> {
    let mut found: HashMap<i32, (&'static str, Info)> = HashMap::new();
    for pid in proc::all() {
        let Some(tool) = other_ai(pid) else { continue };
        let Some(info) = proc::info(pid) else { continue };
        // The Mac needs a terminal for it; Windows has none to ask for.
        if !info.mine || (info.tty.is_none() && !cfg!(windows)) {
            continue;
        }
        found.insert(pid, (tool, info));
    }
    found
}
