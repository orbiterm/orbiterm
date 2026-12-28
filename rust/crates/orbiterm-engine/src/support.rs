//! Prices, tool categories, redaction, labels, shell-command reading and time (Engine/Support.swift).

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{LazyLock, Mutex};

use orbiterm_base::paths;
use orbiterm_base::proc;
use orbiterm_base::tp;
use regex::{Captures, Regex, Replacer};
use serde_json::Value;

use crate::record::{Input, Usage};

// MARK: pricing (list price, $ per million tokens)
// Cache writes bill 1.25x input (5m TTL) or 2x input (1h TTL); cache reads bill `cr`.

#[derive(Clone, Copy)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cr: f64,
    pub ctx: f64,
    pub long_at: Option<i64>,
    pub long_in: f64,
    pub long_out: f64,
    pub long_cr: f64,
}

const fn price(input: f64, output: f64, cr: f64, ctx: f64) -> Price {
    Price { input, output, cr, ctx, long_at: None, long_in: 0.0, long_out: 0.0, long_cr: 0.0 }
}

pub const PRICES: &[(&str, Price)] = &[
    ("claude-fable-5-1", price(10.0, 50.0, 0.25, 1e6)),
    ("claude-mythos-5-1", price(10.0, 50.0, 0.25, 1e6)),
    ("claude-fable-5", price(10.0, 50.0, 1.0, 1e6)),
    ("claude-mythos-5", price(10.0, 50.0, 1.0, 1e6)),
    ("claude-opus-5-5", price(4.0, 20.0, 0.2, 1e6)),
    ("claude-opus-5", price(5.0, 25.0, 0.5, 1e6)),
    ("claude-opus-4", price(5.0, 25.0, 0.5, 1e6)),
    ("claude-sonnet-5", price(2.0, 10.0, 0.2, 1e6)),
    ("claude-sonnet-4", price(3.0, 15.0, 0.3, 1e6)),
    (
        "claude-haiku-5-5",
        Price { input: 0.1, output: 0.5, cr: 0.01, ctx: 0.0, long_at: Some(100_000), long_in: 0.5, long_out: 2.5, long_cr: 0.05 },
    ),
    ("claude-haiku-4-5", price(1.0, 5.0, 0.1, 2e5)),
];

pub fn price_for(model: Option<&str>) -> Option<Price> {
    let model = model.filter(|m| !m.is_empty())?;
    PRICES.iter().find(|(prefix, _)| model.starts_with(prefix)).map(|(_, p)| *p)
}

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

/// A JSON value as a whole number (0 when it is none).
pub fn int(v: Option<&Value>) -> i64 {
    match v {
        Some(Value::Number(n)) => n.as_i64().unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
        _ => 0,
    }
}

pub fn cost_of(model: Option<&str>, u: &Usage) -> f64 {
    let Some(p) = price_for(model) else { return 0.0 };
    let inp = u.input_tokens.0 as f64;
    let out = u.output_tokens.0 as f64;
    let cr = u.cache_read_input_tokens.0 as f64;
    let cw = u.cache_creation_input_tokens.0 as f64;
    let w1h = u.cache_creation.0.as_ref().map_or(0, |c| c.ephemeral_1h_input_tokens.0) as f64;
    let w5m = (cw - w1h).max(0.0);
    let (mut pin, mut pout, mut pcr) = (p.input, p.output, p.cr);
    if let Some(at) = p.long_at
        && inp + cr + cw > at as f64 {
            (pin, pout, pcr) = (p.long_in, p.long_out, p.long_cr);
        }
    let speed = if u.speed.get() == Some("fast") { 2.0 } else { 1.0 };
    speed * (inp * pin + out * pout + cr * pcr + w5m * pin * 1.25 + w1h * pin * 2.0) / 1e6
}

pub fn saved_of(model: Option<&str>, u: &Usage) -> f64 {
    let Some(p) = price_for(model) else { return 0.0 };
    u.cache_read_input_tokens.0 as f64 * (p.input - p.cr) / 1e6
}

static MODEL_DATE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"-\d{8}$").unwrap());
static MODEL_MINOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([a-z]+)-(\d+)-(\d+)$").unwrap());
static MODEL_MAJOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^([a-z]+)-(\d+)$").unwrap());

