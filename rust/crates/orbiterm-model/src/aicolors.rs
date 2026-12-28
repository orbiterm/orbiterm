//! The AI tools draw in the app's theme (on unless the user turns it off): Claude Code, Codex and Antigravity take the themes of
//! theirs that use the terminal's 16 colours (Claude's dark-ansi or light-ansi, Codex's tui.theme "ansi", Antigravity's colorScheme
//! "terminal"). A theme then recolours their text and highlights too, at once. Each tool's own choice is kept and goes back when
//! this is turned off; one the user changes afterwards is theirs and stays.
//!
//! These calls write the tools' own settings files (`~/.claude/settings.json`, `~/.codex/config.toml`,
//! `~/.gemini/antigravity-cli/settings.json`): they only run when the user turns the switch, or at launch when it is on.

use crate::util::{exists, keep_aside, read_object};
use anyhow::{Context, Result, bail};
use orbiterm_base::paths;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// One run at a time (a switch and the launch's start must not write over each other).
static RUN: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Claude,
    Codex,
    Agy,
}

const ALL: [Tool; 3] = [Tool::Claude, Tool::Codex, Tool::Agy];

impl Tool {
    fn key(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
            Tool::Agy => "agy",
        }
    }
}

fn record_path() -> PathBuf {
    paths::data().join("ai-colors.json")
}

fn claude_settings() -> PathBuf {
    paths::claude().join("settings.json")
}

fn codex_config() -> PathBuf {
    paths::codex().join("config.toml")
}

fn agy_settings() -> PathBuf {
    paths::agy().join("settings.json")
}

fn record() -> Map<String, Value> {
    read_object(&record_path()).unwrap_or_default()
}

fn save(rec: &Map<String, Value>) -> Result<()> {
    let out = serde_json::to_vec_pretty(&Value::Object(rec.clone()))?;
    if read_object(&record_path()).is_none() && !keep_aside(&record_path()) {
        bail!("the AI colours record can't be read");
    }
    paths::write_private(&record_path(), &out).context("cannot save the AI colours record")
}

/// On unless the user turned it off.
pub fn is_on() -> bool {
    let _g = RUN.lock().unwrap_or_else(|e| e.into_inner());
    record().get("on").and_then(Value::as_bool) != Some(false)
}

/// At a launch: a tool installed since gets the theme's colours too. Blocks (file reads and writes): call it off the main thread.
pub fn auto_start() -> Result<()> {
    let _g = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let mut rec = record();
    if rec.get("on").and_then(Value::as_bool) == Some(false) {
        return Ok(());
    }
    for tool in ALL {
        if !rec.contains_key(tool.key())
            && let Some(kept) = apply(tool)
        {
            rec.insert(tool.key().into(), kept);
        }
    }
    save(&rec)
}

/// The switch: on gives each tool the theme's colours (what it had is kept), off puts what each had back.
pub fn set(on: bool) -> Result<()> {
    let _g = RUN.lock().unwrap_or_else(|e| e.into_inner());
    let mut rec = record();
    rec.insert("on".into(), Value::Bool(on));
    for tool in ALL {
        if on && !rec.contains_key(tool.key()) && let Some(kept) = apply(tool) {
            rec.insert(tool.key().into(), kept);
        }
        // What couldn't be put back now stays known.
        if !on && rec.get(tool.key()).is_some_and(|kept| put_back(tool, kept)) {
            rec.shift_remove(tool.key());
        }
    }
    save(&rec)
}

// ---------- each tool ----------

/// The tool on its terminal-colour theme; what it had before and what it was given, to put back. None: not installed, or its
/// settings don't read.
fn apply(tool: Tool) -> Option<Value> {
    match tool {
        Tool::Claude => set_json(&claude_settings(), "theme", paths::claude(), |old| {
            // Claude's theme, light or dark as the user chose it.
            let was = old.and_then(Value::as_str).unwrap_or("dark");
            if was.ends_with("-ansi") { None } else { Some(if was.starts_with("light") { "light-ansi" } else { "dark-ansi" }.to_owned()) }
        }),
        Tool::Agy => {
            let file = agy_settings();
            let folder = file.parent()?.to_path_buf();
            set_json(&file, "colorScheme", &folder, |old| if old.and_then(Value::as_str) == Some("terminal") { None } else { Some("terminal".into()) })
        }
        Tool::Codex => {
            if !exists(paths::codex()) {
                return None;
            }
            let path = codex_config();
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
                // It is there and doesn't read (not UTF-8, no right to it): written as an empty one, its settings would be lost.
                Err(_) => return None,
            };
            let (next, kept) = codex_themed(&text)?;
            if let Err(e) = write_bytes(&path, next.as_bytes()) {
                tracing::warn!("cannot change {}: {e}", path.display());
                return None;
            }
            Some(kept)
        }
    }
}

