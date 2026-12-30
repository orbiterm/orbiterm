//! Other programs: where one is, and how it is run to its end.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

/// The most that is kept of what a program printed.
const MOST: usize = 8 << 20;

/// Whether the file is a program this user may run.
pub fn runs(path: &Path) -> bool {
    let Ok(m) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        m.is_file() && m.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        m.is_file()
    }
}

/// The folders of Windows' PATH a program is looked for in. `%VAR%` is filled in first, as Windows builds the environment; a
/// semicolon inside double quotes doesn't split, and the quotes go. Only folders written out in full on a drive: not the current one,
/// nor a network folder (one that's offline holds the look for tens of seconds, and Windows sends it the user's sign-in).
fn windows_path_dirs(path: &str, var: impl Fn(&str) -> Option<String>) -> Vec<PathBuf> {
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

/// The first of `names` there is: the folders the installers use, then PATH (on Windows with PATHEXT's endings, see `windows_path_dirs`).
pub fn find(names: &[&str], extra: &[PathBuf]) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = extra.to_vec();
    if let Some(path) = std::env::var_os("PATH").or_else(|| std::env::var_os("Path")) {
        if cfg!(windows) {
            dirs.extend(windows_path_dirs(&path.to_string_lossy(), |v| std::env::var(v).ok()));
        } else {
            dirs.extend(std::env::split_paths(&path));
        }
    }
    let files: Vec<String> = names.iter().flat_map(|n| with_endings(n)).collect();
    for dir in dirs {
        // The folder first: a drive that's offline costs one wait, not one per name.
        if !dir.is_absolute() || (cfg!(windows) && !dir.is_dir()) {
            continue;
        }
        if let Some(found) = files.iter().map(|f| dir.join(f)).find(|p| runs(p)) {
            return Some(found);
        }
    }
    None
}

/// What a program of this name can be called on this computer.
fn with_endings(name: &str) -> Vec<String> {
    if !cfg!(windows) || Path::new(name).extension().is_some() {
        return vec![name.to_owned()];
    }
    let set = std::env::var("PATHEXT").unwrap_or_default();
    let mut ends: Vec<String> = set.split(';').map(|e| e.trim().to_lowercase()).filter(|e| e.len() > 1 && e.starts_with('.')).collect();
    if ends.is_empty() {
        ends = [".com", ".exe", ".bat", ".cmd"].map(String::from).into();
    }
    ends.iter().map(|e| format!("{name}{e}")).collect()
}

/// Starts a program that is only opened for the user (Console, Explorer), off the caller's thread. It is waited for: one that nobody
/// waits for stays in the list of processes until the app quits.
pub fn start(mut cmd: Command) {
    std::thread::spawn(move || {
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if let Err(e) = cmd.status() {
            tracing::warn!("cannot start {}: {e}", cmd.get_program().display());
        }
    });
}

/// Runs a program to its end with no input, given up on after `limit`: then it is ended, and what it started with it (a login shell's
/// `claude` would live on otherwise). How it ended (None: its time was up) and what it printed when `read`; None when it didn't
/// start. Never waits for a program that was left running with the output still open (a shell's rc file can start one).
pub fn run(cmd: &mut Command, limit: Duration, read: bool) -> Option<(Option<ExitStatus>, Vec<u8>)> {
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
                let mut out = out.lock();
                // Read to its end all the same: a program with a full pipe never ends.
                let room = MOST.saturating_sub(out.len()).min(n);
                out.extend_from_slice(&buf[..room]);
            }
            let _ = ended.send(());
        });
    } else {
        drop(ended);
    }
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                #[cfg(unix)]
                // SAFETY: a plain call; the child is not waited for yet, so the number is still its own.
                unsafe {
                    libc::kill(-(child.id() as i32), libc::SIGKILL);
                }
                #[cfg(windows)]
                {
                    let mut kill = Command::new("taskkill");
                    kill.args(["/PID", &child.id().to_string(), "/T", "/F"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
                    no_window(&mut kill);
                    let _ = kill.status();
                }
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let _ = end.recv_timeout(Duration::from_secs(1));
    let all = std::mem::take(&mut *out.lock());
    Some((status, all))
}

/// What a short-lived program printed and how it ended, or None when it didn't start or didn't finish within `limit`.
pub fn output(mut cmd: Command, limit: Duration) -> Option<(ExitStatus, Vec<u8>)> {
    let (status, out) = run(&mut cmd, limit, true)?;
    Some((status?, out))
}

/// A program of Windows started without a console window of its own. Nothing elsewhere.
pub fn no_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}
