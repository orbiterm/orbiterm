//! Small helpers every part of the model shares: how a folder is written and named, and where a program is.

use orbiterm_base::paths;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// What stands between two parts of a path as the list writes it.
const SEP: &str = if cfg!(windows) { "\\" } else { "/" };

fn is_sep(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

/// The same folder however it's written (a trailing slash, `.`, `..`, a doubled slash): Swift's `standardizingPath` and the
/// list's folder key. On Windows in small letters, either slash, a drive's root without one, and `\\server\share` stays a share.
pub fn folder_key(cwd: &str) -> String {
    let win = cfg!(windows);
    let rooted = cwd.starts_with(is_sep);
    let share = win && rooted && cwd[1..].starts_with(is_sep);
    let (drive, rest) = if win && cwd.as_bytes().get(1) == Some(&b':') && cwd.is_char_boundary(2) { cwd.split_at(2) } else { ("", cwd) };
    let mut parts: Vec<&str> = Vec::with_capacity(12);
    for p in rest.split(is_sep) {
        match p {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|l| *l != "..") {
                    parts.pop();
                } else if !rooted && drive.is_empty() {
                    parts.push("..");
                }
            }
            _ => parts.push(p),
        }
    }
    // /private/var, /private/tmp and /private/etc are the system's links to /var, /tmp and /etc.
    if cfg!(target_os = "macos") && parts.first() == Some(&"private") && matches!(parts.get(1), Some(&"var" | &"tmp" | &"etc")) {
        parts.remove(0);
    }
    let mut out = String::with_capacity(cwd.len() + 1);
    if share {
        out.push_str(SEP);
    }
    out.push_str(drive);
    // The root alone stays "/"; any other path has no trailing slash.
    if rooted || (!drive.is_empty() && !parts.is_empty()) {
        out.push_str(SEP);
    }
    for (i, p) in parts.iter().enumerate() {
        if i > 0 {
            out.push_str(SEP);
        }
        out.push_str(p);
    }
    if win { out.to_lowercase() } else { out }
}

/// `~/x` for a path under the home folder (on Windows in any case); not for a folder whose name only starts with the home folder's.
pub fn tildify(p: &str) -> String {
    let home = paths::home().to_string_lossy();
    let home = home.trim_end_matches(is_sep);
    let (Some(head), Some(rest)) = (p.get(..home.len()), p.get(home.len()..)) else { return p.to_owned() };
    let same = if cfg!(windows) { head.eq_ignore_ascii_case(home) } else { head == home };
    if same && !home.is_empty() && (rest.is_empty() || rest.starts_with(is_sep)) { format!("~{rest}") } else { p.to_owned() }
}

/// A text as a search compares it: small letters, and one form for letters that are written in several. Small letters alone don't
/// do for Turkish: "İ" becomes an i and a loose dot, and "I" an i while the user types "ı".
pub fn search_fold(s: &str, out: &mut String) {
    use unicode_normalization::UnicodeNormalization;
    if s.is_ascii() {
        let at = out.len();
        out.push_str(s);
        out[at..].make_ascii_lowercase();
        return;
    }
    out.extend(s.nfc().flat_map(char::to_lowercase).filter(|c| *c != '\u{307}').map(|c| if c == 'ı' { 'i' } else { c }));
}

/// A text of the app's in small letters, by its language's rules: "I" is "ı" in Turkish.
pub fn lower(s: &str) -> String {
    if orbiterm_base::i18n::lang() == "tr" { s.replace('I', "ı").replace('İ', "i").to_lowercase() } else { s.to_lowercase() }
}

/// Whether one of these texts, or one after the other, has `query` in it (`query` folded already). `buf`: kept between calls.
pub fn search_hit(texts: &[&str], query: &str, buf: &mut String) -> bool {
    buf.clear();
    for t in texts {
        search_fold(t, buf);
        buf.push(' ');
    }
    buf.contains(query)
}

/// What the user typed in a search field, as `search_hit` takes it.
pub fn search_query(typed: &str) -> String {
    let mut q = String::new();
    search_fold(typed.trim(), &mut q);
    q
}

/// A path with this computer's own slash (git writes `/` on Windows too).
pub fn native(p: &str) -> std::borrow::Cow<'_, str> {
    if cfg!(windows) && p.contains('/') { p.replace('/', "\\").into() } else { p.into() }
}

fn path_parts(p: &str) -> Vec<&str> {
    p.split(is_sep).filter(|s| !s.is_empty()).collect()
}

/// The last two parts of a folder's path ("repo/sub").
pub fn project_label(cwd: &str) -> String {
    let shown = tildify(cwd);
    let parts = path_parts(&shown);
    parts[parts.len().saturating_sub(2)..].join(SEP)
}

