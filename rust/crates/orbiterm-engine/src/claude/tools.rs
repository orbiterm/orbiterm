//! Claude's tool calls and their results.
use super::*;

impl State {
    pub(super) fn on_tool_use(&mut self, b: &Block, s: &mut Session, a: &mut Option<SubAgent>, ts: f64, today: bool, cwd: &str) {
        let name = b.name.get().unwrap_or("?");
        let id = b.id.get().map_or_else(|| uuid_like(ts), str::to_owned);
        let c = cat_of(name);
        let none = Default::default();
        let input = b.input.0.as_ref().unwrap_or(&none);
        let sm = summarize(name, input);
        let p = Pending::new(name, c, sm.label.clone(), ts);
        let aid = a.as_ref().map(|x| x.id.clone());
        {
            let actor = actor(s, a);
            actor.pending_set(&id, p.clone());
            actor.last = Some(p);
            actor.sig.push(format!("{name}|{}", sm.label));
            if actor.sig.len() > 4 {
                actor.sig.remove(0);
            }
        }
        // Claude Code ends a subagent by calling SubagentHandback (its last record then has stop_reason "tool_use").
        if name == "SubagentHandback"
            && let Some(a) = a.as_mut() {
                a.end(ts);
            }
        if !today {
            return;
        }
        for t in [Some(&mut s.t), a.as_mut().map(|x| &mut x.t)].into_iter().flatten() {
            t.tools += 1;
            *t.by_cat.entry(c.to_owned()).or_default() += 1;
            if c == "web" {
                t.web += 1;
            }
        }
        s.t.spark.add(ts);
        self.g.tools += 1;
        *self.g.by_cat.entry(c.to_owned()).or_default() += 1;
        if self.g.last_by_cat.get(c).is_none_or(|l| ts >= l.t) {
            self.g.last_by_cat.insert(c.to_owned(), LastCall { l: sm.label.clone(), t: ts, s: s.id.clone() });
        }
        self.minute(ts, |m| {
            m.tools += 1;
            m.cats[cat_index(c)] += 1;
        });
        self.note_ticker(TickerItem { id: id.clone(), t: ts, c: c.into(), st: "run".into(), n: name.into() });
        if c == "web" {
            self.g.web += 1;
            self.note_research(Research {
                id: id.clone(),
                t: ts,
                s: s.id.clone(),
                a: aid.clone(),
                kind: if name == "WebSearch" { "search" } else { "fetch" }.into(),
                l: sm.label.clone(),
                m: String::new(),
                ok: None,
                d: None,
                hosts: Vec::new(),
            });
        }
        if name == "Bash" {
            self.note_shell(ShellCall { id: id.clone(), t: ts, s: s.id.clone(), a: aid.clone(), l: sm.label.clone(), cmd: sm.cmd.clone().unwrap_or_default(), ok: None, d: None });
            if let Some(command) = &sm.cmd {
                self.launched(&id, &s.id, command, ts);
            }
            // Claude running another AI CLI (codex, agy, gemini) in a shell: treat the shell as a subagent of this session so
            // a drone orbits it while it works, just as a Task would. A nested subagent (already inside one) is not given its own.
            if a.is_none()
                && let Some(tool) = sm.cmd.as_deref().and_then(external_ai_sub_agent_tool) {
                    let short: String = id.chars().take(16).collect();
                    let x = self.agent(&s.id, &format!("ext-{tool}-{short}"));
                    if x.t.first_ts == 0.0 {
                        x.t.first_ts = ts;
                    }
                    x.t.last_ts = ts;
                    x.desc = tool.into();
                    x.kind = tool.into();
                    if x.t.model.is_empty() {
                        x.t.model = tool.into();
                    }
                    x.bg = false;
                    x.t.end_turn = false;
                    x.ended_at = 0.0;
                    x.work_ts = ts;
                    x.t.pending_set(&id, Pending::new(tool, "agent", clips(&sm.label, 70), ts));
                    let key = x.key.clone();
                    self.external_bash_agent.insert(id.clone(), key);
                }
        }
        if let Some(file) = &sm.file {
            self.touch_file(file, name, &s.id, aid.as_deref(), ts);
        }
        // The record's own folder, not the session's first: the shell may have moved on (cd).
        if (name == "Bash" || name == "PowerShell")
            && let Some(command) = input.command.get() {
                let files = command_files(command, cwd);
                self.touch_shell(&s.id, &files);
            }
        if (name == "Agent" || name == "Task") && b.input.0.is_some() {
            self.agent_hints.insert(id.clone(), (clip(input.description.get(), 70), input.subagent_type.get().unwrap_or("").to_owned()));
        }
        let mut e = Event::new("tool", ts, &s.id, aid.as_deref());
        e.id = Some(id);
        e.n = Some(name.into());
        e.c = Some(EventC::Cat(c.into()));
        e.l = Some(sm.label);
        self.emit(e, today);
    }

