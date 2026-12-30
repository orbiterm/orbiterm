//! What Cursor's hooks tell: a turn, a call, a subagent.
use super::*;

impl State {
    /// One hooks event; `sub` is the subagent whose own file it is from.
    pub(super) fn apply_cursor_event(&mut self, o: &mut OtherAI, j: &Value, sub: Option<&str>) {
        let (Some(e), Some(p)) = (j.get("e").and_then(Value::as_str), j.get("p").filter(|p| p.is_object())) else { return };
        let ts = j.get("t").and_then(Value::as_f64).unwrap_or_else(now_ms);
        let generation = p.get("generation_id").and_then(Value::as_str).unwrap_or("");
        // Its hooks call the model it picks for itself "default": the TUI says Auto.
        if sub.is_none()
            && let Some(m) = p.get("model").and_then(Value::as_str).filter(|m| !m.is_empty() && *m != "unknown") {
                o.t.model = if m == "default" { "auto".into() } else { m.to_owned() };
            }
        if let Some(s) = sub.and_then(|s| o.cursor_subs.get_mut(s)) {
            s.last = s.last.max(ts);
        }
        let turn_key = format!("cursor:{}", if generation.is_empty() { format!("{}:{}", o.conv_id.clone().unwrap_or_default(), ts as i64) } else { generation.to_owned() });
        match e {
            "sessionStart"
                if o.turn_open.is_none() => {
                    o.turn_open = Some(false);
                }
            "beforeSubmitPrompt" => {
                if sub.is_some() {
                    return;
                }
                self.close_cursor_web(o, ts);
                o.turn_open = Some(true);
                o.turn_start = ts;
                o.call = None;
                o.turns += 1;
                let text = p.get("prompt").and_then(Value::as_str).unwrap_or("").trim().to_owned();
                if !text.is_empty() {
                    o.prompt = clips(&text, 200);
                    self.other_text(o, &format!("{turn_key}:in"), "prompt", &text, ts);
                }
            }
            "afterAgentResponse" => {
                if sub.is_none()
                    && let Some(text) = p.get("text").and_then(Value::as_str) {
                        self.other_text(o, &format!("{turn_key}:say:{}", fnv(text)), "say", text, ts);
                    }
            }
            "stop" => {
                if sub.is_some() {
                    return;
                }
                o.turn_open = Some(false);
                o.call = None;
                self.close_cursor_web(o, ts);
                // The turn is over: a subagent still out (its result lost, or interrupted) isn't running any more.
                for s in o.cursor_subs.values_mut().filter(|s| !s.ended && !s.background) {
                    s.ended = true;
                }
                // Its input counts the cache reads and writes too: what's left is new input (the writes are in it already).
                let cached = int(p.get("cache_read_tokens"));
                let i = (int(p.get("input_tokens")) - cached).max(0);
                let out = int(p.get("output_tokens"));
                if i + out + cached > 0 {
                    self.other_tokens(o, &format!("{turn_key}:tok"), ts, i, out, cached);
                }
            }
            "sessionEnd" => {
                o.turn_open = Some(false);
                o.call = None;
                self.close_cursor_web(o, ts);
                for s in o.cursor_subs.values_mut().filter(|s| !s.ended) {
                    s.ended = true;
                }
            }
            "preCompact"
                if sub.is_none() => {
                    o.ctx = int(p.get("context_tokens"));
                    o.ctx_max = int(p.get("context_window_size")) as f64;
                }
            "preToolUse" => {
                if !self.cursor_call_starts(o, p, ts, sub) {
                    return;
                }
            }
            "postToolUse" | "postToolUseFailure" => {
                if !self.cursor_call_ends(o, p, ts, sub, e == "postToolUseFailure") {
                    return;
                }
            }
            _ => {}
        }
        self.state_dirty = true;
    }

    /// A call begins. False: one of Cursor's own, or one without a name.
    fn cursor_call_starts(&mut self, o: &mut OtherAI, p: &Value, ts: f64, sub: Option<&str>) -> bool {
        let Some(id) = p.get("tool_use_id").and_then(Value::as_str).filter(|_| !cursor_internal(p)) else { return false };
        // A payload cut down by the hook script (a big file written) keeps its names at the top, not under tool_input.
        let tool_name = p.get("tool_name").and_then(Value::as_str);
        let server = tool_name.and_then(|n| n.strip_prefix("MCP:")).and_then(|t| o.cursor_mcp_server.get(t)).cloned();
        let input = p.get("tool_input").filter(|i| !i.is_null()).unwrap_or(p);
        let (call, file) = cursor_call(tool_name.unwrap_or("tool"), Some(input), ts, &o.cwd, server.as_deref());
        let key = format!("cursor:{id}");
        let is_new = !o.counted.contains(&id_key(&key));
        if let Some(sub) = sub {
            if let Some(s) = o.cursor_subs.get_mut(sub) {
                s.call = Some((id.to_owned(), call.clone()));
                if is_new {
                    s.tools += 1;
                    if call.c == "web" {
                        s.web += 1;
                    }
                }
            }
        } else {
            o.call = Some((id.to_owned(), call.clone()));
            if call.n == "Task" {
                Self::cursor_task(o, id, p, ts);
            }
        }
        // Its edit tool reads the file first and writes it after, both under ONE call id: one edit, not a read and an edit.
        let old = self.other_calls.get(&id_key(&key)).map(|c| c.0.clone()).filter(|old| old.c == "read" && call.c == "edit");
        if let Some(old) = old {
            self.cursor_read_became_edit(o, &key, &old, &call, file.as_deref(), sub);
        } else {
            if let (Some(f), "read") = (&file, call.c.as_str()) {
                o.cursor_files.insert(key.clone(), f.clone());
            }
            let shell = if call.c == "bash" { shell_files(p, &o.cwd) } else { Vec::new() };
            let files: Vec<String> = file.into_iter().collect();
            self.other_tool(o, &key, &call, &files, || shell, sub);
        }
        true
    }