/// Codex's config with its theme set to the terminal's colours, and what to keep to put it back. None: it is so already, or `tui` is
/// written in a way a `[tui]` table can't be added to (`tui.x = 1`, `tui = {...}`): a second one would make the file invalid.
pub fn codex_themed(text: &str) -> Option<(String, Value)> {
    let cr = if text.contains("\r\n") { "\r" } else { "" };
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let top = top_lines(&lines);
    let section = tui_section(&lines, &top);
    let mut prev: Option<String> = None;
    if let Some((section, end)) = section {
        if let Some(at) = (section + 1..end).find(|i| top[*i] && is_key(&lines[*i], "theme")) {
            prev = lines[at].split_once('=').map(|(_, v)| v.trim().to_owned());
            if prev.as_deref() == Some("\"ansi\"") {
                return None;
            }
            lines[at] = format!("theme = \"ansi\"{cr}");
        } else {
            lines.insert(section + 1, format!("theme = \"ansi\"{cr}"));
        }
    } else {
        // The keys before the first table are the file's own.
        if (0..lines.len()).take_while(|i| !(top[*i] && bare(&lines[*i]).starts_with('['))).any(|i| top[i] && is_key(&lines[i], "tui")) {
            return None;
        }
        if let Some(last) = lines.last_mut().filter(|l| !l.trim().is_empty()) {
            last.push_str(cr);
            lines.push(String::new());
        }
        // The last piece is what follows the last line end: the new lines go before it.
        lines.pop();
        lines.extend([format!("[tui]{cr}"), format!("theme = \"ansi\"{cr}"), String::new()]);
    }
    Some((lines.join("\n"), json!({"prev": prev, "set": "\"ansi\"", "madeSection": section.is_none()})))
}

/// Codex's config with what it had before put back; None when the user changed it since (then it is theirs).
pub fn codex_unthemed(text: &str, kept: &Value) -> Option<String> {
    let cr = if text.contains("\r\n") { "\r" } else { "" };
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let top = top_lines(&lines);
    let (section, end) = tui_section(&lines, &top)?;
    let at = (section + 1..end).find(|i| top[*i] && is_key(&lines[*i], "theme"))?;
    if lines[at].split_once('=').map(|(_, v)| v.trim()) != kept.get("set").and_then(Value::as_str) {
        return None;
    }
    if let Some(prev) = kept.get("prev").and_then(Value::as_str) {
        lines[at] = format!("theme = {prev}{cr}");
    } else {
        lines.remove(at);
        // A section that was the app's alone goes with it.
        let made = kept.get("madeSection").and_then(Value::as_bool) == Some(true);
        if made && at == section + 1 && lines[at..end - 1].iter().all(|l| l.trim().is_empty()) {
            lines.remove(section);
        }
    }
    Some(lines.join("\n"))
}

/// For each line of a TOML file, whether it starts a table or a key of its own: not one inside a list, a table or a text that goes
/// over several lines.
fn top_lines(lines: &[String]) -> Vec<bool> {
    let mut depth = 0i32;
    let mut text: Option<&str> = None;
    lines
        .iter()
        .map(|line| {
            let top = depth == 0 && text.is_none();
            let table = top && line.trim_start().starts_with('[');
            let mut rest = line.as_str();
            while !rest.is_empty() {
                if let Some(end) = text {
                    // Inside a text over several lines: to its closing three quotes (an escaped one isn't it).
                    let Some(p) = rest.find(end) else { break };
                    if end == "\"\"\"" && rest[..p].bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1 {
                        rest = &rest[p + 1..];
                        continue;
                    }
                    rest = &rest[p + 3..];
                    text = None;
                    continue;
                }
                if let Some(q) = ["\"\"\"", "'''"].into_iter().find(|q| rest.starts_with(q)) {
                    text = Some(q);
                    rest = &rest[3..];
                    continue;
                }
                let mut chars = rest.chars();
                match chars.next() {
                    Some('#') | None => break,
                    Some(q @ ('"' | '\'')) => {
                        let mut escaped = false;
                        for c in chars.by_ref() {
                            if escaped {
                                escaped = false;
                            } else if c == '\\' && q == '"' {
                                escaped = true;
                            } else if c == q {
                                break;
                            }
                        }
                    }
                    Some('[' | '{') => depth += 1,
                    Some(']' | '}') => depth = (depth - 1).max(0),
                    Some(_) => {}
                }
                rest = chars.as_str();
            }
            if table {
                depth = 0;
            }
            top
        })
        .collect()
}

