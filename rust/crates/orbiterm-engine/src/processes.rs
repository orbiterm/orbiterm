//! The live processes: Claude's CPU and memory, and the other AI tools found running in terminals, each a session.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Instant;

use orbiterm_base::proc::{self, Info};
use orbiterm_base::t;
use orbiterm_usage::cursor_hooks;

use crate::model::{OtherAI, Pending};
use crate::state::State;
use crate::support::*;
use orbiterm_base::ais::other_ai;
use orbiterm_base::now_ms;
use orbiterm_base::text::clip as clips;

static START: LazyLock<Instant> = LazyLock::new(Instant::now);

/// Seconds on a clock that only goes forward (the Swift engine's systemUptime).
pub fn uptime() -> f64 {
    START.elapsed().as_secs_f64()
}

/// Who started whom, for one look at the processes. The Mac is asked for each; on Windows each answer costs a list of
/// every process there is, so one list, made when first needed, serves the whole look.
#[derive(Default)]
struct Family {
    #[cfg(windows)]
    all: std::cell::OnceCell<proc::Snapshot>,
}

impl Family {
    #[cfg(windows)]
    fn children(&self, pid: i32) -> Vec<i32> {
        self.all.get_or_init(proc::snapshot).children.get(&pid).cloned().unwrap_or_default()
    }

    #[cfg(not(windows))]
    fn children(&self, pid: i32) -> Vec<i32> {
        proc::children(pid)
    }
}

const SHELL_NAMES: [&str; 5] = ["sh", "bash", "zsh", "fish", "dash"];

impl State {
    pub(crate) fn poll_processes(&mut self) {
        let now = uptime();
        let mut alive_pids: HashSet<i32> = HashSet::new();
        let mut dirty = false;
        for s in self.sessions.values_mut().filter(|s| s.live) {
            let Some(pid) = s.pid else { continue };
            let Some(info) = proc::info(pid) else { continue };
            alive_pids.insert(pid);
            if s.ppid != Some(info.ppid) || s.tty != info.tty {
                dirty = true;
            }
            s.ppid = Some(info.ppid);
            s.tty = info.tty.clone();
            if let Some(&(ns, at)) = self.cpu_seen.get(&pid)
                && now > at && info.cpu_time >= ns {
                    s.cpu = (info.cpu_time - ns) as f64 / ((now - at) * 1e9) * 100.0;
                }
            self.cpu_seen.insert(pid, (info.cpu_time, now));
            s.mem = (info.rss / 1_048_576) as i64;
            // /autocompact changed the window mid-session: the gauge follows within seconds, not at Claude's next reply.
            if !s.t.model.is_empty() {
                let limit = context_limit(Some(&s.t.model), &s.cwd);
                if limit != s.ctx_max {
                    s.ctx_max = limit;
                    dirty = true;
                }
            }
        }
        if dirty {
            self.state_dirty = true;
        }
        self.cpu_seen.retain(|p, _| alive_pids.contains(p));
        self.poll_others();
        self.match_tabs();
    }

