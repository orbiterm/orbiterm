//! Copying what git doesn't keep (.env files and the like) into a new worktree.
use super::*;

/// What a copy did.
#[derive(Debug, Clone, Default, Serialize)]
pub struct CopyResult {
    pub copied: usize,
    pub warnings: Vec<String>,
}

pub(super) fn inside_real(p: &Path, root: &str) -> bool {
    std::fs::canonicalize(p).map(|r| fsx::standard(r.to_string_lossy().strip_prefix(r"\\?\").unwrap_or(&r.to_string_lossy()))).is_ok_and(|r| r == root || r.starts_with(&format!("{root}/")))
}

/// A plain file copied without ever overwriting.
pub(super) fn copy_file_new(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut src = std::fs::File::open(from)?;
    let mut new = std::fs::OpenOptions::new();
    new.write(true).create_new(true);
    // Nobody else's until it has the permissions of the file it is a copy of: an .env stays private while it's copied.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    let mut dst = new.open(to)?;
    std::io::copy(&mut src, &mut dst)?;
    if let Ok(md) = src.metadata() {
        let _ = std::fs::set_permissions(to, md.permissions());
    }
    Ok(())
}

pub(super) fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let (f, d) = (e.path(), to.join(e.file_name()));
        let ty = e.file_type()?;
        if ty.is_dir() {
            copy_tree(&f, &d)?;
        } else if ty.is_file() {
            copy_file_new(&f, &d)?;
        } else if ty.is_symlink() {
            // A link is copied as the link it is, never followed.
            #[cfg(unix)]
            std::os::unix::fs::symlink(std::fs::read_link(&f)?, &d)?;
        }
    }
    Ok(())
}

/// A whole file or folder at once: a clone on APFS (no room used), else a plain copy.
pub(super) fn copy_entry(from: &Path, to: &Path, is_dir: bool) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        if let (Ok(a), Ok(b)) = (CString::new(from.as_os_str().as_bytes()), CString::new(to.as_os_str().as_bytes())) {
            // SAFETY: both are valid nul-terminated paths; clonefile never overwrites and doesn't follow a link.
            let r = unsafe { libc::clonefile(a.as_ptr(), b.as_ptr(), 0x0001) };
            if r == 0 {
                return Ok(());
            }
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::AlreadyExists || err.kind() == std::io::ErrorKind::PermissionDenied {
                return Err(err);
            }
        }
    }
    if is_dir { copy_tree(from, to) } else { copy_file_new(from, to) }
}

