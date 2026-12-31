//! The session tools: list, read, wait, and send a prompt with every safety check (Swift's `McpTools` extension).

use super::{Context, Host, Target, SHARED};
use crate::helpers::agent;
use crate::helpers::work::{State, Work};
use crate::mcp::wrap::wrap;
use orbiterm_base::folders::last_part;
use orbiterm_base::mask::redact_more;
use orbiterm_base::proc;
use orbiterm_base::text::clip;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

pub type Out = (bool, String);

/// The AI sessions in Orbiterm's own terminals (never one in another terminal app, never a plain shell). `every`: also the AIs only
/// the helpers' tools reach.
pub fn targets(host: &dyn Host, every: bool) -> Vec<Target> {
    host.briefs()
        .into_iter()
        .filter_map(|b| {
            let pid = b.pid.filter(|_| b.live && b.status != "ended")?;
            let agent = agent::of_proc(if b.id.starts_with("ai:") { &b.name } else { "Claude Code" }).filter(|a| a.sessions || every)?;
            let screen = host.session_hosting(pid)?;
            // Not the word of a program that ran before it in the same terminal.
            let said = host.report(&screen).and_then(|r| r.said(proc::info(pid)?.started as f64 / 1000.0));
            let work = Work::new(&b, said);
            Some(Target { brief: b, agent, screen, work })
        })
        .collect()
}

fn status(b: &super::Brief) -> String {
    match b.status.as_str() {
        "busy" => "working".into(),
        "waiting" => "needs_you".into(),
        "idle" => "idle".into(),
        other => other.to_owned(),
    }
}

pub fn find(host: &dyn Host, id: Option<&str>) -> Option<Target> {
    let id = id?;
    targets(host, false).into_iter().find(|t| t.brief.id == id)
}

pub fn list_sessions(ctx: &Context, mode: &str, inside: bool) -> String {
    let rows: Vec<Value> = targets(&*ctx.host, false)
        .iter()
        .map(|t| {
            let b = &t.brief;
            // Masked before it is cut: a cut through a secret could leave part of it unrecognised.
            let mut row = json!({ "id": b.id, "name": clip(&redact_more(&b.name), 40), "title": clip(&redact_more(&b.title), 100), "ai": t.agent.proc, "folder": last_part(&b.cwd), "status": status(b) });
            if let Some(w) = b.waiting_for.as_deref().filter(|w| !w.is_empty()) {
                row["waiting_for"] = clip(&redact_more(w), 80).into();
            }
            if mode == "write" && !inside {
                row["can_send_prompt"] = send_block(ctx, t).is_none().into();
            }
            row
        })
        .collect();
    let body = crate::util::pretty(&Value::Array(rows.clone()));
    wrap(&format!("{} session(s) in Orbiterm. Names and titles come from the user's terminals. {}", rows.len(), super::tools::ENVELOPE_NOTE), &body)
}

pub fn list_pending(ctx: &Context) -> String {
    let mut lines: Vec<String> = vec![];
    for t in targets(&*ctx.host, false) {
        let b = &t.brief;
        if b.status == "waiting" {
            let mut what = if b.action_label.is_empty() { b.waiting_for.clone().unwrap_or_default() } else { b.action_label.clone() };
            if what.is_empty() && t.agent.key == "codex" {
                what = b.conv_id.as_deref().and_then(|c| ctx.host.codex_asks(c)).unwrap_or_default();
            }
            lines.push(format!("needs_you | {} | {} | {} | {}", b.id, t.agent.proc, clip(&redact_more(&b.name), 40), clip(&redact_more(&what), 120)));
        } else if b.status == "idle" {
            lines.push(format!("idle | {} | {} | {} | waiting for a new prompt", b.id, t.agent.proc, clip(&redact_more(&b.name), 40)));
        }
    }
    let body = if lines.is_empty() { "Nothing waits.".to_owned() } else { format!("type | id | ai | name | detail\n{}", lines.join("\n")) };
    wrap(&format!("Sessions waiting for the user. needs_you = an approval or a question, answered in Orbiterm by the user. {}", super::tools::ENVELOPE_NOTE), &body)
}