    pub(super) fn on_tool_result(&mut self, b: &Block, rec: &Record, s: &mut Session, a: &mut Option<SubAgent>, ts: f64, today: bool) {
        let Some(id) = b.tool_use_id.get() else { return };
        let aid = a.as_ref().map(|x| x.id.clone());
        let p = actor(s, a).pending_get(id).cloned().or_else(|| s.t.pending_get(id).cloned());
        actor(s, a).pending_remove(id);
        s.t.pending_remove(id);
        let ok = !b.is_error.0;
        self.launches.ended(id, ts);
        let hint = self.agent_hints.remove(id);
        let d: Option<f64> = p.as_ref().map(|p| if ts > 0.0 { (ts - p.t).max(0.0) } else { 0.0 });
        // External-AI shell (Codex, agy, Gemini run as a Bash subagent): its drone retires on the result.
        if let Some(key) = self.external_bash_agent.remove(id)
            && let Some(x) = self.agents.get_mut(&key) {
                x.t.pending_remove(id);
                x.t.last_ts = x.t.last_ts.max(ts);
                x.t.end_turn = true;
                x.end(ts);
                if !ok {
                    x.t.errors += 1;
                }
            }
        let mut meta = String::new();
        let mut hosts: Vec<String> = Vec::new();
        if let Some(tr) = &rec.tool_use_result.0 {
            if let (true, Some(code)) = (tr.url.0, &tr.code.0) {
                let bytes = tr.bytes.0;
                meta = format!("{code}{}", if bytes > 0 { format!(" · {}", fmt_bytes(bytes)) } else { String::new() });
            } else if let (true, Some(results)) = (tr.query.0, &tr.results.0) {
                let mut links = 0;
                for l in results.iter().filter_map(|r| r.0.as_ref()?.content.0.as_ref()).flatten() {
                    links += 1;
                    let h = host_of(l.0.as_ref().and_then(|l| l.url.get()));
                    if hosts.len() < 4 && !h.is_empty() && !hosts.contains(&h) {
                        hosts.push(h);
                    }
                }
                meta = format!("{links} results");
            } else if let Some(agent_id) = tr.agent_id.get() {
                meta = tr.status.get().unwrap_or("").to_owned();
                // The result may name the agent this record is in (a nested one): its own copy is the one at hand.
                let key = format!("{}:{agent_id}", s.id);
                let own = a.as_mut().filter(|x| x.key == key);
                let sub_ref: &mut SubAgent = match own {
                    Some(x) => x,
                    None => self.agent(&s.id, agent_id),
                };
                if sub_ref.desc.is_empty() {
                    sub_ref.desc = clip(tr.description.get().or(hint.as_ref().map(|h| h.0.as_str())), 70);
                }
                if sub_ref.kind.is_empty()
                    && let Some((_, ty)) = hint {
                        sub_ref.kind = ty;
                    }
                if sub_ref.t.model.is_empty()
                    && let Some(rm) = tr.resolved_model.get() {
                        sub_ref.t.model = rm.to_owned();
                    }
                // A foreground Agent/Task call's result: the agent is done (a background launch answers "async_launched").
                if let Some(st) = tr.status.get()
                    && st != "async_launched" && st != "running" {
                        sub_ref.end(ts);
                    }
            } else if tr.interrupted.0 {
                meta = "interrupted".into();
            }
        }
        if !today {
            return;
        }
        if !ok {
            actor(s, a).errors += 1;
            if a.is_some() {
                s.t.errors += 1;
            }
            self.g.errors += 1;
        }
        if let Some(t) = self.g.ticker.iter_mut().rev().find(|t| t.id == id) {
            t.st = if ok { "ok" } else { "err" }.into();
        }
        if let Some(r) = self.g.research.iter_mut().rev().find(|r| r.id == id) {
            r.ok = Some(ok);
            r.d = d;
            r.m = meta.clone();
            r.hosts = hosts;
        }
        if let Some(sh) = self.g.shells.iter_mut().rev().find(|r| r.id == id) {
            sh.ok = Some(ok);
            sh.d = d;
        }
        let mut e = Event::new("result", ts, &s.id, aid.as_deref());
        e.id = Some(id.to_owned());
        e.ok = Some(ok);
        e.m = Some(meta);
        if let Some(p) = &p {
            e.n = Some(p.n.clone());
            e.c = Some(EventC::Cat(p.c.clone()));
        }
        e.d = d;
        self.emit(e, today);
    }
}
