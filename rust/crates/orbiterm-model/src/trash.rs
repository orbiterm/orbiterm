//! A chat deleted from the chats list: Claude Code's, Codex's, Antigravity's or Cursor's. It leaves the list at once and stays in
//! Settings' deleted chats for 30 days, where it can be put back; then it's deleted from the computer. Until then nothing of the
//! conversation is touched, so putting it back is only taking it off the list.
//!
//! Deleting files is the dangerous part: nothing is ever deleted by a name that isn't a conversation id (8-4-4-4-12 hex digits),
//! by a path that isn't plain names under the tool's own folder, or through a link.

use crate::import::{self, OldTrash};
use crate::util::{exists, find_program, modified_ms, remove_item, run_bounded};
use orbiterm_base::{paths, prefs};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a deleted chat is kept (ms).
pub const KEEP: f64 = 30.0 * 86_400_000.0;
const DAY: f64 = 86_400_000.0;
const KEY: &str = "chatTrash";

#[derive(Clone, Debug, PartialEq)]
pub struct TrashedChat {
    pub id: String,
    pub title: String,
    pub cwd: String,
    /// "claude", "codex", "antigravity" or "cursor" (ChatItem.tool).
    pub tool: String,
    /// Its transcript when it was deleted (Codex's: its log; Cursor's: its meta.json).
    pub path: String,
    /// When it was deleted (ms).
    pub at: f64,
}

impl TrashedChat {
    fn saved(&self) -> Value {
        let mut m = Map::new();
        for (k, v) in [("title", &self.title), ("cwd", &self.cwd), ("tool", &self.tool), ("path", &self.path)] {
            m.insert(k.into(), Value::String(v.clone()));
        }
        m.insert("at".into(), Value::from(self.at));
        Value::Object(m)
    }

    fn from_saved(id: &str, v: &Value) -> Option<Self> {
        let s = |k: &str, d: &str| v.get(k).and_then(Value::as_str).unwrap_or(d).to_owned();
        Some(Self { id: id.to_owned(), title: s("title", ""), cwd: s("cwd", ""), tool: s("tool", "claude"), path: v.get("path")?.as_str()?.to_owned(), at: v.get("at")?.as_f64()? })
    }
}

/// Where each tool keeps its files. `for_user` is the real ones; anything else (a scratch folder) is for trying.
#[derive(Clone, Debug)]
pub struct Roots {
    /// Claude Code's folder (~/.claude, or CLAUDE_CONFIG_DIR).
    pub claude: PathBuf,
    /// Other Claude accounts' own folders (checkpoints, shell environment, tasks, images, debug log, to-dos). Their `projects`
    /// is the default's through a link: never swept.
    pub claude_accounts: Vec<PathBuf>,
    pub codex: PathBuf,
    pub agy: PathBuf,
    pub cursor: PathBuf,
    pub home: PathBuf,
}

impl Roots {
    pub fn for_user() -> Self {
        let cursor = std::env::var_os("CURSOR_CONFIG_DIR").filter(|v| !v.is_empty()).map_or_else(|| paths::home().join(".cursor"), PathBuf::from);
        Self {
            claude: paths::claude().to_path_buf(),
            claude_accounts: crate::accounts::ClaudeAccounts::all().into_iter().filter_map(|a| a.dir.map(PathBuf::from)).collect(),
            codex: paths::codex().to_path_buf(),
            agy: paths::agy().to_path_buf(),
            cursor,
            home: paths::home().to_path_buf(),
        }
    }
}

pub fn load() -> BTreeMap<String, TrashedChat> {
    match prefs::get(KEY) {
        Some(Value::Object(m)) => m.iter().filter_map(|(id, v)| Some((id.clone(), TrashedChat::from_saved(id, v)?))).collect(),
        _ => BTreeMap::new(),
    }
}

pub fn save(all: &BTreeMap<String, TrashedChat>) {
    prefs::set(KEY, Value::Object(all.iter().map(|(id, c)| (id.clone(), c.saved())).collect()));
}

