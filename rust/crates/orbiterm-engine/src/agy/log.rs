//! agy's own log: which conversation, what it asks, when it was born.
use super::*;

/// A glog line's time ("I1111 00:00:39.359043 ...", local, without a year), in ms.
pub(super) fn glog_time(line: &str) -> Option<f64> {
    use chrono::{Datelike, Duration, Local, TimeZone};
    let mut parts = line.split(' ').filter(|p| !p.is_empty());
    let (first, second) = (parts.next()?, parts.next()?);
    if first.chars().count() != 5 {
        return None;
    }
    let month: u32 = first.get(1..3)?.parse().ok()?;
    let day: u32 = first.get(3..5)?.parse().ok()?;
    let hms: Vec<&str> = second.split(':').collect();
    if hms.len() != 3 {
        return None;
    }
    let (h, m): (u32, u32) = (hms[0].parse().ok()?, hms[1].parse().ok()?);
    let sec: f64 = hms[2].parse().ok()?;
    let now = Local::now();
    let at = |year: i32| Local.with_ymd_and_hms(year, month, day, h, m, sec as u32).earliest();
    let mut date = at(now.year())?;
    if date > now + Duration::seconds(86_400) {
        date = at(now.year() - 1)?;
    }
    Some(date.timestamp() as f64 * 1000.0 + (sec % 1.0) * 1000.0)
}

/// A subagent's whole transcript (it's short): when it started and last moved, what it was asked, its last reply's tool
/// calls, and its counts (tools, errors, web, tokens), as Claude's subagents have them; and each call, its result and each
/// reply's tokens, named by `id` (the subagent's conversation), for the day's counts.
pub(super) fn agy_log(reader: &mut LineReader, path: &str, mtime: f64, id: &str) -> AgyLog {
    let mut log = AgyLog { mtime, ..Default::default() };
    let (Ok(mut file), Some((size, _))) = (std::fs::File::open(path), file_stat(path)) else { return log };
    reader.read(&mut file, 0, size, false, |_| false, |line| {
        let Ok(j) = serde_json::from_slice::<Value>(line) else { return };
        let ts = parse_iso(j.get("created_at").and_then(Value::as_str));
        let idx = int(j.get("step_index"));
        let step = j.get("status").and_then(Value::as_str).unwrap_or("");
        if log.first_ts == 0.0 {
            log.first_ts = ts;
        }
        log.last_ts = log.last_ts.max(ts);
        if step == "ERROR" {
            log.errors += 1;
        }
        let kind = j.get("type").and_then(Value::as_str);
        match kind {
            Some("SYSTEM_MESSAGE") if log.prompt.is_empty() => {
                // The session's message to it: what it was asked.
                let text = j.get("content").and_then(Value::as_str).unwrap_or("");
                if let Some(r) = text.find(" content=") {
                    log.prompt = text[r + " content=".len()..].replace("</SYSTEM_MESSAGE>", "").trim().to_owned();
                }
            }
            Some("USER_INPUT") if log.prompt.is_empty() => log.prompt = agy_request(j.get("content")),
            Some("PLANNER_RESPONSE") => {
                let calls: Vec<Value> = j.get("tool_calls").and_then(Value::as_array).cloned().unwrap_or_default();
                log.tools += calls.len() as i64;
                log.web += calls.iter().filter(|c| matches!(agy_tool(c, ts).c.as_str(), "web" | "browser")).count() as i64;
                log.tok_in += int(j.get("input_tokens"));
                log.tok_out += int(j.get("output_tokens"));
                log.tok_cache += int(j.get("cache_read_tokens"));
                log.usage.push(AgyUsageRow {
                    key: format!("agy:{id}:{idx}:tok"),
                    ts,
                    i: int(j.get("input_tokens")),
                    o: int(j.get("output_tokens")),
                    r: int(j.get("cache_read_tokens")),
                });
                for (k, call) in calls.iter().enumerate() {
                    let p = agy_tool(call, ts);
                    log.calls.push(AgyCall { key: format!("agy:{id}:{idx}:{k}"), file: agy_file(call, &p.c), command: agy_command(call, &p.c), p });
                }
                log.plan = (!calls.is_empty()).then_some(AgyPlan { idx, calls, ts });
            }
            Some(k) if k != "USER_INPUT" && k != "SYSTEM_MESSAGE" => {
                // A tool's own step, right after the reply that called it.
                let Some(plan) = &log.plan else { return };
                let n = idx - plan.idx - 1;
                if !["DONE", "ERROR", "CANCELED"].contains(&step) || n < 0 || n as usize >= plan.calls.len() {
                    return;
                }
                let key = format!("agy:{id}:{}:{n}", plan.idx);
                log.results.push(AgyResult { key, ok: step == "DONE", ts, d: agy_duration(j.get("content")) });
            }
            _ => {}
        }
    });
    log
}

/// The log of the CLI `pid`, started at `since` (ms): the newest one whose first lines name that pid.
pub(crate) fn log_of(root: &str, pid: i32, since: f64) -> Option<String> {
    let dir = format!("{root}/log");
    let tag = format!("with pid {pid}");
    let mut names: Vec<String> = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.starts_with("cli-") && n.ends_with(".log")).collect();
    names.sort();
    names.reverse();
    let mut head = vec![0u8; 4096];
    let name = names.into_iter().find(|name| {
        // Windows: one named for a time before the CLI started (cli-20261111_015629.log) is an earlier run's.
        if cfg!(windows) && log_born(name).is_some_and(|b| b < since - 120_000.0) {
            return false;
        }
        let Ok(mut fh) = std::fs::File::open(format!("{dir}/{name}")) else { return false };
        let n = fh.read(&mut head).unwrap_or(0);
        // The line that starts its language server names it: the first one, unless something came before it (`--model` with a
        // model its config doesn't list writes two lines first).
        String::from_utf8_lossy(&head[..n])
            .split('\n')
            .take(12)
            .map(|l| l.trim_end_matches('\r'))
            .any(|l| l.contains("Starting language server process") && (l.ends_with(&tag) || l.contains(&format!("{tag} "))))
    })?;
    Some(format!("{dir}/{name}"))
}

/// The conversation a line of a CLI's log says a prompt went to.
pub(crate) fn sent_to(line: &str) -> Option<String> {
    const SENT: &str = "Sending user message to conversation ";
    Some(line[line.find(SENT)? + SENT.len()..].chars().take_while(|ch| !ch.is_whitespace() && *ch != '(').collect())
}

/// When a CLI log was started, from its name (cli-20261111_015629.log), in ms: Windows tells earlier runs' logs by it.
pub(super) fn log_born(name: &str) -> Option<f64> {
    use chrono::{Local, TimeZone};
    let d = name.strip_prefix("cli-")?;
    let n = |a: usize, b: usize| d.get(a..b)?.parse::<u32>().ok();
    let date = Local.with_ymd_and_hms(d.get(0..4)?.parse().ok()?, n(4, 6)?, n(6, 8)?, n(9, 11)?, n(11, 13)?, n(13, 15)?).earliest()?;
    Some(date.timestamp() as f64 * 1000.0)
}