/// The `[tui]` table: its header's line, and the line after its last one.
fn tui_section(lines: &[String], top: &[bool]) -> Option<(usize, usize)> {
    let header = |i: usize| top[i] && bare(&lines[i]).starts_with('[');
    let at = (0..lines.len()).find(|i| {
        header(*i) && bare(&lines[*i]).strip_prefix('[').and_then(|r| r.split_once(']')).is_some_and(|(name, rest)| name.trim().trim_matches(['"', '\'']) == "tui" && (rest.trim().is_empty() || rest.trim().starts_with('#')))
    })?;
    Some((at, (at + 1..lines.len()).find(|i| header(*i)).unwrap_or(lines.len())))
}

fn bare(line: &str) -> &str {
    line.trim_start_matches('\u{feff}').trim()
}

/// Whether a line sets `key` (quoted or not), or a part of it (`key.x = 1`).
fn is_key(line: &str, key: &str) -> bool {
    let name = bare(line).split(['=', '.']).next().unwrap_or("").trim();
    bare(line).contains('=') && name.trim_matches(['"', '\'']) == key
}

/// True when done: put back, or left alone because the user has changed it since. False when the file couldn't be read or written.
fn put_back(tool: Tool, kept: &Value) -> bool {
    match tool {
        Tool::Claude => restore_json(&claude_settings(), "theme", kept),
        Tool::Agy => restore_json(&agy_settings(), "colorScheme", kept),
        Tool::Codex => {
            let path = codex_config();
            let text = match std::fs::read_to_string(&path) {
                Ok(t) => t,
                Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
            };
            let Some(next) = codex_unthemed(&text, kept) else { return true };
            write_bytes(&path, next.as_bytes()).inspect_err(|e| tracing::warn!("cannot put back {}: {e}", path.display())).is_ok()
        }
    }
}

/// A JSON settings file's `key` set to what `value` makes of the old one (None: leave it), when the tool is there (`requires`, its
/// folder). A file that doesn't read as JSON is left alone (writing it back would lose the rest of what is in it).
fn set_json(path: &Path, key: &str, requires: &Path, value: impl FnOnce(Option<&Value>) -> Option<String>) -> Option<Value> {
    if !exists(requires) {
        return None;
    }
    let mut json = read_json(path)?;
    let old = json.get(key).cloned();
    let next = value(old.as_ref())?;
    json.insert(key.to_owned(), Value::String(next.clone()));
    if let Err(e) = write_json(path, &json) {
        tracing::warn!("cannot change {}: {e}", path.display());
        return None;
    }
    Some(json!({"prev": old, "set": next}))
}

fn restore_json(path: &Path, key: &str, kept: &Value) -> bool {
    let Some(mut json) = read_json(path) else { return false };
    // Changed by the user since: theirs.
    if json.get(key) != kept.get("set") {
        return true;
    }
    match kept.get("prev") {
        None | Some(Value::Null) => {
            json.shift_remove(key);
        }
        Some(p) => {
            json.insert(key.to_owned(), p.clone());
        }
    }
    write_json(path, &json).inspect_err(|e| tracing::warn!("cannot put back {}: {e}", path.display())).is_ok()
}

/// The file's JSON object; an empty or missing file is an empty one; anything else that isn't an object is None.
fn read_json(path: &Path) -> Option<Map<String, Value>> {
    if std::fs::read(path).is_ok_and(|b| b.iter().all(u8::is_ascii_whitespace)) { Some(Map::new()) } else { read_object(path) }
}

fn write_json(path: &Path, json: &Map<String, Value>) -> Result<()> {
    let mut out = serde_json::to_vec_pretty(&Value::Object(json.clone()))?;
    out.push(b'\n');
    write_bytes(path, &out)
}

/// Whole or not at all, through a link when the file is one, and as open or closed to others as it was.
fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if let Some(dir) = real.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let was = std::fs::metadata(&real).ok().map(|m| m.permissions());
    paths::write_private(&real, bytes)?;
    if let Some(p) = was {
        std::fs::set_permissions(&real, p)?;
    }
    Ok(())
}
