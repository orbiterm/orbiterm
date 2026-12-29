//! The live processes: Claude's CPU and memory, and the other AI tools found running in terminals, each a session.

mod others;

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