/// Whole days left before a chat deleted at `at` is deleted for good: 30 on the day it's deleted, 1 on its last.
pub fn days_left(at: f64, now: f64) -> i64 {
    (((at + KEEP - now) / DAY).ceil() as i64).max(0)
}

/// Whether its 30 days are over.
pub fn expired(chat: &TrashedChat, now: f64) -> bool {
    now - chat.at >= KEEP
}

/// A conversation's id as all the tools write it (8-4-4-4-12 hex digits), and the name their files go by. An empty or odd one
/// would name a whole folder.
pub fn is_session_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('-').collect();
    parts.len() == 5 && parts.iter().zip([8, 4, 4, 4, 12]).all(|(p, n)| p.len() == n && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn is_sep(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

/// Whether the part of `path` under `root` is plain names (no "..", "." or empty one), `count` of them.
fn plain(path: &str, root: &Path, count: Option<usize>) -> bool {
    let root = root.to_string_lossy();
    let root = root.trim_end_matches(is_sep);
    if root.chars().count() < 2 || path.len() <= root.len() + 1 {
        return false;
    }
    let (Some(head), Some(rest)) = (path.get(..root.len()), path.get(root.len()..)) else { return false };
    let same = if cfg!(windows) { head.eq_ignore_ascii_case(root) } else { head == root };
    let mut chars = rest.chars();
    if !same || !chars.next().is_some_and(is_sep) {
        return false;
    }
    let names: Vec<&str> = chars.as_str().split(is_sep).collect();
    !names.iter().any(|n| n.is_empty() || *n == "." || *n == "..") && count.is_none_or(|c| names.len() == c)
}

fn file_name(p: &str) -> &str {
    p.rsplit(is_sep).next().unwrap_or(p)
}

// ---------- Claude Code ----------

/// Whether `path` is a transcript in Claude's projects folder under `root`: projects/<folder>/<name>.jsonl, nothing else. The
/// folder beside a transcript goes by its name without the ending, so a file named only ".jsonl" would name its whole project
/// folder: that isn't one.
pub fn is_transcript(path: &str, root: &Path) -> bool {
    path.ends_with(".jsonl") && plain(path, &root.join("projects"), Some(2)) && file_name(path).len() > ".jsonl".len()
}

fn names_in(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir).map(|d| d.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect()).unwrap_or_default()
}

/// Everything Claude Code keeps of one conversation: its transcript and the folder beside it (its subagents and tool results; only
/// one named by a conversation's id: `memory.jsonl` must not take the project's `memory` folder), in whichever project folders have
/// them; its file checkpoints, its shell environment, its tasks and to-dos, its pasted images and
/// its debug log, and another account's own of those. Claude's prompt history (history.jsonl, the up key's) stays: every running
/// Claude writes to that one file.
pub fn claude_files(chat: &TrashedChat, roots: &Roots) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut add = |p: PathBuf| {
        // A link counts too, where it points or not: it's the link that goes.
        if !out.contains(&p) && exists(&p) {
            out.push(p);
        }
    };
    let root = &roots.claude;
    if is_transcript(&chat.path, root) {
        add(PathBuf::from(&chat.path));
        let beside = &chat.path[..chat.path.len() - ".jsonl".len()];
        if is_session_id(file_name(beside)) {
            add(PathBuf::from(beside));
        }
    }
    if !is_session_id(&chat.id) || root.as_os_str().len() < 2 {
        return out;
    }
    let projects = root.join("projects");
    for name in names_in(&projects) {
        add(projects.join(&name).join(format!("{}.jsonl", chat.id)));
        add(projects.join(&name).join(&chat.id));
    }
    let own = |add: &mut dyn FnMut(PathBuf), root: &Path| {
        for sub in ["file-history", "session-env", "tasks", "image-cache"] {
            add(root.join(sub).join(&chat.id));
        }
        add(root.join("debug").join(format!("{}.txt", chat.id)));
        let todos = root.join("todos");
        for name in names_in(&todos) {
            if name.starts_with(&format!("{}-", chat.id)) {
                add(todos.join(name));
            }
        }
    };
    own(&mut add, root);
    for other in &roots.claude_accounts {
        if other.as_os_str().len() < 2 || same_folder(other, root) {
            continue;
        }
        own(&mut add, other);
    }
    out
}

