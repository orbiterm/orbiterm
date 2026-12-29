//! The state as the dashboard and the native windows read it (RadarEngine.swift's snapshot).

use std::collections::HashMap;

use orbiterm_usage::{agy_usage, limits};
use serde_json::{Value, json};

use crate::WorktreeInfo;
use crate::claude::file_stat;
use crate::model::{FileHeat, OtherAI, Pending, Session, SubAgent};
use crate::state::{MIN, State};
use crate::support::*;
use orbiterm_base::now_ms;
use orbiterm_base::text::clip as clips;
use orbiterm_usage::prices::short_model;
use orbiterm_base::folders::{last_part, tildify};
use crate::view::*;

fn status_order(s: &str) -> i32 {
    match s {
        "waiting" => 0,
        "idle" => 1,
        "busy" => 2,
        _ => 3,
    }
}

/// The CPU a card shows: whole percents, so its jitter alone is no change of the state (a trace of it stays one).
fn shown_cpu(cpu: f64) -> f64 {
    if cpu > 0.0 && cpu < 0.5 { 0.1 } else { cpu.round() }
}

/// The session's name, or its folder's with the start of its id.
fn display_name(s: &Session) -> String {
    if s.name.is_empty() {
        let folder = last_part(&s.cwd);
        clips(&format!("{folder}-{}", s.id.chars().take(2).collect::<String>()), 24)
    } else {
        s.name.clone()
    }
}

/// A linked worktree as the cards say it.
fn linked_worktree(w: &WorktreeInfo) -> Option<WorktreeInfo> {
    w.linked.then(|| WorktreeInfo { main: cwd_label(Some(&w.main)), top: cwd_label(Some(&w.top)), ..w.clone() })
}

fn pending_list(t: &crate::model::Track, now: f64) -> Vec<Pending> {
    t.pending.iter().filter(|(_, p)| now - p.t < 3.0 * 3_600_000.0).map(|(_, p)| p.clone()).collect()
}

fn mem_tree(pid: i32) -> Option<(u64, Vec<(String, u64)>)> {
    crate::memory::tree_of(pid).map(|t| (t.bytes, t.top))
}

pub struct Snapshot {
    pub state: StateView,
    pub briefs: Vec<SessionBrief>,
}

/// What the chats add to a snapshot, one after the other.
struct Rows {
    list: Vec<SessionView>,
    briefs: Vec<SessionBrief>,
    running_agents: i64,
    pending_by_cat: HashMap<String, i64>,
}

/// The last half hour, minute by minute (each kind of tool's for a quarter of an hour).
struct Sparks {
    cats: HashMap<String, Vec<i64>>,
    tools: Vec<i64>,
    tok: Vec<i64>,
    cost: Vec<f64>,
}

