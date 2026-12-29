//! The tools' transcript lines that carry token counts.
use super::*;

/// A Claude reply: counted the first time its id comes; a later line of the same reply (the one just counted) adds
/// what it has more of.
pub(super) fn claude_line(st: &mut State, line: &[u8], mark: &mut Mark, keys: &mut DayKeys) {
    let Some(rec) = reply(line).filter(|r| r.kind.get() == Some("assistant") && r.api_error != Some(true)) else { return };
    let Some(m) = &rec.message else { return };
    let (Some(u), Some(mid)) = (&m.usage, m.id.get()) else { return };
    if m.model.get() == Some("<synthetic>") {
        return;
    }
    let c = Counts {
        i: u.input_tokens.0,
        o: u.output_tokens.0,
        r: u.cache_read_input_tokens.0,
        w: u.cache_creation_input_tokens.0,
        t: u.output_tokens_details.as_ref().map_or(0, |d| d.thinking_tokens.0),
        n: 1,
    };
    let h = fnv(&format!("c:{mid}"));
    if mark.last == Some(h)
        && let (Some(had), Some(key), Some(day)) = (mark.last_c.clone(), mark.last_key.clone(), mark.last_day.clone()) {
            let more = Counts {
                i: (c.i - had.i).max(0),
                o: (c.o - had.o).max(0),
                r: (c.r - had.r).max(0),
                w: (c.w - had.w).max(0),
                t: (c.t - had.t).max(0),
                n: 0,
            };
            if more.is_empty() && more.t <= 0 {
                return;
            }
            st.add(&day, &key, &more);
            mark.last_c = Some(Counts { i: c.i.max(had.i), o: c.o.max(had.o), r: c.r.max(had.r), w: c.w.max(had.w), t: c.t.max(had.t), n: 1 });
            return;
        }
    if st.seen.contains(&h) {
        return;
    }
    let ts = parse_iso(rec.timestamp.get());
    if ts <= 0.0 {
        return;
    }
    st.remember(h);
    let day = keys.key(ts);
    let key = key_name("claude", &model(m.model.get()), rec.turn_effort.get().or(rec.effort.get()));
    st.add(&day, &key, &c);
    mark.last = Some(h);
    mark.last_c = Some(c);
    mark.last_key = Some(key);
    mark.last_day = Some(day);
}

