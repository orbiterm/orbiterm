//! An account's folder on the disk: made, linked to the default one's files, and deleted without following a link.
use super::*;

pub(super) fn make_private_dir(p: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(p)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// A link from `dest` to `src`. Windows: a junction for a folder (no right needed); a file link needs Developer Mode there, else
/// the file is copied.
pub(super) fn link_item(src: &Path, dest: &Path) {
    #[cfg(unix)]
    {
        if let Err(e) = std::os::unix::fs::symlink(src, dest) {
            tracing::warn!("cannot link {}: {e}", dest.display());
        }
    }
    #[cfg(windows)]
    {
        if src.is_dir() {
            use std::os::windows::process::CommandExt;
            // Both paths always in quotes: cmd takes an & in a user's name for the end of the command. (A quote can't be in a path.)
            let mut mklink = std::process::Command::new("cmd");
            mklink.raw_arg(format!("/D /S /C \"mklink /J \"{}\" \"{}\"\"", dest.display(), src.display()));
            mklink.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            program::no_window(&mut mklink);
            if !mklink.status().is_ok_and(|s| s.success()) {
                tracing::warn!("cannot link {}", dest.display());
            }
        } else if std::os::windows::fs::symlink_file(src, dest).is_err() && std::fs::copy(src, dest).is_err() {
            tracing::warn!("cannot link or copy {}", dest.display());
        }
    }
}

/// An account folder Orbiterm made: `~/.claude-accounts/<one name>`, a real folder (not a link), and not the default's folder, the
/// home folder or anything in them by another way.
pub(super) fn own_folder(dir: &str) -> bool {
    let p = Path::new(dir);
    let Ok(rest) = p.strip_prefix(root()) else { return false };
    let mut parts = rest.components();
    let (Some(name), None) = (parts.next(), parts.next()) else { return false };
    if matches!(name.as_os_str().to_str(), None | Some("" | "." | "..")) {
        return false;
    }
    // symlink_metadata doesn't follow a link at the end of the path.
    let Ok(meta) = std::fs::symlink_metadata(p) else { return false };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return false;
    }
    let real = |x: &Path| x.canonicalize().unwrap_or_else(|_| x.to_path_buf());
    let (r, claude, home) = (real(p), real(paths::claude()), real(paths::home()));
    r != home && r != claude && !r.starts_with(&claude) && !claude.starts_with(&r)
}

/// Deletes an account folder: each entry in it is removed without following a link (the shared history, settings, skills... are
/// unlinked, never emptied); then the folder. Checked again right before.
pub(super) fn delete_folder(dir: &str) {
    let _io = IO.lock();
    // An account added again under the same name while the sign-out ran owns the folder now.
    if !own_folder(dir) || ClaudeAccounts::all().iter().any(|a| a.dir.as_deref() == Some(dir)) {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let _ = crate::util::remove_item(&e.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
}

/// Whether the installed app has an account in this folder (true too when its list is there and can't be read).
pub(super) fn in_old_app(dir: &str) -> bool {
    let Some(file) = paths::legacy_data().map(|d| d.join("claude-accounts.json")) else { return false };
    let Some(j) = read_object(&file) else { return true };
    let real = |p: &str| folder_key(&Path::new(p).canonicalize().unwrap_or_else(|_| PathBuf::from(p)).to_string_lossy());
    j.get("accounts").and_then(Value::as_array).into_iter().flatten().filter_map(|a| a.get("dir")?.as_str()).any(|d| !d.is_empty() && real(d) == real(dir))
}