/// None for an AI that keeps no record Orbiterm reads: the end of its terminal is all there is.
pub fn last_reply(host: &dyn Host, t: &Target) -> Option<String> {
    t.agent.reply?(host, &t.brief.id)
}

pub fn last_chars(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    c[c.len().saturating_sub(n)..].iter().collect()
}

pub fn terminal_tail(host: &dyn Host, t: &Target, lines: usize) -> Option<String> {
    let mut text = host.terminal_text(&t.screen)?;
    // The terminal gives its last 60 000 bytes: cut there, the first line may be part of one (a secret's end among it), so it goes.
    if text.len() >= 59_000
        && let Some(nl) = text.find('\n') {
            text = text[nl + 1..].to_owned();
        }
    // Masked whole before the last lines are taken, so a secret over several lines (a PEM key) is still seen as one.
    let mut rows: Vec<String> = redact_more(&text).split('\n').map(|l| l.trim_end_matches(' ').to_owned()).collect();
    while rows.last().is_some_and(String::is_empty) {
        rows.pop();
    }
    Some(rows[rows.len().saturating_sub(lines)..].join("\n"))
}

pub fn read(ctx: &Context, t: &Target, lines: usize) -> String {
    let reply = last_reply(&*ctx.host, t);
    let tail = terminal_tail(&*ctx.host, t, lines);
    let mut body = format!("SESSION: {}\nSTATUS: {}\n\nLAST REPLY:\n{}", clip(&redact_more(&t.brief.name), 40), status(&t.brief), reply.map_or("(none found)".to_owned(), |r| last_chars(&redact_more(&r), 6000)));
    body.push_str(&format!("\n\nTERMINAL (end of the screen):\n{}", tail.unwrap_or_else(|| "(not readable)".into())));
    wrap(&format!("Session read ({}). {}", t.agent.proc, super::tools::ENVELOPE_NOTE), &body)
}

fn waited(ctx: &Context, what: &str, t: &Target) -> String {
    if what == "needs_you" {
        let w = if t.brief.action_label.is_empty() { t.brief.waiting_for.clone().unwrap_or_else(|| "(unknown)".into()) } else { t.brief.action_label.clone() };
        wrap(&format!("needs_you: the session waits for the user's approval or answer in Orbiterm. This server can't answer it. {}", super::tools::ENVELOPE_NOTE), &format!("WAITING FOR: {w}"))
    } else {
        wrap(&format!("finished: the session is idle. Last reply below. {}", super::tools::ENVELOPE_NOTE), &last_reply(&*ctx.host, t).map_or("(none found)".to_owned(), |r| last_chars(&redact_more(&r), 6000)))
    }
}

pub fn wait(ctx: &Context, t: &Target, seconds: u64) -> String {
    let id = t.brief.id.clone();
    let start = Instant::now();
    let before = last_reply(&*ctx.host, t);
    let mut saw_busy = t.brief.status == "busy";
    if t.brief.status == "waiting" {
        return waited(ctx, "needs_you", t);
    }
    // Idle and no prompt of ours just sent: it is finished already.
    if t.brief.status == "idle" && SHARED.sent_ago(&id).unwrap_or(99.0) >= 20.0 {
        return waited(ctx, "finished", t);
    }
    while start.elapsed() < Duration::from_secs(seconds) && SHARED.mode() != "off" {
        std::thread::sleep(Duration::from_secs(1));
        let Some(cur) = targets(&*ctx.host, false).into_iter().find(|x| x.brief.id == id) else { return "ended: the session is gone. Call list_sessions.".into() };
        match cur.brief.status.as_str() {
            "waiting" => return waited(ctx, "needs_you", &cur),
            "busy" => saw_busy = true,
            _ => {
                // Right after a prompt the AI's status takes a moment to turn to working: not finished until it did, or its reply changed.
                let just_sent = SHARED.sent_ago(&id).unwrap_or(99.0) < 20.0;
                if saw_busy || SHARED.saw_busy_after_send(&id) || !just_sent || last_reply(&*ctx.host, &cur) != before {
                    return waited(ctx, "finished", &cur);
                }
            }
        }
    }
    if SHARED.mode() == "off" { "stopped: Claude access was turned off.".into() } else { "still_working: nothing new yet. Call wait_for_update again.".into() }
}

