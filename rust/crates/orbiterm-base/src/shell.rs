//! The user's shell: which it is, what it is started with, and how a word is quoted for it.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::{paths, program};

/// The user's login shell; on Windows PowerShell 7 when it is there, else Windows PowerShell. Asked once: `getpwuid` answers in
/// one buffer for every thread.
pub fn user_shell() -> PathBuf {
    static SHELL: OnceLock<PathBuf> = OnceLock::new();
    SHELL.get_or_init(read_shell).clone()
}

#[cfg(unix)]
fn read_shell() -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    // SAFETY: getpwuid returns a pointer into libc's own buffer (or null), read at once.
    let shell = unsafe {
        let pw = libc::getpwuid(libc::getuid());
        (!pw.is_null() && !(*pw).pw_shell.is_null())
            .then(|| PathBuf::from(std::ffi::OsStr::from_bytes(std::ffi::CStr::from_ptr((*pw).pw_shell).to_bytes())))
    };
    shell.filter(|s| program::runs(s)).unwrap_or_else(|| "/bin/zsh".into())
}

#[cfg(windows)]
fn read_shell() -> PathBuf {
    program::find(&["pwsh.exe"], &[]).unwrap_or_else(|| {
        let root = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
        root.join("System32\\WindowsPowerShell\\v1.0\\powershell.exe")
    })
}

/// The environment of a terminal: the app's, minus anything that would make Claude think it runs inside another terminal or
/// another Claude. `account_dir`: another Claude account's folder; a key that would override its sign-in is left out.
/// `extra`: a folder of the app's own programs, last on the PATH so one of the user's own comes first.
pub fn environment(account_dir: Option<&Path>, extra: Option<&Path>) -> Vec<(String, String)> {
    const DROP: [&str; 18] = [
        "TERM_SESSION_ID", "LC_TERMINAL", "LC_TERMINAL_VERSION", "TERM_PROGRAM_VERSION", "OLDPWD", "NO_COLOR", "LC_ALL",
        "LC_CTYPE", "GIT_PAGER", "GH_PAGER", "ORBITERM_SESSION", "ORBITERM_GIVER", "CLAUDE_PID", "TERM", "TERM_PROGRAM",
        // Herdr's: an AI in a terminal here is none of its terminals.
        "HC_TERMINAL_ID", "HC_TERMINAL_SOCKET", "HC_SCOPE",
    ];
    const PREFIXES: [&str; 5] = ["ITERM_", "CLAUDECODE", "CLAUDE_CODE_", "CODEX_", "WT_"];
    const OVERRIDES: [&str; 3] = ["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CONFIG_DIR"];
    let same = |a: &str, b: &str| if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b };
    let mut env: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .filter(|(k, _)| {
            // On Windows nothing sets these again, as a Mac's login shell does.
            let kept = cfg!(windows) && ["CODEX_HOME", "CLAUDE_CODE_GIT_BASH_PATH"].iter().any(|x| same(k, x));
            let upper = if cfg!(windows) { k.to_ascii_uppercase() } else { k.clone() };
            let dropped = PREFIXES.iter().any(|p| upper.starts_with(p)) || DROP.iter().any(|d| same(k, d));
            let overrides = account_dir.is_some() && OVERRIDES.iter().any(|o| same(k, o));
            kept || !(dropped || overrides)
        })
        .collect();
    let mut set = |key: &str, value: String| {
        env.retain(|(k, _)| !same(k, key));
        env.push((key.to_owned(), value));
    };
    if let Some(dir) = account_dir {
        set("CLAUDE_CONFIG_DIR", dir.to_string_lossy().into_owned());
    }
    // Claude's full-screen renderer keeps the whole conversation scrollable inside Claude; the classic one redraws by
    // clearing the screen, which takes the top of a long conversation out of the scrollback. A user who chose the classic
    // one (/tui default) keeps it.
    if claude_tui().as_deref() != Some("default") {
        set("CLAUDE_CODE_NO_FLICKER", "1".into());
    }
    set("TERM", "xterm-256color".into());
    set("COLORTERM", "truecolor".into());
    set("TERM_PROGRAM", if cfg!(windows) { "Orbiterm" } else { "AtalaysTerminal" }.into());
    if cfg!(unix) {
        if !env.iter().any(|(k, _)| k == "LANG") {
            env.push(("LANG".into(), "en_US.UTF-8".into()));
        }
        if !env.iter().any(|(k, _)| k == "HOME") {
            env.push(("HOME".into(), paths::home().to_string_lossy().into_owned()));
        }
    }
    if let Some(extra) = extra {
        let separator = if cfg!(windows) { ';' } else { ':' };
        match env.iter_mut().find(|(k, _)| same(k, "PATH")) {
            Some((_, path)) => *path = format!("{path}{separator}{}", extra.display()),
            None => env.push(("PATH".into(), format!("/usr/bin:/bin:/usr/sbin:/sbin{separator}{}", extra.display()))),
        }
    }
    env
}

/// The renderer the user picked in Claude Code (`/tui`): "fullscreen", "default" or None.
fn claude_tui() -> Option<String> {
    let bytes = std::fs::read(paths::claude().join("settings.json")).ok()?;
    serde_json::from_slice::<serde_json::Value>(&bytes).ok()?.get("tui")?.as_str().map(str::to_owned)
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
