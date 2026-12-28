//! The stdio side: run by Claude Desktop, Claude Code, Codex, Antigravity or Cursor as `Orbiterm --mcp-bridge` (Swift's `McpBridge`).
//! It speaks MCP (JSON-RPC lines) on stdin and stdout and forwards each call to the running app over its socket.

use super::Config;
use parking_lot::Mutex;
use serde_json::{json, Map, Value};
use std::io::{BufRead, Read, Write};
use std::sync::Arc;
use std::time::Duration;

const NOT_OPEN: &str = "Orbiterm isn't open, or Claude access is turned off. Open Orbiterm and turn it on in Settings > Claude.";

/// The app answers on its socket; closed, it says so plainly. Returns (ok, text).
pub fn call(config: &Config, tool: &str, args: &Map<String, Value>, scope: &str) -> (bool, String) {
    let Ok(token) = std::fs::read_to_string(config.token_file()) else { return (false, NOT_OPEN.into()) };
    let request = json!({ "token": token.trim(), "tool": tool, "args": args, "scope": scope }).to_string() + "\n";
    let line = match exchange(config, &request) {
        Some(l) => l,
        None => return (false, "Orbiterm didn't answer. It may have just been closed or Claude access turned off.".into()),
    };
    match serde_json::from_slice::<Value>(&line) {
        Ok(v) if v.is_object() => {
            if v.get("ok").and_then(Value::as_bool) == Some(true) {
                (true, v.get("text").and_then(Value::as_str).unwrap_or("").to_owned())
            } else {
                (false, v.get("error").and_then(Value::as_str).unwrap_or("Orbiterm refused the request.").to_owned())
            }
        }
        _ => (false, "Orbiterm didn't answer. It may have just been closed or Claude access turned off.".into()),
    }
}

/// One request line out, one answer line back; None when the app isn't there (that is told as `NOT_OPEN` by the caller's text).
fn exchange(config: &Config, request: &str) -> Option<Vec<u8>> {
    let timeout = Some(Duration::from_secs(40));
    #[cfg(unix)]
    let mut stream = {
        let s = std::os::unix::net::UnixStream::connect(config.socket()).ok()?;
        s.set_read_timeout(timeout).ok()?;
        s.set_write_timeout(timeout).ok()?;
        s
    };
    #[cfg(windows)]
    let mut stream = {
        let port: u16 = std::fs::read_to_string(config.port_file()).ok()?.trim().parse().ok()?;
        let s = std::net::TcpStream::connect(("127.0.0.1", port)).ok()?;
        s.set_read_timeout(timeout).ok()?;
        s.set_write_timeout(timeout).ok()?;
        s
    };
    stream.write_all(request.as_bytes()).ok()?;
    let mut out = Vec::new();
    std::io::BufReader::new((&mut stream).take(1 << 20)).read_until(b'\n', &mut out).ok()?;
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
