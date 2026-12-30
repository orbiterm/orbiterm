//! agy's steps of a turn: what runs, how long it took, what still waits.
use super::*;

/// What the steps of a conversation's database say.
pub(super) struct Steps {
    pub(super) active: bool,
    pub(super) open: Option<i64>,
    pub(super) waiting: Option<i64>,
    pub(super) canceled: bool,
}

pub(super) static DURATION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Created At:\s*\S+\s+Completed At:\s*\S+").unwrap());

pub(super) static TASK_ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"task-\d+").unwrap());

/// How long an Antigravity tool step took: its result starts "Created At: ...\nCompleted At: ...".
pub(super) fn agy_duration(content: Option<&Value>) -> Option<f64> {
    let s = content?.as_str()?;
    let m = DURATION.find(s)?;
    let words: Vec<&str> = m.as_str().split_whitespace().collect();
    if words.len() != 6 {
        return None;
    }
    let (from, to) = (parse_iso(Some(words[2])), parse_iso(Some(words[5])));
    (from > 0.0 && to >= from).then_some(to - from)
}

/// The tool call a step runs: the reply's calls run in order, a step each, right after it.
pub(super) fn agy_planned(plan: &AgyPlan, step: i64) -> Option<&Value> {
    let k = step - plan.idx - 1;
    if k < 0 { None } else { plan.calls.get(k as usize) }
}

pub(super) fn agy_call(plan: &AgyPlan, step: i64) -> Option<Pending> {
    agy_planned(plan, step).map(|c| agy_tool(c, plan.ts))
}

pub(super) fn run_status(status: &str) -> bool {
    status.ends_with("_RUNNING") || status.ends_with("_BUSY") || status.ends_with("_CANCELING")
}

/// A conversation's steps not over yet, from its own database: whether any step in the current turn is still active
/// (1 pending, 2 running, 8 model generating reply, 9 waiting, 11 queued), the first tool step that runs, and the first
/// WAITING for the user's permission. None: it can't be read.
pub(super) fn agy_steps(root: &str, id: &str, since_step: i64, plan_idx: Option<i64>) -> Option<Steps> {
    let db = agy_open(&format!("{root}/conversations/{id}.db"))?;
    let (mut active, mut open, mut waiting, mut last_status) = (false, None, None, 0i64);
    let min_plan = plan_idx.unwrap_or(since_step);
    let read = agy_rows(&db, &format!("SELECT idx, status FROM steps WHERE idx >= {} ORDER BY idx", since_step.max(0)), &[], |col| {
        let idx: i64 = col(0).parse().unwrap_or(0);
        let st: i64 = col(1).parse().unwrap_or(0);
        last_status = st;
        if [1, 2, 8, 9, 11].contains(&st) {
            active = true;
        }
        if idx > min_plan {
            if [1, 2, 9, 11].contains(&st) && open.is_none() {
                open = Some(idx);
            }
            if st == 9 {
                waiting = Some(idx);
            } else if st == 2 || st == 3 || st == 8 {
                waiting = None;
            }
        }
        true
    });
    read.then_some(Steps { active, open, waiting, canceled: !active && last_status == 6 })
}

/// What an Antigravity conversation goes on with by itself once its turn is over, from its steps not over yet: a
/// `schedule` timer until it fires (its task's start plus the call's DurationSeconds), a background task while it's at
/// work (its output, tasks/task-<step>.log, written, or a command it started using the CPU, `cpu_at`, in the last minute,
/// or started less than a minute ago). A server it leaves running isn't work once it listens on a port (its processes:
/// Antigravity's own that started with the task), and a watcher goes quiet once it's up: the user's turn then. Any other
/// step still open (pending, being written, waiting, queued) counts while the conversation wrote in the last half hour.
pub(super) fn agy_pending_work(root: &str, id: &str, pid: i32, now: f64, cpu_at: f64) -> bool {
    let Some(db) = agy_open(&format!("{root}/conversations/{id}.db")) else { return false };
    let dir = format!("{root}/brain/{id}/.system_generated");
    let wrote = file_stat(&format!("{dir}/logs/transcript.jsonl")).map_or(0.0, |s| s.1);
    let key = "CAST('\"DurationSeconds\":' AS BLOB)";
    let sql = format!(
        "SELECT idx, status, instr(metadata, CAST('schedule' AS BLOB)) > 0 AND instr(metadata, {key}) > 0, \
         CAST(substr(metadata, instr(metadata, {key}) + 18, 12) AS TEXT) FROM steps WHERE status IN (1, 2, 8, 9, 11)"
    );
    let mut pending = false;
    agy_rows(&db, &sql, &[], |col| {
        if col(1) != "2" {
            pending = now - wrote < 30.0 * MIN;
            return !pending;
        }
        let log = format!("{dir}/tasks/task-{}.log", col(0));
        let created = std::fs::metadata(&log).ok().and_then(|m| m.created().ok()).and_then(|c| c.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64() * 1000.0);
        let start = created.unwrap_or(wrote);
        let seconds: Option<f64> = col(3).chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok();
        if let (true, Some(seconds)) = (col(2) == "1", seconds) {
            pending = now < start + seconds * 1000.0 + 60_000.0;
        } else if created.is_some() && proc::started_around(start, pid).into_iter().any(proc::listens) {
            pending = false;
        } else {
            pending = now - start < 60_000.0 || now - file_stat(&log).map_or(0.0, |s| s.1) < 60_000.0 || now - cpu_at < 60_000.0;
        }
        !pending
    });
    pending
}
