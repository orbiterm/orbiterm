//! The one-click connection: the launcher files the AIs run, Claude Desktop's config, Claude Code's `mcp add`, and the Claude
//! Desktop extension (Swift's `McpConnect`). The launchers start this app as the stdio bridge, wherever the app is now.

use super::Config;
use crate::ai::Tool;
use crate::servers;
use orbiterm_base::prefs;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The app's path as the launcher file writes it.
fn quote(s: &str) -> String {
    if !cfg!(windows) {
        return format!("'{}'", s.replace('\'', "'\\''"));
    }
    // cmd.exe reads the file in the PC's old code page: a user name with letters outside ASCII comes from the environment instead.
    for name in ["LOCALAPPDATA", "USERPROFILE"] {
        if let Some(rest) = std::env::var(name).ok().filter(|d| !d.is_empty()).and_then(|d| s.strip_prefix(&d).filter(|r| r.starts_with('\\')).map(str::to_owned)) {
            return format!("\"%{name}%{}\"", rest.replace('%', "%%"));
        }
    }
    format!("\"{}\"", s.replace('%', "%%"))
}

fn ext() -> &'static str {
    if cfg!(windows) { ".cmd" } else { "" }
}

/// `<app data>/bin/orbiterm-mcp[-tag]`.
pub fn launcher(c: &Config) -> PathBuf {
    let suffix = if c.tag.is_empty() { String::new() } else { format!("-{}", c.tag) };
    orbiterm_base::paths::data().join("bin").join(format!("orbiterm-mcp{suffix}{}", ext()))
}

/// The notes-only launcher, for the AIs inside Orbiterm: the same bridge, which then offers no session tool.
pub fn notes_launcher(c: &Config) -> PathBuf {
    launcher_for(c, "notes")
}

/// The one through which they give one another work: only the helpers' tools.
pub fn helpers_launcher(c: &Config) -> PathBuf {
    launcher_for(c, "helpers")
}

fn launcher_for(c: &Config, scope: &str) -> PathBuf {
    let l = launcher(c);
    let stem = l.file_stem().and_then(|s| s.to_str()).unwrap_or("orbiterm-mcp").to_owned();
    l.with_file_name(format!("{stem}-{scope}{}", ext()))
}

/// Claude Desktop's settings, where it is installed. On Windows the Store's (also WinGet's and the new setup's) reads its own copy
/// in its package's folder, and a change to the other has no effect there: each that is there.
#[cfg(windows)]
fn desktop_configs() -> Vec<PathBuf> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
    let packages = std::fs::read_dir(env("LOCALAPPDATA").join("Packages")).into_iter().flatten().flatten();
    let stores = packages.filter(|d| d.file_name().to_string_lossy().starts_with("Claude_")).map(|d| d.path().join(r"LocalCache\Roaming\Claude"));
    let classic = Some(env("APPDATA").join("Claude")).filter(|d| d.exists());
    classic.into_iter().chain(stores).map(|d| d.join("claude_desktop_config.json")).collect()
}

#[cfg(not(windows))]
fn desktop_configs() -> Vec<PathBuf> {
    let dir = orbiterm_base::paths::home().join("Library/Application Support/Claude");
    Some(dir.join("claude_desktop_config.json")).filter(|_| dir.exists()).into_iter().collect()
}

pub fn desktop_found() -> bool {
    !desktop_configs().is_empty()
}

