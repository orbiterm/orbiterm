//! Which file names are env files, and where a folder really is.
use super::*;

pub(super) const TEMPLATE_WORDS: [&str; 7] = ["example", "sample", "template", "dist", "tpl", "default", "defaults"];

/// What an env-style file is by its name, None for any other file: `.env`, `.env.<anything>` (.env.local, .env.production
/// ...), `<name>.env`, `.envrc`, and a template of them (`.env.example`, `app.env.sample`). A template word as the last part
/// marks it a template. The app's own copy of one being saved on Windows (`.env.orbiterm-1a2b3c4d`) is none.
pub fn kind_of(name: &str) -> Option<Kind> {
    let n = name.to_lowercase();
    if is_temp_name(&n) {
        return None;
    }
    if n == ".envrc" {
        return Some(Kind::Envrc);
    }
    let last = n.rsplit('.').find(|p| !p.is_empty()).unwrap_or("");
    let templated = TEMPLATE_WORDS.contains(&last);
    if n == ".env" {
        return Some(Kind::Env);
    }
    if n.starts_with(".env.") && n.chars().count() > 5 {
        return Some(if templated { Kind::Template } else { Kind::Env });
    }
    if n.ends_with(".env") && n.chars().count() > 4 {
        return Some(Kind::Env);
    }
    if templated && n.contains(".env.") && !n.starts_with('.') && !n.ends_with('.') {
        return Some(Kind::Template);
    }
    None
}

/// `<name>.orbiterm-<8 hex digits>`: the copy the Windows save makes beside a file.
pub(super) fn is_temp_name(n: &str) -> bool {
    match n.rfind(".orbiterm-") {
        Some(i) => {
            let tail = &n[i + 10..];
            tail.len() == 8 && tail.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        }
        None => false,
    }
}

pub(super) fn home_string() -> String {
    real(&orbiterm_base::paths::home().to_string_lossy())
}

/// The path with every link resolved, as the system does it; the path tidied when it can't be resolved.
pub fn real(p: &str) -> String {
    match std::fs::canonicalize(p) {
        Ok(c) => strip_verbatim(&c.to_string_lossy()),
        Err(_) => tidy(p),
    }
}

/// Windows' `\\?\C:\x` spelling back to `C:\x`.
pub(super) fn strip_verbatim(s: &str) -> String {
    if cfg!(windows) {
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return rest.to_owned();
        }
    }
    s.to_owned()
}

/// `.` and `..` folded away without touching the disk (Foundation's `standardizedFileURL`).
pub(super) fn tidy(p: &str) -> String {
    let path = Path::new(p);
    let abs: PathBuf = if path.is_absolute() { path.to_path_buf() } else { std::env::current_dir().unwrap_or_default().join(path) };
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    out.to_string_lossy().into_owned()
}

pub(super) const SEP: char = std::path::MAIN_SEPARATOR;

/// A resolved path as two of them are compared: on Windows case doesn't matter.
pub(crate) fn fold(p: &str) -> String {
    if cfg!(windows) { p.to_lowercase() } else { p.to_owned() }
}

/// Where a folder lies below another, "/"-separated ("" when it is that folder); None when it lies elsewhere. Both resolved.
pub(crate) fn below(folder: &str, root: &str) -> Option<String> {
    let mut f = Path::new(folder).components();
    for r in Path::new(root).components() {
        let c = f.next()?;
        if fold(&c.as_os_str().to_string_lossy()) != fold(&r.as_os_str().to_string_lossy()) {
            return None;
        }
    }
    Some(f.map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/"))
}

pub(super) fn with_sep(dir: &str) -> String {
    if dir.ends_with(SEP) { dir.to_owned() } else { format!("{dir}{SEP}") }
}

/// The disk's root or the home folder: only its own files are looked at, never a walk of a whole disk or home.
pub(super) fn is_shallow(real_root: &str) -> bool {
    let home = home_string();
    if with_sep(real_root) == with_sep(&home) {
        return true;
    }
    Path::new(real_root).parent().is_none()
}
