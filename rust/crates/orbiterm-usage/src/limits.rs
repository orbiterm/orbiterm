//! Claude's usage limits, the 5-hour and the weekly window, as Claude Code's status line reports them: the account's, so
//! they count what was used anywhere (claude.ai, the phone), as of Claude Code's last request on this computer. Claude
//! Code's settings (statusLine) run the status line script on every status update; the script keeps the latest status
//! JSON that carries `rate_limits`, so nothing here needs Claude's credentials.
//!
//! The script is a shell script on the Mac and a PowerShell script on Windows. It finds its folder from where it lies (the
//! app's data folder), so a scratch data folder works the same. Another Orbiterm's script already there serves this copy too
//! (`copies`): nothing is written, and Claude's limits are read from that copy's folder.

use crate::copies::{self, Folder, Owner};
use crate::support::{edit_object, read_object, write_script, write_text};
use orbiterm_base::paths;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// Orbiterm's Claude accounts, as the status line and its hook need them.
#[derive(Clone, Debug, Default)]
pub struct Accounts {
    /// Orbiterm's accounts folder: a status line run with `CLAUDE_CONFIG_DIR` under it writes that account's own limits
    /// file (`limits-claude-<first 8 hex of the sha256 of the folder's path>.json`), so each account's limits stay apart;
    /// any other (unset, the default folder, a folder of the user's own) writes `limits.json`.
    pub root: PathBuf,
    /// The default account's id.
    pub default_id: String,
    /// (id, folder) of every account.
    pub dirs: Vec<(String, PathBuf)>,
}

fn script_file() -> PathBuf {
    paths::data().join(if cfg!(windows) { "statusline.ps1" } else { "statusline.sh" })
}

/// The status line the user had before ours (its command): ours hands Claude's JSON on to it and shows what it prints.
fn next_file() -> PathBuf {
    paths::data().join("statusline-next")
}

static FOLDER: Folder = Folder::new();

/// The data folder of another Orbiterm whose script Claude Code's status line runs.
fn other_copy() -> Option<PathBuf> {
    let settings = read_object(&paths::claude().join("settings.json"))?;
    match owner(settings.get("statusLine")?.get("command")?.as_str()?) {
        Owner::Other(dir) => Some(dir),
        _ => None,
    }
}

fn owner(cmd: &str) -> Owner {
    copies::owner(cmd, &script_file(), "limits.json")
}

/// The folder the status line's script writes Claude's limits to, every account's: this copy's data folder, or that of the
/// installed app while its script is the one Claude Code runs.
pub fn folder() -> PathBuf {
    FOLDER.get(other_copy)
}

/// The default account's limits, `limits.json` in that folder.
pub fn path() -> PathBuf {
    folder().join("limits.json")
}

#[cfg(not(windows))]
fn script(accounts: &Accounts) -> String {
    let root = accounts.root.to_string_lossy().replace('\'', "'\\''");
    format!(
        r#"#!/bin/sh
# Orbiterm: Claude Code passes its status JSON here (statusLine in its settings.json). The latest one that
# carries the account's usage limits is kept for the dashboard. A status line of your own (statusline-next) still
# gets the JSON and shows what it prints.
dir=$(cd "$(dirname "$0")" && pwd)
json=$(cat)
case "$json" in
*'"rate_limits"'*)
  mkdir -p "$dir" 2>/dev/null
  name=limits.json
  case "$CLAUDE_CONFIG_DIR" in
  '{root}'/?*)
    name="limits-claude-$(printf '%s' "$CLAUDE_CONFIG_DIR" | /usr/bin/shasum -a 256 | cut -c1-8).json" ;;
  esac
  tmp="$dir/limits.$$.json"
  printf '%s' "$json" > "$tmp" && mv -f "$tmp" "$dir/$name"
  ;;
esac
if [ -s "$dir/statusline-next" ]; then printf '%s' "$json" | /bin/sh -c "$(cat "$dir/statusline-next")"; fi
exit 0
"#
    )
}

#[cfg(windows)]
fn script(accounts: &Accounts) -> String {
    use base64::Engine;
    let root = base64::engine::general_purpose::STANDARD.encode(accounts.root.to_string_lossy().as_bytes());
    WINDOWS_SCRIPT.replace("@ROOT_B64@", &root)
}

