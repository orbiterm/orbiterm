//! Which conversation in agy's summary database is this process's.
use super::*;

/// One row of conversation_summaries.
#[derive(Clone, Debug)]
pub(super) struct Row {
    pub(super) id: String,
    pub(super) title: String,
    pub(super) status: String,
    pub(super) modified: String,
}

/// A row of conversation_summaries by its id.
pub(super) fn row_by_id(db: &Connection, cid: &str) -> Option<Row> {
    let mut row = None;
    agy_rows(db, "SELECT conversation_id, title, status, workspace_uris, last_modified_time FROM conversation_summaries WHERE conversation_id = ?", &[cid], |col| {
        row = Some(Row { id: col(0), title: col(1), status: col(2), modified: col(4) });
        false
    });
    row
}

/// The best conversation of a folder so far: one that runs beats one that doesn't, then the newer.
pub(super) struct Pick<'a> {
    pub(super) root: &'a str,
    pub(super) since: f64,
    pub(super) continued: bool,
    pub(super) best: Option<(Row, bool, f64)>,
    pub(super) seen: HashSet<String>,
}

impl Pick<'_> {
    /// Its time ("2026-11-04 20:08:07.021044+00:00") or the live mtime of its transcript / WAL (since a background
    /// `agy -p /usage` call can checkpoint and unlink conversation_summaries.db-wal while a TUI session runs).
    pub(super) fn live_time(&self, cid: &str, iso: &str) -> f64 {
        let root = self.root;
        let m = |p: String| file_stat(&p).map_or(0.0, |s| s.1);
        parse_iso(Some(iso)).max(m(format!("{root}/brain/{cid}/.system_generated/logs/transcript.jsonl"))).max(m(format!("{root}/conversations/{cid}.db-wal"))).max(m(format!("{root}/conversations/{cid}.db")))
    }

    pub(super) fn consider(&mut self, row: Row) {
        if !self.seen.insert(row.id.clone()) {
            return;
        }
        let t = self.live_time(&row.id, &row.modified);
        // One nothing has touched since the CLI's start is an earlier run's.
        if !(self.continued || t == 0.0 || t >= self.since) {
            return;
        }
        let run = run_status(&row.status);
        let better = match &self.best {
            Some((_, brun, bt)) => {
                if run != *brun {
                    run
                } else {
                    t > *bt
                }
            }
            None => true,
        };
        if better {
            self.best = Some((row, run, t));
        }
    }
}

/// Antigravity's conversation in `cwd`: the one its CLI says it's in there (cache/last_conversations.json, by folder),
/// else its newest there (a folder as a file:// address, as it writes it). The desktop Antigravity's conversations share
/// the list (app_data_dir "antigravity"): one of those, months old, is no CLI's. Folders compare with their links
/// resolved: the CLI may write the one it was started in, the process has the real one. One nothing has touched since
/// `since` (the CLI's start) is an earlier run's: a CLI starts a new conversation, so it has sent nothing yet, unless it
/// was started with `--conversation <id>` or `-c` / `--continue`.
pub(super) fn agy_conversation(db: &Connection, pid: i32, cwd: &str, root: &str, since: f64, claimed: &HashSet<String>, sticky: Option<&str>) -> Option<Row> {
    let here = folder_key(cwd);
    let args = proc::arguments(pid).unwrap_or_default();
    let mut explicit: Option<String> = sticky.map(str::to_owned);
    let mut continued = false;
    for (i, a) in args.iter().enumerate() {
        if (a == "--conversation" || a == "-r" || a == "--resume") && i + 1 < args.len() {
            explicit = Some(args[i + 1].clone());
        } else if let Some(v) = a.strip_prefix("--conversation=") {
            explicit = Some(v.to_owned());
        } else if a == "-c" || a == "--continue" {
            continued = true;
        }
    }
    if let Some(cid) = explicit.filter(|c| !c.is_empty() && !claimed.contains(c))
        && let Some(row) = row_by_id(db, &cid)
    {
        return Some(row);
    }
    let mut last_ids: HashSet<String> = HashSet::new();
    if let Some(Value::Object(last)) = std::fs::read(format!("{root}/cache/last_conversations.json")).ok().and_then(|d| serde_json::from_slice::<Value>(&d).ok()) {
        for (dir, id) in &last {
            if let Some(id) = id.as_str().filter(|id| folder_key(dir) == here && !claimed.contains(*id)) {
                last_ids.insert(id.to_owned());
            }
        }
    }
    let mut pick = Pick { root, since, continued, best: None, seen: HashSet::new() };
    let cols = "conversation_id, title, status, workspace_uris, last_modified_time";
    // Older CLIs' lists have no app_data_dir.
    for filter in ["nesting_depth = 0 AND IFNULL(app_data_dir, '') != 'antigravity'", "nesting_depth = 0"] {
        let read = agy_rows(db, &format!("SELECT {cols} FROM conversation_summaries WHERE {filter} ORDER BY last_modified_time DESC LIMIT 40"), &[], |col| {
            let cid = col(0);
            if claimed.contains(&cid) {
                return true;
            }
            let uris: Vec<String> = serde_json::from_str(&col(3)).unwrap_or_default();
            if !(last_ids.contains(&cid) || uris.iter().any(|u| file_uri_path(u).is_some_and(|p| folder_key(&p) == here))) {
                return true;
            }
            pick.consider(Row { id: cid, title: col(1), status: col(2), modified: col(4) });
            true
        });
        if read {
            break;
        }
    }
    for id in &last_ids {
        if !pick.seen.contains(id)
            && let Some(row) = row_by_id(db, id)
        {
            pick.consider(row);
        }
    }
    pick.best.map(|b| b.0)
}
