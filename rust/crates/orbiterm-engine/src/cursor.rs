//! Cursor (cursor-agent): its hooks' events and its transcripts, read as the engine's session of it.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use md5::{Digest, Md5};
use orbiterm_usage::cursor_hooks;
use serde_json::Value;

use crate::chat_paths::cursor_project_slug;
use crate::claude::file_stat;
use crate::model::{CursorSub, OtherAI, Pending, Tokens, id_key};
use crate::record::Input;
use crate::state::{MIN, State};
use crate::shellfiles::command_files;
use crate::support::*;
use orbiterm_base::{now_ms, paths};
use orbiterm_base::text::{clip as clips, fnv};
use orbiterm_usage::support::int;
use crate::view::{AgentView, Event, EventC};

/// What the Windows side looks up by hand: where a chat's transcripts and meta.json are (its folder key isn't guessable
/// there), found once and kept, looked for again every 10 s at most.
#[derive(Default)]
pub struct CursorState {
    tr_base: HashMap<String, String>,
    tr_looked: HashMap<String, f64>,
    meta_looked: HashMap<String, f64>,
}

/// How long (s) a Cursor tool call of each kind may run with nothing to show for it (no shell, no CPU) before it's taken
/// for waiting on the user's approval. The ones that never ask (reads, searches) aren't here; a web or MCP call waits on
/// the network, so it gets longer.
pub(crate) fn cursor_ask_after(cat: &str) -> Option<f64> {
    match cat {
        "bash" | "edit" => Some(4.0),
        "web" | "mcp" | "browser" => Some(20.0),
        _ => None,
    }
}

pub(crate) fn cursor_chats_root() -> String {
    format!("{}/chats", paths::cursor().to_string_lossy())
}