    /// The other AI tools running in terminals, each a session: busy while it, or anything it runs, works the
    /// CPU (its screen redrawing as it streams, its tools; Codex's npm launcher only waits while its own binary works),
    /// idle once it has been quiet for 10 seconds; one that quits leaves the dashboard at once and is kept two more minutes
    /// as ended, so its window turns back into a terminal.
    fn poll_others(&mut self) {
        let now = uptime();
        let ms = now_ms();
        if self.codex_running() {
            self.refresh_codex_waits();
        } else {
            self.codex.waits.clear();
        }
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
                None => {
                    let mut o = OtherAI::new(&id, tool, pid);
                    if tool == "Antigravity" {
                        o.turn_open = Some(false);
                    }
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
                        // `--resume <id>` starts in that chat, and Cursor fires no sessionStart for it.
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
                    o.t.first_ts = info.started as f64 / 1000.0;
                    o.t.last_ts = ms;
                    o.status_since = ms;
                    self.state_dirty = true;
                    o
                }
            };
            // Its CPU and its descendants', each since the last look (one that started since counts from the next).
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
            // The screen alone draws 2-3 % all the time: more than that, with its servers and children counted whenever
            // they began, is a call at work (an MCP server, a web fetch in-process).
            if o.tool == "Cursor" && used >= 8.0 {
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
            let running = Self::running_command(pid, &family);
            let command = running.as_ref().map(|r| r.0.clone());
            if command != o.command {
                o.command = command;
                o.command_since = ms;
                self.state_dirty = true;
            }
            o.command_started = running.map_or(0.0, |r| r.1);
            if o.tool == "Codex" && !cwd.is_empty() {
                self.read_codex_log(&mut o, &cwd, info.started as f64 / 1_000_000.0, ms);
            }
            if o.tool == "Antigravity" && !cwd.is_empty() {
                self.read_antigravity(&mut o, &cwd);
            }
            if o.tool == "Cursor" {
                if !cwd.is_empty() {
                    o.cwd = cwd.clone();
                }
                self.read_cursor_events(&mut o);
            }
            if busy != o.busy || cwd != o.cwd || o.tty != info.tty || o.ppid != info.ppid {
                o.busy = busy;
                o.cwd = cwd;
                o.tty = info.tty.clone();
                o.ppid = info.ppid;
                self.state_dirty = true;
            }
            // Since when it shows what it shows (your.call's clock), its records' turn included, not only its CPU.
            let shown = self.other_status(&o, ms).0;
            if shown != o.shown {
                o.shown = shown;
                o.status_since = ms;
                self.state_dirty = true;
            }
            self.others.insert(id, o);
        }
        for o in self.others.values_mut().filter(|o| o.ended_at == 0.0 && !seen.contains(&o.id)) {
            o.ended_at = ms;
            o.busy = false;
            self.state_dirty = true;
        }
        // A Codex or an Antigravity just started has its limits at once, not at the next minute's read.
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

    /// The command a tool has a shell run right now (`zsh -lc "npm test"`), from its child processes, and when that shell started.
    fn running_command(pid: i32, family: &Family) -> Option<(String, f64)> {
        let mut level = family.children(pid);
        let mut found: Option<(String, f64)> = None;
        for _ in 0..3 {
            if level.is_empty() {
                break;
            }
            for &p in &level {
                let Some(name) = proc::name(p) else { continue };
                let name = name.to_lowercase();
                let name = name.strip_suffix(".exe").unwrap_or(&name);
                if !(SHELL_NAMES.contains(&name) || (cfg!(windows) && ["powershell", "pwsh", "cmd"].contains(&name))) {
                    continue;
                }
                let Some(args) = proc::arguments(p) else { continue };
                let Some(i) = args.iter().position(|a| ["-c", "-lc", "-ic"].contains(&a.as_str()) || (cfg!(windows) && ["-command", "/c", "/C"].contains(&a.as_str()))) else { continue };
                if i + 1 < args.len() {
                    found = Some((args[i + 1].clone(), proc::info(p).map_or(0.0, |x| x.started as f64 / 1000.0)));
                }
            }
            level = level.iter().flat_map(|p| family.children(*p)).collect();
        }
        found.map(|(line, started)| (clips(&line.replace('\n', " "), 120), started))
    }

