//! The saved chats for the sidebar: Claude's transcripts, Antigravity's, Codex's and Cursor's conversations.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use orbiterm_base::paths;
use orbiterm_base::text::percent_decode;
use serde_json::Value;

use crate::chat_paths::{cursor_project_slug, is_codex_log, is_session_id};
use crate::claude::file_stat;
use crate::lines::{has, head};
use crate::record::ListRecord;
use crate::sqlite::{agy_open, agy_rows};
use crate::state::{EngineEvent, State};
use crate::support::standardize;
use orbiterm_base::text::clip as clips;
use orbiterm_usage::support::{first_time, parse_iso};
use crate::view::ChatItem;
use crate::Host;

#[derive(Default)]
pub struct HistoryState {
    /// Cursor's meta.json files as last read, by path: size, time, and whether the chat is one to list.
    metas: HashMap<String, (u64, f64, bool)>,
}

/// A path as Codex keeps it on Windows, without the `\\?\` it puts before a drive.
fn plain_path(p: &str) -> String {
    if cfg!(windows) {
        if let Some(r) = p.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{r}");
        }
        if let Some(r) = p.strip_prefix(r"\\?\") {
            return r.to_owned();
        }
    }
    p.to_owned()
}

/// Fills `buf` from `from` on; returns how many bytes there were.
fn read_at(fh: &mut std::fs::File, from: u64, buf: &mut [u8]) -> usize {
    if fh.seek(SeekFrom::Start(from)).is_err() {
        return 0;
    }
    let mut got = 0;
    while got < buf.len() {
        match fh.read(&mut buf[got..]) {
            Ok(0) | Err(_) => break,
            Ok(n) => got += n,
        }
    }
    got
}

impl State {
    pub(crate) fn scan_history(&mut self, force: bool) {
        let Ok(dirs) = std::fs::read_dir(&self.projects) else { return };
        let mut changed = force;
        let mut present: HashSet<String> = HashSet::new();
        // One buffer for all of them (hundreds, at the first scan).
        let mut buf: Vec<u8> = Vec::new();
        for d in dirs.flatten() {
            let dir = d.path();
            let Ok(names) = std::fs::read_dir(&dir) else { continue };
            for n in names.flatten() {
                let name = n.file_name().to_string_lossy().into_owned();
                let Some(sid) = name.strip_suffix(".jsonl") else { continue };
                let path = n.path().to_string_lossy().into_owned();
                present.insert(sid.to_owned());
                let Some((size, mtime)) = file_stat(&path) else { continue };
                if self.history.get(sid).is_some_and(|o| o.mtime == mtime && o.size == size) {
                    continue;
                }
                let mut item = self.history.get(sid).cloned().unwrap_or_else(|| ChatItem { id: sid.to_owned(), tool: "claude".into(), ..Default::default() });
                // Where it started doesn't change while the file only grows.
                if size < item.size {
                    item.cwd.clear();
                }
                item.path = path;
                item.mtime = mtime;
                item.size = size;
                read_tail(&mut item, self.host.as_ref(), &mut buf);
                self.history.insert(sid.to_owned(), item);
                changed = true;
            }
        }
        let gone: Vec<String> = self.history.iter().filter(|(k, v)| v.tool == "claude" && !present.contains(*k)).map(|(k, _)| k.clone()).collect();
        for k in gone {
            self.history.remove(&k);
            changed = true;
        }
        // The renames remembered of chats whose transcript is gone (deleted, or Claude's own clean-up) go too.
        self.host.prune_chat_names(&present);
        // Antigravity's conversations from its SQLite database, Codex's, Cursor's.
        changed = self.scan_agy_history(&mut present) || changed;
        changed = self.scan_codex_history() || changed;
        changed = self.scan_cursor_history() || changed;
        if changed {
            self.publish_history();
        }
    }

    /// The saved chats for the sidebar, with the names given to them (Rename) in place of their own titles.
    pub(crate) fn publish_history(&mut self) {
        let mut items: Vec<ChatItem> = self
            .history
            .values()
            .filter(|i| !i.cwd.is_empty() && (!i.title.is_empty() || !i.last_prompt.is_empty()))
            .map(|i| {
                let mut i = i.clone();
                // Already there: the AI's title under a /rename one.
                if i.orig_title.is_empty() {
                    i.orig_title = i.title.clone();
                }
                i.title = self.host.chat_title(&i.id, None, &i.title);
                i
            })
            .collect();
        items.sort_by(|a, b| b.mtime.total_cmp(&a.mtime));
        // A closed channel means the app is gone: nothing to tell.
        let _ = self.out.try_send(EngineEvent::History(items));
    }

