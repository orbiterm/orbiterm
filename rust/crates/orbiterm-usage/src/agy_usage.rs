//! Antigravity's usage limits, as its CLI reports them (`agy -p /usage --output-format json`: no agent turn, and with
//! `--log-file /dev/null` (NUL on Windows) no log file left behind). Its models come in groups (Gemini, Claude and GPT,
//! Gemini 4 Argon…), each with its own 5-hour and weekly window.

use crate::support::{find_program, parse_iso, run_for_output};
use orbiterm_base::paths;
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

/// `{groups: [{name, models, fiveHour: {pct, resetsAt}, week: {pct, resetsAt}}], at}`, pct used, times in ms; None when
/// the CLI isn't installed or doesn't answer (20 s at most).
pub fn read() -> Option<Value> {
    let args = ["-p", "/usage", "--output-format", "json", "--log-file", if cfg!(windows) { "NUL" } else { "/dev/null" }];
    let mut cmd = if cfg!(windows) {
        // The CLI is a .cmd there, found by the shell as the Electron app finds it.
        let mut c = Command::new("cmd");
        // No quotes inside: they would reach agy as part of the prompt, which is then a turn of the AI and no command.
        c.args(["/d", "/s", "/c", "agy -p /usage --output-format json --log-file NUL"]);
        c
    } else {
        let mut c = Command::new(executable()?);
        c.args(args);
        c
    };
    cmd.env_remove("NO_COLOR");
    let (_, data) = run_for_output(cmd, Duration::from_secs(20))?;
    parse(&String::from_utf8_lossy(&data))
}

/// The CLI's JSON answer as `read` gives it, None when it isn't the answer.
pub fn parse(text: &str) -> Option<Value> {
    let j: Value = serde_json::from_str(text).ok()?;
    let groups = j.get("command")?.get("data")?.get("groups")?.as_array()?;
    let mut list: Vec<Value> = Vec::new();
    for g in groups.iter().filter(|g| g.is_object()) {
        // "Models within this group: Gemini Flash, Gemini Pro"
        let about = g.get("description").and_then(Value::as_str).unwrap_or("");
        let models = about.strip_prefix("Models within this group:").unwrap_or("").trim();
        let mut item = Map::new();
        item.insert("name".into(), json!(g.get("name").and_then(Value::as_str).unwrap_or("")));
        item.insert("models".into(), json!(models));
        for b in g.get("buckets").and_then(Value::as_array).into_iter().flatten() {
            let Some(left) = b.get("remaining_fraction").and_then(Value::as_f64) else { continue };
            let key = match b.get("window").and_then(Value::as_str) {
                Some("5h") => "fiveHour",
                Some("weekly") => "week",
                _ => continue,
            };
            let pct = ((1.0 - left) * 100.0).clamp(0.0, 100.0);
            item.insert(key.into(), json!({"pct": pct, "resetsAt": parse_iso(b.get("reset_time").and_then(Value::as_str))}));
        }
        list.push(Value::Object(item));
    }
    if list.is_empty() {
        return None;
    }
    Some(json!({"groups": list, "at": orbiterm_base::now_ms()}))
}

fn words_of(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// The groups the top bar shows, a column each in the CLI's order: the one the model in use draws on (the group listing it:
/// "Gemini 4 Argon", "Claude Opus"), and any other under half; one nobody uses, at 100%, would only take room. With no
/// model known (or one no group lists), every group used at all. Each has only the windows it has: Argon's is weekly only
/// (Google: "a separate weekly-only Argon quota for Pro"), and Argon's work doesn't move Gemini's 5 hours.
/// `{id, name, group, windows, fiveHour?, week?, at}`, the shape of the other tools' limits.
pub fn pools(usage: &Value, model: &str) -> Vec<Value> {
    let groups: Vec<&Value> = usage.get("groups").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let id = model.to_lowercase();
    let text = |g: &Value, key: &str| g.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
    // A name lists the model when each of its words is in the model's id or name ("Gemini 4 Argon", "Claude Opus").
    let lists = |g: &Value| -> bool {
        let models = text(g, "models");
        std::iter::once(text(g, "name")).chain(models.split(',').map(str::to_owned)).any(|name| {
            let words = words_of(&name);
            !words.is_empty() && words.iter().all(|w| id.contains(w.as_str()))
        })
    };
    // What's left, while its reset hasn't passed (after it, the number says nothing until the CLI reports again).
    let now = orbiterm_base::now_ms();
    let left = |w: Option<&Value>| -> Option<f64> {
        let w = w?;
        let pct = w.get("pct").and_then(Value::as_f64)?;
        let reset = w.get("resetsAt").and_then(Value::as_f64).unwrap_or(0.0);
        if reset > 0.0 && reset <= now { None } else { Some(100.0 - pct) }
    };
    let mine: Vec<&Value> = if id.is_empty() { Vec::new() } else { groups.iter().copied().filter(|g| lists(g)).collect() };
    let mut out = Vec::new();
    for g in groups {
        let windows: Vec<&str> = ["fiveHour", "week"].into_iter().filter(|k| g.get(*k).is_some()).collect();
        let lefts: Vec<f64> = windows.iter().filter_map(|k| left(g.get(*k))).collect();
        let name = text(g, "name");
        let in_use = if mine.is_empty() { lefts.iter().any(|v| *v < 100.0) } else { mine.iter().any(|m| text(m, "name") == name) };
        if !in_use && !lefts.iter().any(|v| *v < 50.0) {
            continue;
        }
        let models = text(g, "models");
        // Its short name: a family's first word ("Gemini Models": gemini), a single model's last ("Gemini 4 Argon": argon).
        let words = words_of(&name);
        let short = if models.is_empty() { words.last() } else { words.first() }.cloned().unwrap_or_else(|| "agy".into());
        let mut pool = Map::new();
        pool.insert("id".into(), json!(format!("agy-{short}")));
        pool.insert("name".into(), json!(format!("agy {short}")));
        pool.insert("group".into(), json!(if models.is_empty() { name.clone() } else { format!("{name}: {models}") }));
        pool.insert("windows".into(), json!(windows));
        pool.insert("at".into(), usage.get("at").cloned().unwrap_or(Value::Null));
        for key in &windows {
            if let Some(w) = g.get(*key) {
                pool.insert((*key).into(), w.clone());
            }
        }
        out.push(Value::Object(pool));
    }
    out
}

fn executable() -> Option<PathBuf> {
    let home = paths::home();
    find_program(&["agy"], &[home.join(".local").join("bin"), PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")])
}
