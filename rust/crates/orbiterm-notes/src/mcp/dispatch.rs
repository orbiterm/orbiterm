//! What a request from the socket does: who is calling, which tool, and the checks before it runs (Swift's `McpTools.run`).

use super::notes_tools::{self, Caller};
use super::server::Asker;
use super::send::{self, Out};
use super::tools::{self, Audience, ToolDef};
use super::{Context, SHARED};
use crate::ai::Mode;
use crate::helpers;
use serde_json::{Map, Value};

fn int(args: &Map<String, Value>, k: &str, default: i64) -> i64 {
    args.get(k).and_then(Value::as_i64).unwrap_or(default)
}

/// Runs one tool for `by`; `scope` is "full", "notes" or "helpers".
pub fn run(ctx: &Context, tool: &str, args: &Map<String, Value>, by: &Asker, scope: &str) -> Out {
    if !SHARED.allow("all", 120) {
        return (false, "Too many requests. Wait a little.".into());
    }
    let mode = SHARED.mode();
    let hub_on = mode != "off";
    if scope == "helpers" {
        return match tool {
            "__tools" if helpers::on() => {
                let defs: Vec<Value> = helpers::tools::definitions().iter().map(ToolDef::json).collect();
                (true, serde_json::to_string(&defs).unwrap_or_else(|_| "[]".into()))
            }
            "__tools" => (true, "[]".into()),
            _ => ctx.helpers.run(tool, args, &helpers::Caller { session: by.session.clone(), connected: by.connected }),
        };
    }
    // Where the caller runs, from its process chain: used to offer the notes' tools and to refuse typing, never to allow anything
    // more (a caller that hides from it only loses the notes' tools).
    let inside_screen = by.session.clone();
    let inside = inside_screen.is_some();
    // A caller registered as notes-only (the AIs inside Orbiterm get `orbiterm-notes`) never reaches the session tools.
    let session_tools = hub_on && scope != "notes";
    match tool {
        "__tools" => {
            let defs = tools::definitions(inside, session_tools, hub_on, &|| crate::ai::mode() != Mode::Off);
            (true, serde_json::to_string(&defs).unwrap_or_else(|_| "[]".into()))
        }
        "list_sessions" | "list_pending" | "read_session" | "wait_for_update" | "send_prompt" => {
            if !session_tools {
                return (false, if hub_on { "This server is notes-only.".into() } else { "Claude access to sessions is turned off in Orbiterm.".into() });
            }
            let id = args.get("id").and_then(Value::as_str);
            let no_session = || (false, "No such session. Call list_sessions.".to_owned());
            match tool {
                "list_sessions" => (true, send::list_sessions(ctx, &mode, inside)),
                "list_pending" => (true, send::list_pending(ctx)),
                "read_session" => match send::find(&*ctx.host, id) {
                    Some(t) => (true, send::read(ctx, &t, int(args, "lines", 40).clamp(1, 120) as usize)),
                    None => no_session(),
                },
                "wait_for_update" => match send::find(&*ctx.host, id) {
                    Some(t) => (true, send::wait(ctx, &t, int(args, "seconds", 25).clamp(1, 25) as u64)),
                    None => no_session(),
                },
                _ => {
                    if mode != "write" {
                        return (false, "Orbiterm is set to 'Watch only'. The user can switch to 'Watch and type' in Orbiterm > Settings > Claude.".into());
                    }
                    // A call from a session inside Orbiterm can't type into any session: nothing writes into itself, or sets two sessions talking.
                    if inside {
                        return (false, "Refused: this request comes from a session inside Orbiterm, and those can't type into sessions.".into());
                    }
                    let Some(t) = send::find(&*ctx.host, id) else { return no_session() };
                    if !SHARED.allow("prompt", 6) {
                        return (false, "Too many prompts: at most 6 a minute.".into());
                    }
                    send::send(ctx, &t, args.get("text").and_then(Value::as_str).unwrap_or(""))
                }
            }
        }
        _ => {
            let Some(t) = tools::find_notes(tool).filter(|_| crate::ai::mode() != Mode::Off) else { return (false, "Unknown tool, or turned off in Orbiterm.".into()) };
            if inside && t.audience == Audience::Outside {
                return (false, "This tool isn't available to sessions inside Orbiterm.".into());
            }
            if !inside && t.audience == Audience::Inside {
                return (false, "This tool is only for sessions inside Orbiterm.".into());
            }
            if scope == "notes" && t.audience == Audience::Outside {
                return (false, "This server is notes-only.".into());
            }
            if !inside && !hub_on {
                return (false, "Claude access is turned off in Orbiterm.".into());
            }
            notes_tools::run(ctx, tool, args, &Caller { peer: by.peer, inside_screen, hub_mode: mode })
        }
    }
}