/// Shortest path suffix that tells projects apart: "05_AI" twice becomes "0019_F1Reels/…/05_AI" and
/// "0020_SecondReels/…/05_AI". At least `least` of the path's last parts.
pub fn distinct_labels(cwds: &[String], least: usize) -> HashMap<String, String> {
    let shown: HashMap<&str, String> = cwds.iter().map(|c| (c.as_str(), tildify(c))).collect();
    let parts: HashMap<&str, Vec<&str>> = shown.iter().map(|(c, s)| (*c, path_parts(s))).collect();
    let mut out = HashMap::with_capacity(parts.len());
    let mut pending: Vec<&str> = parts.keys().copied().collect();
    pending.sort_unstable();
    let mut k = least.max(1);
    while !pending.is_empty() {
        let mut seen: HashMap<String, Vec<&str>> = HashMap::new();
        for cwd in &pending {
            let p = &parts[cwd];
            let tail = &p[p.len().saturating_sub(k)..];
            let label = if tail.len() <= 2 { tail.join(SEP) } else { format!("{}{SEP}…{SEP}{}", tail[0], tail[tail.len() - 1]) };
            seen.entry(label).or_default().push(cwd);
        }
        let mut done: HashSet<&str> = HashSet::new();
        for (label, owners) in &seen {
            if owners.len() == 1 || owners.iter().all(|o| parts[o].len() <= k) {
                for o in owners {
                    out.insert((*o).to_owned(), if owners.len() == 1 { label.clone() } else { shown[o].clone() });
                    done.insert(o);
                }
            }
        }
        pending.retain(|c| !done.contains(c));
        k += 1;
    }
    out
}

/// One line of at most `n` characters: whitespace runs become one space, a longer text ends in "…" (Swift `clip`).
pub fn clip(s: &str, n: usize) -> String {
    let t = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n { format!("{}…", t.chars().take(n.saturating_sub(1)).collect::<String>()) } else { t }
}

/// The last part of a path, whichever slash it uses.
pub fn last_part(s: &str) -> String {
    s.split(['/', '\\']).rfind(|p| !p.is_empty()).map_or_else(|| s.to_owned(), str::to_owned)
}

/// Whether anything is at `p`, a link counting too, where it points or not.
pub fn exists(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

pub fn is_dir(p: &str) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_dir())
}

/// When a file was last written (ms).
pub fn modified_ms(p: &Path) -> Option<f64> {
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs_f64() * 1000.0)
}

/// A file of the app's that doesn't read as it should is kept beside itself (`x.json.broken`) before a new one is written: it may be
/// one bad edit away from what the user had. False when it couldn't be moved: then nothing should be written over it.
pub fn keep_aside(path: &Path) -> bool {
    if !exists(path) {
        return true;
    }
    let named = |tail: String| {
        let mut n = path.file_name().unwrap_or_default().to_os_string();
        n.push(tail);
        path.with_file_name(n)
    };
    let mut to = named(".broken".into());
    if exists(&to) {
        to = named(format!(".broken-{}", orbiterm_base::now_ms() as u64));
    }
    let moved = std::fs::rename(path, &to);
    if let Err(e) = &moved {
        tracing::warn!("cannot keep {} aside: {e}", path.display());
    }
    moved.is_ok()
}

/// A JSON object from a file: None when it can't be read or isn't one, an empty one when there is no file.
pub fn read_object(path: &Path) -> Option<serde_json::Map<String, serde_json::Value>> {
    match std::fs::read(path) {
        Ok(b) => match serde_json::from_slice(b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&b)) {
            Ok(serde_json::Value::Object(m)) => Some(m),
            _ => None,
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(serde_json::Map::new()),
        Err(_) => None,
    }
}

/// A file or folder deleted without following a link: a link is unlinked.
pub fn remove_item(p: &Path) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(p)?;
    if meta.file_type().is_symlink() {
        // On Windows a link to a folder goes by remove_dir.
        std::fs::remove_file(p).or_else(|_| std::fs::remove_dir(p))
    } else if meta.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

