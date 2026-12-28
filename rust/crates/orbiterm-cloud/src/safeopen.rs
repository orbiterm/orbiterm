//! What a link opens when the user didn't see where it leads: a click in a terminal (an OSC 8 link shows any text), a link
//! in a Markdown preview, a link on the dashboard. A web page or a mail opens in its app, a document in its app, a folder in
//! the file manager. An application, a program, a script or a file that starts one is shown in the file manager instead;
//! another app's link (smb://, vscode://) asks first. Ports SafeOpen.swift (the file rules are SwiftTerm's, from Ghostty's).
//! This module only decides: opening and asking belong to the window that has the user in front of it.

use std::path::Path;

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
    let scheme = url.split(':').next().unwrap_or("").to_lowercase();
    ["http", "https", "mailto"].contains(&scheme.as_str())
}

/// A link: a `file:` URL is looked at as a file, a web link opens, any other asks.
pub fn decide_url(url: &str) -> Action {
    if let Some(rest) = url.strip_prefix("file://") {
        let path = rest.strip_prefix("localhost").unwrap_or(rest);
        return decide_file(Path::new(&percent_decode(path)));
    }
    if web(url) { Action::Open } else { Action::Ask }
}

/// A file or a folder: opened in its app, or shown in the file manager when opening it would start something.
pub fn decide_file(path: &Path) -> Action {
    if runs(path) { Action::Reveal } else { Action::Open }
}

/// The extensions that start something by themselves.
pub const STARTS_BY_EXTENSION: &[&str] = &[
    "action", "app", "applescript", "class", "command", "desktop", "fileloc", "inetloc", "jar", "mobileconfig", "mpkg", "pkg", "scpt", "terminal",
    "tool", "url", "webloc", "workflow",
    // Windows starts these too (File Explorer shows them, as the Electron app does since 0.19.1).
    "exe", "bat", "cmd", "com", "msi", "msc", "scr", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "lnk", "pif", "reg", "hta", "cpl",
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

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() && let Ok(h) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
            out.push(h);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
