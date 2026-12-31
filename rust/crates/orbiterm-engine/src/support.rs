//! What a reply costs, tool categories, labels, and which files a shell command changes (Engine/Support.swift).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

use orbiterm_base::ais::binary_name;
use orbiterm_base::folders::{last_part, tildify};
use orbiterm_base::mask::redact;
use orbiterm_base::text::{clip as clips, percent_decode};
use orbiterm_base::{now_ms, paths, tp};
use orbiterm_usage::prices::{self, Spent, price_for};
use serde_json::Value;

use crate::record::{Input, Usage};

// MARK: pricing (the list prices are the usage crate's)

/// The context a session really works with: its model's window, or less when Claude's auto-compact window is set
/// (/autocompact), since Claude compacts at the smaller of the two.
pub fn context_limit(model: Option<&str>, cwd: &str) -> f64 {
    let window = price_for(model).map_or(0.0, |p| p.ctx);
    if window <= 0.0 {
        return window;
    }
    auto_compact_window(cwd).map_or(window, |set| window.min(set))
}

/// The auto-compact window in tokens, as Claude resolves it: CLAUDE_CODE_AUTO_COMPACT_WINDOW, else the
/// `autoCompactWindow` setting from the project's local settings, the project's, then the user's ("auto" or none: None).
/// The files are read at most every 5 s.
pub fn auto_compact_window(cwd: &str) -> Option<f64> {
    if let Some(n) = std::env::var("CLAUDE_CODE_AUTO_COMPACT_WINDOW").ok().and_then(|v| token_count(&v)) {
        return Some(n);
    }
    let claude = paths::claude();
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    if !cwd.is_empty() {
        files.push(Path::new(cwd).join(".claude").join("settings.local.json"));
        files.push(Path::new(cwd).join(".claude").join("settings.json"));
    }
    files.push(claude.join("settings.json"));
    files.iter().find_map(|f| compact_setting(f))
}

static COMPACT_CACHE: LazyLock<Mutex<HashMap<std::path::PathBuf, (Option<f64>, f64)>>> = LazyLock::new(Default::default);

/// What a settings file says, read again once the cached answer is 5 s old: None when it doesn't set the window.
fn compact_setting(file: &Path) -> Option<f64> {
    let now = now_ms() / 1000.0;
    let mut cache = COMPACT_CACHE.lock().ok()?;
    if let Some((value, at)) = cache.get(file)
        && now - at < 5.0 {
            return *value;
        }
    let mut value = None;
    if let Some(v) = std::fs::read(file).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()).and_then(|j| j.get("autoCompactWindow").cloned()) {
        value = match v {
            Value::Number(n) => n.as_f64().map(|x| if x < 10_000.0 { x * 1000.0 } else { x }),
            Value::String(s) => token_count(&s),
            _ => None,
        };
    }
    cache.insert(file.to_path_buf(), (value, now));
    value
}

/// "500k", "1M", "200000", or "200" as shorthand for 200k; "auto" or anything else: None.
fn token_count(text: &str) -> Option<f64> {
    let t = text.trim().to_lowercase();
    let unit = if t.ends_with('m') {
        1e6
    } else if t.ends_with('k') {
        1e3
    } else {
        1.0
    };
    let body = if unit == 1.0 { t.as_str() } else { &t[..t.len() - 1] };
    let n: f64 = body.parse().ok().filter(|n| *n > 0.0)?;
    let tokens = n * unit;
    Some(if tokens < 10_000.0 { tokens * 1000.0 } else { tokens })
}

pub fn cost_of(model: Option<&str>, u: &Usage) -> f64 {
    prices::cost(
        model,
        &Spent {
            input: u.input_tokens.0,
            output: u.output_tokens.0,
            read: u.cache_read_input_tokens.0,
            written: u.cache_creation_input_tokens.0,
            written_1h: u.cache_creation.0.as_ref().map_or(0, |c| c.ephemeral_1h_input_tokens.0),
            fast: u.speed.get() == Some("fast"),
        },
    )
}

// MARK: tool categories

pub const CATS: [&str; 9] = ["web", "browser", "read", "search", "edit", "bash", "agent", "mcp", "plan"];

pub fn cat_of(name: &str) -> &'static str {
    match name {
        "WebSearch" | "WebFetch" => "web",
        "Read" | "NotebookRead" => "read",
        "Grep" | "Glob" | "ToolSearch" | "LSP" | "ListMcpResourcesTool" | "ReadMcpResourceTool" | "ReadMcpResourceDirTool" => "search",
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => "edit",
        "Bash" | "BashOutput" | "KillShell" | "KillBash" | "Monitor" | "PowerShell" => "bash",
        "Agent" | "Task" | "Workflow" | "SendMessage" | "TaskStop" | "TaskOutput" | "ListAgents" => "agent",
        _ if name.starts_with("mcp__claude-in-chrome__") || name.starts_with("mcp__computer") || name == "computer" => "browser",
        _ if name.starts_with("mcp__") => "mcp",
        _ => "plan",
    }
}