/// The folders of Windows' PATH a program is looked for in. `%VAR%` is filled in first, as Windows builds the environment; a
/// semicolon inside double quotes doesn't split, and the quotes go. Only folders written out in full on a drive: not the current one,
/// nor a network folder (one that's offline holds the look for tens of seconds, and Windows sends it the user's sign-in).
pub fn windows_path_dirs(path: &str, var: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
    let mut full = String::with_capacity(path.len());
    let mut rest = path;
    while let Some(a) = rest.find('%') {
        full.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        match after.find('%').filter(|b| *b > 0).and_then(|b| Some((var(&after[..b])?, b))) {
            Some((v, b)) => {
                full.push_str(&v);
                rest = &after[b + 1..];
            }
            None => {
                full.push('%');
                rest = after;
            }
        }
    }
    full.push_str(rest);
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for c in full.chars() {
        match (c, parts.last_mut()) {
            ('"', _) => quoted = !quoted,
            (';', _) if !quoted => parts.push(String::new()),
            (c, Some(p)) => p.push(c),
            _ => {}
        }
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for part in parts {
        let dir = part.trim().replace('/', "\\");
        let dir = dir.trim_end_matches('\\');
        let plain = dir.strip_prefix("\\\\?\\").unwrap_or(dir).as_bytes();
        let on_a_drive = plain.len() >= 2 && plain[0].is_ascii_alphabetic() && plain[1] == b':' && (plain.len() == 2 || plain[2] == b'\\');
        let key = dir.to_lowercase();
        if on_a_drive && !seen.contains(&key) {
            seen.push(key);
            dirs.push(PathBuf::from(format!("{dir}\\")));
        }
    }
    dirs
}

/// A program by name: the folders the installers use, then PATH (on Windows with PATHEXT's endings, see `windows_path_dirs`).
pub fn find_program(name: &str, extra: &[PathBuf]) -> Option<PathBuf> {
    #[cfg(unix)]
    let runnable = |p: &Path| {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    #[cfg(not(unix))]
    let runnable = |p: &Path| std::fs::metadata(p).is_ok_and(|m| m.is_file());
    let mut dirs: Vec<PathBuf> = extra.to_vec();
    if let Some(path) = std::env::var_os("PATH").or_else(|| std::env::var_os("Path")) {
        if cfg!(windows) {
            dirs.extend(windows_path_dirs(&path.to_string_lossy(), |v| std::env::var(v).ok()));
        } else {
            dirs.extend(std::env::split_paths(&path));
        }
    }
    let exts: Vec<String> = if cfg!(windows) && Path::new(name).extension().is_none() {
        let pe = std::env::var("PATHEXT").unwrap_or_default();
        let mut v: Vec<String> = pe.split(';').map(|e| e.trim().to_lowercase()).filter(|e| e.len() > 1 && e.starts_with('.')).collect();
        if v.is_empty() {
            v = vec![".com".into(), ".exe".into(), ".bat".into(), ".cmd".into()];
        }
        v
    } else {
        vec![String::new()]
    };
    for dir in dirs {
        // The folder first: a drive that's offline costs one wait, not one per ending.
        if !dir.is_absolute() || (cfg!(windows) && !dir.is_dir()) {
            continue;
        }
        for e in &exts {
            let f = dir.join(format!("{name}{e}"));
            if runnable(&f) {
                return Some(f);
            }
        }
    }
    None
}

/// Runs a program to its end with no input, given up on after `limit`: then it is ended, and what it started with it (a login shell's
/// `claude` would live on otherwise). What it printed when `read`; None when it didn't start. Never waits for a program that was left
/// running with the output still open (a shell's rc file can start one).
pub fn run_bounded(cmd: &mut std::process::Command, limit: std::time::Duration, read: bool) -> Option<Vec<u8>> {
    use std::io::Read;
    use std::process::Stdio;
    use std::sync::{Arc, mpsc};
    use std::time::{Duration, Instant};
    cmd.stdin(Stdio::null()).stdout(if read { Stdio::piped() } else { Stdio::null() }).stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A session of its own: it can be ended as a whole, and an interactive shell doesn't wait for the app's terminal.
        // SAFETY: setsid is async-signal-safe and touches no memory of ours.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    no_window(cmd);
    let mut child = cmd.spawn().ok()?;
    let out = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let (ended, end) = mpsc::channel::<()>();
    if let Some(mut pipe) = child.stdout.take() {
        let out = out.clone();
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = pipe.read(&mut buf)
                && n > 0
            {
                out.lock().extend_from_slice(&buf[..n]);
            }
            let _ = ended.send(());
        });
    } else {
        drop(ended);
    }
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(30)),
            _ => {
                #[cfg(unix)]
                // SAFETY: a plain call; the child is not waited for yet, so the number is still its own.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                #[cfg(windows)]
                {
                    let mut kill = std::process::Command::new("taskkill");
                    kill.args(["/PID", &child.id().to_string(), "/T", "/F"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                    no_window(&mut kill);
                    let _ = kill.status();
                }
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let _ = end.recv_timeout(Duration::from_secs(1));
    let all = std::mem::take(&mut *out.lock());
    Some(all)
}

/// A program of Windows started without a console window of its own. Nothing elsewhere.
pub fn no_window(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// A word for a POSIX shell: single quotes.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// A word for PowerShell: single quotes, and the typographic ones doubled as `'` is.
pub fn ps_quote(s: &str) -> String {
    let mut out = String::from("'");
    for c in s.chars() {
        out.push(c);
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// The quote of this computer's shell.
pub fn quote(s: &str) -> String {
    if cfg!(windows) { ps_quote(s) } else { shell_quote(s) }
}
