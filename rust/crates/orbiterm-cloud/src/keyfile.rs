//! The app's own secrets on this computer (the notes' key, the old message keys): files in its folder that only this
//! user can read, as the device token is. Never the Keychain: macOS lets an app read its own Keychain items without asking
//! only when Apple knows who signed it, and an app signed with a certificate of its own was asked for the Mac's password
//! after every update (KeyFile.swift). On Windows each file is sealed by Windows for this user (DPAPI), as the Electron
//! app seals them (safeStorage).

use anyhow::{Context, Result};
use orbiterm_base::paths;
#[cfg(windows)]
use orbiterm_base::dpapi;
use std::path::{Path, PathBuf};

/// `<data>/Keys`
pub fn folder() -> PathBuf {
    paths::data().join("Keys")
}

pub fn path(name: &str) -> PathBuf {
    folder().join(name)
}

/// What the file holds, or None when there is none or Windows can't open it for this user.
pub fn load(name: &str) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path(name)).ok()?;
    #[cfg(windows)]
    {
        dpapi::unprotect(&bytes)
    }
    #[cfg(not(windows))]
    {
        Some(bytes)
    }
}

/// Deleted for good (the old message keys, once nothing is left that they open). True when it was there.
pub fn remove(name: &str) -> bool {
    std::fs::remove_file(path(name)).is_ok()
}

/// Written whole or not at all (a file beside it, moved onto its name), and never readable by anyone else on the way.
/// With `fresh`, only when there's none yet: two copies of the app starting at once keep one key, not two. Ok(false):
/// `fresh` and the file was already there.
pub fn save(name: &str, data: &[u8], fresh: bool) -> Result<bool> {
    let dir = folder();
    paths::make_private(&dir);
    let file = dir.join(name);
    #[cfg(windows)]
    let data = dpapi::protect(data).context("Windows can't protect the key right now")?;
    #[cfg(not(windows))]
    let data = data.to_vec();
    if fresh {
        // link() gives the file its name only while the name is free; rename() takes the old file's place in one step.
        let part = dir.join(format!(".{name}.{}.{}.part", std::process::id(), uuid::Uuid::new_v4().simple()));
        write_new(&part, &data)?;
        let linked = std::fs::hard_link(&part, &file);
        let _ = std::fs::remove_file(&part);
        return match linked {
            Ok(()) => Ok(true),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e).context("cannot keep the key"),
        };
    }
    paths::write_private(&file, &data).context("cannot keep the key")?;
    Ok(true)
}

fn write_new(file: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut f = options.open(file).context("cannot open the key's file")?;
    f.write_all(data)?;
    f.sync_all()?;
    Ok(())
}