/// Cursor files a chat under the md5 of its folder's path.
pub(crate) fn cursor_folder_key(cwd: &str) -> String {
    // As its process sees the folder (a real path: /private/tmp, not /tmp), without a closing slash.
    let mut resolved = cwd;
    while resolved.len() > 1 && resolved.ends_with('/') {
        resolved = &resolved[..resolved.len() - 1];
    }
    Md5::digest(resolved.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// A folder as the file system has it, its links resolved as far as it exists.
pub(crate) fn real_folder(path: &str) -> String {
    let std = standardize(path);
    if let Ok(p) = std::fs::canonicalize(&std) {
        return p.to_string_lossy().into_owned();
    }
    let p = Path::new(&std);
    if let (Some(parent), Some(name)) = (p.parent(), p.file_name())
        && let Ok(real) = std::fs::canonicalize(parent) {
            return real.join(name).to_string_lossy().into_owned();
        }
    std
}

/// The bytes of a file from `from` to its end.
fn read_from(path: &str, from: u64) -> Vec<u8> {
    let Ok(mut fh) = std::fs::File::open(path) else { return Vec::new() };
    if fh.seek(SeekFrom::Start(from)).is_err() {
        return Vec::new();
    }
    let mut data = Vec::new();
    let _ = fh.read_to_end(&mut data);
    data
}

/// The lines of a hooks event file past `offset` (read on from there; a long file's last 2 MB), each parsed.
fn cursor_lines(path: &str, offset: &mut u64) -> Vec<Value> {
    let Some((size, _)) = file_stat(path) else { return Vec::new() };
    if size <= *offset {
        return Vec::new();
    }
    let from = (*offset).max(size.saturating_sub(2 << 20));
    let data = read_from(path, from);
    let Some(last) = data.iter().rposition(|b| *b == b'\n') else { return Vec::new() };
    *offset = from + last as u64 + 1;
    data[..last].split(|b| *b == b'\n').filter_map(|l| serde_json::from_slice::<Value>(l).ok()).filter(Value::is_object).collect()
}

/// A Cursor tool call as a pending tool: its kind and what it's on, from the hook's tool name and input.
pub(crate) fn cursor_call(name: &str, input: Option<&Value>, at: f64, cwd: &str, server: Option<&str>) -> (Pending, Option<String>) {
    let empty = Value::Null;
    let args = input.filter(|i| i.is_object()).unwrap_or(&empty);
    let str_of = |keys: &[&str]| -> Option<String> { keys.iter().find_map(|k| args.get(*k).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)) };
    let mut file = str_of(&["path", "file_path", "target_file", "filePath", "target_notebook"]);
    // Its calls name a file as they were asked to (`m.py`): one file, whichever way it's named.
    if let Some(f) = &file
        && !is_abs(f) && !f.starts_with('~') && !cwd.is_empty() {
            file = Some(format!("{}/{f}", cwd.trim_end_matches('/')));
        }
    let mut what = str_of(&["command", "query", "search_term", "url", "pattern", "glob_pattern", "glob", "description", "prompt"]).or_else(|| file.clone()).unwrap_or_else(|| name.to_owned());
    let mut name = name.to_owned();
    // Its Glob comes as a Grep with no pattern, only a `glob`.
    if name == "Grep" && args.get("pattern").and_then(Value::as_str).unwrap_or("").is_empty()
        && let Some(g) = args.get("glob").and_then(Value::as_str).filter(|g| !g.is_empty()) {
            name = "Glob".into();
            what = g.to_owned();
        }
    let low = name.to_lowercase();
    let (n, c): (String, &str) = match low.as_str() {
        "shell" | "bash" | "writeshellstdin" | "runterminalcmd" | "run_terminal_cmd" => ("Bash".into(), "bash"),
        "websearch" | "web_search" => ("WebSearch".into(), "web"),
        "webfetch" | "fetch" | "web_fetch" => ("WebFetch".into(), "web"),
        "read" | "readfile" | "read_file" | "readlints" => ("Read".into(), "read"),
        "glob" | "ls" | "list_dir" | "listdir" => ("Glob".into(), "search"),
        "grep" | "semanticsearch" | "codebase_search" | "filesearch" | "file_search" => ("Grep".into(), "search"),
        "write" | "strreplace" | "str_replace" | "delete" | "applypatch" | "apply_patch" | "editnotebook" | "edit" | "multiedit" | "edit_file" | "delete_file" => ("Edit".into(), "edit"),
        "task" | "subagent" => ("Task".into(), "agent"),
        "computeruse" | "recordscreen" => ("Browser".into(), "browser"),
        x if x.starts_with("mcp") || x == "callmcptool" || x == "fetchmcpresource" || x == "listmcpresources" => ("MCP".into(), "mcp"),
        _ => (name.clone(), "plan"),
    };
    // Named as Claude's calls are (summarize), so the map's beams, the log and the panels read the same for either.
    let path = file.as_deref().unwrap_or("");
    let given = |keys: &[&str]| str_of(keys).unwrap_or_else(|| what.clone());
    let (one, two);
    let input = match n.as_str() {
        "WebSearch" => {
            one = given(&["search_term", "query"]);
            Input { query: one.as_str().into(), ..Default::default() }
        }
        "WebFetch" => {
            one = given(&["url"]);
            Input { url: one.as_str().into(), ..Default::default() }
        }
        "Read" | "Edit" => Input { file_path: path.into(), ..Default::default() },
        "Grep" => Input { pattern: args.get("pattern").and_then(Value::as_str).unwrap_or(&what).into(), path: path.into(), ..Default::default() },
        "Glob" => {
            one = given(&["glob_pattern", "glob"]);
            Input { pattern: one.as_str().into(), ..Default::default() }
        }
        "Bash" => {
            one = given(&["command"]);
            two = str_of(&["description"]).unwrap_or_default();
            Input { command: one.as_str().into(), description: two.as_str().into(), ..Default::default() }
        }
        "Task" => {
            one = given(&["description"]);
            Input { description: one.as_str().into(), ..Default::default() }
        }
        _ => Input::default(),
    };
    let mut label = summarize(&n, &input).label;
    if n == "MCP" {
        let tool = name.strip_prefix("MCP:").unwrap_or(&name);
        label = server.map_or_else(|| tool.to_owned(), |s| format!("{s}.{tool}"));
    }
    if label.is_empty() || n == "plan" {
        label = clips(&what.replace('\n', " "), 120);
    }
    // One file, whichever way its folder is named (`/tmp` and `/private/tmp`).
    let real = if c == "read" || c == "edit" { file.as_deref().map(real_folder) } else { None };
    (Pending::new(&n, c, label.replace('\n', " "), at), real)
}

/// Cursor spills a big tool result (a web page, a long output) into a file of its own under its folder
/// (`~/.cursor/projects/<folder>/agent-tools/<id>.txt`) with a Write call: its housekeeping, not the user's file.
fn cursor_internal(p: &Value) -> bool {
    let input = p.get("tool_input").filter(|i| i.is_object()).unwrap_or(&Value::Null);
    let f = input.get("file_path").and_then(Value::as_str).or(input.get("path").and_then(Value::as_str)).or(p.get("file_path").and_then(Value::as_str)).unwrap_or("");
    let (mut f, mut home) = (f.replace('\\', "/"), paths::cursor().to_string_lossy().replace('\\', "/"));
    if cfg!(windows) {
        f = f.to_lowercase();
        home = home.to_lowercase();
    }
    f.contains("/agent-tools/") && (f.starts_with(&format!("{home}/projects/")) || f.contains("/.cursor/projects/"))
}

impl State {
    /// Cursor's own records of the chat: its title, from the meta.json of its saved chat (~/.cursor/chats/<md5 of the
    /// folder>/<conversation id>/), read again when it changes. On Windows the key isn't guessable: the chat is looked for
    /// under every key, every 10 s at most.
    fn read_cursor_title(&mut self, o: &mut OtherAI) {
        let Some(conv) = o.conv_id.clone().filter(|_| !o.cwd.is_empty()) else { return };
        let root = cursor_chats_root();
        let mut path = format!("{root}/{}/{conv}/meta.json", cursor_folder_key(&o.cwd));
        if cfg!(windows) && !Path::new(&path).exists() {
            let now = now_ms();
            if now - self.cursor.meta_looked.get(&o.id).copied().unwrap_or(0.0) < 10_000.0 {
                return;
            }
            self.cursor.meta_looked.insert(o.id.clone(), now);
            let found = std::fs::read_dir(&root).ok().and_then(|rd| rd.flatten().map(|e| format!("{}/{conv}/meta.json", e.path().to_string_lossy())).find(|f| Path::new(f).exists()));
            let Some(f) = found else { return };
            path = f;
        }
        let Some((_, mtime)) = file_stat(&path) else { return };
        if mtime == o.cursor_meta_mark {
            return;
        }
        o.cursor_meta_mark = mtime;
        let Some(title) = std::fs::read(&path).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()).and_then(|j| j.get("title").and_then(Value::as_str).map(str::to_owned)) else { return };
        let t = title.trim();
        if t != o.title {
            o.title = clips(t, 90);
            self.state_dirty = true;
        }
    }

    /// Cursor's hooks events (CursorHooks) for the conversation this cursor-agent is in: the turn open or over, the prompt,
    /// the tools it calls and their results, its subagents, its tokens. The conversation is the one its process last
    /// announced; a new one (`/new`, a resume) starts the reading again.
    pub(crate) fn read_cursor_events(&mut self, o: &mut OtherAI) {
        // `since` in ms, as the hooks crate takes it.
        if let Some(conv) = cursor_hooks::conversation(o.pid as u32, o.t.first_ts).filter(|c| Some(c) != o.conv_id.as_ref()) {
            o.conv_id = Some(conv.clone());
            o.log = Some(cursor_hooks::log(&conv).to_string_lossy().into_owned());
            o.log_offset = 0;
            o.turn_open = Some(false);
            o.call = None;
            o.cursor_subs.clear();
            o.cursor_sub_files.clear();
            o.cursor_tr_offset.clear();
            o.cursor_tr_lines.clear();
            o.cursor_web_open.clear();
            o.cursor_files.clear();
            o.cursor_mcp_server.clear();
            o.agents = Vec::new();
            o.title = String::new();
            o.prompt = String::new();
            o.cursor_meta_mark = 0.0;
            self.cursor.tr_base.remove(&o.id);
            self.cursor.meta_looked.remove(&o.id);
            self.state_dirty = true;
        }
        let Some(path) = o.log.clone() else { return };
        // Its transcript first, once it's known: it says which server an MCP call goes to, the hook's own event doesn't.
        if !o.cursor_tr_offset.is_empty() {
            self.read_cursor_transcripts(o);
        }
        let mut off = o.log_offset;
        let lines = cursor_lines(&path, &mut off);
        o.log_offset = off;
        self.apply_cursor_lines(o, &lines, None);
        self.read_cursor_sub_files(o);
        self.read_cursor_transcripts(o);
        self.read_cursor_title(o);
        let now = now_ms();
        let mut subs: Vec<&CursorSub> = o.cursor_subs.values().collect();
        subs.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut views: Vec<AgentView> = Vec::new();
        for s in subs {
            // Finished more than 15 minutes ago: off the list, as Claude's.
            if s.ended && now - s.last >= 15.0 * MIN {
                continue;
            }
            views.push(AgentView {
                id: s.id.clone(),
                sid: o.id.clone(),
                desc: if s.desc.is_empty() { if s.kind.is_empty() { "subagent".into() } else { s.kind.clone() } } else { s.desc.clone() },
                kind: s.kind.clone(),
                model: if s.model.is_empty() { o.t.model.clone() } else { s.model.clone() },
                bg: s.background,
                running: !s.ended,
                parked: Some(false),
                ended: Some(s.ended),
                first_ts: s.start,
                last_ts: s.last,
                tools: s.tools,
                errors: s.errors,
                web: s.web,
                cost: 0.0,
                tok: Tokens { input: s.tok_in, out: s.tok_out, cr: s.tok_cache, cw: 0 },
                pending: s.call.iter().map(|c| c.1.clone()).collect(),
                is_loop: false,
                last: s.call.as_ref().map(|c| c.1.clone()),
            });
        }
        let key = |list: &[AgentView]| -> Vec<String> {
            list.iter().map(|a| format!("{}{}{}{}{}", a.id, a.running, a.ended.unwrap_or(false), a.last.as_ref().map_or("", |l| l.l.as_str()), a.tools)).collect()
        };
        if key(&views) != key(&o.agents) {
            self.state_dirty = true;
        }
        o.agents = views;
    }

    /// The Read and the Write Cursor fires for one edit call are the same call (one id): what was counted as a read of the
    /// file becomes the edit it was part of, in the day's counts, the ticker, the files and on the map.
    fn cursor_read_became_edit(&mut self, o: &mut OtherAI, key: &str, old: &Pending, p: &Pending, file: Option<&str>, aid: Option<&str>) {
        let ts = p.t;
        o.resulted.remove(&id_key(key));
        let r = o.t.by_cat.entry("read".into()).or_default();
        *r = (*r - 1).max(0);
        *o.t.by_cat.entry("edit".into()).or_default() += 1;
        let r = self.g.by_cat.entry("read".into()).or_default();
        *r = (*r - 1).max(0);
        *self.g.by_cat.entry("edit".into()).or_default() += 1;
        self.minute(old.t, |m| {
            let r = &mut m.cats[cat_index("read")];
            *r = (*r - 1).max(0);
            m.cats[cat_index("edit")] += 1;
        });
        if let Some(t) = self.g.ticker.iter_mut().rev().find(|t| t.id == key) {
            t.c = "edit".into();
            t.n = p.n.clone();
            t.st = "run".into();
        }
        if let Some(f) = o.cursor_files.remove(key)
            && let Some(heat) = self.g.files.get_mut(&f) {
                heat.r = (heat.r - 1).max(0);
            }
        self.note_last_call("edit", &p.l, ts, &o.id);
        // The read line on the map and in the log ends there, the edit starts under the same name.
        let mut e = Event::new("result", ts, &o.id, aid);
        e.id = Some(key.into());
        e.ok = Some(true);
        e.m = Some(String::new());
        e.n = Some(old.n.clone());
        e.c = Some(EventC::Cat(old.c.clone()));
        self.emit(e, true);
        self.other_calls.insert(id_key(key), (p.clone(), false));
        if let Some(file) = file {
            self.touch_file(file, "Edit", &o.id, aid, ts);
        }
        let mut e = Event::new("tool", ts, &o.id, aid);
        e.id = Some(key.into());
        e.n = Some(p.n.clone());
        e.c = Some(EventC::Cat(p.c.clone()));
        e.l = Some(p.l.clone());
        self.emit(e, true);
        self.state_dirty = true;
    }

    /// The folder of a chat's transcripts (`projects/<folder>/agent-transcripts/<chat id>`): under its folder's name with
    /// every other character a dash; on Windows else looked for under every project (every 10 s at most), and kept.
    fn cursor_transcript_dir(&mut self, o: &OtherAI) -> Option<String> {
        let conv = o.conv_id.as_ref().filter(|_| !o.cwd.is_empty())?;
        if let Some(b) = self.cursor.tr_base.get(&o.id) {
            return Some(b.clone());
        }
        let projects = format!("{}/projects", paths::cursor().to_string_lossy());
        let guess = format!("{projects}/{}/agent-transcripts/{conv}", cursor_project_slug(&o.cwd));
        if !cfg!(windows) || Path::new(&guess).exists() {
            return Some(guess);
        }
        let now = now_ms();
        if now - self.cursor.tr_looked.get(&o.id).copied().unwrap_or(0.0) < 10_000.0 {
            return None;
        }
        self.cursor.tr_looked.insert(o.id.clone(), now);
        let found = std::fs::read_dir(&projects).ok()?.flatten().map(|e| format!("{}/agent-transcripts/{conv}", e.path().to_string_lossy())).find(|d| Path::new(d).exists())?;
        self.cursor.tr_base.insert(o.id.clone(), found.clone());
        Some(found)
    }

    /// Web calls (WebSearch, WebFetch) fire no hook at all in Cursor. They are in its transcript of the chat, which it
    /// writes as it goes (`agent-transcripts/<chat id>/<chat id>.jsonl`, a subagent's under `subagents/`) as a
    /// `CallDynamicTool` of the `cursor` namespace: read from there, each line named by its number. The transcript has no
    /// times and no results: a call began when its line was first seen, and ended when the next line came or the turn did.
    fn read_cursor_transcripts(&mut self, o: &mut OtherAI) {
        let Some(conv) = o.conv_id.clone().filter(|_| !o.cwd.is_empty()) else { return };
        let Some(base) = self.cursor_transcript_dir(o) else { return };
        let mut files: Vec<(String, String, Option<String>)> = vec![(format!("{base}/{conv}.jsonl"), conv.clone(), None)];
        for (sid, s) in &o.cursor_subs {
            if !s.conv.is_empty() {
                files.push((format!("{base}/subagents/{}.jsonl", s.conv), s.conv.clone(), Some(sid.clone())));
            }
        }
        let now = now_ms();
        for (path, owner, aid) in files {
            let Some((size, _)) = file_stat(&path).filter(|s| s.0 > 0) else { continue };
            // First time this process sees the file (the app was reopened, Cursor was found running, a chat was resumed):
            // what's in it is history, not live. Only the turn in progress counts, from the last prompt line on, at that
            // turn's start, and its calls are over at once: nothing replays beams or waits for a result.
            let first = !o.cursor_tr_offset.contains_key(&path);
            let mut offset = o.cursor_tr_offset.get(&path).copied().unwrap_or(0);
            if size <= offset {
                o.cursor_tr_offset.insert(path, offset);
                continue;
            }
            let from = offset.max(size.saturating_sub(2 << 20));
            let data = read_from(&path, from);
            let Some(last) = data.iter().rposition(|b| *b == b'\n') else { continue };
            offset = from + last as u64 + 1;
            o.cursor_tr_offset.insert(path.clone(), offset);
            // Each line with the byte offset it starts at: the name of its calls (a resumed chat counts from where it is).
            let mut lines: Vec<(u64, Value)> = Vec::new();
            let mut pos = from;
            for raw in data[..last].split(|b| *b == b'\n') {
                if let Ok(j) = serde_json::from_slice::<Value>(raw)
                    && j.is_object() {
                        lines.push((pos, j));
                    }
                pos += raw.len() as u64 + 1;
            }
            if first {
                if aid.is_none() && !(o.turn_open == Some(true) && o.turn_start > 0.0) {
                    continue;
                }
                if let Some(u) = lines.iter().rposition(|l| l.1.get("role").and_then(Value::as_str) == Some("user")) {
                    lines.drain(..u);
                } else if aid.is_none() {
                    continue;
                }
            }
            if lines.is_empty() {
                continue;
            }
            let when = if first { aid.as_ref().and_then(|a| o.cursor_subs.get(a)).map(|s| s.start).unwrap_or(o.turn_start) } else { now };
            // A line after the open web calls tells they're over.
            let open: Vec<(String, f64)> = o.cursor_web_open.iter().filter(|(_, v)| v.1 == aid).map(|(k, v)| (k.clone(), v.0)).collect();
            for (key, start) in open {
                self.other_result(o, &key, true, now, Some((now - start).max(0.0)), aid.as_deref());
                o.cursor_web_open.remove(&key);
            }
            if aid.is_none() && o.call.as_ref().is_some_and(|c| c.1.c == "web") {
                o.call = None;
            }
            for (at, j) in &lines {
                if j.get("type").and_then(Value::as_str) == Some("turn_ended") {
                    continue;
                }
                let Some(content) = j.get("message").and_then(|m| m.get("content")).and_then(Value::as_array) else { continue };
                for (k, item) in content.iter().enumerate() {
                    if item.get("type").and_then(Value::as_str) != Some("tool_use") || item.get("name").and_then(Value::as_str) != Some("CallDynamicTool") {
                        continue;
                    }
                    let Some(input) = item.get("input").filter(|i| i.is_object()) else { continue };
                    let (Some(ns), Some(tool)) = (input.get("namespace").and_then(Value::as_str), input.get("toolName").and_then(Value::as_str)) else { continue };
                    // An MCP tool's server is the namespace Cursor calls it in (its hook says only the tool).
                    if ns != "cursor" {
                        o.cursor_mcp_server.insert(tool.to_owned(), ns.to_owned());
                        continue;
                    }
                    if tool != "WebSearch" && tool != "WebFetch" {
                        continue;
                    }
                    // Named as the hook calls are (Claude's labels: a URL as host and path, a query with its secrets masked).
                    let (call, _) = cursor_call(tool, input.get("arguments"), when, &o.cwd, None);
                    let key = format!("cursor:tr:{owner}:{at}:{k}");
                    self.other_tool(o, &key, &call, &[], Vec::new, aid.as_deref());
                    if first {
                        self.other_result(o, &key, true, when, Some(0.0), aid.as_deref());
                    } else {
                        o.cursor_web_open.insert(key.clone(), (now, aid.clone()));
                        match &aid {
                            None => o.call = Some((key.clone(), call.clone())),
                            Some(a) => {
                                if let Some(s) = o.cursor_subs.get_mut(a) {
                                    s.call = Some((key.clone(), call.clone()));
                                }
                            }
                        }
                    }
                    if let Some(s) = aid.as_ref().and_then(|a| o.cursor_subs.get_mut(a)) {
                        s.tools += 1;
                        s.web += 1;
                    }
                }
            }
        }
    }

    /// The web calls still open (their end isn't in any hook) end with the turn.
    fn close_cursor_web(&mut self, o: &mut OtherAI, ts: f64) {
        let open: Vec<(String, (f64, Option<String>))> = o.cursor_web_open.drain().collect();
        for (key, (start, aid)) in open {
            self.other_result(o, &key, true, ts, Some((ts - start).max(0.0)), aid.as_deref());
            if let Some(s) = aid.as_ref().and_then(|a| o.cursor_subs.get_mut(a)) {
                s.call = None;
            }
        }
        if o.call.as_ref().is_some_and(|c| c.1.c == "web") {
            o.call = None;
        }
    }

    /// A subagent's own tool events: Cursor runs it as a conversation of its own, in an event file of the same cursor-agent
    /// process (each event names it) that begins with a tool call, not a session. Its file goes to the Task call whose
    /// result names it (agentId), or while that is out, to the oldest Task call without one.
    fn read_cursor_sub_files(&mut self, o: &mut OtherAI) {
        if !o.cursor_subs.values().any(|s| !s.ended || s.background) && o.cursor_sub_files.is_empty() {
            return;
        }
        let dir = cursor_hooks::dir();
        let names: Vec<String> = std::fs::read_dir(&dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".jsonl")).collect()).unwrap_or_default();
        for name in names {
            let path = dir.join(&name).to_string_lossy().into_owned();
            if Some(&path) == o.log.as_ref() || o.cursor_sub_files.contains_key(&path) || o.cursor_skip.contains(&path) {
                continue;
            }
            let Some((_, mtime)) = file_stat(&path).filter(|s| s.1 >= o.t.first_ts) else { continue };
            let mut off = 0u64;
            let lines = cursor_lines(&path, &mut off);
            match lines.first() {
                Some(first) if first.get("agent").and_then(Value::as_i64) == Some(i64::from(o.pid)) && first.get("e").and_then(Value::as_str) == Some("preToolUse") => {
                    o.cursor_sub_files.insert(path, first.get("t").and_then(Value::as_f64).unwrap_or(mtime));
                }
                _ => {
                    o.cursor_skip.insert(path);
                }
            }
        }
        // Which subagent each file is: by the Task result's agentId, else in order.
        let mut by_time: Vec<(&String, &f64)> = o.cursor_sub_files.iter().collect();
        by_time.sort_by(|a, b| a.1.total_cmp(b.1));
        let claimed: Vec<String> = o.cursor_subs.values().filter(|s| !s.conv.is_empty()).map(|s| cursor_hooks::log(&s.conv).to_string_lossy().into_owned()).collect();
        let mut free: Vec<String> = by_time.into_iter().map(|(p, _)| p.clone()).filter(|p| !claimed.contains(p)).collect();
        let mut ids: Vec<String> = o.cursor_subs.keys().cloned().collect();
        ids.sort_by(|a, b| o.cursor_subs[a].start.total_cmp(&o.cursor_subs[b].start));
        for id in ids {
            if o.cursor_subs[&id].conv.is_empty() && !free.is_empty() {
                let f = free.remove(0);
                let stem = f.rsplit(['/', '\\']).next().unwrap_or("");
                let stem = stem.rsplit_once('.').map_or(stem, |(s, _)| s).to_owned();
                if let Some(s) = o.cursor_subs.get_mut(&id) {
                    s.conv = stem;
                }
            }
        }
        let list: Vec<(String, CursorSub)> = o.cursor_subs.iter().filter(|(_, s)| !s.conv.is_empty()).map(|(k, s)| (k.clone(), s.clone())).collect();
        for (id, s) in list {
            let mut offset = s.offset;
            let lines = cursor_lines(&cursor_hooks::log(&s.conv).to_string_lossy(), &mut offset);
            if let Some(x) = o.cursor_subs.get_mut(&id) {
                x.offset = offset;
            }
            self.apply_cursor_lines(o, &lines, Some(&id));
            // A background one has no result at its end: quiet for two minutes, it's over.
            if s.background && !s.ended && now_ms() - s.last > 2.0 * MIN
                && let Some(x) = o.cursor_subs.get_mut(&id) {
                    x.ended = true;
                }
        }
    }

    /// A batch of hooks events.
    fn apply_cursor_lines(&mut self, o: &mut OtherAI, lines: &[Value], sub: Option<&str>) {
        for j in lines {
            self.apply_cursor_event(o, j, sub);
        }
    }

    /// One hooks event; `sub` is the subagent whose own file it is from.
    fn apply_cursor_event(&mut self, o: &mut OtherAI, j: &Value, sub: Option<&str>) {
        let (Some(e), Some(p)) = (j.get("e").and_then(Value::as_str), j.get("p").filter(|p| p.is_object())) else { return };
        let ts = j.get("t").and_then(Value::as_f64).unwrap_or_else(now_ms);
        let generation = p.get("generation_id").and_then(Value::as_str).unwrap_or("");
        // Its hooks call the model it picks for itself "default": the TUI says Auto.
        if sub.is_none()
            && let Some(m) = p.get("model").and_then(Value::as_str).filter(|m| !m.is_empty() && *m != "unknown") {
                o.t.model = if m == "default" { "auto".into() } else { m.to_owned() };
            }
        if let Some(s) = sub.and_then(|s| o.cursor_subs.get_mut(s)) {
            s.last = s.last.max(ts);
        }
        let turn_key = format!("cursor:{}", if generation.is_empty() { format!("{}:{}", o.conv_id.clone().unwrap_or_default(), ts as i64) } else { generation.to_owned() });
        match e {
            "sessionStart"
                if o.turn_open.is_none() => {
                    o.turn_open = Some(false);
                }
            "beforeSubmitPrompt" => {
                if sub.is_some() {
                    return;
                }
                self.close_cursor_web(o, ts);
                o.turn_open = Some(true);
                o.turn_start = ts;
                o.call = None;
                o.turns += 1;
                let text = p.get("prompt").and_then(Value::as_str).unwrap_or("").trim().to_owned();
                if !text.is_empty() {
                    o.prompt = clips(&text, 200);
                    self.other_text(o, &format!("{turn_key}:in"), "prompt", &text, ts);
                }
            }
            "afterAgentResponse" => {
                if sub.is_none()
                    && let Some(text) = p.get("text").and_then(Value::as_str) {
                        self.other_text(o, &format!("{turn_key}:say:{}", fnv(text)), "say", text, ts);
                    }
            }
            "stop" => {
                if sub.is_some() {
                    return;
                }
                o.turn_open = Some(false);
                o.call = None;
                self.close_cursor_web(o, ts);
                // The turn is over: a subagent still out (its result lost, or interrupted) isn't running any more.
                for s in o.cursor_subs.values_mut().filter(|s| !s.ended && !s.background) {
                    s.ended = true;
                }
                // Its input counts the cache reads and writes too: what's left is new input (the writes are in it already).
                let cached = int(p.get("cache_read_tokens"));
                let i = (int(p.get("input_tokens")) - cached).max(0);
                let out = int(p.get("output_tokens"));
                if i + out + cached > 0 {
                    self.other_tokens(o, &format!("{turn_key}:tok"), ts, i, out, cached);
                }
            }
            "sessionEnd" => {
                o.turn_open = Some(false);
                o.call = None;
                self.close_cursor_web(o, ts);
                for s in o.cursor_subs.values_mut().filter(|s| !s.ended) {
                    s.ended = true;
                }
            }
            "preCompact"
                if sub.is_none() => {
                    o.ctx = int(p.get("context_tokens"));
                    o.ctx_max = int(p.get("context_window_size")) as f64;
                }
            "preToolUse" => {
                let Some(id) = p.get("tool_use_id").and_then(Value::as_str) else { return };
                if cursor_internal(p) {
                    return;
                }
                // A payload cut down by the hook script (a big file written) keeps its names at the top, not under tool_input.
                let tool_name = p.get("tool_name").and_then(Value::as_str);
                let server = tool_name.and_then(|n| n.strip_prefix("MCP:")).and_then(|t| o.cursor_mcp_server.get(t)).cloned();
                let input = p.get("tool_input").filter(|i| !i.is_null()).unwrap_or(p);
                let (call, file) = cursor_call(tool_name.unwrap_or("tool"), Some(input), ts, &o.cwd, server.as_deref());
                let key = format!("cursor:{id}");
                let is_new = !o.counted.contains(&id_key(&key));
                if let Some(sub) = sub {
                    if let Some(s) = o.cursor_subs.get_mut(sub) {
                        s.call = Some((id.to_owned(), call.clone()));
                        if is_new {
                            s.tools += 1;
                            if call.c == "web" {
                                s.web += 1;
                            }
                        }
                    }
                } else {
                    o.call = Some((id.to_owned(), call.clone()));
                    // A Task call is a subagent, running until its result.
                    if call.n == "Task" {
                        let empty = Value::Null;
                        let input = p.get("tool_input").filter(|i| i.is_object()).unwrap_or(&empty);
                        let sid = format!("{:08x}", fnv(id) as u32);
                        let mut s = o.cursor_subs.get(&sid).cloned().unwrap_or_else(|| CursorSub { id: sid.clone(), ..Default::default() });
                        s.call_id = id.to_owned();
                        if let Some(t) = input.get("subagent_type").and_then(Value::as_str) {
                            s.kind = t.to_owned();
                        }
                        let first_line = input.get("prompt").and_then(Value::as_str).unwrap_or("").lines().find(|l| !l.is_empty()).unwrap_or("").to_owned();
                        s.desc = clips(input.get("description").and_then(Value::as_str).filter(|d| !d.is_empty()).unwrap_or(&first_line), 90);
                        if let Some(m) = input.get("model").and_then(Value::as_str).filter(|m| !m.is_empty() && *m != "inherit") {
                            s.model = m.to_owned();
                        }
                        s.background = input.get("run_in_background").and_then(Value::as_bool) == Some(true);
                        if s.start == 0.0 {
                            s.start = ts;
                        }
                        s.last = s.last.max(ts);
                        o.cursor_subs.insert(sid, s);
                    }
                }
                // Its edit tool reads the file first and writes it after, both under ONE call id: one edit, not a read and an edit.
                let old = self.other_calls.get(&id_key(&key)).map(|c| c.0.clone()).filter(|old| old.c == "read" && call.c == "edit");
                if let Some(old) = old {
                    self.cursor_read_became_edit(o, &key, &old, &call, file.as_deref(), sub);
                } else {
                    if let (Some(f), "read") = (&file, call.c.as_str()) {
                        o.cursor_files.insert(key.clone(), f.clone());
                    }
                    // A shell call's command, from the folder the hook names (or the chat's).
                    let mut shell: Vec<String> = Vec::new();
                    if call.c == "bash" {
                        let input = p.get("tool_input").filter(|i| i.is_object()).unwrap_or(p);
                        let dir = ["working_directory", "workdir", "cwd"]
                            .iter()
                            .find_map(|k| input.get(*k).and_then(Value::as_str).or(p.get(*k).and_then(Value::as_str)).filter(|s| !s.is_empty()))
                            .unwrap_or(&o.cwd)
                            .to_owned();
                        if let Some(command) = input.get("command").and_then(Value::as_str) {
                            shell = command_files(command, &dir);
                        }
                    }
                    let files: Vec<String> = file.into_iter().collect();
                    self.other_tool(o, &key, &call, &files, || shell, sub);
                }
            }
            "postToolUse" | "postToolUseFailure" => {
                let Some(id) = p.get("tool_use_id").and_then(Value::as_str) else { return };
                if cursor_internal(p) {
                    return;
                }
                let key = format!("cursor:{id}");
                if let Some(sub) = sub {
                    if let Some(s) = o.cursor_subs.get_mut(sub) {
                        if s.call.as_ref().is_some_and(|c| c.0 == id) {
                            s.call = None;
                        }
                        if e == "postToolUseFailure" && o.counted.contains(&id_key(&key)) && !o.resulted.contains(&id_key(&key)) {
                            s.errors += 1;
                        }
                    }
                } else {
                    if o.call.as_ref().is_some_and(|c| c.0 == id) {
                        o.call = None;
                    }
                    if let Some(sid) = o.cursor_subs.iter().find(|(_, s)| s.call_id == id).map(|(k, _)| k.clone()) {
                        // The Task is over, and its result names the subagent's conversation.
                        let out = p.get("tool_output").and_then(Value::as_str).and_then(|s| serde_json::from_str::<Value>(s).ok()).filter(Value::is_object);
                        if let Some(s) = o.cursor_subs.get_mut(&sid) {
                            if let Some(out) = &out {
                                if let Some(agent) = out.get("agentId").and_then(Value::as_str).filter(|a| !a.is_empty()) {
                                    s.conv = agent.to_owned();
                                }
                                if out.get("isBackground").and_then(Value::as_bool) == Some(true) {
                                    s.background = true;
                                }
                            }
                            if !s.background || e == "postToolUseFailure" {
                                s.ended = true;
                            }
                            s.last = s.last.max(ts);
                            s.call = None;
                        }
                    }
                }
                let d = self.other_calls.get(&id_key(&key)).map(|c| (ts - c.0.t).max(0.0));
                self.other_result(o, &key, e == "postToolUse", ts, d, sub);
            }
            _ => {}
        }
        self.state_dirty = true;
    }
}