/// The files Claude (and the AIs in Orbiterm) run: they start this app as the stdio bridge, wherever the app is now (rewritten at
/// every start).
pub fn write_launcher(c: &Config) {
    let exe = c.exe.to_string_lossy().into_owned();
    let all = [(launcher(c), "", "Orbiterm's sessions"), (notes_launcher(c), " notes", "the notes in Orbiterm"), (helpers_launcher(c), " helpers", "the AIs it gives work to in Orbiterm")];
    for (path, arg, what) in all {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let script = if cfg!(windows) {
            format!("@echo off\r\nrem Written by Orbiterm: an AI runs this to reach {what} on this computer.\r\n{} --mcp-bridge{arg}\r\n", quote(&exe))
        } else {
            format!("#!/bin/sh\n# Written by Orbiterm: an AI runs this to reach {what} on this Mac.\nexec {} --mcp-bridge{arg}\n", quote(&exe))
        };
        if std::fs::read_to_string(&path).ok().as_deref() != Some(script.as_str())
            && let Err(e) = std::fs::write(&path, &script) {
                tracing::warn!("launcher {} not written: {e}", path.display());
                continue;
            }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
        }
    }
}

pub fn desktop_connected(c: &Config) -> bool {
    let now = launcher(c);
    desktop_configs().iter().any(|f| servers::command(f, &c.server_name()).is_some_and(|s| Path::new(&s) == now))
}

/// Adds Orbiterm to Claude Desktop's config, next to what's there; a file that isn't JSON is left alone. None when done, else why not
/// (the texts are the catalog's `system.mcp.*` keys' English; the app translates the keys it gets).
pub fn connect_desktop(c: &Config) -> Option<&'static str> {
    let files = desktop_configs();
    if files.is_empty() {
        return Some("desktop_missing");
    }
    if !files.iter().all(|f| servers::readable(f)) {
        return Some("desktop_unreadable");
    }
    write_launcher(c);
    if files.iter().all(|f| point_desktop(f, c)) { None } else { Some("desktop_write") }
}

/// One config with this app's launcher in it. The first time, the file as it was is kept beside it.
fn point_desktop(file: &Path, c: &Config) -> bool {
    let mut backup = file.to_path_buf().into_os_string();
    backup.push(".orbiterm-backup");
    let backup = PathBuf::from(backup);
    if file.exists() && !backup.exists() {
        let _ = std::fs::copy(file, &backup);
    }
    servers::set(file, &c.server_name(), Some(json!({ "command": launcher(c).to_string_lossy(), "args": [] })))
}

pub fn disconnect_desktop(c: &Config) {
    for file in desktop_configs() {
        servers::set(&file, &c.server_name(), None);
    }
}

/// What was connected in the app this one takes the place of goes on here: that app's launcher starts a program that is gone.
/// Slow (it runs Claude Code's own command): off the main thread.
pub fn take_over(c: &Config) {
    /// Claude Code's entry is being replaced: a start that doesn't find it puts it in.
    const MOVING: &str = "mcpCodeMoving";
    let (name, now) = (c.server_name(), launcher(c));
    let old = |command: &String| Path::new(command) != now && Path::new(command).file_name().is_some_and(|f| f.to_string_lossy().starts_with("orbiterm-mcp"));
    for file in desktop_configs() {
        if servers::command(&file, &name).as_ref().is_some_and(old) && !point_desktop(&file, c) {
            tracing::warn!("Claude Desktop still starts the older Orbiterm");
        }
    }
    let was = Tool::Claude.registered(&name);
    if was.as_ref().map_or_else(|| prefs::get(MOVING).is_some(), old) {
        prefs::set(MOVING, true);
        let launcher = now.to_string_lossy();
        if was.is_some() { Tool::Claude.replace(&name, &launcher) } else { Tool::Claude.add(&name, &launcher) };
        // What is there now counts, not the commands' answers: one of a start that was cut short may still have been at it.
        if Tool::Claude.registered(&name).is_none_or(|c| old(&c)) {
            return tracing::warn!("Claude Code still starts the older Orbiterm, the next start tries again");
        }
    }
    prefs::remove(MOVING);
}

pub fn code_connected(c: &Config) -> bool {
    Tool::Claude.registered(&c.server_name()).is_some()
}