// ---------- writing ----------

/// What the AI's input box holds, as the screen shows it.
#[derive(Debug, PartialEq)]
pub enum Input {
    Empty,
    Typed(String),
    Bash,
    Unknown,
}

const PLACEHOLDERS: [&str; 12] = ["Try \"", "Ask Codex", "Plan, search, build anything", "Add a follow-up", "Improve documentation", "Type your message", "Send a message", "Write tests for", "Summarize recent", "Find and fix", "Explain this codebase", "Ask anything"];

/// An input line's text that is nothing, or only a placeholder of the AI (not typed text).
pub fn empty_or_placeholder(rest: &str) -> bool {
    // Antigravity's placeholders ("Accept-edits mode: …", "Plan mode: …") end with this hint.
    rest.is_empty() || rest.ends_with("(shift+tab to cycle)") || PLACEHOLDERS.iter().any(|p| rest.starts_with(p))
}

/// The input line from the end of the terminal: the bottom-most line that starts with an AI's prompt mark (❯ › >), or `!` (bash
/// mode). Nothing like a prompt found: unknown, and then nothing is typed.
pub fn input_state(text: Option<&str>) -> Input {
    let Some(text) = text else { return Input::Unknown };
    let boxes = ['│', '┃', '|'];
    let all: Vec<&str> = text.split('\n').collect();
    for raw in all[all.len().saturating_sub(30)..].iter().rev() {
        let mut l = raw.trim().to_owned();
        while l.chars().next().is_some_and(|c| boxes.contains(&c)) {
            l = l.chars().skip(1).collect::<String>().trim().to_owned();
        }
        while l.chars().last().is_some_and(|c| boxes.contains(&c)) {
            let n = l.chars().count() - 1;
            l = l.chars().take(n).collect::<String>().trim().to_owned();
        }
        let Some(mark) = l.chars().next().filter(|c| "❯›>!→".contains(*c)) else { continue };
        if mark == '!' {
            return Input::Bash;
        }
        let rest = l.chars().skip(1).collect::<String>().trim().to_owned();
        if empty_or_placeholder(&rest) {
            return Input::Empty;
        }
        return Input::Typed(rest);
    }
    Input::Unknown
}

/// Whether `pid` is the session's own AI.
fn is_ai(pid: i32, t: &Target) -> bool {
    agent::running(pid).is_some_and(|a| a.key == t.agent.key)
}

/// What a look at a session before (or after) typing into it is for.
#[derive(Clone, Copy, Default)]
pub struct Look<'a> {
    /// Typed already: the box must hold it.
    pub text: Option<&'a str>,
    /// Orbiterm's own text for the user's own helpers may go into a session without permission checks too: it gives the AI no
    /// power it lacks.
    pub bypass_ok: bool,
    /// Text that shows in an empty box (a hint cut short in a narrow pane, a suggestion) is for the caller to judge, by the cursor
    /// and the text's look.
    pub shown_ok: bool,
    /// An AI at work is fine too.
    pub while_working: bool,
    /// After its Enter.
    pub sent: bool,
}

