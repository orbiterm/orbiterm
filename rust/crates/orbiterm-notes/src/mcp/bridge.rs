//! The stdio side: run by Claude Desktop, Claude Code, Codex, Antigravity or Cursor as `Orbiterm --mcp-bridge [scope]` (Swift's
//! `McpBridge`). It speaks MCP (JSON-RPC lines) on stdin and stdout and forwards each call to the running app over its socket.

use super::Config;
use crate::helpers::{self, codex};
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::sync::Arc;
use std::time::Duration;

const NOT_OPEN: &str = "Orbiterm isn't open, or Claude access is turned off. Open Orbiterm and turn it on in Settings > Claude.";
const NO_ANSWER: &str = "Orbiterm didn't answer. It may have just been closed or Claude access turned off.";

/// Ends a call that waits for its answer.
type HangUp = Box<dyn Fn() + Send>;

/// What the app answered, and whether the caller runs in one of its terminals.
struct Answer {
    ok: bool,
    text: String,
    here: bool,
}

struct Bridge {
    /// This build first, then the other one that may run beside it.
    builds: Vec<Config>,
    scope: &'static str,
    out: Mutex<std::io::Stdout>,
    /// The calls under way, by their request's id: how each is ended (None until it is connected); gone from here: given up.
    running: Mutex<HashMap<String, Option<HangUp>>>,
}

/// The app's end of the line, with a limit for each read and write; else what to tell the AI.
#[cfg(unix)]
fn connect(config: &Config, limit: Duration) -> Result<(std::os::unix::net::UnixStream, HangUp), &'static str> {
    let s = std::os::unix::net::UnixStream::connect(config.socket()).map_err(|_| NOT_OPEN)?;
    s.set_read_timeout(Some(limit)).and(s.set_write_timeout(Some(limit))).map_err(|_| NO_ANSWER)?;
    let other = s.try_clone().map_err(|_| NO_ANSWER)?;
    Ok((s, Box::new(move || _ = other.shutdown(std::net::Shutdown::Both))))
}

#[cfg(windows)]
fn connect(config: &Config, limit: Duration) -> Result<(super::pipe::Pipe, HangUp), &'static str> {
    use super::pipe::Opened;
    match config.pipe().and_then(|name| super::pipe::open(&name)) {
        Ok(Opened::Pipe(mut p)) => {
            p.limit = limit;
            let hang_up = Box::new(p.hang_up().map_err(|_| NO_ANSWER)?);
            Ok((p, hang_up))
        }
        Ok(Opened::Closed) => Err(NOT_OPEN),
        Ok(Opened::NotOurs) => Err("Another program holds Orbiterm's line on this PC, so nothing was sent. Quit Orbiterm and open it again."),
        Err(_) => Err(NO_ANSWER),
    }
}

/// One request line out, one answer line back.
fn exchange(stream: &mut (impl Read + Write), request: &str) -> Option<Vec<u8>> {
    stream.write_all(request.as_bytes()).ok()?;
    let mut out = Vec::new();
    std::io::BufReader::new(stream).read_until(b'\n', &mut out).ok()?;
    if out.last() == Some(&b'\n') {
        out.pop();
    }
    (!out.is_empty()).then_some(out)
}

impl Bridge {
    /// One app answers on its socket; closed, it says so plainly.
    fn ask(&self, app: &Config, key: Option<&str>, tool: &str, args: &Map<String, Value>, thread: Option<&str>) -> Result<Answer, String> {
        let token = std::fs::read_to_string(app.token_file()).map_err(|_| NOT_OPEN)?;
        let request = json!({ "token": token.trim(), "tool": tool, "args": args, "scope": self.scope, "thread": thread }).to_string() + "\n";
        // Longer than the longest wait for a helper (`helpers::agent`).
        let limit = Duration::from_secs(if self.scope == "helpers" { 200 } else { 40 });
        let (mut line, hang_up) = connect(app, limit)?;
        if let Some(key) = key {
            match self.running.lock().get_mut(key) {
                Some(call) => *call = Some(hang_up),
                None => return Err("cancelled".into()),
            }
        }
        let v = exchange(&mut line, &request).and_then(|l| serde_json::from_slice::<Value>(&l).ok()).filter(Value::is_object).ok_or(NO_ANSWER)?;
        let is = |k: &str| v.get(k).and_then(Value::as_bool) == Some(true);
        let text = |k: &str, or: &str| v.get(k).and_then(Value::as_str).unwrap_or(or).to_owned();
        let ok = is("ok");
        Ok(Answer { ok, text: if ok { text("text", "") } else { text("error", "Orbiterm refused the request.") }, here: is("here") })
    }