    /// Its status: ended, or what its records say (over is the user's turn, unless its subagents still work, as Claude's
    /// background ones; a step waiting for the user's permission, its own or a subagent's, waits; without Antigravity's
    /// steps to tell, a tool call that runs nothing and burns nothing for a few seconds does), else busy while it works the
    /// CPU or runs a command.
    pub(crate) fn other_status(&self, o: &OtherAI, now: f64) -> (String, Option<String>) {
        let s = |v: &str| v.to_owned();
        if o.ended_at != 0.0 {
            return (s("ended"), None);
        }
        let command = Self::other_command(o);
        let Some(open) = o.turn_open else {
            return (s(if (o.tool != "Antigravity" && o.busy) || command.is_some() { "busy" } else { "idle" }), None);
        };
        if o.waits_for_user || o.agent_waiting.is_some() {
            let call = if o.waits_for_user { o.call.as_ref().map(|c| &c.1) } else { o.agent_waiting.as_ref() };
            let l = call.map_or_else(|| t("engine.pending.step"), |p| p.l.clone());
            return (s("waiting"), Some(format!("approval: {l}")));
        }
        // A recorded Codex turn is authoritative. UI redraws, MCP servers and leftover shells must not restart a completed
        // turn, nor does low CPU prove that an active tool needs approval.
        if o.tool == "Codex" {
            if open
                && let Some(command) = self.codex_wait(o) {
                    return (s("waiting"), Some(format!("approval: {command}")));
                }
            return (s(if open { "busy" } else { "idle" }), None);
        }
        // Cursor's hooks tell its turns exactly (beforeSubmitPrompt, stop). It asks before a shell command, an edit, a web
        // fetch or an MCP tool, and no hook says so: a call of those it has out that runs nothing (no shell below it, no
        // CPU) for a few seconds waits for the user (its screen draws all the time, 2-3 % CPU: no use as a sign). Its
        // subagents at work keep the session working after its turn.
        let agents_running = o.agents.iter().any(|a| a.running);
        if o.tool == "Cursor" {
            if open {
                let wait = o.call.as_ref().map_or(f64::INFINITY, |c| crate::cursor::cursor_ask_after(&c.1.c).unwrap_or(f64::INFINITY) * 1000.0);
                // A web, MCP or browser call waits on the network or a server of its own: one that works the CPU isn't asking.
                if let Some((id, call)) = &o.call
                    && !id.starts_with("cursor:tr:")
                        && command.is_none()
                        && now - call.t > wait
                        && (["bash", "edit"].contains(&call.c.as_str()) || now - o.child_cpu_at.max(o.cursor_work_at) > wait)
                    {
                        return (s("waiting"), Some(format!("approval: {}", call.l)));
                    }
                return (s("busy"), None);
            }
            return (s(if agents_running { "busy" } else { "idle" }), None);
        }
        if !open {
            return (s(if (o.tool != "Antigravity" && command.is_some()) || agents_running { "busy" } else { "idle" }), None);
        }
        if o.tool != "Antigravity" && !o.steps_known && command.is_none() && !o.busy
            && let Some((_, call)) = &o.call
                && now - call.t > 4000.0 {
                    return (s("waiting"), Some(format!("approval: {}", call.l)));
                }
        (s("busy"), None)
    }

    /// The command it has a shell run, when that's work. Where its records tell its turns (Codex, Antigravity), a shell
    /// started before its last turn, or with none yet, is a server it keeps by it (an MCP server under `sh -c npx ...`) and
    /// would show it working for good. A turn counts from a few seconds after the tool's start: one it resumed began
    /// earlier, and the servers it starts with would pass for that turn's commands.
    pub(crate) fn other_command(o: &OtherAI) -> Option<&str> {
        let c = o.command.as_deref()?;
        if o.tool == "Antigravity" || o.tool == "Codex" || o.tool == "Cursor" {
            return (o.turn_open == Some(true) && o.turn_start > 0.0 && o.command_started >= o.turn_start.max(o.t.first_ts + 5000.0)).then_some(c);
        }
        Some(c)
    }

    /// The pending tool an other-AI session runs now: a shell of its own right now, else the call its log has it on.
    pub(crate) fn other_running(o: &OtherAI) -> Option<Pending> {
        // Cursor's hooks name its call exactly; its shell child's own line is a long wrapper script.
        if o.tool == "Cursor" && o.call.is_some() {
            return o.call.as_ref().map(|c| c.1.clone());
        }
        Self::other_command(o).map(|c| Pending::new("Bash", "bash", c, o.command_since)).or_else(|| o.call.as_ref().map(|c| c.1.clone()))
    }

    /// Ties each session to the in-app terminal it runs in.
    pub(crate) fn match_tabs(&mut self) {
        let mut dirty = false;
        for s in self.sessions.values_mut() {
            let tab = if s.live { s.ppid.and_then(|p| self.app_shells.get(&p).cloned()) } else { None };
            if tab != s.host_tab {
                dirty = true;
            }
            s.host_tab = tab;
        }
        for o in self.others.values_mut() {
            // Codex may be behind an npm/node launcher: walk up to the shell instead of requiring its direct parent to be
            // the app's shell.
            let mut tab = None;
            let mut pid = o.pid;
            if o.ended_at == 0.0 {
                for _ in 0..8 {
                    if let Some(hit) = self.app_shells.get(&pid) {
                        tab = Some(hit.clone());
                        break;
                    }
                    match proc::parent(pid) {
                        Some(parent) if parent > 1 => pid = parent,
                        _ => break,
                    }
                }
            }
            if tab != o.host_tab {
                dirty = true;
            }
            o.host_tab = tab;
        }
        if dirty {
            self.state_dirty = true;
        }
    }
}