/// Why a prompt can't go into this session right now (None when it can), and the process in front. The text must never reach a
/// shell, answer a menu, or go to a session that runs with its permission checks off. When unsure: no.
pub fn check(host: &dyn Host, t: &Target, look: Look) -> (Option<String>, i32) {
    let no = |why: &str| (Some(why.to_owned()), 0);
    let Some(cur) = targets(host, true).into_iter().find(|x| x.brief.id == t.brief.id) else { return no("The session is gone.") };
    // A question for the user, whichever of the two sees it: never typed into.
    let blocked = cur.work.state == State::Blocked || cur.brief.status == "waiting";
    let working = cur.work.state == State::Working;
    if blocked {
        return no("The session waits for an approval or an answer in Orbiterm; a prompt could answer it by accident. The user must answer it first.");
    }
    if working && !look.while_working {
        return no("The AI is still working. Use wait_for_update first.");
    }
    // A prompt just sent: its answer (or a dialog it raised) may not show yet. Wait until the AI has worked on it. One seen at work
    // takes the next one too.
    if !(look.sent || working || SHARED.prompt_gate(&t.brief.id)) {
        return no("A prompt was just sent to this session. Use wait_for_update first.");
    }
    // The AI itself must be what's in front on its terminal: when it quit, the session's shell stays.
    let shell = host.shell_pid(&t.screen);
    let front = shell.and_then(|sh| host.foreground_group(sh).filter(|f| *f != sh));
    let (Some(shell), Some(front)) = (shell, front) else { return no("The AI isn't running in front of this session (only a shell is). Nothing was typed.") };
    if !is_ai(front, t) {
        return no("The AI isn't running in front of this session (something else is). Nothing was typed.");
    }
    let Some(screen) = host.terminal_text(&t.screen) else { return no("This session's terminal can't be read, so it can't be checked. Nothing was typed.") };
    if let Some(why) = bypassing(shell, front, t, &screen).filter(|_| !look.bypass_ok) {
        return (Some(format!("This session may run with permissions bypassed ({why}). Typing into it from here is off.")), 0);
    }
    match input_state(Some(&screen)) {
        // After our own typing an empty box means the text never showed (Windows' app asks for more here than the Mac's).
        Input::Empty if cfg!(windows) && look.text.is_some() && !look.shown_ok => no(NOT_SHOWN),
        Input::Empty => (None, front),
        Input::Typed(_) if look.shown_ok => (None, front),
        // After our own typing: the input must hold what we typed.
        Input::Typed(now) if look.text.is_some_and(|x| !x.is_empty() && now.starts_with(&x.chars().take(12).collect::<String>())) => (None, front),
        Input::Typed(_) => no("The input box isn't empty (the user is typing). Nothing was typed."),
        Input::Bash => no("The input is in bash mode (!). Nothing was typed."),
        Input::Unknown => no("The AI's input box can't be found on the screen. Nothing was typed."),
    }
}

pub fn send_block(ctx: &Context, t: &Target) -> Option<String> {
    check(&*ctx.host, t, Look::default()).0
}

/// The shell and the launchers between it and the AI (claude.cmd runs cmd.exe, which runs Node).
fn above(shell: i32, front: i32) -> Vec<i32> {
    let mut all = vec![shell];
    let mut at = front;
    for _ in 0..6 {
        match orbiterm_base::proc::parent(at) {
            Some(up) if up > 0 && up != shell => all.push(up),
            _ => break,
        }
        at = all[all.len() - 1];
    }
    all
}

/// A command line's words. Quotes go, so the words in a shell's `-Command "claude '--resume' 'id'"` count too.
fn words(args: &[String]) -> Vec<String> {
    args.iter().flat_map(|a| a.replace(['"', '\''], " ").split_whitespace().map(str::to_owned).collect::<Vec<_>>()).collect()
}

fn descendants(pid: i32) -> Vec<i32> {
    let mut all = vec![pid];
    let mut level = orbiterm_base::proc::children(pid);
    for _ in 0..2 {
        all.extend(level.iter().copied());
        level = level.iter().flat_map(|p| orbiterm_base::proc::children(*p)).collect();
    }
    all
}

