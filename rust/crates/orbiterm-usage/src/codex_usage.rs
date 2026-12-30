//! Reads the authenticated account's current Codex limits from `codex app-server`.
//! Rollout files remain useful for per-chat tokens, but they are not the source of truth for account limits.

use orbiterm_base::program::{self, no_window};
use orbiterm_base::paths;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// `{fiveHour, week, at, plan, source: "Codex"}` (each window `{pct, resetsAt, windowMinutes}`, times in ms), or None.
/// Starts a `codex app-server`, asks, and ends it again (20 s at most).
pub fn read() -> Option<Value> {
    let mut cmd = if cfg!(windows) {
        // Codex is a .cmd there, found by the shell as the Electron app finds it.
        let mut c = Command::new("cmd");
        c.args(["/d", "/s", "/c", "codex app-server"]);
        c
    } else {
        let mut c = Command::new(executable()?);
        // No --stdio: stdio is the default, and older Codex (0.104) refuses the flag and exits.
        c.arg("app-server");
        c
    };
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    no_window(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let (tx, rx) = channel::<Value>();
    std::thread::spawn(move || {
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            if let Ok(message) = serde_json::from_str::<Value>(&line)
                && tx.send(message).is_err() {
                    break;
                }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut send = |value: Value| -> bool {
        let mut line = value.to_string();
        line.push('\n');
        // A codex that exits early (an old one without app-server) makes the write fail, nothing more.
        input.write_all(line.as_bytes()).and_then(|()| input.flush()).is_ok()
    };
    let result = (|| {
        if !send(json!({"method": "initialize", "id": 1, "params": {"clientInfo": {"name": "atalay-terminal", "version": "0.17.0"}}})) {
            return None;
        }
        let initialized = response(&rx, 1, deadline)?;
        if initialized.get("error").is_some() || !send(json!({"method": "initialized", "params": {}})) || !send(json!({"method": "account/rateLimits/read", "id": 2})) {
            return None;
        }
        let reply = response(&rx, 2, deadline)?;
        if reply.get("error").is_some() {
            return None;
        }
        normalize(reply.get("result")?)
    })();
    // The closed input is what ends codex itself (behind a shell on Windows, killing only ends the shell).
    drop(input);
    let _ = child.kill();
    let _ = child.wait();
    result
}

/// The reply with this id (other messages are skipped).
fn response(rx: &Receiver<Value>, id: i64, deadline: Instant) -> Option<Value> {
    loop {
        let left = deadline.checked_duration_since(Instant::now())?;
        match rx.recv_timeout(left) {
            Ok(m) if m.get("id").and_then(Value::as_i64) == Some(id) => return Some(m),
            Ok(_) => {}
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return None,
        }
    }
}

fn first<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    keys.iter().find_map(|k| v.get(*k).filter(|x| !x.is_null()))
}

fn normalize(result: &Value) -> Option<Value> {
    // Current app-server calls it rateLimits; accept the snake_case spelling from older builds too.
    let snapshot = first(result, &["rateLimits", "rate_limits"]).filter(|s| s.is_object())?;
    let window = |name: &str| -> Value {
        let Some(w) = snapshot.get(name).filter(|w| w.is_object()) else { return Value::Null };
        let Some(pct) = first(w, &["usedPercent", "used_percent", "used_percentage"]).and_then(Value::as_f64) else { return Value::Null };
        let reset = first(w, &["resetsAt", "resets_at"]).and_then(Value::as_f64).unwrap_or(0.0);
        let minutes = first(w, &["windowDurationMins", "window_duration_mins", "window_minutes"]).and_then(Value::as_f64).unwrap_or(0.0);
        json!({"pct": pct, "resetsAt": if reset > 0.0 && reset < 1e12 { reset * 1000.0 } else { reset }, "windowMinutes": minutes})
    };
    let (primary, secondary) = (window("primary"), window("secondary"));
    if primary.is_null() && secondary.is_null() {
        return None;
    }
    let plan = first(snapshot, &["planType", "plan_type"]).and_then(Value::as_str).unwrap_or("");
    Some(json!({"fiveHour": primary, "week": secondary, "at": orbiterm_base::now_ms(), "plan": plan, "source": "Codex"}))
}

/// The `codex` program: the usual places, then the PATH's.
pub fn executable() -> Option<PathBuf> {
    let home = paths::home();
    let mut usual = vec![home.join(".npm-global").join("bin"), home.join(".local").join("bin")];
    if cfg!(windows) {
        // Where npm puts it: the app may have started before the install, with a PATH that doesn't have it yet.
        usual.extend(std::env::var_os("APPDATA").map(|app| PathBuf::from(app).join("npm")));
    } else {
        usual.splice(..0, ["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    }
    program::find(&["codex"], &usual)
}