// PowerShell, as Claude Code can run the command from Git Bash or from PowerShell. A status line the user had runs as
// Claude Code would run it: through Git Bash when it's installed, else PowerShell (cmd would break a bash command).
#[cfg(windows)]
const WINDOWS_SCRIPT: &str = r#"# Orbiterm: Claude Code passes its status JSON here (statusLine in its settings.json). The latest one that
# carries the account's usage limits is kept for the dashboard. A status line of your own (statusline-next) still gets
# the JSON and shows what it prints, run as Claude Code runs one: through Git Bash when it's installed, else PowerShell.
$ErrorActionPreference = 'SilentlyContinue'
$dir = Split-Path -Parent $MyInvocation.MyCommand.Path
# The JSON's own bytes (UTF-8), not the console code page's reading of them.
$buf = New-Object IO.MemoryStream
[Console]::OpenStandardInput().CopyTo($buf)
$bytes = $buf.ToArray()
$json = [Text.Encoding]::UTF8.GetString($bytes)
if ($json -match '"rate_limits"') {
  # Run with CLAUDE_CONFIG_DIR set to one of Orbiterm's accounts (Orbiterm sets it for that account's terminals) it writes
  # limits-claude-<first 8 hex of the sha256 of the folder's path>.json, so each account's limits stay apart; any other
  # (unset, the default folder, a folder of the user's own) writes limits.json, as before there were accounts.
  # The folder is baked in as Base64 of its UTF-8: Windows PowerShell reads a script without a BOM in the ANSI code page, which
  # would garble a user folder with a letter outside ASCII, and every account's limits would land in limits.json. The script
  # itself stays ASCII.
  $name = 'limits.json'
  $cfg = $env:CLAUDE_CONFIG_DIR
  $root = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String('@ROOT_B64@'))
  if ($cfg -and $cfg.Length -gt $root.Length + 1 -and $cfg.StartsWith($root + [char]92, [StringComparison]::OrdinalIgnoreCase)) {
    $sha = [Security.Cryptography.SHA256]::Create()
    $hex = [BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($cfg))).Replace('-', '').ToLower()
    $name = 'limits-claude-' + $hex.Substring(0, 8) + '.json'
  }
  $tmp = Join-Path $dir ('limits.' + $PID + '.tmp')
  [IO.File]::WriteAllBytes($tmp, $bytes)
  Move-Item -Force -LiteralPath $tmp -Destination (Join-Path $dir $name)
}
$next = Join-Path $dir 'statusline-next'
if (-not (Test-Path -LiteralPath $next) -or (Get-Item -LiteralPath $next).Length -eq 0) { exit 0 }
# Its command is read from the file, so no quote in it is lost on the way, and gets the JSON as UTF-8.
$OutputEncoding = New-Object Text.UTF8Encoding $false
$git = $env:Path -split ';' | Where-Object { $_ } | ForEach-Object { "$_\git.exe" } | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
$bash = @($env:CLAUDE_CODE_GIT_BASH_PATH, $(if ($git) { Join-Path (Split-Path (Split-Path $git)) 'bin\bash.exe' }),
  "$env:ProgramFiles\Git\bin\bash.exe", "$env:LOCALAPPDATA\Programs\Git\bin\bash.exe") |
  Where-Object { $_ -and (Test-Path -LiteralPath $_) } | Select-Object -First 1
if ($bash) {
  $script = $next.Replace([char]92, [char]47)
  $json | & $bash $script
} else {
  $ps1 = Join-Path $dir 'statusline-next.ps1'
  Copy-Item -Force -LiteralPath $next -Destination $ps1
  $json | & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $ps1
}
exit 0
"#;

/// The command Claude Code's statusLine runs: ours.
fn ours() -> String {
    let file = script_file().to_string_lossy().into_owned();
    if cfg!(windows) {
        // Forward slashes: the same command works from Git Bash, cmd and PowerShell.
        format!("powershell.exe -NoProfile -ExecutionPolicy Bypass -File \"{}\"", file.replace('\\', "/"))
    } else {
        format!("/bin/sh '{file}'")
    }
}

fn script_is_current(accounts: &Accounts) -> bool {
    std::fs::read_to_string(script_file()).is_ok_and(|have| have == script(accounts))
}

/// Cheap check (a file compare) that the script installed is this build's: an older app that shares the folder (the
/// installed one next to staging) writes its own at its launch, and its script sends every account's limits to
/// limits.json. With two or more accounts it is looked at on every registry poll, and put back at once. Another copy's
/// script is that copy's to keep: only that it is still there is looked at.
pub fn ensure_script(accounts: &Accounts) {
    let dir = folder();
    let there = if dir == paths::data() { script_is_current(accounts) } else { script_file().file_name().is_some_and(|n| dir.join(n).exists()) };
    if !there {
        install_script(accounts);
    }
}