    /// Folders where chats ran, newest first (for the folder picker's "recent" list).
    pub(crate) fn recent_folders(&self, limit: usize) -> Vec<(String, f64)> {
        let mut list: Vec<&ChatItem> = self.history.values().collect();
        list.sort_by(|a, b| b.mtime.total_cmp(&a.mtime));
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for i in list {
            if i.cwd.is_empty() || !seen.insert(i.cwd.clone()) {
                continue;
            }
            if Path::new(&i.cwd).is_dir() {
                out.push((i.cwd.clone(), i.mtime));
            }
            if out.len() >= limit {
                break;
            }
        }
        out
    }

    /// Reads Antigravity's conversation_summaries.db and upserts items into `history`. Returns true when anything changed.
    /// `present` gets every id seen so stale ones are pruned.
    fn scan_agy_history(&mut self, present: &mut HashSet<String>) -> bool {
        let root = paths::agy().to_string_lossy().into_owned();
        let Some(db) = agy_open(&format!("{root}/conversation_summaries.db")) else { return false };
        let mut changed = false;
        // Fallback folder map from cache/last_conversations.json (folder -> conversation_id) when workspace_uris is empty.
        let mut last_by_conv = std::collections::HashMap::new();
        if let Some(Value::Object(last)) = std::fs::read(format!("{root}/cache/last_conversations.json")).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) {
            for (dir, cid) in last {
                if let Some(cid) = cid.as_str() {
                    last_by_conv.insert(cid.to_owned(), dir);
                }
            }
        }
        // Top-level CLI conversations only; skip the desktop app's own UI conversations. Older CLIs' lists may not have
        // app_data_dir, so fall back to nesting_depth = 0.
        let mut rows: Vec<(String, String, String, f64, String)> = Vec::new();
        for filter in ["nesting_depth = 0 AND IFNULL(app_data_dir, '') != 'antigravity'", "nesting_depth = 0"] {
            let sql = format!(
                "SELECT conversation_id, title, preview, last_modified_time, last_user_input_time, workspace_uris \
                 FROM conversation_summaries WHERE {filter} ORDER BY last_modified_time DESC LIMIT 200"
            );
            let mut got = Vec::new();
            let read = agy_rows(&db, &sql, &[], |col| {
                got.push((col(0), col(1), col(2), parse_iso(Some(&col(3))), col(5)));
                true
            });
            if read {
                rows = got;
                break;
            }
        }
        for (id, title, preview, row_mtime, uri_json) in rows {
            if id.is_empty() {
                continue;
            }
            present.insert(id.clone());
            // workspace_uris: a JSON array of "file:///absolute/path" strings; else last_conversations.json.
            let mut cwd = serde_json::from_str::<Vec<String>>(&uri_json).ok().and_then(|a| a.into_iter().next()).and_then(|u| file_url_path(&u)).unwrap_or_default();
            if cwd.is_empty()
                && let Some(dir) = last_by_conv.get(&id) {
                    cwd = dir.clone();
                }
            if cwd.is_empty() {
                continue;
            }
            let cwd = standardize(&cwd);
            let t_path = format!("{root}/brain/{id}/.system_generated/logs/transcript.jsonl");
            let db_path = format!("{root}/conversations/{id}.db");
            let t_stat = file_stat(&t_path).or_else(|| file_stat(&db_path));
            // Listed with nothing of it on disk any more (deleted from the chats list): it wouldn't open.
            if file_stat(&db_path).is_none() && t_stat.is_none() {
                present.remove(&id);
                continue;
            }
            let size = t_stat.map_or(0, |s| s.0);
            let mtime = row_mtime.max(t_stat.map_or(0.0, |s| s.1));
            // Only update when mtime or transcript size changed; a rename may not move the times: the title is compared too.
            if self.history.get(&id).is_some_and(|o| o.mtime == mtime && o.size == size && o.title == clips(&title, 90)) {
                continue;
            }
            let mut item = self.history.get(&id).cloned().unwrap_or_else(|| ChatItem { id: id.clone(), cwd: cwd.clone(), tool: "antigravity".into(), ..Default::default() });
            item.path = t_path.clone();
            item.mtime = mtime;
            item.size = size;
            item.cwd = cwd;
            item.title = clips(&title, 90);
            let mut last_prompt = clips(&preview, 160);
            if let (Ok(mut fh), Some((tsize, _))) = (std::fs::File::open(&t_path), t_stat)
                && tsize > 0 {
                    let mut data = vec![0u8; tsize.min(65_536) as usize];
                    let n = read_at(&mut fh, tsize - data.len() as u64, &mut data);
                    for line in data[..n].split(|b| *b == b'\n').rev() {
                        let Ok(rec) = serde_json::from_slice::<Value>(line) else { continue };
                        if rec.get("type").and_then(Value::as_str) == Some("USER_INPUT") {
                            let q = crate::agy::agy_request(rec.get("content"));
                            if !q.is_empty() {
                                last_prompt = clips(&q, 160);
                                break;
                            }
                        }
                    }
                }
            item.last_prompt = last_prompt;
            item.tool = "antigravity".into();
            self.history.insert(id, item);
            changed = true;
        }
        // Remove stale agy items whose conversation was deleted from the DB.
        let gone: Vec<String> = self.history.iter().filter(|(k, v)| v.tool == "antigravity" && !present.contains(*k)).map(|(k, _)| k.clone()).collect();
        for k in gone {
            self.history.remove(&k);
            changed = true;
        }
        changed
    }

    /// Codex's saved conversations, from its own state database (state_<n>.sqlite, as `codex resume` lists them): the ones
    /// begun in a terminal (its TUI), not its desktop app's or `codex exec`'s, nor those it archived, each with its log still
    /// on disk. Returns true when anything changed.
    fn scan_codex_history(&mut self) -> bool {
        let home = paths::codex().to_string_lossy().into_owned();
        let mut present: HashSet<String> = HashSet::new();
        let mut changed = false;
        // The newest schema's database (state_5.sqlite today). One that can't be read just now keeps the list as it was.
        let newest = std::fs::read_dir(&home).ok().and_then(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    let n = e.file_name().to_string_lossy().into_owned();
                    let v: u64 = n.strip_prefix("state_")?.strip_suffix(".sqlite")?.parse().ok()?;
                    Some((v, n))
                })
                .max_by_key(|(v, _)| *v)
        });
        let Some((_, newest)) = newest else { return self.prune_tool("codex", &present, changed) };
        let Some(db) = agy_open(&format!("{home}/{newest}")) else { return false };
        let mut cols: HashSet<String> = HashSet::new();
        agy_rows(&db, "SELECT name FROM pragma_table_info('threads')", &[], |col| {
            cols.insert(col(0));
            true
        });
        if !["id", "rollout_path", "cwd", "source"].iter().all(|c| cols.contains(*c)) {
            return self.prune_tool("codex", &present, changed);
        }
        let text = |n: &str| if cols.contains(n) { format!("IFNULL({n}, '')") } else { "''".to_owned() };
        let number = |n: &str| if cols.contains(n) { format!("IFNULL({n}, 0)") } else { "0".to_owned() };
        // Its TUI: "cli" before, and since it runs on Codex's app server, that server's source with the TUI as originator.
        let terminal = if cols.contains("originator") { "(source = 'cli' OR originator = 'codex-tui')" } else { "source = 'cli'" };
        let sql = format!(
            "SELECT id, rollout_path, cwd, {}, {}, {}, {}, {} FROM threads WHERE {} = 0 AND {terminal} ORDER BY {} DESC LIMIT 300",
            text("name"),
            text("title"),
            text("first_user_message"),
            text("preview"),
            number("updated_at_ms"),
            number("archived"),
            number("updated_at_ms"),
        );
        let mut found: Vec<Vec<String>> = Vec::new();
        agy_rows(&db, &sql, &[], |col| {
            found.push((0..8).map(&col).collect());
            true
        });
        for r in found {
            let (id, path) = (r[0].clone(), plain_path(&r[1]));
            if !is_codex_log(&path, &id, Path::new(&home)) {
                continue;
            }
            let Some((size, st_mtime)) = file_stat(&path) else { continue };
            let cwd = plain_path(&r[2]);
            if cwd.is_empty() {
                continue;
            }
            present.insert(id.clone());
            let mtime = r[7].parse::<f64>().unwrap_or(0.0).max(st_mtime);
            let title = [&r[3], &r[4], &r[5]].into_iter().find(|s| !s.is_empty()).cloned().unwrap_or_default();
            // Codex's /rename sets `name` without moving the times: the title is compared too.
            if self.history.get(&id).is_some_and(|o| o.mtime == mtime && o.size == size && o.title == clips(&title, 90)) {
                continue;
            }
            let prompt = if r[6].is_empty() { &r[5] } else { &r[6] };
            self.history.insert(
                id.clone(),
                ChatItem {
                    id,
                    path,
                    cwd: standardize(&cwd),
                    mtime,
                    size,
                    title: clips(&title, 90),
                    orig_title: String::new(),
                    last_prompt: clips(prompt, 160),
                    tool: "codex".into(),
                },
            );
            changed = true;
        }
        self.prune_tool("codex", &present, changed)
    }

    /// Items of `tool` that weren't seen go; returns whether anything changed.
    fn prune_tool(&mut self, tool: &str, present: &HashSet<String>, mut changed: bool) -> bool {
        let gone: Vec<String> = self.history.iter().filter(|(k, v)| v.tool == tool && !present.contains(*k)).map(|(k, _)| k.clone()).collect();
        for k in gone {
            self.history.remove(&k);
            changed = true;
        }
        changed
    }

    /// Cursor's saved chats, from the meta.json it keeps of each (chats/<md5 of the folder>/<chat id>/): the folder, the
    /// title it gave (after the first turn), the last change; the first line of the chat's transcript is its prompt. Not its
    /// subagents' chats, nor one nothing was said in. Returns true when anything changed.
    fn scan_cursor_history(&mut self) -> bool {
        let home = paths::cursor().to_string_lossy().into_owned();
        let root = format!("{home}/chats");
        let mut present: HashSet<String> = HashSet::new();
        let mut changed = false;
        let keys = std::fs::read_dir(&root).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>()).unwrap_or_default();
        for key in keys {
            let ids = std::fs::read_dir(format!("{root}/{key}")).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect::<Vec<_>>()).unwrap_or_default();
            for id in ids.into_iter().filter(|i| is_session_id(i)) {
                let path = format!("{root}/{key}/{id}/meta.json");
                let Some((size, st_mtime)) = file_stat(&path) else { continue };
                // One not written since it was read says the same.
                if let Some(&(s, t, listed)) = self.hist.metas.get(&path)
                    && (s, t) == (size, st_mtime) {
                        if listed {
                            present.insert(id);
                        }
                        continue;
                    }
                let Some(j) = std::fs::read(&path).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) else { continue };
                self.hist.metas.insert(path.clone(), (size, st_mtime, false));
                if j.get("hasConversation").and_then(Value::as_bool) != Some(true) || j.get("isSubagent").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                let Some(cwd) = j.get("cwd").and_then(Value::as_str).filter(|c| !c.is_empty()) else { continue };
                present.insert(id.clone());
                self.hist.metas.insert(path.clone(), (size, st_mtime, true));
                let mtime = orbiterm_usage::support::int(j.get("updatedAtMs")) as f64;
                let mtime = mtime.max(st_mtime);
                if self.history.get(&id).is_some_and(|o| o.mtime == mtime) {
                    continue;
                }
                let mut title = j.get("title").and_then(Value::as_str).unwrap_or("").trim().to_owned();
                let mut prompt = String::new();
                let transcript = format!("{home}/projects/{}/agent-transcripts/{id}/{id}.jsonl", cursor_project_slug(cwd));
                if let Ok(mut fh) = std::fs::File::open(&transcript) {
                    let mut start = vec![0u8; 16_384];
                    let n = read_at(&mut fh, 0, &mut start);
                    if let Some(line) = start[..n].split(|b| *b == b'\n').next() {
                        let first = serde_json::from_slice::<Value>(line).ok().and_then(|rec| {
                            rec.get("message")?.get("content")?.as_array()?.iter().find_map(|c| c.get("text").and_then(Value::as_str).map(str::to_owned))
                        });
                        if let Some(text) = first {
                            prompt = match (text.find("<user_query>"), text.find("</user_query>")) {
                                (Some(a), Some(b)) if b >= a + 12 => text[a + 12..b].to_owned(),
                                _ => text,
                            };
                            prompt = prompt.trim().to_owned();
                        }
                    }
                }
                if title.is_empty() {
                    title = prompt.clone();
                }
                self.history.insert(
                    id.clone(),
                    ChatItem { id, path, cwd: cwd.to_owned(), mtime, size, title: clips(&title, 90), orig_title: String::new(), last_prompt: clips(&prompt, 160), tool: "cursor".into() },
                );
                changed = true;
            }
        }
        self.prune_tool("cursor", &present, changed)
    }
}