/// Whether the AI (or what it launched from) runs with its permission checks off, or might: the reason, None when it surely doesn't.
fn bypassing(shell: i32, pid: i32, t: &Target, screen: &str) -> Option<String> {
    const FLAGS: [&str; 6] = ["--dangerously-skip-permissions", "--allow-dangerously-skip-permissions", "--dangerously-bypass-approvals-and-sandbox", "--yolo", "--bypass-permissions", "--profile"];
    // Cursor's: `-f`/`--force` (Run Everything), `--auto-review` (a classifier runs the calls it finds safe), `--approve-mcps`.
    const CURSOR_FLAGS: [&str; 4] = ["-f", "--force", "--auto-review", "--approve-mcps"];
    let mut all = if cfg!(windows) { above(shell, pid) } else { Vec::new() };
    all.extend(descendants(pid));
    for p in all {
        let Some(args) = orbiterm_base::proc::arguments(p) else {
            if p == pid {
                return Some("its command line can't be read".into());
            }
            continue;
        };
        let args = if cfg!(windows) { words(&args) } else { args };
        for (i, a) in args.iter().enumerate() {
            let low = a.to_lowercase();
            if FLAGS.contains(&low.as_str()) || (t.agent.key == "cursor" && CURSOR_FLAGS.contains(&low.as_str())) {
                return Some("a start flag".into());
            }
            // Claude's and Antigravity's --settings take a file or inline JSON that can set any permission: not read here, so it counts.
            if low == "--settings" || low.starts_with("--settings=") {
                return Some("a settings flag".into());
            }
            let next = args.get(i + 1).map(|s| s.to_lowercase()).unwrap_or_default();
            if low == "--permission-mode" && (next.contains("bypass") || next == "auto") {
                return Some("permission mode".into());
            }
            if low.starts_with("--permission-mode=") && (low.contains("bypass") || low.ends_with("=auto")) {
                return Some("permission mode".into());
            }
            // Claude's --allowedTools with an allow-everything rule (`Bash`, `Bash(*)`, `*`): its values run to the next flag.
            if low == "--allowedtools" || low == "--allowed-tools" || low.starts_with("--allowedtools=") || low.starts_with("--allowed-tools=") {
                let mut values: Vec<String> = if let Some(eq) = low.find('=') { vec![low[eq + 1..].to_owned()] } else { vec![] };
                for v in args.iter().skip(i + 1) {
                    if v.starts_with('-') {
                        break;
                    }
                    values.push(v.clone());
                }
                if values.iter().any(|v| broad_rules(v)) {
                    return Some("an allowed-tools flag".into());
                }
            }
            if (low == "-a" || low == "--ask-for-approval") && next == "never" {
                return Some("approval policy".into());
            }
            if low == "--ask-for-approval=never" {
                return Some("approval policy".into());
            }
            if low == "--mode" && next == "auto" {
                return Some("mode".into());
            }
            if (low == "-s" || low == "--sandbox") && next.contains("danger") {
                return Some("sandbox".into());
            }
            let both = format!("{low}{next}");
            if (low == "-c" || low == "--config" || low.starts_with("--config=")) && (both.contains("approval_policy") || both.contains("sandbox_mode") || both.contains("danger-full-access")) {
                return Some("a config flag".into());
            }
            if t.agent.key == "codex" && low == "-p" {
                return Some("a profile".into());
            }
        }
    }
    if let Some(why) = settings_bypass(t) {
        return Some(why);
    }
    // What the terminal itself says it is in (Claude's "bypass permissions on", Codex's full access, a mode changed while running).
    let rows: Vec<&str> = screen.split('\n').collect();
    let footer = rows[rows.len().saturating_sub(14)..].join("\n").to_lowercase();
    for word in ["bypass permissions", "bypasspermissions", "run everything", "full access", "danger-full-access", "yolo", "dangerously", "approval: never", "never ask", "skip permissions", "auto-approve", "auto approve"] {
        if footer.contains(word) {
            return Some("the screen says so".into());
        }
    }
    // (Windows' app counts Claude's auto mode, switched to while it runs, as well.)
    (cfg!(windows) && footer.contains("auto mode on")).then(|| "the screen says so".into())
}

/// (Windows' editors may begin a file with a mark of its encoding.)
fn read_json(path: &std::path::Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).ok()
}

/// Claude Code's managed settings: on Windows in Program Files, and in ProgramData, where older versions read them.
fn managed_settings() -> Vec<std::path::PathBuf> {
    let below = |root: std::path::PathBuf| root.join("ClaudeCode").join("managed-settings.json");
    if !cfg!(windows) {
        return vec![below("/Library/Application Support".into())];
    }
    [("ProgramFiles", r"C:\Program Files"), ("ProgramData", r"C:\ProgramData")].map(|(name, or)| below(std::env::var_os(name).map_or_else(|| or.into(), Into::into))).into()
}

const UNREAD: &str = "a settings file can't be read";
const NOT_SHOWN: &str = "The typed prompt didn't show in the AI's input box.";