/// Through Claude Code's own command. Runs on a thread of its own; `done` gets true when it worked.
pub fn connect_code(c: &Config, done: impl FnOnce(bool) + Send + 'static) {
    write_launcher(c);
    let (name, launcher) = (c.server_name(), launcher(c).to_string_lossy().into_owned());
    if let Err(e) = std::thread::Builder::new().name("mcp-connect".into()).spawn(move || done(Tool::Claude.add(&name, &launcher))) {
        tracing::warn!("Claude Code can't be asked: {e}");
    }
}

#[cfg(not(windows))]
fn pack(work: &Path, file: &Path) -> std::io::Result<std::process::ExitStatus> {
    std::process::Command::new("/usr/bin/zip").current_dir(work).arg("-qr").arg(file).args(["manifest.json", "server"]).status()
}

/// Windows' own tar (10 and later) writes a zip only for a name that ends in .zip: the file gets its own name after.
#[cfg(windows)]
fn pack(work: &Path, file: &Path) -> std::io::Result<std::process::ExitStatus> {
    let root = std::env::var_os("SystemRoot").map_or_else(|| "C:\\Windows".into(), PathBuf::from);
    let zip = file.with_extension("zip");
    let _ = std::fs::remove_file(&zip);
    let mut tar = std::process::Command::new(root.join("System32").join("tar.exe"));
    tar.current_dir(work).args(["-a", "-c", "-f"]).arg(&zip).args(["manifest.json", "server"]);
    orbiterm_base::program::no_window(&mut tar);
    let status = tar.status()?;
    if status.success() {
        std::fs::rename(&zip, file)?;
    }
    Ok(status)
}

/// A Claude Desktop extension (.mcpb) with the same server: written to the app's folder. The app opens it so Claude Desktop shows
/// its own install window. Returns the file, or why not.
pub fn install_extension(c: &Config, version: &str) -> Result<PathBuf, &'static str> {
    write_launcher(c);
    let work = c.dir.join("extension-build");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(work.join("server")).map_err(|_| "extension_prepare")?;
    let manifest = json!({
        "manifest_version": "0.3", "name": c.server_name(), "display_name": "Orbiterm", "version": version,
        "description": "Lets Claude see your Orbiterm AI sessions and send them prompts, on this computer only.",
        "author": { "name": "Orbiterm" },
        "server": { "type": "node", "entry_point": "server/index.js", "mcp_config": { "command": "node", "args": ["${__dirname}/server/index.js"] } },
        "compatibility": { "platforms": [if cfg!(windows) { "win32" } else { "darwin" }] },
    });
    // The extension only passes stdio through to the launcher, which is the app. By hand, not 'inherit': Claude Desktop runs
    // extensions on its own Node, where an inherited stdin isn't Claude's pipe and the bridge saw it closed at once.
    let path = launcher(c).to_string_lossy().into_owned();
    // (Through a shell on Windows, as Node starts no .cmd without one: in quotes, for a folder with a space in it.)
    let path_js = Value::String(if cfg!(windows) { format!("\"{path}\"") } else { path }).to_string();
    let js = format!("const {{ spawn }} = require('child_process');\nconst c = spawn({path_js}, [], {{ stdio: ['pipe', 'pipe', 'inherit']{} }});\nc.stdin.on('error', () => {{}});\nprocess.stdin.pipe(c.stdin);\nc.stdout.pipe(process.stdout);\nc.on('close', (code) => process.exit(code ?? 0));\n", if cfg!(windows) { ", shell: true, windowsHide: true" } else { "" });
    std::fs::write(work.join("manifest.json"), serde_json::to_vec_pretty(&manifest).map_err(|_| "extension_prepare")?).map_err(|_| "extension_prepare")?;
    std::fs::write(work.join("server/index.js"), js).map_err(|_| "extension_prepare")?;
    let file = c.dir.join("Orbiterm.mcpb");
    let _ = std::fs::remove_file(&file);
    // The archive is packed by the system's own zip (a .mcpb is a zip file).
    let status = pack(&work, &file);
    let _ = std::fs::remove_dir_all(&work);
    match status {
        Ok(s) if s.success() => Ok(file),
        _ => Err("extension_pack"),
    }
}
