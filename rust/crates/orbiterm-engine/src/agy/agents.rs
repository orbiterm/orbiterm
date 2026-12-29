//! agy's helpers.
use super::*;

impl State {
    /// Antigravity's subagents: its conversation's children in conversation_summaries.db, each running or done, with its
    /// role, what it was asked and the tool it's on (its steps; its transcript, read again when it changes), as Claude's
    /// subagents are shown. One waiting for the user's permission is the session's wait.
    pub(super) fn read_antigravity_agents(&mut self, o: &mut OtherAI, db: &Connection, parent: &str, root: &str) {
        let now = now_ms();
        let mut views: Vec<AgentView> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut waiting: Option<Pending> = None;
        agy_rows(
            db,
            "SELECT conversation_id, title, status, agent_name, killed FROM conversation_summaries WHERE parent_conversation_id = ? ORDER BY last_modified_time DESC LIMIT 12",
            &[parent],
            |col| {
                let (id, title, status, agent, killed) = (col(0), col(1), col(2), col(3), col(4) == "1");
                seen.insert(id.clone());
                let path = format!("{root}/brain/{id}/.system_generated/logs/transcript.jsonl");
                let mtime = file_stat(&path).map_or(0.0, |s| s.1);
                // Running: its summary says so, or it goes on by itself though its turn is over (its summary says IDLE then),
                // as a subagent that set a `schedule` timer or waits on a background task does (agy_pending_work): its
                // parent's planet must not park meanwhile. One that hasn't written for six hours isn't looked into.
                let mut running = (status.ends_with("_RUNNING") || status.ends_with("_BUSY")) && !killed;
                if !running && !killed && now - mtime < 360.0 * MIN {
                    running = agy_pending_work(root, &id, o.pid, now, o.child_cpu_at);
                }
                if o.agent_logs.get(&id).is_none_or(|l| l.mtime != mtime) {
                    let mut log = agy_log(&mut self.reader, &path, mtime, &id);
                    self.state_dirty = true;
                    // Its calls and tokens count as the session's, as a Claude subagent's do.
                    let cwd = o.cwd.clone();
                    for u in std::mem::take(&mut log.usage) {
                        self.other_tokens(o, &u.key, u.ts, u.i, u.o, u.r);
                    }
                    for c in std::mem::take(&mut log.calls) {
                        let files: Vec<String> = c.file.iter().cloned().collect();
                        self.other_tool(o, &c.key, &c.p, &files, || c.command.as_deref().map(|x| command_files(x, &cwd)).unwrap_or_default(), Some(&id));
                    }
                    for r in std::mem::take(&mut log.results) {
                        self.other_result(o, &r.key, r.ok, r.ts, r.d, Some(&id));
                    }
                    o.agent_logs.insert(id.clone(), log);
                }
                if !running && let Some(plan) = o.agent_logs.get(&id).and_then(|l| l.plan.clone()) {
                    self.close_agy_calls(o, &id, &plan, root, Some(&id));
                }
                // Done more than 15 minutes ago: off the list, as Claude's.
                if !(running || now - mtime < 15.0 * MIN) {
                    return true;
                }
                let Some(log) = o.agent_logs.get(&id) else { return true };
                let mut call: Option<Pending> = None;
                let mut waits = false;
                if running && let Some(plan) = &log.plan {
                    {
                        if let Some(steps) = agy_steps(root, &id, plan.idx, Some(plan.idx)) {
                            call = steps.waiting.or(steps.open).and_then(|s| agy_call(plan, s));
                            let can_wait = call.as_ref().is_none_or(|c| !["read", "search", "edit"].contains(&c.c.as_str()));
                            waits = steps.waiting.is_some() && can_wait;
                        } else {
                            call = plan.calls.last().map(|c| agy_tool(c, plan.ts));
                        }
                    }
                }
                if waits && waiting.is_none() {
                    waiting = Some(call.clone().unwrap_or_else(|| Pending::new("Agent", "agent", t("engine.pending.step"), now)));
                }
                let asked = o.agent_roles.get(&id);
                let prompt_src = match asked {
                    Some(a) if !a.1.is_empty() => a.1.as_str(),
                    _ => log.prompt.as_str(),
                };
                let first_line = prompt_src.lines().find(|l| !l.is_empty()).map(str::to_owned);
                let desc = [asked.map(|a| a.0.clone()), Some(title.clone()), first_line, Some(agent.clone())].into_iter().flatten().find(|s| !s.is_empty()).unwrap_or_else(|| "subagent".into());
                views.push(AgentView {
                    id: id.clone(),
                    sid: o.id.clone(),
                    desc: clip(Some(&desc), 90),
                    kind: if agent == "self" { String::new() } else { agent.clone() },
                    model: o.t.model.clone(),
                    bg: true,
                    running,
                    parked: None,
                    ended: None,
                    first_ts: if log.first_ts > 0.0 { log.first_ts } else { mtime },
                    last_ts: log.last_ts.max(mtime),
                    tools: log.tools,
                    errors: log.errors,
                    web: log.web,
                    cost: 0.0,
                    tok: crate::model::Tokens { input: log.tok_in, out: log.tok_out, cr: log.tok_cache, cw: 0 },
                    pending: call.iter().cloned().collect(),
                    is_loop: false,
                    last: call,
                });
                true
            },
        );
        o.agent_logs.retain(|k, _| seen.contains(k));
        let key = |list: &[AgentView]| -> Vec<String> { list.iter().map(|a| format!("{}{}{}", a.id, a.running, a.last.as_ref().map_or("", |l| l.l.as_str()))).collect() };
        if key(&views) != key(&o.agents) || waiting.as_ref().map(|w| &w.l) != o.agent_waiting.as_ref().map(|w| &w.l) {
            self.state_dirty = true;
        }
        o.agents = views;
        o.agent_waiting = waiting;
    }
}