/// Writes the script the status line command runs, so it is there even if the folder was cleared, and hooks it into
/// Claude Code's settings (every account's). Nothing at all while another Orbiterm's script is there.
pub fn install_script(accounts: &Accounts) {
    let other = other_copy();
    FOLDER.set(other.clone());
    if let Some(dir) = other {
        return tracing::info!("limits: Claude's status line runs the Orbiterm in {}, read from there", dir.display());
    }
    if !script_is_current(accounts)
        && let Err(e) = write_script(&script_file(), &script(accounts)) {
            return tracing::warn!("limits: cannot write {}: {e}", script_file().display());
        }
    hook_status_line(accounts);
}

/// Points Claude Code's statusLine at the script, or the limits never reach the dashboard. A status line the user already
/// had keeps working through it (its command moves to statusline-next); a settings file that doesn't read as JSON is left
/// alone. Every account's settings.json, once per real file: the other accounts' are links to the default's, and a write
/// goes to what the link points at, so the link stays one.
fn hook_status_line(accounts: &Accounts) {
    let mut done: HashSet<PathBuf> = HashSet::new();
    let mut files = vec![paths::claude().join("settings.json")];
    for (id, dir) in &accounts.dirs {
        // Another account's folder that isn't there (being removed): not made again for a settings file.
        if *id != accounts.default_id && !dir.exists() {
            continue;
        }
        files.push(dir.join("settings.json"));
    }
    for file in files {
        let real = std::fs::canonicalize(&file).unwrap_or(file);
        let key = if cfg!(windows) { PathBuf::from(real.to_string_lossy().to_lowercase()) } else { real.clone() };
        if done.insert(key) {
            hook_file(&real);
        }
    }
}

fn hook_file(file: &Path) {
    let ours = ours();
    let done = edit_object(file, true, |settings| {
        let mut line = match settings.get("statusLine") {
            Some(Value::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        let current = line.get("command").and_then(Value::as_str).unwrap_or("").to_owned();
        if current == ours {
            return false;
        }
        match owner(&current) {
            // Never an Orbiterm's as the next one: two scripts that hand the JSON on to each other would never end.
            Owner::Ours | Owner::Gone => {}
            Owner::Other(_) => return false,
            Owner::User if current.is_empty() => {}
            Owner::User => {
                if let Err(e) = write_text(&next_file(), &current) {
                    tracing::warn!("limits: cannot keep the status line you had: {e}");
                    return false;
                }
            }
        }
        line.insert("type".into(), json!("command"));
        line.insert("command".into(), json!(ours));
        settings.insert("statusLine".into(), Value::Object(line));
        true
    });
    if let Err(e) = done {
        tracing::warn!("limits: cannot hook {}: {e}", file.display());
    }
}

/// `{fiveHour: {pct, resetsAt}, week: {pct, resetsAt}, at}` with times in ms, or None if nothing was reported yet.
pub fn parse(mtime: f64) -> Option<Value> {
    parse_file(&path(), mtime)
}

pub fn parse_file(path: &Path, mtime: f64) -> Option<Value> {
    let data = std::fs::read(path).ok()?;
    let j: Value = serde_json::from_slice(&data).ok()?;
    let rl = j.get("rate_limits").filter(|r| r.is_object())?;
    let window = |key: &str| -> Value {
        let Some(w) = rl.get(key).filter(|w| w.is_object()) else { return Value::Null };
        let Some(pct) = w.get("used_percentage").and_then(Value::as_f64) else { return Value::Null };
        let reset = w.get("resets_at").and_then(Value::as_f64).unwrap_or(0.0);
        json!({"pct": pct, "resetsAt": if reset < 1e12 { reset * 1000.0 } else { reset }})
    };
    Some(json!({"fiveHour": window("five_hour"), "week": window("seven_day"), "at": mtime}))
}

fn tool_file(tool: &str) -> PathBuf {
    paths::data().join(format!("limits-{tool}.json"))
}

/// The last limits another tool reported (Codex's, Antigravity's), kept so they still show while it isn't running and
/// after a restart.
pub fn save(value: &Value, tool: &str) {
    let Ok(data) = serde_json::to_vec(value) else { return };
    if let Err(e) = paths::write_private(&tool_file(tool), &data) {
        tracing::warn!("limits: cannot keep {tool}'s: {e}");
    }
}

pub fn remove(tool: &str) {
    let _ = std::fs::remove_file(tool_file(tool));
}

pub fn load(tool: &str) -> Option<Value> {
    let data = std::fs::read(tool_file(tool)).ok()?;
    serde_json::from_slice(&data).ok().filter(Value::is_object)
}