/// The path of a `file://` address, percent-decoded.
fn file_url_path(u: &str) -> Option<String> {
    let rest = u.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let p = percent_decode(rest);
    // On Windows "/C:/x" is "C:/x".
    let p = if cfg!(windows) && p.len() > 2 && p.starts_with('/') && p.as_bytes()[2] == b':' { p[1..].replace('/', "\\") } else { p };
    (!p.is_empty()).then_some(p)
}

/// The first folder a transcript's records name. It is where the chat started: `claude --resume` must run from there, later
/// records follow any `cd` the session made. A resumed or compacted conversation can open with records that have none, well
/// past the first 64 KB: the head is read in steps, up to 8 MB, until a record with one turns up.
fn first_cwd(fh: &mut std::fs::File, size: u64, buf: &mut Vec<u8>) -> Option<String> {
    let (mut have, mut offset, mut step) = (0usize, 0u64, 16usize << 10);
    while offset < size.min(8 << 20) {
        if buf.len() < have + step {
            buf.resize(have + step, 0);
        }
        let n = read_at(fh, offset, &mut buf[have..have + step]);
        if n == 0 {
            break;
        }
        offset += n as u64;
        step = 256 << 10;
        let end = have + n;
        let Some(nl) = memchr::memrchr(b'\n', &buf[..end]) else {
            have = end;
            continue;
        };
        for line in buf[..nl].split(|b| *b == b'\n').filter(|l| has(head(l, 800), b"\"cwd\":\"")) {
            let Ok(rec) = serde_json::from_slice::<ListRecord>(line) else { continue };
            if let Some(cwd) = rec.cwd.get().filter(|c| !c.is_empty()) {
                return Some(cwd.to_owned());
            }
        }
        buf.copy_within(nl + 1..end, 0);
        have = end - nl - 1;
    }
    None
}