    /// A Task call is a subagent, running until its result.
    fn cursor_task(o: &mut OtherAI, id: &str, p: &Value, ts: f64) {
        let empty = Value::Null;
        let input = p.get("tool_input").filter(|i| i.is_object()).unwrap_or(&empty);
        let sid = format!("{:08x}", fnv(id) as u32);
        let mut s = o.cursor_subs.get(&sid).cloned().unwrap_or_else(|| CursorSub { id: sid.clone(), ..Default::default() });
        s.call_id = id.to_owned();
        if let Some(t) = input.get("subagent_type").and_then(Value::as_str) {
            s.kind = t.to_owned();
        }
        let first_line = input.get("prompt").and_then(Value::as_str).unwrap_or("").lines().find(|l| !l.is_empty()).unwrap_or("").to_owned();
        s.desc = clips(input.get("description").and_then(Value::as_str).filter(|d| !d.is_empty()).unwrap_or(&first_line), 90);
        if let Some(m) = input.get("model").and_then(Value::as_str).filter(|m| !m.is_empty() && *m != "inherit") {
            s.model = m.to_owned();
        }
        s.background = input.get("run_in_background").and_then(Value::as_bool) == Some(true);
        if s.start == 0.0 {
            s.start = ts;
        }
        s.last = s.last.max(ts);
        o.cursor_subs.insert(sid, s);
    }

    /// A call is over. False: as when it began.
    fn cursor_call_ends(&mut self, o: &mut OtherAI, p: &Value, ts: f64, sub: Option<&str>, failed: bool) -> bool {
        let Some(id) = p.get("tool_use_id").and_then(Value::as_str).filter(|_| !cursor_internal(p)) else { return false };
        let key = format!("cursor:{id}");
        if let Some(sub) = sub {
            if let Some(s) = o.cursor_subs.get_mut(sub) {
                if s.call.as_ref().is_some_and(|c| c.0 == id) {
                    s.call = None;
                }
                if failed && o.counted.contains(&id_key(&key)) && !o.resulted.contains(&id_key(&key)) {
                    s.errors += 1;
                }
            }
        } else {
            if o.call.as_ref().is_some_and(|c| c.0 == id) {
                o.call = None;
            }
            if let Some(sid) = o.cursor_subs.iter().find(|(_, s)| s.call_id == id).map(|(k, _)| k.clone()) {
                if let Some(s) = o.cursor_subs.get_mut(&sid) {
                    task_over(s, p, ts, failed);
                }
            }
        }
        let d = self.other_calls.get(&id_key(&key)).map(|c| (ts - c.0.t).max(0.0));
        self.other_result(o, &key, !failed, ts, d, sub);
        true
    }
}

/// The files a shell call's command changes, from the folder the hook names (or the chat's, `cwd`).
fn shell_files(p: &Value, cwd: &str) -> Vec<String> {
    let input = p.get("tool_input").filter(|i| i.is_object()).unwrap_or(p);
    let dir = ["working_directory", "workdir", "cwd"]
        .iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str).or(p.get(*k).and_then(Value::as_str)).filter(|s| !s.is_empty()))
        .unwrap_or(cwd)
        .to_owned();
    input.get("command").and_then(Value::as_str).map(|command| command_files(command, &dir)).unwrap_or_default()
}

/// The Task is over, and its result names the subagent's conversation.
fn task_over(s: &mut CursorSub, p: &Value, ts: f64, failed: bool) {
    let out = p.get("tool_output").and_then(Value::as_str).and_then(|s| serde_json::from_str::<Value>(s).ok()).filter(Value::is_object);
    if let Some(out) = &out {
        if let Some(agent) = out.get("agentId").and_then(Value::as_str).filter(|a| !a.is_empty()) {
            s.conv = agent.to_owned();
        }
        if out.get("isBackground").and_then(Value::as_bool) == Some(true) {
            s.background = true;
        }
    }
    if !s.background || failed {
        s.ended = true;
    }
    s.last = s.last.max(ts);
    s.call = None;
}
