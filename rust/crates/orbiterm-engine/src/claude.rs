//! Claude Code: its transcripts (every prompt, tool call, result and token count) and its session registry.

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use serde_json::Value;

use crate::lines::unread_record;
use crate::model::{Cursor, ModelAgg, Pending, Session, SubAgent, Track, id_key};
use crate::record::{Block, Content, Record};
use crate::state::{MIN, State};
use crate::support::*;
use crate::view::{Event, EventC, LastCall, Research, ShellCall, TickerItem};

const BIG_FILE: u64 = 8 << 20;

/// The size and last change (ms) of a file.
pub fn file_stat(path: &str) -> Option<(u64, f64)> {
    let m = std::fs::metadata(path).ok()?;
    let mtime = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64() * 1000.0;
    Some((m.len(), mtime))
}

/// When a file was created (ms): its birth, else its last change.
fn born(path: &str) -> f64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.created().or_else(|_| m.modified()).ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(f64::MAX, |d| d.as_secs_f64() * 1000.0)
}

/// The first record's time in a piece of a transcript ("timestamp":"2026-10-24T19:41:07.123Z").
pub(crate) fn first_time(piece: &[u8]) -> Option<f64> {
    const KEY: &[u8] = b"\"timestamp\":\"";
    memchr::memmem::find_iter(piece, KEY).find_map(|at| {
        let rest = &piece[at + KEY.len()..];
        let text = std::str::from_utf8(&rest[..memchr::memchr(b'"', &rest[..rest.len().min(40)])?]).ok()?;
        (text.as_bytes().get(10) == Some(&b'T')).then(|| parse_iso(Some(text))).filter(|t| *t > 0.0)
    })
}

/// Binary search for the byte offset where records reach `since`, so huge transcripts load fast.
pub fn seek_time(path: &str, size: u64, since: f64) -> u64 {
    let Ok(mut fh) = std::fs::File::open(path) else { return 0 };
    // The time of the first record that begins after `pos`: looked for 2 MB far at most (one line can hold a picture).
    const PIECE: usize = 128 << 10;
    let mut buf = vec![0u8; PIECE];
    let mut probe = |pos: u64| -> Option<f64> {
        fh.seek(SeekFrom::Start(pos)).ok()?;
        let (mut looked, mut kept, mut in_record) = (0usize, 0usize, false);
        while looked < 2 << 20 {
            let n = fh.read(&mut buf[kept..]).ok().filter(|n| *n > 0)?;
            looked += n;
            let mut piece = &buf[..kept + n];
            if !in_record {
                let Some(nl) = memchr::memchr(b'\n', piece) else { continue };
                in_record = true;
                piece = &piece[nl + 1..];
            }
            if let Some(t) = first_time(piece) {
                return Some(t);
            }
            // A time cut in two by the piece's end is whole in the next.
            let tail = piece.len().min(64);
            let from = kept + n - tail;
            buf.copy_within(from..kept + n, 0);
            kept = tail;
        }
        None
    };
    let (mut lo, mut hi) = (0u64, size);
    let mut i = 0;
    while i < 32 && hi - lo > 1 << 20 {
        let mid = (lo + hi) / 2;
        if probe(mid).is_some_and(|t| t < since) {
            lo = mid;
        } else {
            hi = mid;
        }
        i += 1;
    }
    lo
}