fn same_folder(a: &Path, b: &Path) -> bool {
    let (a, b) = (a.canonicalize().unwrap_or_else(|_| a.to_path_buf()), b.canonicalize().unwrap_or_else(|_| b.to_path_buf()));
    if cfg!(windows) { a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()) } else { a == b }
}

// ---------- Codex ----------

/// Whether `path` is the log Codex keeps of conversation `id`: sessions/.../rollout-...-<id>.jsonl in its folder.
pub fn is_codex_log(path: &str, id: &str, home: &Path) -> bool {
    let name = file_name(path);
    is_session_id(id) && plain(path, &home.join("sessions"), None) && name.starts_with("rollout-") && name.ends_with(&format!("-{id}.jsonl"))
}

/// Where Codex's own program is, or None.
pub fn codex_executable() -> Option<PathBuf> {
    let home = paths::home();
    let mut extra = vec![PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin"), home.join(".npm-global/bin"), home.join(".local/bin")];
    if cfg!(windows) {
        if let Some(app) = std::env::var_os("APPDATA") {
            extra.push(PathBuf::from(app).join("npm"));
        }
        extra.push(home.join(".local").join("bin"));
    }
    find_program("codex", &extra)
}

/// Codex deletes its own conversation (`codex delete --force <id>`: its log and its entry in its state database); without Codex
/// on the computer any more, its log goes. True when the log is gone.
fn erase_codex(chat: &TrashedChat, roots: &Roots) -> bool {
    if !is_session_id(&chat.id) {
        return false;
    }
    if let Some(exe) = codex_executable() {
        // Told which Codex folder: without it, it would delete from its default one.
        let mut cmd = std::process::Command::new(exe);
        cmd.args(["delete", "--force", &chat.id]).env("CODEX_HOME", &roots.codex).current_dir(&roots.home);
        run_bounded(&mut cmd, Duration::from_secs(30), false);
    }
    // Codex didn't (it's gone, or it doesn't know this one any more): its log goes all the same.
    let log = is_codex_log(&chat.path, &chat.id, &roots.codex);
    if log && exists(Path::new(&chat.path)) {
        let _ = remove_item(Path::new(&chat.path));
    }
    !(log && exists(Path::new(&chat.path)))
}

// ---------- Cursor ----------

/// Cursor files a project's transcripts under its folder's path with every other character a dash.
pub fn cursor_project_slug(cwd: &str) -> String {
    let mut out = String::new();
    for c in cwd.chars() {
        let c = if c.is_ascii_alphanumeric() { c } else { '-' };
        if !(c == '-' && out.ends_with('-')) {
            out.push(c);
        }
    }
    out.trim_matches('-').to_owned()
}

/// Whether `path` is the meta.json of Cursor's chat `id`: chats/<key of its folder>/<id>/meta.json.
pub fn is_cursor_chat(path: &str, id: &str, home: &Path) -> bool {
    let names: Vec<&str> = path.rsplit(is_sep).take(2).collect();
    is_session_id(id) && plain(path, &home.join("chats"), Some(3)) && names.first() == Some(&"meta.json") && names.get(1) == Some(&id)
}

/// What Cursor keeps of one chat: its folder in chats/ (its store and meta) and its transcript's folder under projects/. The Mac
/// finds that by the chat's folder's name; Windows looks in every project folder. Cursor has no delete command of its own.
pub fn cursor_files(chat: &TrashedChat, roots: &Roots) -> Vec<PathBuf> {
    let home = &roots.cursor;
    if !is_cursor_chat(&chat.path, &chat.id, home) {
        return Vec::new();
    }
    let mut out = vec![Path::new(&chat.path).parent().map(Path::to_path_buf).unwrap_or_default()];
    let projects = home.join("projects");
    if cfg!(windows) {
        for name in names_in(&projects) {
            let p = projects.join(name).join("agent-transcripts").join(&chat.id);
            if !out.contains(&p) {
                out.push(p);
            }
        }
    } else if !chat.cwd.is_empty() {
        out.push(projects.join(cursor_project_slug(&chat.cwd)).join("agent-transcripts").join(&chat.id));
    }
    out.retain(|p| exists(p));
    out
}

// ---------- Antigravity ----------

fn open_db(path: &Path, write: bool) -> Option<Connection> {
    let flags = if write { OpenFlags::SQLITE_OPEN_READ_WRITE } else { OpenFlags::SQLITE_OPEN_READ_ONLY } | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let db = Connection::open_with_flags(path, flags).ok()?;
    // Antigravity may be writing to it: wait for it a little.
    db.busy_timeout(Duration::from_secs(3)).ok()?;
    Some(db)
}

/// A conversation's subagents' conversations (theirs too), from Antigravity's list of conversations.
pub fn agy_children(id: &str, root: &Path) -> Vec<String> {
    let Some(db) = (is_session_id(id)).then(|| open_db(&root.join("conversation_summaries.db"), false)).flatten() else { return Vec::new() };
    let mut out: Vec<String> = Vec::new();
    let mut next = vec![id.to_owned()];
    while let Some(parent) = next.pop() {
        if out.len() >= 200 {
            break;
        }
        let Ok(mut stmt) = db.prepare("SELECT conversation_id FROM conversation_summaries WHERE parent_conversation_id = ?") else { break };
        let Ok(rows) = stmt.query_map([&parent], |r| r.get::<_, Option<String>>(0)) else { break };
        for c in rows.flatten().flatten() {
            if is_session_id(&c) && c != id && !out.contains(&c) {
                out.push(c.clone());
                next.push(c);
            }
        }
    }
    out
}

/// The files Antigravity keeps of these conversations: each one's own database, its folder (transcript, steps, subagents,
/// scratch files), its annotations and its lock.
pub fn agy_files(ids: &[String], root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for id in ids.iter().filter(|i| is_session_id(i)) {
        for p in [
            format!("conversations/{id}.db"), format!("conversations/{id}.db-wal"), format!("conversations/{id}.db-shm"),
            format!("conversations/{id}.db-journal"), format!("brain/{id}"), format!("annotations/{id}.pbtxt"), format!("presence/{id}.lock"),
        ] {
            let full = root.join(p);
            if exists(&full) {
                out.push(full);
            }
        }
    }
    out
}

/// These conversations out of Antigravity's list of them (and its search index), so neither it nor the chats list shows them any
/// more. True when that's done (or there's no list).
pub fn agy_forget(ids: &[String], root: &Path) -> bool {
    let ids: Vec<&String> = ids.iter().filter(|i| is_session_id(i)).collect();
    let path = root.join("conversation_summaries.db");
    if ids.is_empty() || !exists(&path) {
        return true;
    }
    let Some(mut db) = open_db(&path, true) else { return false };
    let tables: rusqlite::Result<HashSet<String>> =
        db.prepare("SELECT name FROM sqlite_master WHERE type = 'table'").and_then(|mut s| s.query_map([], |r| r.get::<_, String>(0))?.collect());
    // Its tables not readable now (locked, damaged): not done, so the files stay too and it's tried again.
    let Ok(tables) = tables else { return false };
    let Ok(tx) = db.transaction_with_behavior(TransactionBehavior::Immediate) else { return false };
    for table in ["conversation_summaries", "conversations_fts"] {
        if !tables.contains(table) {
            continue;
        }
        for id in &ids {
            // A failure drops the transaction: it rolls back.
            if tx.execute(&format!("DELETE FROM {table} WHERE conversation_id = ?"), [id.as_str()]).is_err() {
                return false;
            }
        }
    }
    tx.commit().is_ok()
}

/// These conversations out of Antigravity's caches: its metadata of each, and the conversation `agy -c` would continue in a folder.
fn agy_cache_forget(ids: &[String], root: &Path) {
    let gone: HashSet<&str> = ids.iter().map(String::as_str).collect();
    let rewrite = |name: &str, change: &dyn Fn(&mut Map<String, Value>) -> bool| {
        let path = root.join("cache").join(name);
        let Ok(bytes) = std::fs::read(&path) else { return };
        let Ok(Value::Object(mut j)) = serde_json::from_slice::<Value>(&bytes) else { return };
        if !change(&mut j) {
            return;
        }
        let Ok(out) = serde_json::to_vec_pretty(&j) else { return };
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        let kept = std::fs::metadata(&path).map(|m| m.permissions());
        if std::fs::write(&tmp, out).is_err() {
            return;
        }
        if let Ok(p) = kept {
            let _ = std::fs::set_permissions(&tmp, p);
        }
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    };
    rewrite("conversation_metadata.json", &|j| {
        let Some(Value::Object(all)) = j.get_mut("conversations") else { return false };
        if !all.keys().any(|k| gone.contains(k.as_str())) {
            return false;
        }
        all.retain(|k, _| !gone.contains(k.as_str()));
        true
    });
    rewrite("last_conversations.json", &|j| {
        let before = j.len();
        j.retain(|_, v| !v.as_str().is_some_and(|s| gone.contains(s)));
        j.len() != before
    });
}

/// Deletes an Antigravity conversation and its subagents': out of its list first, then their files. True when its database is gone
/// and it's out of the list.
fn erase_agy(chat: &TrashedChat, root: &Path) -> bool {
    if !is_session_id(&chat.id) {
        return false;
    }
    let mut ids = vec![chat.id.clone()];
    ids.extend(agy_children(&chat.id, root));
    // Out of its list first: a conversation listed with its files gone would show there, and wouldn't open.
    if !agy_forget(&ids, root) {
        return false;
    }
    for p in agy_files(&ids, root) {
        let _ = remove_item(&p);
    }
    agy_cache_forget(&ids, root);
    !exists(&root.join("conversations").join(format!("{}.db", chat.id)))
}

// ---------- any tool ----------

/// Whether a saved chat of the list is one this can delete: Claude's transcript, Codex's log, Antigravity's id, Cursor's meta.json.
pub fn deletable(tool: &str, path: &str, id: &str, roots: &Roots) -> bool {
    match tool {
        "claude" => is_transcript(path, &roots.claude),
        "codex" => is_codex_log(path, id, &roots.codex),
        "antigravity" => is_session_id(id),
        "cursor" => is_cursor_chat(path, id, &roots.cursor),
        _ => false,
    }
}

/// The files a deleted chat has on the computer (its transcript first), whichever tool's.
pub fn files_of(chat: &TrashedChat, roots: &Roots) -> Vec<PathBuf> {
    match chat.tool.as_str() {
        "codex" => if is_codex_log(&chat.path, &chat.id, &roots.codex) && exists(Path::new(&chat.path)) { vec![PathBuf::from(&chat.path)] } else { Vec::new() },
        "antigravity" => {
            let mut ids = vec![chat.id.clone()];
            ids.extend(agy_children(&chat.id, &roots.agy));
            agy_files(&ids, &roots.agy)
        }
        "cursor" => cursor_files(chat, roots),
        _ => claude_files(chat, roots),
    }
}

/// Deletes a conversation from the computer, for good. True when it's gone (else it's tried again later).
pub fn erase(chat: &TrashedChat, roots: &Roots) -> bool {
    match chat.tool.as_str() {
        "codex" => erase_codex(chat, roots),
        "antigravity" => erase_agy(chat, &roots.agy),
        "cursor" => {
            for p in cursor_files(chat, roots) {
                let _ = remove_item(&p);
            }
            cursor_files(chat, roots).is_empty()
        }
        _ => {
            for p in claude_files(chat, roots) {
                let _ = remove_item(&p);
            }
            !claude_files(chat, roots).iter().any(|p| p.to_string_lossy().ends_with(".jsonl"))
        }
    }
}

/// When anything in a folder was last written: its own files and those of the folders in it, no deeper and through no link.
fn newest_in(dir: &Path, deeper: bool) -> Option<f64> {
    let mut newest: Option<f64> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let Ok(kind) = e.file_type() else { continue };
        let t = if kind.is_file() { modified_ms(&e.path()) } else if kind.is_dir() && deeper { newest_in(&e.path(), false) } else { None };
        newest = newest.into_iter().chain(t).reduce(f64::max);
    }
    newest
}