/// Reads a Claude transcript's head and tail for the sidebar: its folder (unless it's known), title and last prompt.
fn read_tail(item: &mut ChatItem, host: &dyn Host, buf: &mut Vec<u8>) {
    let Ok(mut fh) = std::fs::File::open(&item.path) else { return };
    let size = item.size;
    let path = item.path.clone();
    let id = item.id.clone();
    let mut custom_seen = false;
    // The lines of a window, the newest first. The newest AI title is kept in `orig_title`, and `title` takes only a
    // /rename one until both windows are read.
    let mut scan = |item: &mut ChatItem, data: &[u8], tail: bool| {
        for line in data.split(|b| *b == b'\n').rev().filter(|l| !l.is_empty()) {
            if !item.orig_title.is_empty() && !item.last_prompt.is_empty() && !item.cwd.is_empty() && custom_seen {
                return;
            }
            let start = head(line, 800);
            let is_custom = !custom_seen && has(start, b"\"type\":\"custom-title\"");
            let is_title = item.orig_title.is_empty() && has(start, b"\"type\":\"ai-title\"");
            let is_prompt = item.last_prompt.is_empty() && has(start, b"\"type\":\"last-prompt\"");
            let has_cwd = item.cwd.is_empty() && has(start, b"\"cwd\":\"");
            if !(is_custom || is_title || is_prompt || has_cwd) {
                continue;
            }
            let Ok(rec) = serde_json::from_slice::<ListRecord>(line) else { continue };
            if is_custom && let Some(t) = rec.custom_title.get() {
                // An empty one is Claude's "no name" (a name cleared): the AI's title stands, not an older name.
                if !t.is_empty() {
                    item.title = clips(t, 90);
                    // The newest name only (the head's may be an old one): against a name typed here, dated by the file.
                    if tail {
                        host.note_custom_title(&id, t, false, &|until| renamed_at(&path, t, until));
                    }
                }
                custom_seen = true;
                continue;
            }
            if is_title && let Some(t) = rec.ai_title.get() {
                item.orig_title = clips(t, 90);
            }
            if is_prompt && let Some(p) = rec.last_prompt.get() {
                item.last_prompt = clips(p, 160);
            }
            if item.cwd.is_empty() && let Some(c) = rec.cwd.get() {
                item.cwd = c.to_owned();
            }
        }
    };
    item.title.clear();
    item.orig_title.clear();
    item.last_prompt.clear();
    if item.cwd.is_empty() {
        item.cwd = first_cwd(&mut fh, size, buf).unwrap_or_default();
    }
    const WINDOW: usize = 96 << 10;
    if buf.len() < WINDOW {
        buf.resize(WINDOW, 0);
    }
    let from = size.saturating_sub(WINDOW as u64);
    let n = read_at(&mut fh, from, &mut buf[..WINDOW]);
    // The first line of a window in the middle of the file is the end of one: it goes.
    let first = if from > 0 { memchr::memchr(b'\n', &buf[..n]).map_or(n, |nl| nl + 1) } else { 0 };
    scan(item, &buf[first..n], true);
    if item.title.is_empty() && item.orig_title.is_empty() && item.last_prompt.is_empty() && from > 0 {
        let n = read_at(&mut fh, 0, &mut buf[..WINDOW]);
        scan(item, &buf[..n], false);
    }
    if item.title.is_empty() {
        item.title = std::mem::take(&mut item.orig_title);
    }
}

