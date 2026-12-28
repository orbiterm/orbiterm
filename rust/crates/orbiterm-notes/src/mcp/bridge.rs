//! The stdio side: run by Claude Desktop, Claude Code, Codex, Antigravity or Cursor as `Orbiterm --mcp-bridge` (Swift's `McpBridge`).
//! It speaks MCP (JSON-RPC lines) on stdin and stdout and forwards each call to the running app over its socket.

use super::Config;
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::io::{BufRead, Read, Write};
use std::sync::Arc;

const NOT_OPEN: &str = "Orbiterm isn't open, or Claude access is turned off. Open Orbiterm and turn it on in Settings > Claude.";
const NO_ANSWER: &str = "Orbiterm didn't answer. It may have just been closed or Claude access turned off.";

/// The app answers on its socket; closed, it says so plainly. Returns (ok, text).
pub fn call(config: &Config, tool: &str, args: &Map<String, Value>, scope: &str) -> (bool, String) {
    let Ok(token) = std::fs::read_to_string(config.token_file()) else { return (false, NOT_OPEN.into()) };
    let request = json!({ "token": token.trim(), "tool": tool, "args": args, "scope": scope }).to_string() + "\n";
    let answer = connect(config).and_then(|mut s| exchange(&mut s, &request).ok_or(NO_ANSWER));
    match answer.map(|line| serde_json::from_slice::<Value>(&line)) {
        Err(why) => (false, why.into()),
        Ok(Ok(v)) if v.is_object() => {
            if v.get("ok").and_then(Value::as_bool) == Some(true) {
                (true, v.get("text").and_then(Value::as_str).unwrap_or("").to_owned())
            } else {
                (false, v.get("error").and_then(Value::as_str).unwrap_or("Orbiterm refused the request.").to_owned())
            }
        }
        Ok(_) => (false, NO_ANSWER.into()),
    }
}

/// The app's end of the line, with a limit for each read and write; else what to tell the AI.
#[cfg(unix)]
fn connect(config: &Config) -> Result<std::os::unix::net::UnixStream, &'static str> {
    let limit = Some(std::time::Duration::from_secs(40));
    let s = std::os::unix::net::UnixStream::connect(config.socket()).map_err(|_| NOT_OPEN)?;
    s.set_read_timeout(limit).and(s.set_write_timeout(limit)).map_err(|_| NO_ANSWER)?;
    Ok(s)
}

#[cfg(windows)]
fn connect(config: &Config) -> Result<super::pipe::Pipe, &'static str> {
    use super::pipe::Opened;
    match config.pipe().and_then(|name| super::pipe::open(&name)) {
        Ok(Opened::Pipe(p)) => Ok(p),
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

fn send(out: &Mutex<std::io::Stdout>, v: Value) {
    let mut line = v.to_string();
    line.push('\n');
    let mut g = out.lock();
    let _ = g.write_all(line.as_bytes());
    let _ = g.flush();
}

/// Speaks MCP on stdin/stdout until the AI closes it. `scope` is "full" or "notes"; `version` is the app's. Returns when stdin ends
/// and every call in flight has answered.
pub fn run(config: Config, scope: &str, version: &str) {
    let scope = if scope == "notes" { "notes" } else { "full" }.to_owned();
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let mut running: Vec<std::thread::JoinHandle<()>> = vec![];
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Some(msg) = serde_json::from_str::<Value>(&line).ok().filter(Value::is_object) else { continue };
        let Some(method) = msg.get("method").and_then(Value::as_str) else { continue };
        let id = msg.get("id").cloned().filter(|i| !i.is_null());
        let result = |id: &Option<Value>, r: Value| {
            if let Some(id) = id {
                send(&out, json!({ "jsonrpc": "2.0", "id": id, "result": r }));
            }
        };
        match method {
            "initialize" => {
                let asked = msg.get("params").and_then(|p| p.get("protocolVersion")).and_then(Value::as_str).unwrap_or("2025-06-18");
                let what = if scope == "notes" { "The user's notes in Orbiterm. " } else { "Orbiterm's AI sessions on this computer. " };
                result(&id, json!({
                    "protocolVersion": asked, "capabilities": { "tools": {} },
                    "serverInfo": { "name": "orbiterm", "title": "Orbiterm", "version": version },
                    "instructions": format!("{what}{}", super::tools::ENVELOPE_NOTE),
                }));
            }
            "ping" => result(&id, json!({})),
            "tools/list" => {
                // The app knows every tool; closed, the built-in ones are all there is.
                let mut tools: Vec<Value> = if scope == "notes" { vec![] } else { super::tools::sessions().iter().map(|t| t.json()).collect() };
                let (ok, text) = call(&config, "__tools", &Map::new(), &scope);
                if ok
                    && let Ok(Value::Array(list)) = serde_json::from_str::<Value>(&text) {
                        tools = list;
                    }
                result(&id, json!({ "tools": tools }));
            }
            "tools/call" => {
                let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
                let name = params.get("name").and_then(Value::as_str).unwrap_or("").to_owned();
                let args = params.get("arguments").and_then(Value::as_object).cloned().unwrap_or_default();
                let (config, scope, out) = (config.clone(), scope.clone(), Arc::clone(&out));
                running.retain(|h| !h.is_finished());
                running.push(std::thread::spawn(move || {
                    let (ok, text) = call(&config, &name, &args, &scope);
                    if let Some(id) = id {
                        send(&out, json!({ "jsonrpc": "2.0", "id": id, "result": { "content": [{ "type": "text", "text": text }], "isError": !ok } }));
                    }
                }));
            }
            _ => {
                if let Some(id) = id {
                    send(&out, json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": "Method not found" } }));
                }
            }
        }
    }
    for h in running {
        let _ = h.join();
    }
}