pub fn short_model(m: Option<&str>) -> String {
    let Some(m) = m.filter(|m| !m.is_empty()) else { return String::new() };
    let s = m.strip_prefix("claude-").unwrap_or(m);
    let s = MODEL_DATE.replace(s, "");
    let s = MODEL_MINOR.replace(&s, "$1 $2.$3");
    MODEL_MAJOR.replace(&s, "$1 $2").into_owned()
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

/// The last component of a path written with either separator.
pub fn last_component(p: &str) -> &str {
    p.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or("")
}

/// A Bash command that invokes another AI CLI (Codex, Antigravity, Gemini) runs as Claude's subagent: a drone on the
/// orbit while it works, as a Task would. None for anything else.
pub fn external_ai_sub_agent_tool(cmd: &str) -> Option<&'static str> {
    for part in cmd.split_whitespace() {
        if part.contains('=') {
            continue;
        }
        let bin = binary_name(last_component(part));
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

/// A program's name as it is told: lower case on Windows without its extension.
fn binary_name(bin: &str) -> String {
    if cfg!(windows) {
        let l = bin.trim_matches(['\'', '"']).to_lowercase();
        for ext in [".cmd", ".exe", ".ps1", ".bat"] {
            if let Some(s) = l.strip_suffix(ext) {
                return s.to_owned();
            }
        }
        l
    } else {
        bin.to_owned()
    }
}

// MARK: value helpers

pub fn str_of(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
}

/// A text on one line, at most `n` characters.
pub fn clip(s: Option<&str>, n: usize) -> String {
    let Some(s) = s.filter(|s| !s.is_empty()) else { return String::new() };
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n { format!("{}…", t.chars().take(n.saturating_sub(1)).collect::<String>()) } else { t }
}

pub fn clips(s: &str, n: usize) -> String {
    clip(Some(s), n)
}

// The radar may end up in a screen recording, so obvious credentials never reach the page.
const MASK: &str = "‹•••›";

// Word boundaries here are ASCII ones: a Unicode `\b` makes the regex engine take its slow path on any text with an accent.
static SECRET_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"sk-ant-[A-Za-z0-9_-]{10,}",
        r"(?-u:\b)sk-[A-Za-z0-9_-]{20,}",
        r"(?-u:\b)(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{20,}",
        r"(?-u:\b)github_pat_[A-Za-z0-9_]{20,}",
        r"(?-u:\b)lin_(?:api|oauth)_[A-Za-z0-9]{20,}",
        r"(?-u:\b)xox[abprs]-[A-Za-z0-9-]{10,}",
        r"(?-u:\b)AKIA[0-9A-Z]{16}(?-u:\b)",
        r"(?-u:\b)eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{4,}",
        r"(?-u:\b)[A-Fa-f0-9]{32,}(?-u:\b)",
    ]
    .iter()
    .map(|p| Regex::new(p).unwrap())
    .collect()
});
static KEY_VALUE_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)(?-u:\b)(pass(?:word|wd)?|secret|token|api[_-]?key|apikey|authorization|bearer)(["']?\s*[:=]\s*["']?|\s+)([^\s"'&;]{6,})"#).unwrap()
});
static LONG_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9+=]{32,}").unwrap());

pub fn redact(s: Option<&str>) -> String {
    let Some(s) = s.filter(|s| !s.is_empty()) else { return String::new() };
    redact_str(s).into_owned()
}

/// `text` with what `rx` finds replaced; the text itself when it finds nothing.
fn replaced<'a>(text: Cow<'a, str>, rx: &Regex, with: impl Replacer) -> Cow<'a, str> {
    let changed = match rx.replace_all(&text, with) {
        Cow::Owned(o) => Some(o),
        Cow::Borrowed(_) => None,
    };
    changed.map_or(text, Cow::Owned)
}