/// When a Claude chat got its newest /rename name `value`, to weigh it against a name typed here. Claude writes the name as
/// a record with no time, then the /rename command's own record with one, and the name again on every turn after: the
/// earliest record of the newest run of that name is the rename, and the first time written after it dates it (the file's
/// last change when none is). Read backward from the end a MB at a time; it stops at a record of the name older than
/// `until` (the typed name is the newer then). None when the file can't be read or `value` isn't its newest.
pub fn renamed_at(path: &str, value: &str, until: f64) -> Option<f64> {
    let (size, mtime) = file_stat(path)?;
    let mut fh = std::fs::File::open(path).ok()?;
    let time = |head: Option<&[u8]>| head.and_then(first_time).unwrap_or(mtime);
    let mut end = size;
    let mut carry: Vec<u8> = Vec::new();
    let mut newest = false;
    let mut renamed = mtime;
    // The head of the nearest record after the one at hand that has a time.
    let mut timed: Option<Vec<u8>> = None;
    'scan: while end > 0 {
        let start = end.saturating_sub(1 << 20);
        let mut chunk = vec![0u8; (end - start) as usize];
        let n = read_at(&mut fh, start, &mut chunk);
        if n == 0 {
            return None;
        }
        chunk.truncate(n);
        let all = [chunk, std::mem::take(&mut carry)].concat();
        let mut parts: Vec<&[u8]> = all.split(|b| *b == b'\n').collect();
        // The piece before the chunk's first newline is the end of a line that begins further back: it goes with the next.
        if start > 0 {
            carry = parts.remove(0).to_vec();
        }
        for line in parts.iter().rev().filter(|l| !l.is_empty()) {
            let start = head(line, 4096);
            if has(head(start, 200), b"\"type\":\"custom-title\"") {
                let Some(t) = serde_json::from_slice::<ListRecord>(line).ok().and_then(|r| r.custom_title.get().map(str::to_owned)).filter(|t| !t.is_empty()) else { continue };
                if t != value {
                    break 'scan;
                }
                newest = true;
                renamed = time(timed.as_deref());
                if renamed < until {
                    break 'scan;
                }
            } else if has(start, b"\"timestamp\":\"") {
                timed = Some(start.to_vec());
            }
        }
        end = start;
    }
    newest.then_some(renamed)
}
