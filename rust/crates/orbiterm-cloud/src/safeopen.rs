//! What a link opens when the user didn't see where it leads: a click in a terminal (an OSC 8 link shows any text), a link
//! in a Markdown preview, a link on the dashboard. A web page or a mail opens in its app, a document in its app, a folder in
//! the file manager. An application, a program, a script or a file that starts one is shown in the file manager instead;
//! another app's link (smb://, vscode://) asks first. Ports SafeOpen.swift (the file rules are SwiftTerm's, from Ghostty's).
//! This module only decides: opening and asking belong to the window that has the user in front of it.

use std::path::{Path, PathBuf};
use url::Url;

/// What to do with a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Open it in its app.
    Open,
    /// Show the file in the file manager: opening it would start something.
    Reveal,
    /// Another app's link: ask which app opens it, and open it only once the user says so.
    Ask,
}

/// Web pages and mail open as they are.
pub fn web(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "mailto"))
}

/// The file a `file:` link names, the name read as the system reads it ("FILE:" and "%2E" too). On the Mac whichever
/// computer it names (`ls --hyperlink` writes this one's name); on Windows only this one: another's would be asked over the
/// network, signing in to it, just for looking.
pub fn file_path(url: &str) -> Option<PathBuf> {
    let u = Url::parse(url).ok().filter(|u| u.scheme() == "file")?;
    if cfg!(windows) {
        return if u.host_str().is_none_or(|h| h.eq_ignore_ascii_case("localhost")) { u.to_file_path().ok() } else { None };
    }
    percent_decode(u.path()).map(PathBuf::from)
}

/// A link: a `file:` URL is looked at as a file, a web link opens, any other asks. Open or show `file_path`'s file then,
/// never the link itself: what was looked at is what opens.
pub fn decide_url(url: &str) -> Action {
    match Url::parse(url) {
        Ok(u) if u.scheme() == "file" => file_path(url).map_or(Action::Reveal, |p| decide_file(&p)),
        _ if web(url) => Action::Open,
        _ => Action::Ask,
    }
}

/// A file or a folder: opened in its app, or shown in the file manager when opening it would start something.
pub fn decide_file(path: &Path) -> Action {
    if runs(path) { Action::Reveal } else { Action::Open }
}

/// The extensions that start something by themselves.
pub const STARTS_BY_EXTENSION: &[&str] = &[
    "action", "app", "applescript", "class", "command", "desktop", "fileloc", "inetloc", "jar", "mobileconfig", "mpkg", "pkg", "scpt", "terminal",
    "tool", "url", "webloc", "workflow",
    // Scripts, whatever starts them (Launch Services' public.script; the Electron app's list has some).
    "bash", "csh", "fish", "ksh", "php", "pl", "py", "pyw", "rb", "scptd", "sh", "tcl", "zsh",
    // What Windows would run (files.js RUNS).
    "exe", "com", "scr", "pif", "msi", "msp", "msix", "appx", "appxbundle", "lnk", "cpl", "hta", "reg", "application", "gadget", "scf", "inf", "sys", "dll",
    "ocx", "appref-ms", "settingcontent-ms", "library-ms", "bat", "cmd", "ps1", "psm1", "psd1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msc", "chm",
];

/// Whether opening the file starts something: an application, a program, a script, or a file the system hands to one by its
/// extension. A link counts as the file it leads to; one that can't be read counts as starting something.
pub fn runs(path: &Path) -> bool {
    let Ok(real) = std::fs::canonicalize(path) else { return true };
    let Ok(meta) = std::fs::metadata(&real) else { return true };
    let ext = real.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    if STARTS_BY_EXTENSION.contains(&ext.as_str()) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // A program that isn't a folder.
        if !meta.is_dir() && meta.permissions().mode() & 0o111 != 0 {
            return true;
        }
        // A script: it starts with a "#!".
        if meta.is_file() {
            use std::io::Read;
            let mut head = [0u8; 2];
            if std::fs::File::open(&real).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == b"#!" {
                return true;
            }
        }
    }
    let _ = meta;
    false
}

/// The path an address names, or None when its %XX are none: what isn't read for sure isn't opened.
fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let digit = |at: usize| char::from(*b.get(at)?).to_digit(16);
            out.push((digit(i + 1)? * 16 + digit(i + 2)?) as u8);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}