/// When the conversation was last written (ms), None when it's gone. An open conversation's new turns can be in its database's `-wal`
/// (Antigravity) or its store (Cursor) while the file the list reads is still the old one.
pub fn last_written(chat: &TrashedChat, roots: &Roots) -> Option<f64> {
    let times: Vec<Option<f64>> = match chat.tool.as_str() {
        "codex" => if is_codex_log(&chat.path, &chat.id, &roots.codex) { vec![modified_ms(Path::new(&chat.path))] } else { Vec::new() },
        "cursor" => cursor_files(chat, roots).iter().map(|dir| newest_in(dir, true)).collect(),
        "antigravity" => {
            if !is_session_id(&chat.id) {
                return None;
            }
            let wal = roots.agy.join("conversations").join(format!("{}.db-wal", chat.id));
            vec![
                modified_ms(&roots.agy.join("conversations").join(format!("{}.db", chat.id))),
                // An empty one is only a reader's.
                std::fs::metadata(&wal).is_ok_and(|m| m.len() > 0).then(|| modified_ms(&wal)).flatten(),
                modified_ms(&roots.agy.join("brain").join(&chat.id).join(".system_generated/logs/transcript.jsonl")),
            ]
        }
        _ => claude_files(chat, roots).iter().filter(|p| p.to_string_lossy().ends_with(".jsonl")).map(|p| modified_ms(p)).collect(),
    };
    times.into_iter().flatten().fold(None, |m, t| Some(m.map_or(t, |m: f64| m.max(t))))
}