/// A category's place in CATS.
pub fn cat_index(cat: &str) -> usize {
    CATS.iter().position(|c| *c == cat).unwrap_or(CATS.len() - 1)
}

/// A Bash command that invokes another AI CLI (Codex, Antigravity, Gemini) runs as Claude's subagent: a drone on the
/// orbit while it works, as a Task would. None for anything else.
pub fn external_ai_sub_agent_tool(cmd: &str) -> Option<&'static str> {
    for part in cmd.split_whitespace() {
        if part.contains('=') {
            continue;
        }
        let bin = binary_name(last_part(part));
        return match bin.as_str() {
            "codex" => Some("codex"),
            "agy" | "antigravity" => Some("agy"),
            "gemini" => Some("gemini"),
            "cursor-agent" => Some("cursor-agent"),
            _ => None,
        };
    }
    None
}

// MARK: value helpers

pub fn str_of(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
}

/// A text on one line, at most `n` characters; empty when there is none.
pub fn clip(s: Option<&str>, n: usize) -> String {
    s.map_or_else(String::new, |s| clips(s, n))
}

/// A text's first bytes, cut between two characters.
fn head_of(s: &str, bytes: usize) -> &str {
    if s.len() <= bytes {
        return s;
    }
    let mut end = bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// A label made of a text that may be very long: its secrets masked, on one line, at most `n` characters. Only the start
/// of the text is looked at, far more of it than the label shows.
pub fn label_of(s: Option<&str>, n: usize) -> String {
    let Some(s) = s.map(str::trim_start).filter(|s| !s.is_empty()) else { return String::new() };
    clip(Some(&redact(head_of(s, 8000))), n)
}

pub fn home_str() -> &'static str {
    static HOME: LazyLock<String> = LazyLock::new(|| paths::home().to_string_lossy().into_owned());
    &HOME
}

/// Claude Code's folder: CLAUDE_CONFIG_DIR, else ~/.claude.
pub fn claude_dir() -> &'static str {
    static DIR: LazyLock<String> = LazyLock::new(|| paths::claude().to_string_lossy().into_owned());
    &DIR
}

/// A URL's host and path, or its text with the secrets masked when it is no URL.
pub fn host_path(u: Option<&str>) -> String {
    let Some(u) = u else { return String::new() };
    match split_url(u) {
        Some((host, path)) => {
            let h = host.strip_prefix("www.").unwrap_or(&host);
            clips(&format!("{h}{}", percent_decode(&path).trim_end_matches('/')), 70)
        }
        None => clips(&redact(u), 70),
    }
}

pub fn host_of(u: Option<&str>) -> String {
    let Some((host, _)) = u.and_then(split_url) else { return String::new() };
    host.strip_prefix("www.").unwrap_or(&host).to_owned()
}

/// (host, path) of an address with a scheme and a host.
pub fn split_url(u: &str) -> Option<(String, String)> {
    let rest = u.split_once("://")?.1;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    let host = authority.rsplit('@').next()?.split(':').next()?;
    if host.is_empty() {
        return None;
    }
    let path = rest[end..].split(['?', '#']).next().unwrap_or("");
    Some((host.to_owned(), path.to_owned()))
}

/// The last two parts of a path.
pub fn short_path(p: Option<&str>) -> String {
    let Some(p) = p.filter(|p| !p.is_empty()) else { return String::new() };
    let parts: Vec<&str> = p.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    parts[parts.len().saturating_sub(2)..].join("/")
}

pub fn cwd_label(cwd: Option<&str>) -> String {
    let shown = tildify(cwd.unwrap_or_default());
    let parts: Vec<&str> = shown.split(['/', '\\']).collect();
    if parts.len() <= 4 {
        return parts.join("/");
    }
    format!("{}/…/{}", parts[..2].join("/"), parts[parts.len() - 2..].join("/"))
}

pub fn fmt_bytes(n: i64) -> String {
    if n >= 1 << 20 {
        format!("{:.1}MB", n as f64 / (1 << 20) as f64)
    } else if n >= 1024 {
        format!("{}KB", n / 1024)
    } else {
        format!("{n}B")
    }
}

/// What a tool call is on: its label, the file it reads or writes, the shell command.
pub struct Summary {
    pub label: String,
    pub file: Option<String>,
    pub cmd: Option<String>,
}