pub fn redact_str(s: &str) -> Cow<'_, str> {
    let mut t = Cow::Borrowed(s);
    for rx in SECRET_PATTERNS.iter() {
        t = replaced(t, rx, MASK);
    }
    t = replaced(t, &KEY_VALUE_SECRET, |c: &Captures| if c[3].starts_with('$') { c[0].to_owned() } else { format!("{}{}{MASK}", &c[1], &c[2]) });
    replaced(t, &LONG_TOKEN, |c: &Captures| {
        let w = &c[0];
        let digits = w.chars().filter(char::is_ascii_digit).count();
        let upper = w.chars().filter(char::is_ascii_uppercase).count();
        let lower = w.chars().filter(char::is_ascii_lowercase).count();
        if digits >= 2 && upper >= 2 && lower >= 2 { MASK.to_owned() } else { w.to_owned() }
    })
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
    clip(Some(&redact_str(head_of(s, 8000))), n)
}

// What leaves the computer for Claude and the other AIs (the local MCP server) is masked further: Bearer tokens, PEM
// keys, addresses with a password in them, secrets named by a key, .env lines wherever they stand on a line, and more
// providers' keys.
static EXTRA_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"-----BEGIN [A-Z ]*(?:PRIVATE KEY|CERTIFICATE|PGP PRIVATE KEY BLOCK)-----[\s\S]*?(?:-----END [A-Z ]*-----|$)",
        r#"\b[a-zA-Z][a-zA-Z0-9+.-]*://[^\s:/@]+:[^\s@/]+@[^\s"']+"#,
        r"\b(?:sk|rk|pk)_(?:live|test)_[A-Za-z0-9]{16,}",
        r"\bwhsec_[A-Za-z0-9]{16,}",
        r"\brpa_[A-Za-z0-9]{16,}",
        r"\bAIza[0-9A-Za-z_-]{30,}",
        r"\bGOCSPX-[A-Za-z0-9_-]{16,}",
        r"\b(?:npm|pypi)_[A-Za-z0-9]{30,}",
        r"\bglpat-[A-Za-z0-9_-]{16,}",
        r"\bvercel_[A-Za-z0-9_]{20,}",
        r"\bsbp_[a-f0-9]{30,}",
    ]
    .iter()
    .map(|p| Regex::new(p).unwrap())
    .collect()
});
/// `Authorization: Bearer <token>`: the token, which the generic key-and-value mask would leave behind.
static BEARER_TOKEN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(\b(?:bearer|basic|token)[ \t]+)[A-Za-z0-9._~+/=-]{8,}").unwrap());
/// A name with a secret word in it (any text around the word, `_` and `-` included), then `:` or `=`, then the value.
/// At most 64 characters around the word each side: unbounded, a long run of word characters backtracked for seconds.
static NAMED_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)([A-Za-z0-9_.-]{0,64}(?:pass(?:word|wd|phrase)?|secret|token|api[_-]?key|apikey|authorization|private[_-]?key|access[_-]?key|credential|auth)[A-Za-z0-9_.-]{0,64}["']?[ \t]*[:=][ \t]*["']?)([^\s"'&;,]{4,})"#,
    )
    .unwrap()
});
static ENV_LINE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?m)(^|[\s❯›>$%#])((?:export[ \t]+)?[A-Z][A-Z0-9_]*(?:KEY|SECRET|TOKEN|PASSWORD|PASSWD|PASS|DSN|URL|URI|CREDENTIALS?|AUTH)[A-Z0-9_]*[ \t]*=[ \t]*)("[^"\n]*"|'[^'\n]*'|\S+)"#,
    )
    .unwrap()
});

pub fn redact_more(s: Option<&str>) -> String {
    let mut t = BEARER_TOKEN.replace_all(s.unwrap_or(""), |c: &Captures| format!("{}{MASK}", &c[1])).into_owned();
    t = redact_str(&t).into_owned();
    for rx in EXTRA_PATTERNS.iter() {
        t = rx.replace_all(&t, MASK).into_owned();
    }
    // A named secret's value, unless it is already masked or only a variable's name.
    t = NAMED_SECRET
        .replace_all(&t, |c: &Captures| {
            if c[2].starts_with('$') || c[2].starts_with('‹') { c[0].to_owned() } else { format!("{}{MASK}", &c[1]) }
        })
        .into_owned();
    ENV_LINE.replace_all(&t, |c: &Captures| format!("{}{}{MASK}", &c[1], &c[2])).into_owned()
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
            clips(&format!("{h}{}", percent_decoded(&path).trim_end_matches('/')), 70)
        }
        None => clips(&redact_str(u), 70),
    }
}