impl State {
    pub(crate) fn status_of(s: &Session, now: f64) -> &'static str {
        if s.live {
            return match s.reg.as_deref() {
                // "shell": Claude's turn is over and only a background shell (a server, a watcher) is still running.
                Some("idle" | "shell") => "idle",
                Some("waiting") => "waiting",
                _ => "busy",
            };
        }
        if now - s.t.last_ts < 90_000.0 { "busy" } else { "ended" }
    }

    fn agent_view(a: &SubAgent, now: f64) -> AgentView {
        // A finished agent is "ended" and leaves the map at once. One still open is "running" while it has a tool call
        // out, a model call open (it can be silent for 13 minutes inside one) or wrote within 3 minutes; else "parked"
        // (dim, not orbiting) until 30 minutes of silence. The chat's own busy/idle no longer matters: Claude keeps a chat
        // "busy" for as long as any background agent lives.
        let quiet = now - a.t.last_ts;
        let alive = !a.ended() && (quiet < 30.0 * MIN || (!a.t.pending.is_empty() && quiet < 180.0 * MIN));
        let running = alive && (!a.t.pending.is_empty() || a.in_flight || quiet < 3.0 * MIN);
        AgentView {
            id: a.id.clone(),
            sid: a.sid.clone(),
            desc: if a.desc.is_empty() { if a.kind.is_empty() { a.id.chars().take(8).collect() } else { a.kind.clone() } } else { a.desc.clone() },
            kind: a.kind.clone(),
            model: short_model(Some(&a.t.model)),
            bg: a.bg,
            running,
            parked: Some(alive && !running),
            ended: Some(a.ended()),
            first_ts: a.t.first_ts,
            last_ts: a.t.last_ts,
            tools: a.t.tools,
            errors: a.t.errors,
            web: a.t.web,
            cost: a.t.cost,
            tok: a.t.tok,
            pending: pending_list(&a.t, now),
            is_loop: a.t.is_loop(),
            last: a.t.last.clone(),
        }
    }

    pub(crate) fn snapshot(&mut self) -> Snapshot {
        let now = now_ms();
        let mut rows = Rows {
            list: Vec::new(),
            briefs: Vec::new(),
            running_agents: 0,
            pending_by_cat: CATS.iter().map(|c| ((*c).to_owned(), 0)).collect(),
        };
        let mut agents_by_session: HashMap<&str, Vec<&SubAgent>> = HashMap::new();
        for a in self.agents.values() {
            agents_by_session.entry(a.sid.as_str()).or_default().push(a);
        }

        let mut dismissed_clear: Vec<String> = Vec::new();
        for s in self.sessions.values() {
            if let Some(&ended) = self.dismissed.get(&s.id) {
                match s.pid {
                    Some(pid) if s.live && pid != ended => dismissed_clear.push(s.id.clone()),
                    _ => continue,
                }
            }
            let mine = agents_by_session.get(s.id.as_str()).map_or(&[][..], Vec::as_slice);
            self.claude_row(s, mine, now, &mut rows);
        }
        for id in dismissed_clear {
            self.dismissed.remove(&id);
        }

        // The other AI tools, after Claude's (a window with both shows Claude): what Claude's sessions show, minus what
        // only its transcript would tell.
        for o in self.others.values() {
            if self.dismissed.get(&o.id) == Some(&o.pid) {
                continue;
            }
            self.other_row(o, now, &mut rows);
        }
        rows.list.sort_by(|a, b| status_order(&a.status).cmp(&status_order(&b.status)).then(b.last_ts.total_cmp(&a.last_ts)).then_with(|| a.id.cmp(&b.id)));
        // The sessions come out of a map in any order: the same ones are the same list.
        rows.briefs.sort_by(|a, b| a.id.cmp(&b.id));

        let sparks = self.sparks(now);
        let files = self.hot_files(now);
        let totals = self.totals(&rows, &sparks);
        let g = &self.g;
        let mut by_model: Vec<&crate::model::ModelAgg> = g.by_model.values().collect();
        by_model.sort_by(|a, b| b.cost.total_cmp(&a.cost).then_with(|| (&a.tool, &a.model).cmp(&(&b.tool, &b.model))));
        let by_model: Vec<ModelView> = by_model
            .into_iter()
            .map(|m| ModelView { model: m.model.clone(), tool: m.tool.clone(), priced: m.priced, cost: m.cost, calls: m.calls, tok: m.tok })
            .collect();
        fn rev<T: Clone>(n: usize, v: &[T]) -> Vec<T> {
            v[v.len().saturating_sub(n)..].iter().rev().cloned().collect()
        }
        let research: Vec<Research> = rev(30, &g.research);
        let shells: Vec<ShellCall> = rev(14, &g.shells);
        let ticker: Vec<TickerItem> = g.ticker[g.ticker.len().saturating_sub(200)..].to_vec();
        let (by_cat, last_by_cat) = (g.by_cat.clone(), g.last_by_cat.clone());

        let limits_json = self.read_limits();
        let limits_by_ai = self.limits_by_ai(now, limits_json.clone());
        Snapshot {
            state: StateView {
                day0: self.day0,
                booted: self.booted,
                app: true,
                sessions: rows.list,
                totals,
                by_cat,
                last_by_cat,
                pending_by_cat: rows.pending_by_cat,
                cat_spark: sparks.cats,
                tool_spark: sparks.tools,
                tok_spark: sparks.tok,
                cost_spark: sparks.cost,
                by_model,
                research,
                shells,
                ticker,
                files,
                limits: limits_json,
                limits_by_ai,
            },
            briefs: rows.briefs,
        }
    }

    /// One Claude chat: its card, its brief for the window, and what it adds to the counts.
    fn claude_row(&self, s: &Session, mine: &[&SubAgent], now: f64, rows: &mut Rows) {
        // A compacted conversation shows once, as the session it continues in.
        if s.superseded_by.is_some() && !s.live {
            return;
        }
        // Claude quit (Ctrl+C, /exit, its terminal closed): the chat leaves the dashboard now, its planet blowing up.
        // Its window still hears that it ended, and it comes back if the conversation is resumed.
        if !s.live && s.ended_at > 0.0 {
            if now - s.t.last_ts >= 30.0 * MIN {
                return;
            }
            let fallback = if s.title.is_empty() { &s.last_prompt } else { &s.title };
            let mut brief = SessionBrief {
                id: s.id.clone(),
                name: if s.name.is_empty() { s.id.chars().take(8).collect() } else { s.name.clone() },
                title: self.host.chat_title(&s.id, None, fallback),
                status: "ended".into(),
                cwd: s.cwd.clone(),
                pid: s.pid,
                ..Default::default()
            };
            brief.model = short_model(Some(&s.t.model));
            brief.effort = s.effort.clone();
            brief.ctx = s.ctx;
            brief.ctx_max = s.ctx_max;
            brief.cost = s.t.cost;
            brief.tools = s.t.tools;
            brief.web = s.t.web;
            brief.errors = s.t.errors;
            brief.status_since = s.ended_at;
            rows.briefs.push(brief);
            return;
        }
        let mut status = Self::status_of(s, now);
        // Claude ended its turn to wait for its background subagents: not the user's turn yet. Nor right after one has
        // finished; Claude picks its result up a moment later.
        if status == "idle"
            && mine.iter().any(|a| a.bg && !a.ended() && (!a.t.pending.is_empty() || a.in_flight || now - a.t.last_ts < 3.0 * MIN || now - a.t.last_ts < 20_000.0))
        {
            status = "busy";
        }
        let host: Option<String> = if s.host_tab.is_some() { Some("app".into()) } else if s.live { Some("term".into()) } else { None };
        if !s.live && now - s.t.last_ts >= 30.0 * MIN {
            return;
        }
        let mut subs: Vec<AgentView> = mine.iter().map(|a| Self::agent_view(a, now)).filter(|a| a.running || a.parked == Some(true) || now - a.last_ts < 15.0 * MIN).collect();
        subs.sort_by(|a, b| b.running.cmp(&a.running).then(b.last_ts.total_cmp(&a.last_ts)).then_with(|| a.id.cmp(&b.id)));
        let n_run = subs.iter().filter(|a| a.running).count() as i64;
        rows.running_agents += n_run;
        let pending = pending_list(&s.t, now);
        for p in &pending {
            *rows.pending_by_cat.entry(p.c.clone()).or_default() += 1;
        }
        for a in &subs {
            for p in &a.pending {
                *rows.pending_by_cat.entry(p.c.clone()).or_default() += 1;
            }
        }
        let spark = s.t.spark.shown(now);
        let mut flags: Vec<String> = Vec::new();
        if s.t.is_loop() || subs.iter().any(|a| a.is_loop) {
            flags.push("loop?".into());
        }
        if status == "busy" && pending.iter().any(|p| now - p.t > 3.0 * MIN) {
            flags.push("slow tool".into());
        }
        if s.ctx_max > 0.0 && s.ctx as f64 / s.ctx_max > 0.8 {
            flags.push("ctx 80%+".into());
        }
        let wt = self.host.worktree_info(&s.cwd);
        let memtree = s.pid.and_then(mem_tree);
        let title = self.host.chat_title(&s.id, None, &s.title);
        rows.list.push(SessionView {
            id: s.id.clone(),
            name: display_name(s),
            tool: "Claude Code".into(),
            title,
            last_prompt: s.last_prompt.clone(),
            cwd: cwd_label(Some(&s.cwd)),
            branch: s.branch.clone(),
            wt: wt.as_ref().and_then(linked_worktree),
            model: short_model(Some(&s.t.model)),
            effort: s.effort.clone(),
            status: status.into(),
            live: s.live,
            status_since: if s.live { s.status_since } else if s.ended_at > 0.0 { s.ended_at } else { s.t.last_ts },
            cpu: shown_cpu(s.cpu),
            mem: s.mem,
            kind: s.kind.clone(),
            entry: s.entry.clone(),
            first_ts: s.t.first_ts,
            last_ts: s.t.last_ts,
            ctx: s.ctx,
            ctx_max: s.ctx_max,
            turn_ms: s.turn_ms,
            tok: s.t.tok,
            cost: s.t.cost,
            tools: s.t.tools,
            errors: s.t.errors,
            web: s.t.web,
            prompts: s.t.prompts,
            by_cat: s.t.by_cat.clone(),
            pending: pending.clone(),
            spark: spark.clone(),
            flags,
            agents: subs,
            agents_running: n_run,
            waiting_for: s.waiting_for.clone(),
            tty: s.tty.clone(),
            pid: s.pid.map(i64::from),
            mem_tree: memtree.as_ref().map(|m| m.0),
            mem_top: memtree.map(|m| m.1),
            host: host.clone(),
            tab: s.host_tab.clone(),
            last: s.t.last.clone(),
            conv_id: None,
        });
        let fallback = if s.title.is_empty() { &s.last_prompt } else { &s.title };
        let mut brief = SessionBrief {
            id: s.id.clone(),
            name: if s.name.is_empty() { s.id.chars().take(8).collect() } else { s.name.clone() },
            title: self.host.chat_title(&s.id, None, fallback),
            status: status.into(),
            waiting_for: s.waiting_for.clone(),
            cwd: s.cwd.clone(),
            live: s.live,
            pid: s.pid,
            host,
            tab: s.host_tab.clone(),
            ..Default::default()
        };
        brief.account = s.account.clone();
        // Only a hit of the process running it now: after a switch, the old account's error is still the transcript's
        // last record until the next reply, and it is not the new account's.
        brief.limit_hit = s.limit_hit_at > 0.0 && s.limit_hit_at >= s.proc_started_at && s.live && now - s.limit_hit_at < 6.0 * 3_600_000.0;
        brief.model = short_model(Some(&s.t.model));
        brief.effort = s.effort.clone();
        brief.fresh = s.last_prompt.is_empty() && s.title.is_empty() && s.t.prompts == 0;
        brief.ctx = s.ctx;
        brief.ctx_max = s.ctx_max;
        brief.cost = s.t.cost;
        brief.tools = s.t.tools;
        brief.web = s.t.web;
        brief.errors = s.t.errors;
        brief.status_since = if s.live { s.status_since } else { s.t.last_ts };
        brief.turn_ms = s.turn_ms;
        brief.spark = spark;
        brief.agents_running = n_run;
        let running = s.t.pending.first().map(|p| p.1.clone()).or_else(|| mine.iter().find_map(|a| a.t.pending.first().map(|p| p.1.clone())));
        if let Some(p) = running.filter(|p| now - p.t < 3.0 * 3_600_000.0) {
            brief.action_name = p.n;
            brief.action_cat = p.c;
            brief.action_label = p.l;
            brief.action_since = p.t;
        }
        rows.briefs.push(brief);
    }

    /// One chat of another AI: what Claude's show, minus what only its transcript would tell.
    fn other_row(&self, o: &OtherAI, now: f64, rows: &mut Rows) {
        let live = o.ended_at == 0.0;
        // What it runs: a shell of its own right now, else the tool call its log has it on.
        let running = Self::other_running(o);
        let (status, waiting) = self.other_status(o, now);
        // Its subagents end with it.
        let agents: Vec<AgentView> = if live {
            o.agents.clone()
        } else {
            o.agents.iter().cloned().map(|mut a| {
                a.running = false;
                a.pending.clear();
                a
            }).collect()
        };
        let agents_running = agents.iter().filter(|a| a.running).count() as i64;
        rows.running_agents += agents_running;
        if live {
            for p in running.iter().chain(agents.iter().flat_map(|a| a.pending.iter())) {
                *rows.pending_by_cat.entry(p.c.clone()).or_default() += 1;
            }
        }
        let host: Option<String> = if o.host_tab.is_some() { Some("app".into()) } else if live { Some("term".into()) } else { None };
        let folder = last_part(&o.cwd).to_owned();
        let spark = o.t.spark.shown(now);
        let flags: Vec<String> = if o.ctx_max > 0.0 && o.ctx as f64 / o.ctx_max > 0.8 { vec!["ctx 80%+".into()] } else { Vec::new() };
        let conv = o.conv_id.clone().or_else(|| if o.tool == "Codex" { o.log.as_deref().and_then(orbiterm_usage::codex_hooks::session_of_log) } else { None });
        let title_fallback = if o.title.is_empty() { folder.clone() } else { o.title.clone() };
        let title = self.host.chat_title(&o.id, conv.as_deref(), &title_fallback);
        let wt = self.host.worktree_info(&o.cwd);
        let memtree = mem_tree(o.pid);
        if live {
            rows.list.push(SessionView {
                id: o.id.clone(),
                name: o.tool.clone(),
                tool: o.tool.clone(),
                title: title.clone(),
                last_prompt: o.prompt.clone(),
                cwd: cwd_label(Some(&o.cwd)),
                branch: wt.as_ref().map(|w| w.branch.clone()).unwrap_or_default(),
                wt: wt.as_ref().and_then(linked_worktree),
                model: if o.t.model.is_empty() { o.tool.clone() } else { o.t.model.clone() },
                effort: o.effort.clone(),
                status: status.clone(),
                live,
                status_since: o.status_since,
                cpu: shown_cpu(o.cpu),
                mem: o.mem,
                kind: String::new(),
                entry: String::new(),
                first_ts: o.t.first_ts,
                last_ts: o.t.last_ts,
                ctx: o.ctx,
                ctx_max: o.ctx_max,
                turn_ms: 0.0,
                tok: o.t.tok,
                cost: 0.0,
                tools: o.t.tools,
                errors: o.t.errors,
                web: o.t.web,
                prompts: o.t.prompts,
                by_cat: o.t.by_cat.clone(),
                pending: running.iter().cloned().collect(),
                spark: spark.clone(),
                flags,
                agents,
                agents_running,
                waiting_for: waiting.clone(),
                tty: o.tty.clone(),
                pid: Some(i64::from(o.pid)),
                mem_tree: memtree.as_ref().map(|m| m.0),
                mem_top: memtree.map(|m| m.1),
                host: host.clone(),
                tab: o.host_tab.clone(),
                last: running.clone(),
                conv_id: Some(o.conv_id.clone()),
            });
        }
        // A Codex's conversation is its log's: the chats list shows a running one once, as that saved conversation.
        let brief_fallback = if !o.title.is_empty() { o.title.clone() } else if o.prompt.is_empty() { folder.clone() } else { o.prompt.clone() };
        let mut brief = SessionBrief {
            id: o.id.clone(),
            name: o.tool.clone(),
            title: self.host.chat_title(&o.id, conv.as_deref(), &brief_fallback),
            status,
            waiting_for: waiting,
            cwd: o.cwd.clone(),
            live,
            pid: Some(o.pid),
            host,
            tab: o.host_tab.clone(),
            conv_id: conv,
            ..Default::default()
        };
        brief.model = if o.t.model.is_empty() { o.tool.clone() } else { o.t.model.clone() };
        brief.effort = o.effort.clone();
        brief.fresh = o.prompt.is_empty() && o.title.is_empty() && o.turns == 0;
        brief.ctx = o.ctx;
        brief.ctx_max = o.ctx_max;
        brief.tools = o.t.tools;
        brief.web = o.t.web;
        brief.errors = o.t.errors;
        brief.spark = spark;
        brief.agents_running = agents_running;
        brief.status_since = if live { o.status_since } else { o.ended_at };
        if let Some(r) = running {
            brief.action_name = r.n;
            brief.action_cat = r.c;
            brief.action_label = r.l;
            brief.action_since = r.t;
        }
        rows.briefs.push(brief);
    }

    /// The last half hour, minute by minute.
    fn sparks(&mut self, now: f64) -> Sparks {
        let m0 = (now / MIN) as i64;
        self.g.minutes.retain(|k, _| *k >= m0 - 90);
        let mut cat_spark: HashMap<String, Vec<i64>> = CATS.iter().map(|c| ((*c).to_owned(), Vec::new())).collect();
        let (mut tool_spark, mut tok_spark, mut cost_spark): (Vec<i64>, Vec<i64>, Vec<f64>) = (Vec::new(), Vec::new(), Vec::new());
        for k in (m0 - 29)..=m0 {
            let b = self.g.minutes.get(&k);
            tool_spark.push(b.map_or(0, |b| b.tools));
            tok_spark.push(b.map_or(0, |b| b.tok));
            cost_spark.push((b.map_or(0.0, |b| b.cost) * 10_000.0).round() / 10_000.0);
            if k > m0 - 15 {
                for (i, c) in CATS.iter().enumerate() {
                    if let Some(list) = cat_spark.get_mut(*c) {
                        list.push(b.map_or(0, |b| b.cats[i]));
                    }
                }
            }
        }
        Sparks { cats: cat_spark, tools: tool_spark, tok: tok_spark, cost: cost_spark }
    }

    /// The files most written and read today, those two chats write at first.
    fn hot_files(&self, now: f64) -> Vec<FileView> {
        // A collision: two chats wrote the file in the last 20 minutes. A chat and its own subagents are one chat (they
        // were taken for two), and `clash` names the chats, for their cards' warning.
        let mut heat: Vec<(&String, &FileHeat, Vec<String>)> = self
            .g
            .files
            .iter()
            .map(|(path, f)| {
                let mut chats: Vec<String> = Vec::new();
                if f.editors.len() > 1 {
                    for e in f.editors.iter().filter(|e| now - e.at < 20.0 * MIN) {
                        if !chats.contains(&e.sid) {
                            chats.push(e.sid.clone());
                        }
                    }
                    chats.sort();
                }
                (path, f, chats)
            })
            .collect();
        // Files alike in all of it keep one order (by name), so the same state is the same list.
        heat.sort_by(|a, b| {
            let (wa, wb) = (a.1.w * 3 + a.1.r, b.1.w * 3 + b.1.r);
            (b.2.len() > 1).cmp(&(a.2.len() > 1)).then(wb.cmp(&wa)).then(b.1.last.total_cmp(&a.1.last)).then_with(|| a.0.cmp(b.0))
        });
        heat.into_iter()
            .take(14)
            .map(|(path, f, chats)| {
                let clash = if chats.len() > 1 { chats } else { Vec::new() };
                FileView {
                    p: tildify(path),
                    short: short_path(Some(path)),
                    r: f.r,
                    w: f.w,
                    last: f.last,
                    collision: !clash.is_empty(),
                    clash,
                    editors: f.editors.iter().map(|e| EditorView { s: e.sid.clone(), a: e.agent.clone() }).collect(),
                }
            })
            .collect()
    }

    /// Today's sums, over every chat of every AI.
    fn totals(&mut self, rows: &Rows, sparks: &Sparks) -> Totals {
        let last5 = |a: &[i64]| a[a.len().saturating_sub(5)..].iter().sum::<i64>() as f64 / 5.0;
        let cost15: f64 = sparks.cost[sparks.cost.len().saturating_sub(15)..].iter().sum();
        let g = &self.g;
        let prompt_tok = (g.tok.input + g.tok.cr + g.tok.cw) as f64;
        // The other AI tools' chats and subagents count too, also once they're gone from the list.
        for o in self.others.values().filter(|o| o.t.last_ts >= self.day0 && (o.t.tools > 0 || o.t.prompts > 0)) {
            self.other_chats_today.insert(o.id.clone());
            for a in o.agents.iter().filter(|a| a.last_ts >= self.day0 && a.tools > 0) {
                self.other_agents_today.insert(format!("{}:{}", o.id, a.id));
            }
        }
        let sessions_today = self.sessions.values().filter(|s| s.t.last_ts >= self.day0 && (s.t.tools > 0 || s.t.prompts > 0)).count() + self.other_chats_today.len();
        let agents_today = self.agents.values().filter(|a| a.t.last_ts >= self.day0 && a.t.tools > 0).count() + self.other_agents_today.len();
        let agent_cost: f64 = self.agents.values().map(|a| a.t.cost).sum();
        Totals {
            live: rows.list.iter().filter(|s| s.live).count() as i64,
            live_hint: self.live_hint,
            sessions_today: sessions_today as i64,
            agents_today: agents_today as i64,
            running_agents: rows.running_agents,
            cost: g.cost,
            saved: g.saved,
            tok: g.tok,
            tools: g.tools,
            errors: g.errors,
            web: g.web,
            prompts: g.prompts,
            cache_hit: if prompt_tok > 0.0 { g.tok.cr as f64 / prompt_tok } else { 0.0 },
            ok_rate: if g.tools > 0 { (g.tools - g.errors) as f64 / g.tools as f64 } else { 1.0 },
            avg_turn: if g.turns > 0 { g.turn_ms / g.turns as f64 } else { 0.0 },
            turns: g.turns,
            tools_per_min: last5(&sparks.tools),
            tok_per_min: last5(&sparks.tok),
            cost_per_hour: cost15 * 4.0,
            agent_share: if g.cost > 0.0 { agent_cost / g.cost } else { 0.0 },
        }
    }

    /// Claude's limits as the status line last wrote them, read again only when the file changed.
    fn read_limits(&mut self) -> Option<Value> {
        let path = limits::path();
        match file_stat(&path.to_string_lossy()) {
            Some((_, mtime)) => {
                if mtime != self.limits.0 {
                    self.limits = (mtime, limits::parse(mtime));
                }
            }
            None => self.limits = (-1.0, None),
        }
        self.limits.1.clone()
    }

    /// Every AI's usage limits for the top bar, in its order, whichever chat is in front: Claude's from its status line,
    /// Codex's and Antigravity's as last read (Antigravity's a column per group in use). One not heard from in a week is
    /// left out.
    fn limits_by_ai(&mut self, now: f64, claude: Option<Value>) -> Vec<Value> {
        let mut pools: Vec<(&str, Option<Value>)> = self.claude_pools(claude).into_iter().map(|v| ("Claude Code", v)).collect();
        pools.push(("Codex", self.usage.codex.clone().map(|v| merged(v, json!({"id": "codex", "name": "codex"})))));
        if let Some(a) = &self.usage.agy {
            pools.extend(agy_usage::pools(a, &self.usage.agy_model).into_iter().map(|v| ("Antigravity", Some(v))));
        }
        pools.push(("Cursor", self.usage.cursor.clone()));
        let mut out = Vec::new();
        for (tool, value) in pools {
            // Claude's, with two or more accounts: a column for each signed-in account, even before it has data.
            let Some(mut v) = value else { continue };
            if v.get("accounts").is_none() && now - v.get("at").and_then(Value::as_f64).unwrap_or(0.0) >= 7.0 * 24.0 * 3_600_000.0 {
                continue;
            }
            if let Some(m) = v.as_object_mut() {
                m.insert("tool".into(), json!(tool));
            }
            out.push(v);
        }
        out
    }

    /// Claude's limit pools for the top bar. One account: the status line's file, as before. Two or more: a pool per quota,
    /// one per organization (accounts of one organization share it), else one per account; the accounts' order is Settings'.
    fn claude_pools(&mut self, own: Option<Value>) -> Vec<Option<Value>> {
        let accounts = self.host.claude_accounts();
        if accounts.len() < 2 {
            return vec![own.map(|v| merged(v, json!({"id": "claude", "name": "claude"})))];
        }
        let mut order: Vec<String> = Vec::new();
        let mut by_key: HashMap<String, Value> = HashMap::new();
        for a in &accounts {
            let key = if a.org_id.is_empty() { a.id.clone() } else { a.org_id.clone() };
            let data = self.account_limits(a);
            let pool = by_key.entry(key.clone()).or_insert_with(|| {
                order.push(key.clone());
                json!({"id": format!("claude:{key}"), "name": "claude", "accounts": [], "at": 0.0})
            });
            if let Some(list) = pool.get_mut("accounts").and_then(Value::as_array_mut) {
                list.push(json!({"id": a.id, "label": a.label, "initial": a.initial, "hue": a.hue, "email": a.email, "plan": a.plan, "orgName": a.org_name}));
            }
            // The newest reading of the pool's accounts (one organization, one quota).
            if let Some(d) = data
                && d.get("at").and_then(Value::as_f64).unwrap_or(0.0) >= pool.get("at").and_then(Value::as_f64).unwrap_or(0.0) {
                    for k in ["fiveHour", "week", "at"] {
                        if let (Some(m), Some(v)) = (pool.as_object_mut(), d.get(k)) {
                            m.insert(k.into(), v.clone());
                        }
                    }
                }
        }
        order.into_iter().map(|k| by_key.remove(&k)).collect()
    }

    /// An account's limits (its status line's file), read again only when the file changed.
    fn account_limits(&mut self, a: &crate::ClaudeAccountInfo) -> Option<Value> {
        let path = a.limits_path.clone().unwrap_or_else(|| limits::path().to_string_lossy().into_owned());
        let (_, mtime) = file_stat(&path)?;
        if let Some((m, json)) = self.acct_limits.get(&path)
            && *m == mtime {
                return json.clone();
            }
        let json = limits::parse_file(std::path::Path::new(&path), mtime);
        self.acct_limits.insert(path, (mtime, json.clone()));
        json
    }
}

/// `value` with the keys of `extra` laid over it.
fn merged(mut value: Value, extra: Value) -> Value {
    if let (Some(m), Some(e)) = (value.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            m.insert(k.clone(), v.clone());
        }
    }
    value
}
