//! The AI tools draw in the app's theme (on unless the user turns it off): Claude Code, Codex and Antigravity take the themes of
//! theirs that use the terminal's 16 colours (Claude's dark-ansi or light-ansi, Codex's tui.theme "ansi", Antigravity's colorScheme
//! "terminal"). A theme then recolours their text and highlights too, at once. Each tool's own choice is kept and goes back when
//! this is turned off; one the user changes afterwards is theirs and stays.
//!
//! These calls write the tools' own settings files (`~/.claude/settings.json`, `~/.codex/config.toml`,
//! `~/.gemini/antigravity-cli/settings.json`): they only run when the user turns the switch, or at launch when it is on.

use crate::util::exists;
use anyhow::{Context, Result};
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
    std::fs::read(record_path()).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| if let Value::Object(m) = v { Some(m) } else { None }).unwrap_or_default()
}

fn save(rec: &Map<String, Value>) -> Result<()> {
    let out = serde_json::to_vec_pretty(&Value::Object(rec.clone()))?;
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
        if !on && let Some(kept) = rec.remove(tool.key()) {
            put_back(tool, &kept);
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
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
            let section = lines.iter().position(|l| l.trim() == "[tui]");
            let mut prev: Option<String> = None;
            if let Some(section) = section {
                let end = lines[section + 1..].iter().position(|l| l.trim().starts_with('[')).map_or(lines.len(), |p| p + section + 1);
                if let Some(at) = lines[section + 1..end].iter().position(|l| is_theme_line(l)).map(|p| p + section + 1) {
                    prev = lines[at].splitn(2, '=').last().map(|s| s.trim().to_owned());
                    if prev.as_deref() == Some("\"ansi\"") {
                        return None;
                    }
                    lines[at] = "theme = \"ansi\"".into();
                } else {
                    lines.insert(section + 1, "theme = \"ansi\"".into());
                }
            } else {
                if lines.last().is_some_and(|l| !l.is_empty()) {
                    lines.push(String::new());
                }
                lines.extend(["[tui]".to_owned(), "theme = \"ansi\"".to_owned(), String::new()]);
            }
            if let Err(e) = write_text(&path, &lines.join("\n")) {
                tracing::warn!("cannot change {}: {e}", path.display());
                return None;
            }
            Some(json!({"prev": prev, "set": "\"ansi\"", "madeSection": section.is_none()}))
        }
    }
}

fn put_back(tool: Tool, kept: &Value) {
    match tool {
        Tool::Claude => restore_json(&claude_settings(), "theme", kept),
        Tool::Agy => restore_json(&agy_settings(), "colorScheme", kept),
        Tool::Codex => {
            let path = codex_config();
            let Ok(text) = std::fs::read_to_string(&path) else { return };
            let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
            let Some(section) = lines.iter().position(|l| l.trim() == "[tui]") else { return };
            let end = lines[section + 1..].iter().position(|l| l.trim().starts_with('[')).map_or(lines.len(), |p| p + section + 1);
            // Changed by the user since: theirs.
            let Some(at) = lines[section + 1..end].iter().position(|l| is_theme_line(l)).map(|p| p + section + 1) else { return };
            if lines[at].splitn(2, '=').last().map(str::trim) != kept.get("set").and_then(Value::as_str) {
                return;
            }
            if let Some(prev) = kept.get("prev").and_then(Value::as_str) {
                lines[at] = format!("theme = {prev}");
            } else {
                lines.remove(at);
                // A section that was the app's alone goes with it.
                let made = kept.get("madeSection").and_then(Value::as_bool) == Some(true);
                if made && (section + 1 >= lines.len() || lines[section + 1].trim().is_empty() || lines[section + 1].trim().starts_with('[')) {
                    lines.remove(section);
                }
            }
            if let Err(e) = write_text(&path, &lines.join("\n")) {
                tracing::warn!("cannot put back {}: {e}", path.display());
            }
        }
    }
}

fn is_theme_line(line: &str) -> bool {
    let t = line.trim();
    t.starts_with("theme") && t[5..].trim().starts_with('=')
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

fn restore_json(path: &Path, key: &str, kept: &Value) {
    let Some(mut json) = read_json(path) else { return };
    // Changed by the user since: theirs.
    if json.get(key) != kept.get("set") {
        return;
    }
    match kept.get("prev") {
        None | Some(Value::Null) => {
            json.remove(key);
        }
        Some(p) => {
            json.insert(key.to_owned(), p.clone());
        }
    }
    if let Err(e) = write_json(path, &json) {
        tracing::warn!("cannot put back {}: {e}", path.display());
    }
}

/// The file's JSON object; an empty or missing file is an empty one; anything else that isn't an object is None.
fn read_json(path: &Path) -> Option<Map<String, Value>> {
    match std::fs::read(path) {
        Ok(b) if b.iter().all(u8::is_ascii_whitespace) => Some(Map::new()),
        Ok(b) => match serde_json::from_slice::<Value>(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)) {
            Ok(Value::Object(m)) => Some(m),
            _ => None,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Map::new()),
        Err(_) => None,
    }
}

fn write_json(path: &Path, json: &Map<String, Value>) -> Result<()> {
    let mut out = serde_json::to_vec_pretty(&Value::Object(json.clone()))?;
    out.push(b'\n');
    write_bytes(path, &out)
}

fn write_text(path: &Path, text: &str) -> Result<()> {
    write_bytes(path, text.as_bytes())
}

/// Whole or not at all, through a link when the file is one.
fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    if let Some(dir) = real.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = real.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    if let Err(e) = std::fs::rename(&tmp, &real) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
    Ok(())
}