fn s(label: String) -> Summary {
    Summary { label, file: None, cmd: None }
}

pub fn summarize(name: &str, i: &Input) -> Summary {
    let on_file = |f: Option<&str>| Summary { label: short_path(f), file: f.map(str::to_owned), cmd: None };
    match name {
        "WebSearch" => return s(label_of(i.query.get(), 90)),
        "WebFetch" => return s(host_path(i.url.get())),
        "Read" | "NotebookRead" | "Edit" | "MultiEdit" | "Write" => return on_file(i.file_path.get()),
        "NotebookEdit" => return on_file(i.notebook_path.get()),
        "Grep" => {
            let target = i.path.get().or(i.glob.get());
            return s(clip(Some(&format!("/{}/ {}", i.pattern.get().unwrap_or(""), short_path(target))), 70));
        }
        "Glob" => return s(clip(i.pattern.get(), 70)),
        "Bash" => {
            return Summary {
                label: label_of(i.description.get().or(i.command.get()), 90),
                file: None,
                cmd: Some(label_of(i.command.get(), 180)),
            };
        }
        "Agent" | "Task" => return s(clip(Some(i.description.get().or(i.subagent_type.get()).unwrap_or("agent")), 70)),
        "Skill" => return s(clip(i.skill.get(), 50)),
        "ToolSearch" => return s(clip(i.query.get(), 60)),
        "TodoWrite" => return s(tp("engine.label.todos", &[("count", &i.todos.0.unwrap_or(0).to_string())])),
        "Workflow" => {
            let n = i.name.get().or_else(|| i.script_path.get().map(last_part)).unwrap_or("workflow");
            return s(clip(Some(n), 60));
        }
        "SendMessage" => return s(clip(Some(&format!("→ {}", i.to.get().unwrap_or(""))), 50)),
        "AskUserQuestion" => {
            let first = i.questions.0.as_ref().and_then(|q| q.first()).and_then(|q| q.0.as_ref());
            return s(clip(first.and_then(|q| q.question.get()), 70));
        }
        _ => {}
    }
    if name.starts_with("mcp__") {
        let parts: Vec<&str> = name.split("__").collect();
        let mut server = parts.get(1).copied().unwrap_or("");
        if let Some(rest) = server.strip_prefix("claude_ai_") {
            server = rest;
        }
        let tool = if parts.len() > 2 { parts[2..].join("__") } else { String::new() };
        let extra = if let Some(u) = i.url.get() {
            host_path(Some(u))
        } else if let Some(n) = i.actions.0 {
            format!("×{n}")
        } else if let Some(a) = i.action.get() {
            a.to_owned()
        } else if let Some(q) = i.query.get() {
            label_of(Some(q), 40)
        } else {
            String::new()
        };
        return s(clip(Some(&format!("{server}.{tool}{}", if extra.is_empty() { String::new() } else { format!(" {extra}") })), 80));
    }
    s(String::new())
}

// MARK: paths

/// An absolute path: from the root, or on Windows from a drive.
pub fn is_abs(p: &str) -> bool {
    p.starts_with('/') || (cfg!(windows) && (p.starts_with('\\') || p.as_bytes().get(1) == Some(&b':')))
}

/// A path with its `.` and `..` worked out (no links followed).
pub fn standardize(path: &str) -> String {
    let sep = if cfg!(windows) && path.contains('\\') { '\\' } else { '/' };
    let norm = path.replace('\\', "/");
    let (prefix, rest) = if cfg!(windows) && norm.as_bytes().get(1) == Some(&b':') { (&norm[..2], &norm[2..]) } else { ("", norm.as_str()) };
    let absolute = rest.starts_with('/');
    let mut out: Vec<&str> = Vec::new();
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if out.last().is_some_and(|l| *l != "..") {
                    out.pop();
                } else if !absolute {
                    out.push("..");
                }
            }
            p => out.push(p),
        }
    }
    let body = out.join("/");
    let joined = if absolute { format!("{prefix}/{body}") } else if body.is_empty() { ".".to_owned() } else { format!("{prefix}{body}") };
    if sep == '\\' { joined.replace('/', "\\") } else { joined }
}

// MARK: time

/// Local midnight of today, in ms.
pub fn day_start() -> f64 {
    use chrono::{Local, TimeZone};
    let today = Local::now().date_naive().and_hms_opt(0, 0, 0).unwrap_or_default();
    Local.from_local_datetime(&today).earliest().map_or_else(|| now_ms() - now_ms() % 86_400_000.0, |d| d.timestamp_millis() as f64)
}