/// A Claude folder name for a working folder: every character that isn't an ASCII letter or digit becomes `-`.
pub fn encode_folder(cwd: &str) -> String {
    cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

fn tag(t: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let start = t.find(&open)? + open.len();
    let end = t[start..].find(&format!("</{name}>"))? + start;
    let v = &t[start..end];
    (!v.is_empty() && !v.contains('<')).then(|| v.trim().to_owned())
}

/// The tool a Claude-written record says it ran (or the main session) as the actor of counts.
fn actor<'a>(s: &'a mut Session, a: &'a mut Option<SubAgent>) -> &'a mut Track {
    match a {
        Some(x) => &mut x.t,
        None => &mut s.t,
    }
}

impl State {
    // MARK: transcript ingestion

    fn ingest(&mut self, rec: &Record, f_sid: Option<&str>, f_agent: Option<&str>, f_caught_up: bool) {
        let Some(sid) = rec.session_id.get().or(f_sid) else { return };
        if let Some(uuid) = rec.uuid.get() {
            let (uuid, mine) = (id_key(uuid), id_key(sid));
            if let Some(&owner) = self.rec_owner.get(&uuid) {
                // Already seen in another session: Claude Code starts a new session id when a compacted or still open
                // conversation is resumed, and repeats its records there. The older one is the same chat.
                if owner != mine && f_agent.is_none()
                    && let Some(o) = self.sessions.values_mut().find(|o| o.superseded_by.is_none() && id_key(&o.id) == owner) {
                        o.superseded_by = Some(sid.to_owned());
                        self.state_dirty = true;
                    }
                return;
            }
            self.rec_owner.insert(uuid, mine);
        }
        let ts = parse_iso(rec.timestamp.get());
        let aid = f_agent.or(if rec.is_sidechain.0 { rec.agent_id.get() } else { None });
        // The session and the agent are taken out of their maps while the record is applied.
        let mut s = self.sessions.remove(sid).unwrap_or_else(|| Session::new(sid));
        let mut a = aid.map(|aid| {
            self.agent(sid, aid);
            self.agents.remove(&format!("{sid}:{aid}")).unwrap_or_else(|| SubAgent::new(sid, aid))
        });
        let today = ts >= self.day0;
        if ts > 0.0 {
            s.t.last_ts = s.t.last_ts.max(ts);
            if s.t.first_ts == 0.0 || ts < s.t.first_ts {
                s.t.first_ts = ts;
            }
            if let Some(a) = a.as_mut() {
                a.t.last_ts = a.t.last_ts.max(ts);
                if a.t.first_ts == 0.0 || ts < a.t.first_ts {
                    a.t.first_ts = ts;
                }
            }
        }
        if s.cwd.is_empty()
            && let Some(cwd) = rec.cwd.get() {
                s.cwd = cwd.to_owned();
            }
        if a.is_none()
            && let Some(b) = rec.git_branch.get().filter(|b| *b != "HEAD" && *b != s.branch) {
                s.branch = b.to_owned();
            }
        match rec.kind.get() {
            Some("ai-title") => {
                if !s.title_is_custom
                    && let Some(t) = rec.ai_title.get() {
                        s.title = clips(&redact_str(t), 90);
                    }
            }
            Some("custom-title") => {
                // Claude's own /rename: it becomes the chat's title. Against a name given here, the newer one wins: one
                // just written is newer; the file's past is left to the list's scan, which can date it.
                if let Some(t) = rec.custom_title.get().filter(|t| !t.is_empty()) {
                    s.title = clips(&redact_str(t), 90);
                    s.title_is_custom = true;
                    if f_caught_up {
                        self.host.note_custom_title(&s.id, t, true, &|_| None);
                    }
                }
            }
            Some("last-prompt") => {
                if a.is_none()
                    && let Some(p) = rec.last_prompt.get() {
                        s.last_prompt = label_of(Some(p), 220);
                    }
            }
            Some("api-request") => {
                // A model call went out: the agent is working even if nothing is written for minutes.
                if let Some(a) = a.as_mut().filter(|_| ts > 0.0) {
                    a.in_flight = true;
                    a.work_ts = a.work_ts.max(ts);
                }
            }
            Some("assistant") => self.on_assistant(rec, &mut s, &mut a, ts, today),
            Some("user") => self.on_user(rec, &mut s, &mut a, ts, today),
            Some("system") => self.on_system(rec, &mut s, &mut a, ts, today),
            _ => {}
        }
        if let Some(a) = a {
            self.agents.insert(a.key.clone(), a);
        }
        self.sessions.insert(s.id.clone(), s);
    }

    fn on_assistant(&mut self, rec: &Record, s: &mut Session, a: &mut Option<SubAgent>, ts: f64, today: bool) {
        let none = Default::default();
        let m = rec.message.0.as_ref().unwrap_or(&none);
        let model = m.model.get();
        let aid = a.as_ref().map(|x| x.id.clone());
        if rec.is_api_error_message.0 || model == Some("<synthetic>") {
            let joined = m.content.blocks().filter_map(|c| c.text.get()).collect::<Vec<_>>().join(" ");
            let txt = clips(&redact_str(&joined), 100);
            let mut e = Event::new("sys", ts, &s.id, aid.as_deref()).label(if txt.is_empty() { orbiterm_base::t("engine.event.apiError") } else { txt });
            e.err = Some(true);
            self.emit(e, today);
            // A 429 on the account's usage limit: the chat window offers to go on with another account, on a click.
            if a.is_none() && rec.error.get() == Some("rate_limit") {
                s.limit_hit_at = s.limit_hit_at.max(ts);
            }
            // A subagent that died on a quota or API error writes nothing more.
            if let Some(a) = a.as_mut() {
                a.end(ts);
            }
            return;
        }
        if let Some(model) = model {
            let t = actor(s, a);
            if t.model != model {
                t.model = model.to_owned();
            }
            // A normal reply after the limit's error: the limit is over.
            if a.is_none() {
                s.limit_hit_at = 0.0;
            }
        }
        if a.is_none()
            && let Some(e) = rec.effort.get().filter(|e| *e != s.effort) {
                s.effort = e.to_owned();
            }
        if let (Some(u), Some(mid)) = (m.usage.0.as_ref(), m.id.get())
            && self.seen_msg.insert(id_key(mid)) {
                let i = u.input_tokens.0;
                let o = u.output_tokens.0;
                let r = u.cache_read_input_tokens.0;
                let w = u.cache_creation_input_tokens.0;
                if a.is_none() {
                    s.ctx = i + r + w;
                    s.ctx_max = context_limit(model, &s.cwd);
                }
                if today {
                    let c = cost_of(model, u);
                    s.t.add_tok(i, o, r, w);
                    s.t.cost += c;
                    if let Some(a) = a.as_mut() {
                        a.t.add_tok(i, o, r, w);
                        a.t.cost += c;
                    }
                    self.g.tok.input += i;
                    self.g.tok.out += o;
                    self.g.tok.cr += r;
                    self.g.tok.cw += w;
                    self.g.cost += c;
                    self.g.saved += saved_of(model, u);
                    let short = short_model(model);
                    let mk = if short.is_empty() { "?".to_owned() } else { short };
                    let bm = self.g.by_model.entry(mk.clone()).or_insert_with(|| ModelAgg::new(&mk, price_for(model).is_some(), "Claude Code"));
                    bm.tok.input += i;
                    bm.tok.out += o;
                    bm.tok.cr += r;
                    bm.tok.cw += w;
                    bm.cost += c;
                    bm.calls += 1;
                    // A subagent's spend is its chat's project's.
                    self.g.by_project.entry(s.cwd.clone()).or_default().entry(mk.clone()).or_default().add_call(c, i, o, r, w);
                    self.minute(ts, |m| {
                        m.tok += i + o + r + w;
                        m.cost += c;
                    });
                    let mut e = Event::new("usage", ts, &s.id, aid.as_deref());
                    e.out = Some(o);
                    e.cr = Some(r);
                    e.cw = Some(w);
                    e.input = Some(i);
                    e.c = Some(EventC::Cost(c));
                    e.m = Some(mk);
                    self.emit(e, today);
                }
            }
        if let Some(a) = a.as_mut().filter(|_| ts > 0.0) {
            a.in_flight = false;
            a.work_ts = a.work_ts.max(ts);
        }
        if let Some(stop) = m.stop_reason.get() {
            actor(s, a).end_turn = stop == "end_turn";
            if stop == "end_turn"
                && let Some(a) = a.as_mut() {
                    a.end(ts);
                }
        }
        for b in m.content.blocks() {
            match b.kind.get() {
                Some("tool_use") => {
                    let cwd = rec.cwd.get().unwrap_or(&s.cwd).to_owned();
                    self.on_tool_use(b, s, a, ts, today, &cwd);
                }
                Some("text") if today => {
                    if let Some(t) = b.text.get().filter(|t| !t.trim().is_empty()) {
                        self.emit(Event::new("say", ts, &s.id, aid.as_deref()).label(label_of(Some(t), 160)), today);
                    }
                }
                Some("thinking") => self.emit(Event::new("think", ts, &s.id, aid.as_deref()), today),
                _ => {}
            }
        }
    }

    fn on_tool_use(&mut self, b: &Block, s: &mut Session, a: &mut Option<SubAgent>, ts: f64, today: bool, cwd: &str) {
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
        if name == "Bash"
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

    fn on_user(&mut self, rec: &Record, s: &mut Session, a: &mut Option<SubAgent>, ts: f64, today: bool) {
        let Some(m) = rec.message.0.as_ref() else { return };
        if let Content::Text(text) = &m.content {
            self.note_ends(text, s, a, ts);
            if a.is_none() {
                self.on_prompt(text, rec, s, ts, today);
            }
            return;
        }
        let mut has_result = false;
        let mut texts: Vec<&str> = Vec::new();
        for b in m.content.blocks() {
            match b.kind.get() {
                Some("tool_result") => {
                    has_result = true;
                    self.on_tool_result(b, rec, s, a, ts, today);
                }
                Some("text") => texts.extend(b.text.get()),
                _ => {}
            }
        }
        if !has_result && !texts.is_empty() {
            let joined = texts.join(" ");
            self.note_ends(&joined, s, a, ts);
            if a.is_none() {
                self.on_prompt(&joined, rec, s, ts, today);
            }
        }
    }

    /// End signals in a user record's text: a subagent's own file says "[Request interrupted" when it was stopped, and a
    /// `<task-notification>` (in the main file, or an outer subagent's for a nested one) names the agent by its task id.
    fn note_ends(&mut self, text: &str, s: &Session, a: &mut Option<SubAgent>, ts: f64) {
        let t = text.trim();
        if t.starts_with("[Request interrupted")
            && let Some(a) = a.as_mut() {
                a.end(ts);
                return;
            }
        if !t.starts_with("<task-notification") {
            return;
        }
        let (Some(id), Some(st)) = (tag(t, "task-id"), tag(t, "status")) else { return };
        if !["completed", "failed", "killed", "stopped"].contains(&st.as_str()) {
            return;
        }
        let key = format!("{}:{id}", s.id);
        // A shell's background task notifies too: an id with no agent never gets a drone, it is only remembered in case the
        // agent's own transcript is read after this record.
        if let Some(own) = a.as_mut().filter(|x| x.key == key) {
            own.end(ts);
        } else if let Some(x) = self.agents.get_mut(&key) {
            x.end(ts);
        } else {
            if self.early_ends.len() > 500 {
                self.early_ends.clear();
            }
            let e = self.early_ends.entry(key).or_insert(0.0);
            *e = e.max(ts);
        }
    }

    fn on_prompt(&mut self, text: &str, rec: &Record, s: &mut Session, ts: f64, today: bool) {
        if rec.is_meta.0 {
            return;
        }
        let t = text.trim();
        if t.is_empty() {
            return;
        }
        if t.starts_with("[Request interrupted") {
            let mut e = Event::new("sys", ts, &s.id, None).label(orbiterm_base::t("engine.event.interrupted"));
            e.err = Some(true);
            self.emit(e, today);
            return;
        }
        if t.starts_with("<task-notification") {
            self.emit(Event::new("sys", ts, &s.id, None).label(orbiterm_base::t("engine.event.backgroundDone")), today);
            return;
        }
        if t.starts_with('<') || t.starts_with("Caveat:") {
            if let Some(cmd) = tag(t, "command-name") {
                let mut e = Event::new("prompt", ts, &s.id, None).label(cmd);
                e.cmd = Some(true);
                self.emit(e, today);
            }
            return;
        }
        s.t.end_turn = false;
        if today {
            s.t.prompts += 1;
            self.g.prompts += 1;
            self.emit(Event::new("prompt", ts, &s.id, None).label(label_of(Some(t), 180)), today);
        }
    }

    fn on_tool_result(&mut self, b: &Block, rec: &Record, s: &mut Session, a: &mut Option<SubAgent>, ts: f64, today: bool) {
        let Some(id) = b.tool_use_id.get() else { return };
        let aid = a.as_ref().map(|x| x.id.clone());
        let p = actor(s, a).pending_get(id).cloned().or_else(|| s.t.pending_get(id).cloned());
        actor(s, a).pending_remove(id);
        s.t.pending_remove(id);
        let ok = !b.is_error.0;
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

    fn on_system(&mut self, rec: &Record, s: &mut Session, a: &mut Option<SubAgent>, ts: f64, today: bool) {
        let subtype = rec.subtype.get();
        if let (Some("turn_duration"), Some(ms)) = (subtype, rec.duration_ms.0) {
            if a.is_none() {
                s.turn_ms = ms;
            }
            if today {
                self.g.turns += 1;
                self.g.turn_ms += ms;
            }
            let mut e = Event::new("turn", ts, &s.id, None);
            e.d = Some(ms);
            self.emit(e, today);
        } else if subtype == Some("compact_boundary") {
            // Claude just replaced the running context with a summary: the old `ctx` from the last usage is stale (a
            // 180k/200k bar for a 5k context). Drop it to 0, and the next assistant usage writes the summary's size.
            if a.is_none() {
                s.ctx = 0;
            }
            self.emit(Event::new("sys", ts, &s.id, None).label(orbiterm_base::t("engine.event.compacted")), today);
        } else if rec.level.get() == Some("error") || subtype == Some("api_error") {
            let text = rec.content.get().or(subtype);
            let mut e = Event::new("sys", ts, &s.id, None).label(label_of(text, 100));
            e.err = Some(true);
            self.emit(e, today);
        }
    }

    // MARK: transcript files

    fn new_cursor(&mut self, fp: &str) -> Cursor {
        let mut c = Cursor { path: fp.to_owned(), ..Default::default() };
        let prefix = format!("{}/", self.projects);
        let rel: Vec<&str> = fp.strip_prefix(&prefix).map(|r| r.split('/').collect()).unwrap_or_default();
        let stem = |n: &str| n.rsplit_once('.').map_or(n.to_owned(), |(s, _)| s.to_owned());
        if rel.len() == 2 {
            c.sid = Some(stem(rel[1]));
        } else if rel.len() >= 3 {
            c.sid = Some(rel[1].to_owned());
            let base = stem(rel[rel.len() - 1]);
            c.agent_id = Some(base.strip_prefix("agent-").map_or(base.clone(), str::to_owned));
            self.load_agent_meta(fp, &c);
        }
        c
    }

    fn load_agent_meta(&mut self, fp: &str, c: &Cursor) {
        let (Some(sid), Some(aid)) = (&c.sid, &c.agent_id) else { return };
        let meta_path = format!("{}.meta.json", fp.rsplit_once('.').map_or(fp, |(s, _)| s));
        let Some(meta) = std::fs::read(&meta_path).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) else { return };
        let finished = meta.get("finished").and_then(Value::as_bool) == Some(true);
        let mtime = file_stat(&meta_path).map_or(0.0, |s| s.1);
        let a = self.agent(sid, aid);
        if let Some(d) = meta.get("description").and_then(Value::as_str) {
            a.desc = clips(d, 70);
        }
        if let Some(t) = meta.get("agentType").and_then(Value::as_str) {
            a.kind = t.to_owned();
        }
        if let Some(m) = meta.get("model").and_then(Value::as_str).filter(|m| *m != "inherit") {
            a.t.model = m.to_owned();
        }
        a.bg = meta.get("requestShape").and_then(Value::as_str) == Some("background");
        // Claude Code (since 14 Nov) writes "finished": true into the meta when the agent is done.
        if finished {
            a.end(mtime);
        }
    }

    /// Reads a transcript on from where it was.
    pub(crate) fn pump(&mut self, fp: &str) {
        let mut c = match self.cursors.remove(fp) {
            Some(c) => c,
            None => self.new_cursor(fp),
        };
        self.pump_cursor(&mut c);
        self.cursors.insert(fp.to_owned(), c);
    }

    fn pump_cursor(&mut self, c: &mut Cursor) {
        let Some((size, _)) = file_stat(&c.path) else { return };
        if size < c.off {
            c.off = 0;
            c.seen = 0;
            c.cut = false;
            c.caught_up = false;
        }
        if !c.started {
            c.started = true;
            if size > BIG_FILE {
                c.off = seek_time(&c.path, size, self.day0 - 10.0 * MIN);
                c.cut = c.off > 0;
            }
        }
        // Nothing new since the last look (what may be left is a line not whole yet).
        if size == c.seen || size <= c.off {
            c.caught_up = true;
            return;
        }
        let Ok(mut fh) = std::fs::File::open(&c.path) else { return };
        let mut reader = std::mem::take(&mut self.reader);
        let end = reader.read(&mut fh, c.off, size, c.cut, unread_record, |line| {
            if let Ok(rec) = serde_json::from_slice::<Record>(line) {
                self.ingest(&rec, c.sid.as_deref(), c.agent_id.as_deref(), c.caught_up);
            }
        });
        self.reader = reader;
        c.cut = c.cut && end == c.off;
        c.off = end;
        c.seen = size;
        c.caught_up = true;
    }

    /// Every transcript under the projects folder written since `since` (ms).
    pub(crate) fn collect_files(&self, since: f64) -> Vec<String> {
        fn walk(dir: &Path, depth: usize, since: f64, out: &mut Vec<String>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                let p = e.path();
                if name.ends_with(".jsonl") {
                    let ps = p.to_string_lossy().into_owned();
                    if file_stat(&ps).is_some_and(|s| s.1 >= since) {
                        out.push(ps);
                    }
                } else if depth < 6 && name != "memory" && !name.contains('.') && e.file_type().is_ok_and(|t| t.is_dir() || (t.is_symlink() && p.is_dir())) {
                    walk(&p, depth + 1, since, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(Path::new(&self.projects), 0, since, &mut out);
        out
    }

    pub(crate) fn transcript_for(&self, cwd: &str, sid: &str) -> String {
        format!("{}/{}/{sid}.jsonl", self.projects, encode_folder(cwd))
    }

    /// The index of the day: every transcript written today and those of the live sessions, oldest first so copied
    /// history is credited to the session that made it, not its fork.
    pub(crate) fn index_today(&mut self) -> usize {
        let mut files: HashSet<String> = self.collect_files(self.day0).into_iter().collect();
        for s in self.sessions.values().filter(|s| s.live) {
            files.insert(self.transcript_for(&s.cwd, &s.id));
        }
        let mut files: Vec<(f64, String)> = files.into_iter().filter(|f| Path::new(f).exists()).map(|f| (born(&f), f)).collect();
        files.sort_by(|a, b| a.0.total_cmp(&b.0));
        let n = files.len();
        for (_, fp) in files {
            self.pump(&fp);
        }
        n
    }

    // MARK: live registry

    /// A live process of this user's: Claude runs as the user, so one of someone else's isn't a chat of theirs, and a
    /// session file naming one (launchd's pid 1, say) would otherwise be a chat forever.
    pub(crate) fn alive(pid: i32) -> bool {
        orbiterm_base::proc::info(pid).is_some_and(|i| i.mine)
    }

    /// Every Claude account's registry (the default's `~/.claude/sessions`, the others' under ~/.claude-accounts/<id>), a
    /// session knowing which one it was found in.
    pub(crate) fn poll_registry(&mut self) {
        // With two or more accounts, each one's status line must write its own limits file.
        if !self.host.read_only() {
            let accounts = self.host.claude_accounts();
            if accounts.len() > 1 {
                orbiterm_usage::limits::ensure_script(&crate::engine::limits_accounts(&accounts));
            }
        }
        let mut seen: HashSet<String> = HashSet::new();
        let mut present: HashSet<String> = HashSet::new();
        // Each real registry folder once: two accounts whose folders lead to one place (a link) are not read twice.
        let mut registries: HashSet<std::path::PathBuf> = HashSet::new();
        let dirs = self.account_dirs();
        set_account_dirs(dirs.iter().map(|d| d.1.clone()).collect());
        let mut readable = false;
        for (account, dir) in dirs {
            let registry = Path::new(&dir).join("sessions");
            readable |= cfg!(windows) && registry.is_dir();
            let real = std::fs::canonicalize(&registry).unwrap_or_else(|_| registry.clone());
            if !registries.insert(real) {
                continue;
            }
            self.poll_registry_of(&account, &registry, &mut seen, &mut present);
        }
        self.reg_cache.retain(|n, _| present.contains(n));
        self.live_hint = (cfg!(windows) && seen.is_empty()).then(|| {
            let running = |chat: bool| self.reg_cache.values().any(|r| r.3 == chat && State::alive(r.2));
            match () {
                _ if !readable => Some("noFolder"),
                _ if present.is_empty() => Some("noEntries"),
                _ if running(false) => Some("notInteractive"),
                // A chat that runs and isn't matched yet is no reason.
                _ if !running(true) && self.reg_cache.values().any(|r| r.3) => Some("notRunning"),
                _ => None,
            }
        }).flatten();
        let now = now_ms();
        let mut changed = false;
        for s in self.sessions.values_mut().filter(|s| s.live && !seen.contains(&s.id)) {
            s.live = false;
            s.reg = None;
            s.ppid = None;
            s.host_tab = None;
            s.ended_at = now;
            changed = true;
        }
        if changed {
            self.state_dirty = true;
        }
    }

    /// (account id, Claude's folder for it), the default's first.
    pub(crate) fn account_dirs(&self) -> Vec<(String, String)> {
        let accounts = self.host.claude_accounts();
        if accounts.is_empty() {
            return vec![("default".into(), claude_dir().to_owned())];
        }
        accounts.into_iter().map(|a| (a.id, a.dir.unwrap_or_else(|| claude_dir().to_owned()))).collect()
    }

    fn poll_registry_of(&mut self, account: &str, registry: &Path, seen: &mut HashSet<String>, present: &mut HashSet<String>) {
        let names: Vec<String> = std::fs::read_dir(registry).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
        for file in names {
            let Some(stem) = file.strip_suffix(".json") else { continue };
            if stem.is_empty() || !stem.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let n = format!("{account}/{file}");
            present.insert(n.clone());
            let path = registry.join(&file).to_string_lossy().into_owned();
            let Some((_, mtime)) = file_stat(&path) else { continue };
            if let Some((cm, csid, cpid, cchat)) = self.reg_cache.get(&n).cloned()
                && cm == mtime {
                    if !cchat || !State::alive(cpid) {
                        continue;
                    }
                    seen.insert(csid.clone());
                    let owner = self.sessions.get(&csid).and_then(|s| s.pid);
                    if owner == Some(cpid) || owner.is_some_and(State::alive) {
                        if let Some(s) = self.sessions.get_mut(&csid)
                            && matches!(s.reg.as_deref(), Some("idle" | "shell")) && !s.t.pending.is_empty() {
                                s.t.pending.clear();
                                self.state_dirty = true;
                            }
                        continue;
                    }
                    // The process that carried this chat is gone; this one holds the same conversation: read it again.
                }
            let Some(j) = std::fs::read(&path).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) else {
                // Caught half written: the chat is still what it said last (unseen, its planet would blow up and come back).
                if let Some((_, csid, cpid, true)) = self.reg_cache.get(&n)
                    && State::alive(*cpid) {
                        seen.insert(csid.clone());
                    }
                continue;
            };
            let (Some(sid), Some(pid)) = (j.get("sessionId").and_then(Value::as_str), j.get("pid").and_then(Value::as_i64)) else {
                if let Some((_, csid, cpid, true)) = self.reg_cache.get(&n)
                    && State::alive(*cpid) {
                        seen.insert(csid.clone());
                    }
                continue;
            };
            let pid = pid as i32;
            // Only the user's chats: Claude Code also registers background jobs and daemons (`kind`), pre-started spare
            // processes and sessions hosted inside another session.
            let chat = j.get("kind").and_then(Value::as_str).unwrap_or("interactive") == "interactive"
                && j.get("spare").and_then(Value::as_bool) != Some(true)
                && j.get("hostSessionId").and_then(Value::as_str).unwrap_or("").is_empty();
            // Same process, new session id: Claude moved this chat on (e.g. after compacting), not a new chat.
            if let Some((_, osid, opid, _)) = self.reg_cache.get(&n).cloned()
                && opid == pid && osid != sid && chat
                    && let Some(s) = self.sessions.get_mut(&osid) {
                        s.superseded_by = Some(sid.to_owned());
                    }
            self.reg_cache.insert(n, (mtime, sid.to_owned(), pid, chat));
            if !chat || !State::alive(pid) {
                continue;
            }
            seen.insert(sid.to_owned());
            // A second live process on this conversation that was updated earlier doesn't take the card over.
            let updated = j.get("updatedAt").and_then(Value::as_f64).unwrap_or(0.0);
            {
                let s = self.session(sid);
                if s.live && s.pid.is_some_and(|cur| cur != pid && State::alive(cur)) && s.reg_updated > updated {
                    continue;
                }
                s.reg_updated = updated;
                s.account = account.to_owned();
                s.live = true;
                s.ended_at = 0.0;
                s.pid = Some(pid);
                if let Some(name) = j.get("name").and_then(Value::as_str) {
                    s.name = name.to_owned();
                }
                // A file without a status says nothing about work: idle until Claude says busy (its transcript still shows
                // real work as it comes).
                s.reg = Some(j.get("status").and_then(Value::as_str).unwrap_or("idle").to_owned());
                s.waiting_for = j.get("waitingFor").and_then(Value::as_str).map(str::to_owned);
                s.status_since = j.get("statusUpdatedAt").and_then(Value::as_f64).or(j.get("updatedAt").and_then(Value::as_f64)).unwrap_or(s.status_since);
                s.kind = j.get("kind").and_then(Value::as_str).unwrap_or("").to_owned();
                s.entry = j.get("entrypoint").and_then(Value::as_str).unwrap_or("").to_owned();
                if s.cwd.is_empty()
                    && let Some(cwd) = j.get("cwd").and_then(Value::as_str) {
                        s.cwd = cwd.to_owned();
                    }
                if s.t.first_ts == 0.0 {
                    s.t.first_ts = j.get("startedAt").and_then(Value::as_f64).unwrap_or(0.0);
                }
                s.proc_started_at = j.get("startedAt").and_then(Value::as_f64).unwrap_or(0.0);
                if matches!(s.reg.as_deref(), Some("idle" | "shell")) {
                    s.t.pending.clear();
                }
            }
            self.state_dirty = true;
            let (cwd, id) = {
                let s = &self.sessions[sid];
                (s.cwd.clone(), s.id.clone())
            };
            let fp = self.transcript_for(&cwd, &id);
            if !self.cursors.contains_key(&fp) && Path::new(&fp).exists() {
                self.pump(&fp);
            }
        }
    }
}

/// A name for a tool call that came without one.
fn uuid_like(ts: f64) -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!("x{}-{}", ts as i64, N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}
