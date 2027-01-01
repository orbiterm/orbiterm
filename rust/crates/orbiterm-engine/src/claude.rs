//! Claude Code: its transcripts (every prompt, tool call, result and token count) and its session registry.

mod registry;
mod tools;

use std::collections::HashSet;
use std::path::Path;

use serde_json::Value;

use crate::lines::unread_record;
use crate::model::{Cursor, ModelAgg, Pending, Session, SubAgent, Track, id_key};
use crate::record::{Block, Content, Record};
use crate::state::{Job, MIN, State};
use crate::shellfiles::command_files;
use crate::support::*;
use orbiterm_base::now_ms;
use orbiterm_base::text::clip as clips;
use orbiterm_usage::support::{parse_iso, seek_time};
use orbiterm_base::mask::redact;
use orbiterm_usage::prices::{cache_saved, price_for, short_model};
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
                if let Some(t) = rec.ai_title.get() {
                    s.ai_title = clips(&redact(t), 90);
                    if !s.title_is_custom {
                        s.title = s.ai_title.clone();
                    }
                }
            }
            Some("custom-title") => self.on_custom_title(rec, &mut s, f_caught_up),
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

    /// Claude's own /rename: it becomes the chat's title. Against a name given here, the newer one wins: one just written is newer;
    /// the file's past is left to the list's scan, which can date it. An empty one is Claude's "no name" (a name cleared): the
    /// AI's title is back.
    fn on_custom_title(&mut self, rec: &Record, s: &mut Session, caught_up: bool) {
        let Some(t) = rec.custom_title.get() else { return };
        let was = std::mem::take(&mut s.title);
        s.title_is_custom = !t.is_empty();
        s.title = if s.title_is_custom { clips(&redact(t), 90) } else { s.ai_title.clone() };
        if !caught_up {
            return;
        }
        if s.title_is_custom {
            self.host.note_custom_title(&s.id, t, true, &|_| None);
        }
        // The list has its titles from the files: read again now, or its row would keep the old one for a minute or two.
        if s.title != was {
            self.state_dirty = true;
            self.after(0.5, Job::HistoryChanged);
        }
    }

    fn on_assistant(&mut self, rec: &Record, s: &mut Session, a: &mut Option<SubAgent>, ts: f64, today: bool) {
        let none = Default::default();
        let m = rec.message.0.as_ref().unwrap_or(&none);
        let model = m.model.get();
        let aid = a.as_ref().map(|x| x.id.clone());
        if rec.is_api_error_message.0 || model == Some("<synthetic>") {
            let joined = m.content.blocks().filter_map(|c| c.text.get()).collect::<Vec<_>>().join(" ");
            let txt = clips(&redact(&joined), 100);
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
                    self.g.saved += cache_saved(model, u.cache_read_input_tokens.0);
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
                c.off = seek_time(Path::new(&c.path), size, self.day0 - 10.0 * MIN);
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
}

/// A name for a tool call that came without one.
fn uuid_like(ts: f64) -> String {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    format!("x{}-{}", ts as i64, N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}