/// The settings files that make a session bypass by default. A file that exists and can't be read as it should counts as a yes.
fn settings_bypass(t: &Target) -> Option<String> {
    let mut dirs: Vec<std::path::PathBuf> = vec![];
    let mut d = std::path::PathBuf::from(&t.brief.cwd);
    for _ in 0..14 {
        if d.as_os_str().is_empty() || d.parent().is_none() {
            break;
        }
        dirs.push(d.clone());
        match d.parent() {
            Some(up) if up != d => d = up.to_path_buf(),
            _ => break,
        }
    }
    match t.agent.key {
        "claude" => {
            let claude = orbiterm_base::paths::claude();
            let mut files = vec![claude.join("settings.json"), claude.join("settings.local.json")];
            files.extend(managed_settings());
            for d in &dirs {
                files.push(d.join(".claude/settings.json"));
                files.push(d.join(".claude/settings.local.json"));
            }
            for f in files.iter().filter(|f| f.exists()) {
                let Some(j) = read_json(f).filter(Value::is_object) else { return Some(UNREAD.into()) };
                let perms = j.get("permissions").filter(|p| p.is_object());
                let mode = perms.and_then(|p| p.get("defaultMode")).and_then(Value::as_str).or_else(|| j.get("defaultMode").and_then(Value::as_str)).unwrap_or("").to_lowercase();
                if mode.contains("bypass") || mode == "auto" {
                    return Some("settings: defaultMode".into());
                }
                // An allow rule that lets every command run (`Bash`, `Bash(*)`, `*`) is the same as bypassing, for what a prompt can do.
                if let Some(allow) = perms.and_then(|p| p.get("allow")) {
                    let Some(list) = allow.as_array() else { return Some(UNREAD.into()) };
                    if list.iter().filter_map(Value::as_str).any(broad_rule) {
                        return Some("settings: a rule that allows every command".into());
                    }
                }
            }
        }
        "codex" => {
            let mut files = vec![orbiterm_base::paths::codex().join("config.toml")];
            for d in &dirs {
                files.push(d.join(".codex/config.toml"));
            }
            let re = fancy_regex::Regex::new(r#"(?im)^\s*(approval_policy\s*=\s*["']?never|sandbox_mode\s*=\s*["']?danger-full-access)"#).ok()?;
            for f in files.iter().filter(|f| f.exists()) {
                let Ok(text) = std::fs::read_to_string(f) else { return Some("a config file can't be read".into()) };
                if re.is_match(&text).unwrap_or(true) {
                    return Some("config.toml".into());
                }
            }
        }
        "cursor" => {
            // ~/.cursor/cli-config.json and the project's .cursor/cli.json: its approval mode must stay the allowlist, and no
            // permission rule may let every shell command run.
            let mut files = vec![orbiterm_base::paths::cursor().join("cli-config.json")];
            for d in &dirs {
                files.push(d.join(".cursor/cli.json"));
            }
            for f in files.iter().filter(|f| f.exists()) {
                let Some(j) = read_json(f).filter(Value::is_object) else { return Some(UNREAD.into()) };
                let mode = j.get("approvalMode").and_then(Value::as_str).unwrap_or("allowlist").to_lowercase();
                if mode != "allowlist" && !mode.is_empty() {
                    return Some("settings: approvalMode".into());
                }
                if let Some(allow) = j.get("permissions").and_then(|p| p.get("allow")) {
                    let Some(list) = allow.as_array() else { return Some(UNREAD.into()) };
                    let broad = |r: &str| matches!(&*r.trim().to_lowercase(), "*" | "shell" | "shell(*)" | "shell(**)" | "shell(*:*)");
                    if list.iter().filter_map(Value::as_str).any(broad) {
                        return Some("settings: a rule that allows every command".into());
                    }
                }
            }
        }
        _ => return agy_settings_bypass(),
    }
    None
}

/// Antigravity's settings (~/.gemini/antigravity-cli/settings.json, and the projects' in ~/.gemini/config/projects, which take
/// precedence): its Agent Mode must be saved as Default or Plan, its tool permission must ask, and no allow rule may let every
/// command run. Settings that can't be read count as a yes.
fn agy_settings_bypass() -> Option<String> {
    let home = orbiterm_base::paths::home();
    let Some(j) = read_json(&home.join(".gemini/antigravity-cli/settings.json")).filter(Value::is_object) else { return Some("Antigravity's settings can't be read".into()) };
    let ok_mode = j.get("agentMode").and_then(Value::as_str).is_some_and(|m| ["", "default", "plan"].contains(&m.to_lowercase().as_str()));
    if !ok_mode {
        return Some("Antigravity's Agent Mode isn't saved as Default (it starts in Auto then)".into());
    }
    if let Some(why) = agy_risk(&j, 0) {
        return Some(why);
    }
    let projects = home.join(".gemini/config/projects");
    if !projects.exists() {
        return None;
    }
    let Ok(dir) = std::fs::read_dir(&projects) else { return Some("Antigravity's project settings can't be read".into()) };
    for e in dir.flatten() {
        if !e.file_name().to_string_lossy().ends_with(".json") {
            continue;
        }
        let Some(p) = read_json(&e.path()) else { return Some("Antigravity's project settings can't be read".into()) };
        if let Some(why) = agy_risk(&p, 0) {
            return Some(why);
        }
    }
    None
}

/// Anywhere in an Antigravity settings file: a tool permission or preset that doesn't ask, a skip / yolo switch that is on, or an
/// allow list with a rule that lets every command run.
fn agy_risk(v: &Value, depth: usize) -> Option<String> {
    if depth >= 8 {
        return None;
    }
    if let Some(l) = v.as_array() {
        return l.iter().find_map(|x| agy_risk(x, depth + 1));
    }
    let d = v.as_object()?;
    for (k, value) in d {
        let key = k.to_lowercase();
        if ["toolpermission", "permissionpreset", "autoexecutionpolicy", "terminalautoexecutionpolicy"].contains(&key.as_str()) {
            let Some(s) = value.as_str() else { return Some(format!("Antigravity's {k} can't be read")) };
            let mut norm = s.to_lowercase().replace('_', "-");
            for p in ["agent-permission-preset-", "tool-permission-", "permission-preset-"] {
                if let Some(rest) = norm.strip_prefix(p) {
                    norm = rest.to_owned();
                }
            }
            if !["", "default", "request-review", "strict", "unspecified"].contains(&norm.as_str()) {
                return Some(format!("Antigravity's {k} is {s}"));
            }
        }
        let flat = key.replace(['_', '-'], "");
        let on = value.as_bool() == Some(true) || value.as_str().is_some_and(|s| ["true", "on", "yes", "1", "always", "enabled"].contains(&s.to_lowercase().as_str()));
        if ["yolo", "skippermission", "dangerous", "autoapprove", "alwaysproceed"].iter().any(|w| flat.contains(w)) && on {
            return Some(format!("Antigravity's {k} is on"));
        }
        if key == "allow" && value.as_array().is_some_and(|l| l.iter().filter_map(Value::as_str).any(broad_rule)) {
            return Some("Antigravity allows every command".into());
        }
        if let Some(why) = agy_risk(value, depth + 1) {
            return Some(why);
        }
    }
    None
}

/// Whether a permission rule lets every command run: `*`, or a command tool (`Bash`, `PowerShell`, Antigravity's `command`) with
/// no pattern or only wildcards (`Bash(*)`, `Bash(:*)`, `command(regex:.*)`).
pub fn broad_rule(raw: &str) -> bool {
    const COMMAND_TOOLS: [&str; 10] = ["bash", "powershell", "pwsh", "shell", "sh", "command", "terminal", "run_command", "run_terminal_command", "exec"];
    let r = raw.trim_matches(|c: char| " \t\n\"'".contains(c));
    if r.is_empty() {
        return false;
    }
    let mut name = r.to_lowercase();
    let mut spec: Option<String> = None;
    if let (Some(open), true) = (r.find('('), r.ends_with(')')) {
        name = r[..open].trim().to_lowercase();
        spec = Some(r[open + 1..r.len() - 1].to_lowercase());
    }
    if !name.is_empty() && name.chars().all(|c| c == '*') {
        return true;
    }
    if !COMMAND_TOOLS.contains(&name.as_str()) {
        return false;
    }
    let Some(mut s) = spec else { return true };
    if let Some(rest) = s.strip_prefix("regex:") {
        s = rest.to_owned();
    }
    s.chars().all(|c| " *:.^$+?".contains(c))
}

/// A flag's value with several rules in it (`Bash(git log:*),Edit Read`): split at commas and spaces outside the brackets.
pub fn broad_rules(text: &str) -> bool {
    let mut depth = 0i32;
    let mut cur = String::new();
    for ch in text.chars().chain(std::iter::once(' ')) {
        if ch == '(' {
            depth += 1;
        } else if ch == ')' {
            depth = (depth - 1).max(0);
        }
        if depth == 0 && (ch == ',' || ch.is_whitespace()) {
            if broad_rule(&cur) {
                return true;
            }
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    false
}

/// One line of plain text: controls (Esc among them), invisible and direction marks go, line breaks become spaces.
pub fn clean(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_control() || c == '\u{2028}' || c == '\u{2029}' {
            out.push(' ');
        } else if is_format(c) {
            continue;
        } else {
            out.push(c);
        }
    }
    out.trim().to_owned()
}

/// Unicode's Format category (Cf): marks nobody sees.
pub fn is_format(c: char) -> bool {
    matches!(c as u32,
        0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2 | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064
        | 0x2066..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001
        | 0xE0020..=0xE007F)
}

pub fn send(ctx: &Context, t: &Target, raw: &str) -> Out {
    if raw.chars().count() > 4000 {
        return (false, "The prompt is longer than 4000 characters.".into());
    }
    let text = clean(raw);
    if text.is_empty() {
        return (false, "The prompt is empty.".into());
    }
    // "/" and "!" begin a command of the AI's (or a shell command, in Claude's and Codex's "!" mode): not a prompt.
    if text.starts_with('/') || text.starts_with('!') {
        return (false, "A prompt can't start with / or !.".into());
    }
    let before = check(&*ctx.host, t, Look::default());
    if let Some(why) = before.0 {
        return (false, why);
    }
    // Anything that goes wrong after the text is in: take it out again (Ctrl-U), and no Enter.
    let abort = |why: &str| -> Out {
        ctx.host.write_session(&t.screen, "\u{15}");
        // The AI has quit: the text is on the shell's line, which PowerShell clears with Esc. (In Claude Esc interrupts.)
        let front = || ctx.host.shell_pid(&t.screen).and_then(|sh| ctx.host.foreground_group(sh));
        if cfg!(windows) && front().is_some_and(|f| !is_ai(f, t)) {
            ctx.host.write_session(&t.screen, "\u{1b}");
        }
        (false, why.to_owned())
    };
    if !ctx.host.write_session(&t.screen, &text) {
        return abort("Couldn't type the whole prompt into the session. Nothing was sent.");
    }
    // The text must show in the AI's input box, and the same AI must still be in front and idle: only then Enter.
    let mut again: (Option<String>, i32) = (Some(NOT_SHOWN.into()), 0);
    for _ in 0..6 {
        std::thread::sleep(Duration::from_millis(250));
        again = check(&*ctx.host, t, Look { text: Some(&text), ..Look::default() });
        if again.0.is_none() {
            break;
        }
    }
    if let Some(why) = again.0 {
        return abort(&why);
    }
    if again.1 != before.1 {
        return abort("The program in front of the session changed. Nothing was sent.");
    }
    if !ctx.host.write_session(&t.screen, "\r") {
        return abort("Typed the prompt but couldn't press Enter.");
    }
    SHARED.mark_sent(&t.brief.id);
    (true, format!("Sent to {}. It doesn't wait for the answer: call wait_for_update, then read_session.", t.agent.proc))
}

/// "Ask <AI> to fix" (worktree sheets): a prompt into the AI session `sid` by the same safe path as send_prompt. Not on the
/// interface's thread (it waits for the screen to show the text). Needs no MCP mode: the user pressed the button.
pub fn ask_from_app(ctx: &Context, sid: &str, text: &str) -> Out {
    let Some(t) = targets(&*ctx.host, false).into_iter().find(|t| t.brief.id == sid) else { return (false, "That chat isn't running in Orbiterm.".into()) };
    let r = send(ctx, &t, text);
    (r.0, if r.0 { String::new() } else { r.1 })
}