    /// An AI knows every build's helpers' server and may call any of them: the call goes to the app whose terminal the caller runs in.
    /// Only that one does anything with it; with none, this build's answer.
    fn call(&self, key: Option<&str>, tool: &str, args: &Map<String, Value>, thread: Option<&str>) -> (bool, String) {
        let mut first = None;
        for app in if self.scope == "helpers" { &self.builds[..] } else { &self.builds[..1] } {
            match self.ask(app, key, tool, args, thread) {
                Ok(a) if a.here => return (a.ok, a.text),
                Ok(a) => _ = first.get_or_insert((a.ok, a.text)),
                Err(why) => _ = first.get_or_insert((false, why)),
            }
        }
        first.unwrap_or_else(|| (false, NOT_OPEN.into()))
    }

    fn send(&self, v: Value) {
        let mut line = v.to_string();
        line.push('\n');
        let mut g = self.out.lock();
        let _ = g.write_all(line.as_bytes());
        let _ = g.flush();
    }

    fn result(&self, id: Option<&Value>, r: Value) {
        if let Some(id) = id {
            self.send(json!({ "jsonrpc": "2.0", "id": id, "result": r }));
        }
    }

    fn about(&self, params: Option<&Value>, version: &str) -> Value {
        let asked = params.and_then(|p| p.get("protocolVersion")).and_then(Value::as_str).unwrap_or("2025-06-18");
        let what = match self.scope {
            "notes" => "The user's notes in Orbiterm. ",
            "helpers" => helpers::INSTRUCTIONS,
            _ => "Orbiterm's AI sessions on this computer. ",
        };
        json!({
            "protocolVersion": asked, "capabilities": { "tools": {} },
            "serverInfo": { "name": "orbiterm", "title": "Orbiterm", "version": version },
            "instructions": format!("{what}{}", super::tools::ENVELOPE_NOTE),
        })
    }

    /// The app knows every tool; closed, the built-in ones are all there is.
    fn tools(&self) -> Value {
        let (ok, text) = self.call(None, "__tools", &Map::new(), None);
        let told = Some(text).filter(|_| ok).and_then(|t| serde_json::from_str::<Value>(&t).ok()).filter(Value::is_array);
        told.unwrap_or_else(|| if self.scope == "full" { super::tools::sessions().iter().map(|t| t.json()).collect() } else { json!([]) })
    }

    /// One tool's call, on a thread of its own; one the AI gave up on gets no answer.
    fn run(&self, id: Option<Value>, params: &Value) {
        let key = id.as_ref().map(Value::to_string).unwrap_or_default();
        let name = params.get("name").and_then(Value::as_str).unwrap_or("");
        let args = params.get("arguments").and_then(Value::as_object).cloned().unwrap_or_default();
        let thread = codex::thread(params.get("_meta"));
        let (ok, text) = self.call(Some(&key), name, &args, thread.as_deref());
        if self.running.lock().remove(&key).is_some() {
            self.result(id.as_ref(), json!({ "content": [{ "type": "text", "text": text }], "isError": !ok }));
        }
    }

    fn give_up(&self, params: Option<&Value>) {
        let Some(id) = params.and_then(|p| p.get("requestId")) else { return };
        if let Some(Some(hang_up)) = self.running.lock().remove(&id.to_string()) {
            hang_up();
        }
    }
}

/// Speaks MCP on stdin/stdout until the AI closes it. `scope` is what this server offers, `version` the app's. Returns when stdin ends
/// and every call in flight has answered.
pub fn run(config: Config, scope: Option<&str>, version: &str) {
    let bridge = Arc::new(Bridge { builds: config.builds(), scope: super::scope(scope), out: Mutex::new(std::io::stdout()), running: Mutex::default() });
    let mut threads: Vec<std::thread::JoinHandle<()>> = vec![];
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Some(msg) = serde_json::from_str::<Value>(&line).ok().filter(Value::is_object) else { continue };
        let Some(method) = msg.get("method").and_then(Value::as_str) else { continue };
        let (id, params) = (msg.get("id").cloned().filter(|i| !i.is_null()), msg.get("params"));
        match method {
            "initialize" => bridge.result(id.as_ref(), bridge.about(params, version)),
            "ping" => bridge.result(id.as_ref(), json!({})),
            "tools/list" => bridge.result(id.as_ref(), json!({ "tools": bridge.tools() })),
            "tools/call" => {
                let (b, params) = (bridge.clone(), params.cloned().unwrap_or_default());
                // Here, so that a "cancelled" read right after this finds it.
                bridge.running.lock().insert(id.as_ref().map(Value::to_string).unwrap_or_default(), None);
                threads.retain(|h| !h.is_finished());
                threads.push(std::thread::spawn(move || b.run(id, &params)));
            }
            "notifications/cancelled" => bridge.give_up(params),
            _ => {
                if let Some(id) = id {
                    bridge.send(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } }));
                }
            }
        }
    }
    for h in threads {
        let _ = h.join();
    }
}