/// Codex: each response's own record where its version writes them; before that, its running total's steps.
pub(super) fn codex_line(st: &mut State, line: &[u8], mark: &mut Mark, path: &Path, keys: &mut DayKeys) {
    let Some(j) = parse(line) else { return };
    let empty = Value::Null;
    let p = j.get("payload").filter(|p| p.is_object()).unwrap_or(&empty);
    let ts = parse_iso(j.get("timestamp").and_then(Value::as_str));
    let mut count = |st: &mut State, mark: &Mark, u: &Value| {
        let cached = int(u.get("cached_input_tokens"));
        let c = Counts {
            i: (int(u.get("input_tokens")) - cached).max(0),
            o: int(u.get("output_tokens")),
            r: cached,
            w: int(u.get("cache_write_input_tokens")),
            t: int(u.get("reasoning_output_tokens")),
            n: 1,
        };
        if ts <= 0.0 || c.is_empty() {
            return;
        }
        st.add(&keys.key(ts), &key_name("codex", &model(mark.model.as_deref()), mark.effort.as_deref()), &c);
    };
    fn s(v: Option<&Value>) -> Option<&str> {
        v.and_then(Value::as_str)
    }
    match (s(j.get("type")), s(p.get("type"))) {
        (Some("session_meta"), _) => {
            if let Some(id) = s(p.get("id")) {
                mark.sid = Some(id.to_owned());
            }
        }
        (Some("turn_context"), _) => {
            if let Some(m) = s(p.get("model")).filter(|m| !m.is_empty()) {
                mark.model = Some(m.to_owned());
            }
            let settings = p.get("collaboration_mode").and_then(|c| c.get("settings"));
            let e = s(p.get("effort")).or_else(|| s(settings.and_then(|x| x.get("reasoning_effort")))).or_else(|| s(p.get("reasoning_effort")));
            if let Some(e) = e {
                mark.effort = Some(e.to_owned());
            }
        }
        (Some("event_msg"), Some("thread_settings_applied")) => {
            let settings = p.get("thread_settings");
            if let Some(m) = s(settings.and_then(|x| x.get("model"))).filter(|m| !m.is_empty()) {
                mark.model = Some(m.to_owned());
            }
            if let Some(e) = s(settings.and_then(|x| x.get("reasoning_effort"))) {
                mark.effort = Some(e.to_owned());
            }
        }
        (Some("token_usage_record"), _) => {
            mark.rec = Some(true);
            let (Some(rid), Some(u)) = (s(p.get("response_id")), p.get("usage").filter(|u| u.is_object())) else { return };
            let h = fnv(&format!("x:{rid}"));
            if st.seen.contains(&h) {
                return;
            }
            st.remember(h);
            count(st, mark, u);
        }
        (Some("event_msg"), Some("token_count")) => {
            // A log that has records counts them instead.
            if mark.rec == Some(true) {
                return;
            }
            let Some(info) = p.get("info").filter(|i| i.is_object()) else { return };
            let Some(last) = info.get("last_token_usage").filter(|l| l.is_object()) else { return };
            let totals = info.get("total_token_usage").and_then(Value::as_object);
            let total = totals.map(|t| {
                let mut names: Vec<&String> = t.keys().collect();
                names.sort();
                names.iter().map(|k| format!("{k}={}", int(t.get(*k)))).collect::<Vec<_>>().join(";")
            });
            if total.is_some() && total == mark.total {
                return;
            }
            mark.total = total;
            let sid = mark.sid.clone().unwrap_or_else(|| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            let stamp = s(j.get("timestamp")).unwrap_or("");
            let all = int(info.get("total_token_usage").and_then(|t| t.get("total_tokens")));
            let h = fnv(&format!("x:{sid}:{stamp}:{all}"));
            if st.seen.contains(&h) {
                return;
            }
            st.remember(h);
            count(st, mark, last);
        }
        _ => {}
    }
}

/// Cursor: a turn's `stop` event, its input (cache writes apart), output and cache reads; once per generation.
pub(super) fn cursor_line(st: &mut State, line: &[u8], keys: &mut DayKeys) {
    let Some(j) = parse(line) else { return };
    if j.get("e").and_then(Value::as_str) != Some("stop") {
        return;
    }
    let (Some(p), Some(at)) = (j.get("p").filter(|p| p.is_object()), j.get("t").and_then(Value::as_f64).filter(|t| *t > 0.0)) else { return };
    // Its input counts the cache reads and writes too (its own price list takes them off): the rest is what was new.
    let cr = int(p.get("cache_read_tokens"));
    let cw = int(p.get("cache_write_tokens"));
    let c = Counts { i: (int(p.get("input_tokens")) - cr - cw).max(0), o: int(p.get("output_tokens")), r: cr, w: cw, t: 0, n: 1 };
    if c.is_empty() {
        return;
    }
    let id = match p.get("generation_id").and_then(Value::as_str).filter(|g| !g.is_empty()) {
        Some(g) => g.to_owned(),
        None => format!("{}:{}", p.get("conversation_id").and_then(Value::as_str).unwrap_or(""), at as i64),
    };
    let h = fnv(&format!("u:{id}"));
    if st.seen.contains(&h) {
        return;
    }
    st.remember(h);
    let m = p.get("model").and_then(Value::as_str);
    let m = if m == Some("default") { Some("auto") } else { m };
    st.add(&keys.key(at), &key_name("cursor", &model(m), None), &c);
}

// What a line that counts has in it: the others aren't parsed.
pub(super) static ASSISTANT: LazyLock<Finder> = LazyLock::new(|| Finder::new(b"\"type\":\"assistant\""));

pub(super) static PLANNER: LazyLock<Finder> = LazyLock::new(|| Finder::new(b"\"PLANNER_RESPONSE\""));

pub(super) static STOP: LazyLock<Finder> = LazyLock::new(|| Finder::new(b"\"e\":\"stop\""));

pub(super) static CODEX_KEYS: LazyLock<regex::bytes::Regex> = LazyLock::new(|| {
    regex::bytes::Regex::new(r#""(?:token_usage_record|token_count|turn_context|thread_settings_applied|session_meta)""#).expect("a fixed pattern")
});

pub(super) static LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:Gemini|Claude|GPT|Gemma)[A-Za-z0-9 .\-]{0,40}\([A-Za-z ]{2,20}\)").expect("a fixed pattern"));