/// A piece of an address with its %20s and the like as what they stand for.
pub(crate) fn percent_decoded(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(v) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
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

pub fn tildify(p: Option<&str>) -> String {
    let Some(p) = p.filter(|p| !p.is_empty()) else { return String::new() };
    let home = home_str();
    match p.strip_prefix(home) {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => format!("~{rest}"),
        _ => p.to_owned(),
    }
}

fn split_parts(p: &str, keep_empty: bool) -> Vec<String> {
    p.split(['/', '\\']).filter(|s| keep_empty || !s.is_empty()).map(str::to_owned).collect()
}

pub fn cwd_label(cwd: Option<&str>) -> String {
    let parts = split_parts(&tildify(cwd), true);
    if parts.len() <= 4 {
        return parts.join("/");
    }
    format!("{}/…/{}", parts[..2].join("/"), parts[parts.len() - 2..].join("/"))
}

pub fn project_label(cwd: Option<&str>) -> String {
    let parts = split_parts(&tildify(cwd), false);
    parts[parts.len().saturating_sub(2)..].join("/")
}

/// Shortest path suffix that tells projects apart: "05_AI" twice becomes "0019_F1Reels/…/05_AI" and
/// "0020_SecondReels/…/05_AI". At least `least` of the path's last components.
pub fn distinct_labels(cwds: &[String], least: usize) -> HashMap<String, String> {
    let parts: HashMap<&String, Vec<String>> = cwds.iter().map(|c| (c, split_parts(&tildify(Some(c)), false))).collect();
    let mut out = HashMap::new();
    let mut pending: Vec<&String> = parts.keys().copied().collect();
    let mut k = least.max(1);
    while !pending.is_empty() {
        let mut seen: HashMap<String, Vec<&String>> = HashMap::new();
        for cwd in &pending {
            let p = &parts[cwd];
            let tail = &p[p.len().saturating_sub(k)..];
            let label = if tail.len() <= 2 { tail.join("/") } else { format!("{}/…/{}", tail[0], tail[tail.len() - 1]) };
            seen.entry(label).or_default().push(cwd);
        }
        for (label, owners) in seen {
            if owners.len() == 1 || owners.iter().all(|o| parts[o].len() <= k) {
                for cwd in &owners {
                    out.insert((*cwd).clone(), if owners.len() == 1 { label.clone() } else { tildify(Some(cwd)) });
                }
                pending.retain(|p| !owners.contains(p));
            }
        }
        k += 1;
    }
    out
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
            let n = i.name.get().or_else(|| i.script_path.get().map(last_component)).unwrap_or("workflow");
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

// MARK: files a shell command changes

/// Folders whose files are no project's: devices and scratch space.
const SCRATCH_FOLDERS: [&str; 7] = ["/dev", "/tmp", "/private/tmp", "/var/tmp", "/private/var/tmp", "/var/folders", "/private/var/folders"];
/// Words before a command that aren't it: wrappers that run it, and the shell's own (`if`, `then`, `do`, `{`, `!`...).
const LEAD_WORDS: [&str; 16] = ["sudo", "command", "builtin", "exec", "env", "time", "nohup", "nice", "xargs", "if", "elif", "then", "else", "while", "until", "do"];

/// The words shell_segments gives for what the shell itself does (a quoted word never starts with the mark).
const SHELL_MARK: char = '\u{1}';
const SUBSHELL_OPEN: &str = "\u{1}(";
const SUBSHELL_CLOSE: &str = "\u{1})";
const READ_FROM: &str = "\u{1}<";

/// `NAME=value` before a command.
fn is_assignment(w: &str) -> bool {
    match w.find('=') {
        Some(eq) if eq > 0 => w[..eq].chars().all(|c| c == '_' || c.is_alphanumeric()),
        _ => false,
    }
}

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

/// The files a shell command writes, deletes or moves, as absolute paths (a deleted one needs no longer exist): `rm`,
/// `unlink`, `git rm`, `mv` (both sides), `cp` (its target), `touch`, `tee` and `>` / `>>` / `&>` redirects. A `cd` earlier
/// in the command (only until its subshell ends) and `git -C` change the folder relative paths mean. What a command
/// merely reads, or a script writes on its own, isn't here: the repo of a file only shows up when the AI itself made the
/// change. Nothing in a scratch folder (/tmp: an AI's throwaway files) or a device (/dev/null).
pub fn command_files(command: &str, base: &str) -> Vec<String> {
    let home = home_str();
    let mut cwd = base.to_owned();
    let mut out: Vec<String> = Vec::new();
    let mut outer: Vec<String> = Vec::new();
    fn resolve(raw: &str, dir: &str, home: &str) -> Option<String> {
        let mut p = raw.replace("${HOME}", home).replace("$HOME", home);
        if p.is_empty() || p.starts_with(SHELL_MARK) || p.contains('$') || p.contains('`') {
            return None;
        }
        if p == "~" || p.starts_with("~/") {
            p = format!("{home}{}", &p[1..]);
        } else if p.starts_with('~') {
            return None; // another user's home (~bob)
        } else if !is_abs(&p) {
            if dir.is_empty() {
                return None;
            }
            p = format!("{dir}/{p}");
        }
        Some(standardize(&p))
    }
    let add = |out: &mut Vec<String>, raw: &str, dir: &str| {
        let Some(p) = resolve(raw, dir, home) else { return };
        if p == "/" || SCRATCH_FOLDERS.iter().any(|s| p == *s || p.starts_with(&format!("{s}/"))) {
            return;
        }
        out.push(p);
    };
    let head: String = command.chars().take(6000).collect();
    for segment in shell_segments(&head) {
        // A subshell's `cd` ends with it: `(cd sub && make); rm x` removes x where the command began.
        if segment.len() == 1 && segment[0] == SUBSHELL_OPEN {
            outer.push(cwd.clone());
            continue;
        }
        if segment.len() == 1 && segment[0] == SUBSHELL_CLOSE {
            if let Some(back) = outer.pop() {
                cwd = back;
            }
            continue;
        }
        // Redirects: `> f`, `>> f`, `2> f`, `&> f` write f; `2>&1` and `>&2` go to a stream, and `< f` only reads f.
        let mut words: Vec<String> = Vec::new();
        let mut i = 0;
        while i < segment.len() {
            let w = &segment[i];
            i += 1;
            if !w.starts_with(SHELL_MARK) {
                words.push(w.clone());
                continue;
            }
            let target = segment.get(i).cloned().unwrap_or_default();
            i += 1;
            if w != READ_FROM && !w.ends_with('&') {
                add(&mut out, &target, &cwd);
            }
        }
        // Environment assignments, the wrappers that run the real command and the shell's own words before it.
        while words.first().is_some_and(|w| w.starts_with('-') || LEAD_WORDS.contains(&w.as_str()) || w == "!" || w == "{" || is_assignment(w)) {
            words.remove(0);
        }
        let Some(first) = words.first() else { continue };
        let head = binary_name(last_component(first));
        let args: Vec<String> = words[1..].to_vec();
        let files: Vec<&String> = args.iter().filter(|a| !a.starts_with('-')).collect();
        match head.as_str() {
            "cd" => {
                // Somewhere it can't tell (`cd "$DIR"`, `cd -`): what comes after is relative to an unknown folder.
                cwd = if args.is_empty() { home.to_owned() } else { files.first().and_then(|f| resolve(f, &cwd, home)).unwrap_or_default() };
            }
            "pushd" | "popd" => {
                cwd = if head == "pushd" { files.first().and_then(|f| resolve(f, &cwd, home)).unwrap_or_default() } else { String::new() };
            }
            "rm" | "unlink" | "rmdir" | "trash" | "mv" | "touch" | "tee" => {
                for f in &files {
                    add(&mut out, f, &cwd);
                }
            }
            "cp"
                if files.len() >= 2 => {
                    add(&mut out, files[files.len() - 1], &cwd);
                }
            "git" => {
                // `git -C dir ...` and `git -c k=v ...` come before the subcommand.
                let mut dir = cwd.clone();
                let mut k = 0;
                while k < args.len() && args[k].starts_with('-') {
                    if args[k] == "-C" && k + 1 < args.len() {
                        dir = resolve(&args[k + 1], &dir, home).unwrap_or_default();
                        k += 2;
                    } else if args[k] == "-c" {
                        k += 2;
                    } else {
                        k += 1;
                    }
                }
                if k < args.len() && ["rm", "mv"].contains(&args[k].as_str()) {
                    for f in args[k + 1..].iter().filter(|f| !f.starts_with('-')) {
                        add(&mut out, f, &dir);
                    }
                }
            }
            _ => {}
        }
        if out.len() > 40 {
            break;
        }
    }
    out.truncate(40);
    out
}

/// A command line as words, one list per simple command (split at `;`, `&&`, `||`, `|`, `&` and line ends), quotes,
/// backslashes and comments honoured. A heredoc's body is skipped: it's text, not commands.
fn shell_segments(src: &str) -> Vec<Vec<String>> {
    let c: Vec<char> = src.chars().collect();
    let mut segments: Vec<Vec<String>> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut in_word = false;
    let mut heredocs: Vec<(String, bool)> = Vec::new();
    let mut i = 0;
    macro_rules! end_word {
        () => {{
            if in_word {
                words.push(std::mem::take(&mut word));
                #[allow(unused_assignments)]
                {
                    in_word = false;
                }
            }
        }};
    }
    macro_rules! end_segment {
        () => {{
            end_word!();
            if !words.is_empty() {
                segments.push(std::mem::take(&mut words));
            }
        }};
    }
    while i < c.len() {
        let ch = c[i];
        i += 1;
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else if ch == '\\' && q == '"' && i < c.len() {
                word.push(c[i]);
                i += 1;
            } else {
                word.push(ch);
            }
            continue;
        }
        match ch {
            '\\' => {
                // A backslash at a line's end continues the line; before anything else, that character as it is.
                if i < c.len() {
                    if c[i] != '\n' {
                        word.push(c[i]);
                        in_word = true;
                    }
                    i += 1;
                }
            }
            '\'' | '"' => {
                quote = Some(ch);
                in_word = true;
            }
            ' ' | '\t' => end_word!(),
            '#' if !in_word => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '(' if word.ends_with('$') => {
                // `$(...)` is part of its word (one that can't be told, so no file): `rm $(ls *.tmp) x` still removes x.
                let mut depth = 1;
                word.push(ch);
                while i < c.len() && depth > 0 {
                    if c[i] == '(' {
                        depth += 1;
                    } else if c[i] == ')' {
                        depth -= 1;
                    }
                    word.push(c[i]);
                    i += 1;
                }
            }
            '(' | ')' => {
                end_segment!();
                segments.push(vec![if ch == '(' { SUBSHELL_OPEN } else { SUBSHELL_CLOSE }.to_owned()]);
            }
            ';' | '|' => end_segment!(),
            '\n' => {
                end_segment!();
                // The heredocs named on the line just ended: their bodies, up to each one's end word.
                for (end, tabs) in std::mem::take(&mut heredocs) {
                    while i < c.len() {
                        let mut j = i;
                        while j < c.len() && c[j] != '\n' {
                            j += 1;
                        }
                        let line: String = c[i..j].iter().collect();
                        i = (j + 1).min(c.len());
                        let cmp = if tabs { line.trim_start_matches('\t').to_owned() } else { line };
                        if cmp == end {
                            break;
                        }
                    }
                }
            }
            '&' => {
                // `&>file` sends both streams to the file; `&&` and a lone `&` end the command.
                if i < c.len() && c[i] == '>' {
                    end_word!();
                    word = "&".into();
                    in_word = true;
                } else {
                    end_segment!();
                }
            }
            '>' => {
                // An operator of its own, with its stream (`2>`, `&>`) and what follows it (`>>`, `>|`, `>&`).
                let mut op = if in_word && (word == "&" || (word.chars().count() == 1 && word.chars().next().is_some_and(|d| d.is_ascii_digit()))) { word.clone() } else { String::new() };
                if op.is_empty() {
                    end_word!();
                } else {
                    word.clear();
                    in_word = false;
                }
                op.push('>');
                while i < c.len() && (c[i] == '>' || c[i] == '|' || c[i] == '&') && op.chars().count() < 4 {
                    op.push(c[i]);
                    i += 1;
                }
                words.push(format!("{SHELL_MARK}{op}"));
            }
            '<' => {
                end_word!();
                if i + 1 < c.len() && c[i] == '<' && c[i + 1] == '<' {
                    i += 2;
                    words.push(READ_FROM.to_owned());
                } else if i < c.len() && c[i] == '<' {
                    // A heredoc: its end word (quotes and `-` aside); the rest of the line goes on as commands.
                    i += 1;
                    let tabs = i < c.len() && c[i] == '-';
                    if tabs {
                        i += 1;
                    }
                    while i < c.len() && (c[i] == ' ' || c[i] == '\t') {
                        i += 1;
                    }
                    let mut end = String::new();
                    while i < c.len() && !" \t\n;|&<>()".contains(c[i]) {
                        if c[i] != '\'' && c[i] != '"' && c[i] != '\\' {
                            end.push(c[i]);
                        }
                        i += 1;
                    }
                    if !end.is_empty() {
                        heredocs.push((end, tabs));
                    }
                } else {
                    words.push(READ_FROM.to_owned());
                }
            }
            _ => {
                word.push(ch);
                in_word = true;
            }
        }
    }
    end_segment!();
    segments
}

// MARK: time

/// Parses "2026-10-24T19:41:07.123Z" into epoch milliseconds.
pub fn parse_iso(s: Option<&str>) -> f64 {
    let Some(s) = s else { return 0.0 };
    let u = s.as_bytes();
    if u.len() < 20 {
        return 0.0;
    }
    let num = |a: usize, b: usize| -> Option<i64> {
        let mut v = 0i64;
        for &d in &u[a..b] {
            if !d.is_ascii_digit() {
                return None;
            }
            v = v * 10 + i64::from(d - b'0');
        }
        Some(v)
    };
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(se)) = (num(0, 4), num(5, 7), num(8, 10), num(11, 13), num(14, 16), num(17, 19)) else {
        return 0.0;
    };
    let mut ms = 0.0;
    if u.len() > 20 && u[19] == b'.' {
        let (mut k, mut frac, mut scale) = (20, 0.0, 100.0);
        while k < u.len() && u[k].is_ascii_digit() {
            frac += f64::from(u[k] - b'0') * scale;
            scale /= 10.0;
            k += 1;
        }
        ms = frac;
    }
    (days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se) as f64 * 1000.0 + ms
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn now_ms() -> f64 {
    orbiterm_base::now_ms()
}

/// Local midnight of today, in ms.
pub fn day_start() -> f64 {
    use chrono::{Local, TimeZone};
    let today = Local::now().date_naive().and_hms_opt(0, 0, 0).unwrap_or_default();
    Local.from_local_datetime(&today).earliest().map_or_else(|| now_ms() - now_ms() % 86_400_000.0, |d| d.timestamp_millis() as f64)
}

// MARK: Claude processes and the other AIs

/// The other Claude accounts' folders (the engine keeps them up to date): their registries name Claude's processes too.
static ACCOUNT_DIRS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(crate) fn set_account_dirs(dirs: Vec<String>) {
    if let Ok(mut d) = ACCOUNT_DIRS.lock() {
        *d = dirs;
    }
}

/// Whether `pid` is a running Claude Code. On the Mac npm and Homebrew installs run as "claude" or "claude.exe" (the
/// desktop app is "Claude", with a capital: not one); the native installer's binary is named after its version
/// (~/.local/share/claude/versions/2.1.316), whatever CLAUDE_CONFIG_DIR it runs with. On Windows it is claude.exe, or node
/// running the npm package. Any other install is known by its `sessions/<pid>.json` in an account's folder (the engine's
/// registry).
pub fn is_claude(pid: i32) -> bool {
    let name = proc::name(pid).unwrap_or_default();
    let program = if cfg!(windows) {
        // The package runs under Node or Bun, or under the shell npm's launcher is.
        const RUNS_PACKAGE: [&str; 6] = ["node", "bun", "deno", "cmd", "powershell", "pwsh"];
        let name = name.to_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        name == "claude"
            || (RUNS_PACKAGE.contains(&name)
                && proc::arguments(pid).is_some_and(|a| a.iter().any(|a| a.replace('\\', "/").to_lowercase().contains("/@anthropic-ai/claude-code/"))))
    } else {
        name.starts_with("claude")
    };
    if program || proc::path(pid).is_some_and(|p| p.replace('\\', "/").contains("/claude/versions/")) {
        return true;
    }
    let file = format!("{pid}.json");
    let registered = |dir: &str| Path::new(dir).join("sessions").join(&file).exists();
    registered(claude_dir()) || ACCOUNT_DIRS.lock().is_ok_and(|d| d.iter().any(|d| registered(d)))
}

/// AI coding tools besides Claude Code, by the command they run as (the program itself, or the script Node, Bun or
/// Python runs for one written in them), with the name the dashboard gives them. A running one is a session there too,
/// a planet like Claude's, without a transcript to read: its CPU tells when it works.
pub const OTHER_AIS: [(&str, &str); 19] = [
    ("codex", "Codex"),
    ("gemini", "Gemini"),
    ("opencode", "OpenCode"),
    ("aider", "Aider"),
    ("cursor-agent", "Cursor"),
    ("amp", "Amp"),
    ("qwen", "Qwen Code"),
    ("crush", "Crush"),
    ("droid", "Droid"),
    ("copilot", "Copilot"),
    ("kiro-cli", "Kiro"),
    ("grok", "Grok"),
    ("auggie", "Auggie"),
    ("cline", "Cline"),
    ("kimi", "Kimi"),
    ("kilocode", "Kilo Code"),
    ("plandex", "Plandex"),
    ("agy", "Antigravity"),
    ("cursor-agent-sea", "Cursor"),
];

fn other_ai_name(program: &str) -> Option<&'static str> {
    OTHER_AIS.iter().find(|(k, _)| *k == program).map(|(_, v)| *v)
}

