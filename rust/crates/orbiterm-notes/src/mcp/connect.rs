//! The one-click connection: the launcher files the AIs run, Claude Desktop's config, Claude Code's `mcp add`, and the Claude
//! Desktop extension (Swift's `McpConnect`). The launchers start this app as the stdio bridge, wherever the app is now.

use super::Config;
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

fn quote(s: &str) -> String {
    if cfg!(windows) { format!("\"{}\"", s.replace('"', "\"\"")) } else { format!("'{}'", s.replace('\'', "'\\''")) }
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
    let l = launcher(c);
    let stem = l.file_stem().and_then(|s| s.to_str()).unwrap_or("orbiterm-mcp").to_owned();
    l.with_file_name(format!("{stem}-notes{}", ext()))
}

fn desktop_config() -> PathBuf {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default().join("Claude/claude_desktop_config.json")
    }
    #[cfg(not(windows))]
    {
        orbiterm_base::paths::home().join("Library/Application Support/Claude/claude_desktop_config.json")
    }
}

pub fn desktop_found() -> bool {
    desktop_config().parent().is_some_and(Path::exists)
}

/// The files Claude (and the AIs in Orbiterm) run: they start this app as the stdio bridge, wherever the app is now (rewritten at
/// every start).
pub fn write_launcher(c: &Config) {
    let exe = c.exe.to_string_lossy().into_owned();
    for (path, arg, what) in [(launcher(c), "", "Orbiterm's sessions"), (notes_launcher(c), " notes", "the notes in Orbiterm")] {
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

/// Claude Desktop's config as JSON: an empty one when there is none yet (missing, or blank). None when it exists and can't be read,
/// or isn't JSON of the right kind: then nothing is written over it.
fn read_desktop() -> Option<Map<String, Value>> {
    let file = std::fs::canonicalize(desktop_config()).unwrap_or_else(|_| desktop_config());
    match std::fs::read(&file) {
        Ok(data) if data.iter().all(|b| matches!(b, b' ' | b'\n' | b'\r' | b'\t')) => Some(Map::new()),
        Ok(data) => serde_json::from_slice::<Value>(&data).ok()?.as_object().cloned(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Map::new()),
        Err(_) => None,
    }
}

/// Written whole onto the file the config really is (a symlink is followed, never replaced by a plain file).
fn write_desktop(root: Map<String, Value>) -> bool {
    let file = std::fs::canonicalize(desktop_config()).unwrap_or_else(|_| desktop_config());
    let Ok(out) = serde_json::to_vec_pretty(&Value::Object(root)) else { return false };
    crate::store::atomic_write(&file, &out).is_ok()
}

pub fn desktop_connected(c: &Config) -> bool {
    let l = launcher(c).to_string_lossy().into_owned();
    read_desktop().and_then(|r| r.get("mcpServers")?.get(c.server_name())?.get("command")?.as_str().map(|s| s == l)).unwrap_or(false)
}

/// Adds Orbiterm to Claude Desktop's config, next to what's there; a file that isn't JSON is left alone. None when done, else why not
/// (the texts are the catalog's `system.mcp.*` keys' English; the app translates the keys it gets).
pub fn connect_desktop(c: &Config) -> Option<&'static str> {
    if !desktop_found() {
        return Some("desktop_missing");
    }
    let Some(mut root) = read_desktop() else { return Some("desktop_unreadable") };
    write_launcher(c);
    let mut servers = root.get("mcpServers").and_then(Value::as_object).cloned().unwrap_or_default();
    servers.insert(c.server_name(), json!({ "command": launcher(c).to_string_lossy(), "args": [] }));
    root.insert("mcpServers".into(), Value::Object(servers));
    // The first time, the file as it was is kept beside it.
    let cfg = desktop_config();
    let mut backup = cfg.clone().into_os_string();
    backup.push(".orbiterm-backup");
    let backup = PathBuf::from(backup);
    if cfg.exists() && !backup.exists() {
        let _ = std::fs::copy(&cfg, &backup);
    }
    if write_desktop(root) { None } else { Some("desktop_write") }
}

pub fn disconnect_desktop(c: &Config) {
    let Some(mut root) = read_desktop() else { return };
    let Some(mut servers) = root.get("mcpServers").and_then(Value::as_object).cloned() else { return };
    if servers.remove(&c.server_name()).is_none() {
        return;
    }
    root.insert("mcpServers".into(), Value::Object(servers));
    write_desktop(root);
}

/// Claude Code keeps its user-level servers in ~/.claude.json.
pub fn code_connected(c: &Config) -> bool {
    let Ok(data) = std::fs::read(orbiterm_base::paths::home().join(".claude.json")) else { return false };
    serde_json::from_slice::<Value>(&data).ok().and_then(|r| r.get("mcpServers")?.get(c.server_name()).cloned()).is_some()
}

/// Through Claude Code's own command, from the user's login shell (where `claude` is on the PATH). Runs on a thread of its own; `done`
/// gets true when it worked.
pub fn connect_code(c: &Config, done: impl FnOnce(bool) + Send + 'static) {
    write_launcher(c);
    let command = format!("claude mcp add --scope user {} -- {}", c.server_name(), quote(&launcher(c).to_string_lossy()));
    std::thread::spawn(move || {
        let mut cmd;
        if cfg!(windows) {
            cmd = std::process::Command::new(std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into()));
            cmd.args(["/C", &command]);
        } else {
            cmd = std::process::Command::new(std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into()));
            cmd.args(["-ilc", &command]);
        }
        let ok = cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success());
        done(ok);
    });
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
    let path_js = Value::String(launcher(c).to_string_lossy().into_owned()).to_string();
    let js = format!("const {{ spawn }} = require('child_process');\nconst c = spawn({path_js}, [], {{ stdio: ['pipe', 'pipe', 'inherit']{} }});\nc.stdin.on('error', () => {{}});\nprocess.stdin.pipe(c.stdin);\nc.stdout.pipe(process.stdout);\nc.on('close', (code) => process.exit(code ?? 0));\n", if cfg!(windows) { ", shell: true" } else { "" });
    std::fs::write(work.join("manifest.json"), serde_json::to_vec_pretty(&manifest).map_err(|_| "extension_prepare")?).map_err(|_| "extension_prepare")?;
    std::fs::write(work.join("server/index.js"), js).map_err(|_| "extension_prepare")?;
    let file = c.dir.join("Orbiterm.mcpb");
    let _ = std::fs::remove_file(&file);
    // The archive is packed by the system's own zip (a .mcpb is a zip file).
    let status = if cfg!(windows) {
        std::process::Command::new("tar").current_dir(&work).args(["-a", "-c", "-f"]).arg(&file).args(["manifest.json", "server"]).status()
    } else {
        std::process::Command::new("/usr/bin/zip").current_dir(&work).arg("-qr").arg(&file).args(["manifest.json", "server"]).status()
    };
    let _ = std::fs::remove_dir_all(&work);
    match status {
        Ok(s) if s.success() => Ok(file),
        _ => Err("extension_pack"),
    }
}
