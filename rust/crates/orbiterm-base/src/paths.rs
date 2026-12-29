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

/// The Antigravity CLI's folder.
pub fn agy() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| home().join(".gemini").join("antigravity-cli"))
}

const OWN: &str = if option_env!("ORBITERM_RELEASE").is_some() { "orbiterm" } else { "orbiterm-rust" };

fn from_env(key: &str) -> Option<PathBuf> {
    std::env::var_os(key).filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// The app's own data: never the Swift or the Electron app's folder, whose data is copied from there. A trial beside them has
/// another one than the app that takes their place, so what was tried (on another server) never gets into the real app's.
/// `ORBITERM_DATA_DIR` points it somewhere else.
pub fn data() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = from_env("ORBITERM_DATA_DIR").unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| home().to_path_buf()).join(OWN));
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
    let result = result.and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// `~/x` for a path under the home folder, as the app shows folders.
pub fn tilde(path: &Path) -> String {
    match path.strip_prefix(home()) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".into(),
        Ok(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        Err(_) => path.display().to_string(),
    }
}
