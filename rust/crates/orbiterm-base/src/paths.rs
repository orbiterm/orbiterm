//! The folders Orbiterm reads and writes.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The user's home folder.
pub fn home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from("/")))
}

/// Claude Code's folder: `CLAUDE_CONFIG_DIR` when it is set, else `~/.claude`.
pub fn claude() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| from_env("CLAUDE_CONFIG_DIR").unwrap_or_else(|| home().join(".claude")))
}

/// Codex's folder: `CODEX_HOME` when it is set, else `~/.codex`.
pub fn codex() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| from_env("CODEX_HOME").unwrap_or_else(|| home().join(".codex")))
}

/// Cursor's folder: `CURSOR_CONFIG_DIR` when it is set, else `~/.cursor`.
pub fn cursor() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| from_env("CURSOR_CONFIG_DIR").unwrap_or_else(|| home().join(".cursor")))
}

/// The Antigravity CLI's folder.
pub fn agy() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| home().join(".gemini").join("antigravity-cli"))
}

/// The data folders and tags of the installed app and of a trial beside it.
pub const BUILDS: [(&str, &str); 2] = [("orbiterm", ""), ("orbiterm-rust", "rust")];

/// This build's.
pub const BUILD: (&str, &str) = BUILDS[if option_env!("ORBITERM_RELEASE").is_some() { 0 } else { 1 }];

fn from_env(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The app's own data: never the Swift or the Electron app's folder, whose data is copied from there. A trial beside them has
/// another one than the app that takes their place, so what was tried (on another server) never gets into the real app's.
/// `ORBITERM_DATA_DIR` points it somewhere else.
pub fn data() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = from_env("ORBITERM_DATA_DIR").unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| home().to_path_buf()).join(BUILD.0));
        make_private(&dir);
        dir
    })
}

/// The folder where the Swift app (Mac) or the Electron app (Windows) keeps its data: only read, to bring it over.
pub fn legacy_data() -> Option<PathBuf> {
    let dir = if cfg!(target_os = "macos") {
        dirs::data_dir()?.join("atalay-terminal")
    } else {
        dirs::config_dir()?.join("Atalay's Terminal")
    };
    dir.is_dir().then_some(dir)
}

/// A run for trying things out (`ORBITERM_HIDDEN`): no window comes up, nothing sounds, bounces or takes the screen.
pub fn hidden() -> bool {
    std::env::var_os("ORBITERM_HIDDEN").is_some()
}

/// Such a run with a data folder of its own (`ORBITERM_DATA_DIR`).
pub fn trying() -> bool {
    hidden() && from_env("ORBITERM_DATA_DIR").is_some()
}

/// Makes a folder only this user can open.
pub fn make_private(dir: &Path) {
    if let Err(e) = std::fs::create_dir_all(dir) {
        tracing::warn!("cannot make {}: {e}", dir.display());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
}

/// Appends to a file only the user can read. What couldn't be written whole is taken back (a full disk): a file of fixed-size
/// parts stays readable, and a log has no half line.
pub fn append_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(path)?;
    let was = f.metadata()?.len();
    f.write_all(bytes).inspect_err(|_| {
        let _ = f.set_len(was);
    })
}

/// When a file was last written (ms).
pub fn modified_ms(path: &Path) -> Option<f64> {
    let at = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(at.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64() * 1000.0)
}

/// A file in the place of another. Windows says no while another program (an antivirus, the indexer) looks at either of them, for a
/// moment: tried again.
fn put_in_place(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut tries = if cfg!(windows) { 4 } else { 0 };
    loop {
        match std::fs::rename(from, to) {
            // Access denied, a sharing violation, a lock violation.
            Err(e) if tries > 0 && matches!(e.raw_os_error(), Some(5 | 32 | 33)) => {
                tries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(30));
            }
            done => return done,
        }
    }
}

/// Writes a file only this user can read, whole or not at all.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let seq = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}-{seq}.tmp", std::process::id()));
    let tmp = path.with_file_name(name);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let result = options.open(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    let result = result.and_then(|()| put_in_place(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}
