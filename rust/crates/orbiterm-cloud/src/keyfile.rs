//! The old message keys on this computer: files in the app's folder that only this user can read, as the device token is.
//! Never the Keychain: macOS lets an app read its own Keychain items without asking only when Apple knows who signed it, and an app signed with a certificate of its own was asked for the Mac's password
//! after every update (KeyFile.swift). On Windows each file is sealed by Windows for this user (DPAPI), as the Electron
//! app seals them (safeStorage).

use orbiterm_base::paths;
#[cfg(windows)]
use orbiterm_base::dpapi;
use std::path::PathBuf;

/// `<data>/Keys`
fn folder() -> PathBuf {
    paths::data().join("Keys")
}

fn path(name: &str) -> PathBuf {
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