/// What each chat in the trash is due now.
#[derive(Default)]
pub struct Due {
    /// Deleted for good.
    pub erase: Vec<TrashedChat>,
    /// Written to after it was deleted (continued in a terminal while the app was closed), or put back in the app its deletion
    /// came from: back to the list instead.
    pub put_back: Vec<TrashedChat>,
}

/// Nothing while its 30 days run; then deleted for good, unless it was written to after it was deleted.
pub fn due(all: &BTreeMap<String, TrashedChat>, now: f64, roots: &Roots) -> Due {
    due_with(all, now, roots, &import::imported_trash(), import::old_trash)
}

/// `due`, with the chats whose deletion was copied from the installed app (`imported`: id to when) and how that app's list is read
/// now. Both apps delete from the same folders: a chat the user has put back there must not go because this copy of the list is old.
pub fn due_with(all: &BTreeMap<String, TrashedChat>, now: f64, roots: &Roots, imported: &BTreeMap<String, f64>, old: impl FnOnce() -> OldTrash) -> Due {
    let mut out = Due::default();
    let theirs = |c: &TrashedChat| imported.get(&c.id) == Some(&c.at);
    let over: Vec<&TrashedChat> = all.values().filter(|c| expired(c, now)).collect();
    let old = over.iter().any(|c| theirs(c)).then(old);
    for chat in over {
        if last_written(chat, roots).is_some_and(|w| w > chat.at) {
            out.put_back.push(chat.clone());
            continue;
        }
        match &old {
            Some(OldTrash::Unreadable) if theirs(chat) => {} // Asked again the next time.
            Some(OldTrash::Now(list)) if theirs(chat) => match list.get(&chat.id) {
                None => out.put_back.push(chat.clone()),
                // Put back and deleted again there: its 30 days run from then.
                Some(at) if now - at < KEEP => {}
                Some(_) => out.erase.push(chat.clone()),
            },
            _ => out.erase.push(chat.clone()),
        }
    }
    out
}
