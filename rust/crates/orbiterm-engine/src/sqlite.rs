//! Read-only access to Antigravity's and Codex's SQLite files (RadarEngine.swift's agyOpen and agyRows).

use std::path::Path;

use rusqlite::{Connection, OpenFlags, ToSql};

/// A read-only connection to one of Antigravity's databases: always tries `mode=ro` first so any live WAL is included,
/// falling back to `immutable=1` when the WAL was merged in and removed.
pub fn agy_open(path: &str) -> Option<Connection> {
    if !Path::new(path).exists() {
        return None;
    }
    let encoded: String = path
        .bytes()
        .map(|b| if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect();
    for mode in ["mode=ro", "immutable=1"] {
        let url = format!("file:{encoded}?{mode}");
        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        if let Ok(db) = Connection::open_with_flags(&url, flags) {
            let _ = db.busy_timeout(std::time::Duration::from_millis(200));
            if db.query_row("SELECT 1 FROM sqlite_master LIMIT 1", [], |_| Ok(())).is_ok() || db.execute_batch("SELECT 1 FROM sqlite_master LIMIT 1").is_ok() {
                return Some(db);
            }
        }
    }
    None
}

/// Each row of a query (its columns as text) until `row` says stop. Returns whether it read (a failed prepare says no).
pub fn agy_rows(db: &Connection, sql: &str, args: &[&str], mut row: impl FnMut(&dyn Fn(usize) -> String) -> bool) -> bool {
    let Ok(mut stmt) = db.prepare(sql) else { return false };
    let params: Vec<&dyn ToSql> = args.iter().map(|a| a as &dyn ToSql).collect();
    let Ok(mut rows) = stmt.query(params.as_slice()) else { return false };
    loop {
        match rows.next() {
            Ok(Some(r)) => {
                let col = |i: usize| -> String {
                    use rusqlite::types::ValueRef;
                    match r.get_ref(i) {
                        Ok(ValueRef::Text(t)) => String::from_utf8_lossy(t).into_owned(),
                        Ok(ValueRef::Integer(n)) => n.to_string(),
                        Ok(ValueRef::Real(f)) => f.to_string(),
                        Ok(ValueRef::Blob(b)) => String::from_utf8_lossy(b).into_owned(),
                        _ => String::new(),
                    }
                };
                if !row(&col) {
                    return true;
                }
            }
            Ok(None) => return true,
            Err(_) => return false,
        }
    }
}
