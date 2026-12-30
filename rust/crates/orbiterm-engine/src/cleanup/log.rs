//! The log of everything Cleanup ended or moved to the Trash.
use super::*;

pub(super) fn stamp_us(us: u64) -> String {
    format!("{:.3}", us as f64 / 1e6)
}

pub(super) fn log_path() -> PathBuf {
    #[cfg(windows)]
    {
        let base = dirs_local().unwrap_or_else(|| paths::home().join("AppData").join("Local"));
        base.join("Orbiterm").join("Logs").join("cleanup.log")
    }
    #[cfg(not(windows))]
    {
        paths::home().join("Library").join("Logs").join("Orbiterm").join("cleanup.log")
    }
}

#[cfg(windows)]
pub(super) fn dirs_local() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub(super) static LOG_LOCK: Mutex<()> = Mutex::new(());

/// The cleanup log's file.
pub fn log_file() -> PathBuf {
    log_path()
}

/// One line per action, fields apart by tabs. Never a command line (it can hold a token), an environment or a file's content.
pub fn log(fields: &[String]) {
    let _g = LOG_LOCK.lock();
    let path = log_path();
    if let Some(dir) = path.parent() {
        paths::make_private(dir);
    }
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1 << 20) {
        let old = path.with_extension("log.1");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&path, &old);
    }
    let mut parts = vec![chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z").to_string()];
    parts.extend(fields.iter().filter(|f| !f.is_empty()).map(|f| f.replace(['\t', '\n', '\r'], " ")));
    let line = format!("{}\n", parts.join("\t"));
    if let Err(e) = paths::append_private(&path, line.as_bytes()) {
        tracing::warn!("cannot write {}: {e}", path.display());
    }
}

pub(super) fn logs(fields: &[&str]) {
    log(&fields.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>());
}