const INTERPRETERS: [&str; 6] = ["node", "bun", "deno", "python", "python3", "Python"];

/// The AI tool `pid` is (its name in OTHER_AIS), if it's one of them.
pub fn other_ai(pid: i32) -> Option<&'static str> {
    let name = binary_name(&proc::name(pid)?);
    let mut found = other_ai_name(&name);
    if found.is_none() {
        let lower = name.to_lowercase();
        if !(INTERPRETERS.contains(&name.as_str()) || INTERPRETERS.contains(&lower.as_str()) || name.starts_with("python")) {
            return None;
        }
        let args = proc::arguments(pid)?;
        // The script, past the interpreter's options (`node --no-warnings .../bin/gemini`, `python -m aider`).
        let script = args.iter().skip(1).find(|a| !a.starts_with('-'))?;
        let file = last_component(script);
        let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
        found = other_ai_name(&binary_name(stem));
        // Cursor's CLI runs as `node .../cursor-agent/versions/<version>/index.js` (its `agent` and `cursor-agent`
        // commands are a bash launcher that execs its bundled Node): known by that folder, never by the name `agent`.
        if found.is_none() && script.replace('\\', "/").contains("/cursor-agent/versions/") && file == "index.js" {
            found = Some("Cursor");
        }
    }
    // Cursor's one-shot commands (`agent status`, `agent ls`, `agent mcp ...`, its `-p` runs) are no session.
    if found == Some("Cursor")
        && let Some(args) = proc::arguments(pid) {
            let rest: Vec<&String> = args.iter().skip_while(|a| !a.ends_with("index.js")).skip(1).collect();
            if rest.iter().any(|a| *a == "-p" || *a == "--print") {
                return None;
            }
            if let Some(sub) = rest.iter().find(|a| !a.starts_with('-')) {
                const ONE_SHOT: [&str; 16] = [
                    "status", "whoami", "about", "login", "logout", "ls", "mcp", "update", "upgrade", "install-shell-integration",
                    "uninstall-shell-integration", "worker-server", "create-chat", "generate-rule", "rule", "models",
                ];
                if ONE_SHOT.contains(&sub.as_str()) || ["help", "agent-pool"].contains(&sub.as_str()) {
                    return None;
                }
            }
        }
    if found == Some("Antigravity")
        && let Some(args) = proc::arguments(pid)
            && args.iter().any(|a| a == "-p" || a == "--prompt" || a == "/usage") {
                return None;
            }
    found
}
