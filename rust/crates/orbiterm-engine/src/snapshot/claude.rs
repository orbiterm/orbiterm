//! A Claude chat's card and brief.
use super::*;

impl State {
    /// One Claude chat: its card, its brief for the window, and what it adds to the counts.
    pub(super) fn claude_row(&self, s: &Session, mine: &[&SubAgent], now: f64, rows: &mut Rows) {
        // A compacted conversation shows once, as the session it continues in.
        if s.superseded_by.is_some() && !s.live {
            return;
        }
        // Claude quit (Ctrl+C, /exit, its terminal closed): the chat leaves the dashboard now, its planet blowing up.
        // Its window still hears that it ended, and it comes back if the conversation is resumed. The same for one that had ended before
        // the app started (no process of it was ever seen).
        if !s.live && (s.ended_at > 0.0 || Self::status_of(s, now) == "ended") {
            if now - s.t.last_ts >= 30.0 * MIN {
                return;
            }
            rows.briefs.push(self.ended_brief(s));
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
            helper_of: None,
            helper_start: false,
            helping: false,
        });
        let mut brief = self.claude_brief(s, status, host, now);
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

    /// What a chat that is over leaves its window.
    fn ended_brief(&self, s: &Session) -> SessionBrief {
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
        brief.status_since = if s.ended_at > 0.0 { s.ended_at } else { s.t.last_ts };
        brief
    }

    /// What a chat's window shows of it, but for what it runs now.
    fn claude_brief(&self, s: &Session, status: &str, host: Option<String>, now: f64) -> SessionBrief {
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
        brief
    }
}