/// Copies `rel` (paths of the folder `src`, a directory's with a trailing "/") into `dst`: a plain file, or a whole
/// directory as one. Never over something that's there already (skipped, with a warning), nothing that isn't a plain file or
/// a directory (a link in the list is skipped), and nothing outside either folder: a path with `..`, or one that goes
/// through a link out of `src`, isn't copied.
pub fn copy(rel: &[String], src: &str, dst: &str) -> CopyResult {
    let mut out = CopyResult::default();
    let (Ok(sr), Ok(dr)) = (std::fs::canonicalize(src), std::fs::canonicalize(dst)) else {
        out.warnings.push(t("wtship.copy.unreadable"));
        return out;
    };
    let clean = |p: &Path| fsx::standard(p.to_string_lossy().strip_prefix(r"\\?\").unwrap_or(&p.to_string_lossy()));
    let (src_real, dst_real) = (clean(&sr), clean(&dr));
    for entry in rel {
        let is_dir_entry = entry.ends_with('/');
        let path = entry.strip_suffix('/').unwrap_or(entry);
        let parts: Vec<&str> = path.split('/').collect();
        let warn = |key: &str| tp(key, &[("entry", entry)]);
        if path.is_empty() || path.starts_with('/') || parts.contains(&"..") || parts.contains(&"") || parts.iter().any(|p| p.eq_ignore_ascii_case(".git")) {
            out.warnings.push(warn("wtship.copy.notPath"));
            continue;
        }
        let (from, to) = (format!("{src}/{path}"), format!("{dst}/{path}"));
        // What's there to copy: a plain file or a directory itself, not a link to one.
        let Ok(md) = std::fs::symlink_metadata(&from) else { continue };
        if !(md.is_file() || md.is_dir()) {
            out.warnings.push(warn("wtship.copy.notFile"));
            continue;
        }
        if md.is_dir() != is_dir_entry && is_dir_entry {
            continue;
        }
        // The way to it mustn't leave the repo through a link.
        let from_parent = fsx::parent(&from);
        if !inside_real(Path::new(&from_parent), &src_real) {
            out.warnings.push(warn("wtship.copy.outsideRepo"));
            continue;
        }
        if std::fs::symlink_metadata(&to).is_ok() {
            out.warnings.push(warn("wtship.copy.exists"));
            continue;
        }
        // Its folders in the worktree, folder by folder, never through a link: one that is a link stops the copy.
        let mut level = dst.to_string();
        let mut blocked = false;
        for part in &parts[..parts.len() - 1] {
            level = format!("{level}/{part}");
            match std::fs::symlink_metadata(&level) {
                Ok(m) => {
                    if !m.is_dir() {
                        blocked = true;
                        break;
                    }
                }
                Err(_) => {
                    if std::fs::create_dir(&level).is_err() {
                        blocked = true;
                        break;
                    }
                }
            }
        }
        if blocked || !inside_real(Path::new(&fsx::parent(&to)), &dst_real) {
            out.warnings.push(warn("wtship.copy.outsideWorktree"));
            continue;
        }
        match copy_entry(Path::new(&from), Path::new(&to), md.is_dir()) {
            Ok(()) => out.copied += 1,
            Err(e) => {
                let denied = e.kind() == std::io::ErrorKind::PermissionDenied;
                out.warnings.push(warn(if denied { "wtship.copy.noPermission" } else { "wtship.copy.failed" }));
            }
        }
    }
    out
}

/// What a new worktree would get from the folder `top` that git doesn't keep: the files that match `.worktreeinclude`
/// (`.env*` when there is none) and that git ignores. Git's own matching both times. A directory comes as one entry,
/// with a "/" at its end.
pub fn copy_list(top: &str) -> (Vec<String>, bool) {
    let include_file = std::fs::symlink_metadata(format!("{top}/.worktreeinclude")).is_ok_and(|m| m.is_file());
    let pattern = if include_file { "--exclude-from=.worktreeinclude" } else { "--exclude=.env*" };
    let Some(listed) = git(top, &["ls-files", "--others", "--ignored", "--directory", "-z", pattern], &Opts::read(20).max(8 << 20)).filter(|r| r.ok()) else { return (vec![], include_file) };
    let found: Vec<String> = listed.out_str().split('\0').filter(|s| !s.is_empty()).map(String::from).collect();
    if found.is_empty() {
        return (vec![], include_file);
    }
    // `check-ignore` is the one command that can't be told to take paths literally: "./" keeps a ":" at the start plain.
    let mut input = vec![];
    for f in &found {
        if f.starts_with(':') {
            input.extend_from_slice(b"./");
        }
        input.extend_from_slice(f.as_bytes());
        input.push(0);
    }
    // Exit 1 is "none of them is ignored".
    let literal = vec![("GIT_LITERAL_PATHSPECS".into(), "0".into())];
    let Some(kept) = git(top, &["check-ignore", "--stdin", "-z"], &Opts::read(20).input(input).env(literal)).filter(|r| r.ok()) else { return (vec![], include_file) };
    let ignored: HashSet<String> = kept.out_str().split('\0').filter(|s| !s.is_empty()).map(|s| s.strip_prefix("./").unwrap_or(s).to_string()).collect();
    // Only plain files and directories (a link isn't copied, so it isn't offered).
    let dirs: Vec<&String> = found.iter().filter(|f| f.ends_with('/') && ignored.contains(*f)).collect();
    let plain = found
        .iter()
        .filter(|entry| {
            if !ignored.contains(*entry) {
                return false;
            }
            // Inside a directory that is listed itself: it comes with the directory.
            if dirs.iter().any(|d| *d != *entry && entry.starts_with(d.as_str())) {
                return false;
            }
            let rel = entry.strip_suffix('/').unwrap_or(entry);
            std::fs::symlink_metadata(format!("{top}/{rel}")).is_ok_and(|m| m.is_file() || m.is_dir())
        })
        .cloned()
        .collect();
    (plain, include_file)
}

/// The files the sheet says it copies: all of them joined as a list when up to three, else the first three and "and N more".
pub fn copy_names(list: &[String]) -> String {
    if list.len() <= 3 {
        let and = if orbiterm_base::i18n::lang() == "tr" { "ve" } else { "and" };
        return match list.len() {
            0 => String::new(),
            1 => list[0].clone(),
            2 => format!("{} {and} {}", list[0], list[1]),
            _ => format!("{}, {and} {}", list[..list.len() - 1].join(", "), list[list.len() - 1]),
        };
    }
    tp("worktree.copy.andMore", &[("names", &list[..3].join(", ")), ("count", &(list.len() - 3).to_string())])
}
