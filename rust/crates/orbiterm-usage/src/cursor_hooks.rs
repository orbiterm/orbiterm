//! Cursor's CLI (cursor-agent, `agent`) writes no log of what it is doing that Orbiterm can follow, but it runs hooks
//! (~/.cursor/hooks.json, https://cursor.com/docs/hooks) with the conversation id, the model and the event's data on stdin.
//! Orbiterm's hook keeps each conversation's events in a file of its own (`dir/<conversation id>.jsonl`, one line per
//! event) and, for the events of the conversation itself, which cursor-agent process (its pid) is in which conversation
//! (`dir/pid/<pid>`). The engine reads those: the turn open or over, the tools it calls, its subagents, its tokens. The hook
//! decides nothing and prints nothing, so Cursor asks and acts as usual; and it does nothing at all when no cursor-agent is
//! above it (the Cursor editor runs the same hooks file).
//!
//! On the Mac the hook is a shell script. On Windows a script would take a second or more to start before every tool call
//! (Cursor waits for preToolUse), so it is a small program, `windows/src/cursorhooks.cs`, built here with .NET Framework's
//! C# compiler into the app's folder as `cursor-hook.exe`.
//!
//! Another Orbiterm's hooks already there serve this copy too (`copies`): nothing is written (Cursor waits for each hook
//! before every tool call, so a second set would double that), and the events are read from that copy's folder.

use crate::copies::{self, Folder, Owner};
use crate::support::{edit_object, mtime_ms, read_object, read_text, sh_quote};
use orbiterm_base::paths;
use serde_json::{Map, Value, json};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The events it takes. None of them can change what Cursor does: the hook prints nothing.
pub const EVENTS: [&str; 9] = [
    "sessionStart",
    "sessionEnd",
    "beforeSubmitPrompt",
    "stop",
    "preToolUse",
    "postToolUse",
    "postToolUseFailure",
    "afterAgentResponse",
    "preCompact",
];

/// Cursor's folder: `CURSOR_CONFIG_DIR` when it is set, else `~/.cursor`.
pub fn cursor_dir() -> PathBuf {
    std::env::var_os("CURSOR_CONFIG_DIR").filter(|v| !v.is_empty()).map_or_else(|| paths::home().join(".cursor"), PathBuf::from)
}

static FOLDER: Folder = Folder::new();

/// Where the hook keeps each conversation's events (`<id>.jsonl`).
pub fn dir() -> PathBuf {
    FOLDER.get(other_copy).join("cursor-events")
}

fn owner(cmd: &str) -> Owner {
    copies::owner(cmd, &hook_file(), "cursor-events")
}

/// The data folder of another Orbiterm whose hooks Cursor runs, when this copy's aren't there.
fn other_copy() -> Option<PathBuf> {
    let root = read_object(&hooks_file())?;
    let mut other = None;
    for cmd in root.get("hooks")?.get("stop")?.as_array()?.iter().filter_map(|h| h.get("command")?.as_str()) {
        match owner(cmd) {
            Owner::Ours => return None,
            Owner::Other(dir) => other = other.or(Some(dir)),
            _ => {}
        }
    }
    other
}

/// Which cursor-agent process is in which conversation (`pid/<pid>`).
pub fn pid_dir() -> PathBuf {
    dir().join("pid")
}

fn hook_file() -> PathBuf {
    paths::data().join(if cfg!(windows) { "cursor-hook.exe" } else { "cursor-hook.sh" })
}

fn hooks_file() -> PathBuf {
    cursor_dir().join("hooks.json")
}

#[cfg(not(windows))]
const SCRIPT: &str = r#"#!/bin/sh
# Orbiterm: Cursor's CLI (cursor-agent) runs this on its hooks (~/.cursor/hooks.json), the event's JSON on stdin. The event
# goes to its conversation's file for the dashboard; nothing is printed, Cursor decides nothing differently. It does
# nothing when no cursor-agent is above it (the Cursor editor runs the same hooks).
dir="$(cd "$(dirname "$0")" && pwd)/cursor-events"
event="$1"
json=$(cat | tr '\n\r' '  ')
[ -n "$json" ] || exit 0
agent=$(/bin/ps -ax -o pid=,ppid=,command= | /usr/bin/awk -v me="$$" '
  { pp[$1] = $2; cmd[$1] = $0 }
  END { p = pp[me]; n = 0
    while (p > 1 && n < 10) { if (index(cmd[p], "cursor-agent/versions/") > 0) { print p; exit } p = pp[p]; n++ } }')
[ -n "$agent" ] || exit 0
field() { printf '%s' "$json" | /usr/bin/grep -oE '"'"$1"'"[[:space:]]*:[[:space:]]*"([^"\\]|\\.)*"' | head -n 1 | sed 's/^"[^"]*"[[:space:]]*:[[:space:]]*"//; s/"$//'; }
sid=$(field conversation_id)
case "$sid" in ''|*[!A-Za-z0-9._-]*) exit 0 ;; esac
# A big payload (a tool's whole output, a file written) is cut down to the fields the dashboard reads.
if [ "${#json}" -gt 16000 ]; then
  small='{"truncated":true'
  for k in conversation_id generation_id model tool_use_id tool_name hook_event_name status subagent_id subagent_type parent_conversation_id command cwd path file_path; do
    v=$(field $k)
    [ -n "$v" ] && small="$small,\"$k\":\"$v\""
  done
  for k in text prompt; do
    v=$(field $k | LC_ALL=en_US.UTF-8 cut -c1-4000 | LC_ALL=en_US.UTF-8 sed -E 's/\\u[0-9a-fA-F]{0,3}$//; s/\\+$//')
    [ -n "$v" ] && small="$small,\"$k\":\"$v\""
  done
  json="$small}"
fi
mkdir -p "$dir/pid" 2>/dev/null
# Parallel tool calls run this at once: one at a time appends (a lock folder), or their lines would interleave.
lock="$dir/.lock-$sid"; n=0
age() { echo $(( $(date +%s) - $(stat -f %m "$1" 2>/dev/null || date +%s) )); }
until mkdir "$lock" 2>/dev/null; do
  n=$((n + 1))
  # A lock older than 3 s was left by a hook that died: whoever moves it away first (one winner) clears it.
  if [ $((n % 25)) -eq 0 ] && [ "$(age "$lock")" -ge 3 ] && mv "$lock" "$lock.stale.$$" 2>/dev/null; then
    # It may have been a live lock taken after the look: only an old one goes, a young one goes back.
    if [ "$(age "$lock.stale.$$")" -ge 3 ]; then rm -rf "$lock.stale.$$"; else mv "$lock.stale.$$" "$lock" 2>/dev/null || rm -rf "$lock.stale.$$"; fi
  fi
  sleep 0.02
done
echo $$ > "$lock/pid" 2>/dev/null
printf '{"e":"%s","t":%s000,"agent":%s,"p":%s}\n' "$event" "$(date +%s)" "$agent" "$json" >> "$dir/$sid.jsonl"
# Only our own lock is let go.
[ "$(cat "$lock/pid" 2>/dev/null)" = "$$" ] && rm -rf "$lock"
case "$event" in
  sessionStart|beforeSubmitPrompt|stop) printf '%s' "$sid" > "$dir/pid/$agent" ;;
esac
exit 0
"#;

#[cfg(windows)]
const SOURCE: &str = include_str!("../../../../windows/src/cursorhooks.cs");

fn command(event: &str) -> String {
    let hook = hook_file().to_string_lossy().into_owned();
    if cfg!(windows) {
        // Runs from cmd.exe and from PowerShell alike, whichever Cursor hands it to (a quoted program first would be a
        // string to PowerShell, not a command).
        format!("cmd.exe /d /c \"{hook}\" {event}")
    } else {
        format!("/bin/sh {} {event}", sh_quote(&hook))
    }
}

/// One of this copy's hooks, whatever its event.
fn ours(cmd: &str) -> bool {
    matches!(owner(cmd), Owner::Ours)
}

/// The hook program, built once per source by .NET Framework's C# compiler under a name that stays, so hooks.json never
/// changes with it. A running one (a hook at work) is moved aside, not overwritten; the ones moved aside go at a later
/// build.
#[cfg(windows)]
fn build() -> anyhow::Result<()> {
    use anyhow::Context;
    let own = paths::data();
    let exe = hook_file();
    let built_from = own.join("cursor-hook.cs");
    if read_text(&built_from).as_deref() == Some(SOURCE) && exe.exists() {
        return Ok(());
    }
    for e in std::fs::read_dir(own).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with("cursor-hook.old-") && name.ends_with(".exe") {
            let _ = std::fs::remove_file(e.path());
        }
    }
    let pid = std::process::id();
    let cs = own.join(format!("cursor-hook-{pid}.cs"));
    let out = own.join(format!("cursor-hook-{pid}.exe"));
    std::fs::write(&cs, SOURCE).context("cannot write the hook's source")?;
    let csc = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("Microsoft.NET")
        .join("Framework64")
        .join("v4.0.30319")
        .join("csc.exe");
    let mut cmd = std::process::Command::new(csc);
    // A windows program, not a console one: no console of its own; its stdin is Cursor's pipe all the same.
    cmd.args(["/nologo", "/target:winexe", "/optimize+"]).arg(format!("/out:{}", out.display())).arg(&cs);
    let result = (|| {
        let (status, output) = crate::support::run_for_output(cmd, std::time::Duration::from_secs(60)).context("csc did not finish")?;
        if !status.success() {
            anyhow::bail!("csc: {}", String::from_utf8_lossy(&output).lines().next().unwrap_or("failed").trim());
        }
        if exe.exists() {
            let _ = std::fs::rename(&exe, own.join(format!("cursor-hook.old-{pid}.exe")));
        }
        std::fs::rename(&out, &exe).context("cannot put the hook in place")?;
        std::fs::rename(&cs, &built_from).context("cannot keep the hook's source")?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&cs);
    let _ = std::fs::remove_file(&out);
    result
}

/// Event files of conversations quiet for two weeks, and pointers of processes quiet for a day, go.
fn prune() {
    let now = orbiterm_base::now_ms();
    for (folder, age) in [(dir(), 14.0 * 86_400_000.0), (pid_dir(), 86_400_000.0)] {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        for e in entries.flatten() {
            if e.file_name() == "pid" {
                continue;
            }
            let path = e.path();
            if mtime_ms(&path).is_some_and(|m| now - m > age) {
                let _ = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
            }
        }
    }
}

/// Writes the hook (on Windows builds it, which takes a moment: run this on a thread) and adds its hooks to Cursor's
/// hooks.json, next to the user's own; once there, nothing changes. A hooks.json that doesn't read as JSON is left alone;
/// without Cursor's folder, or with another Orbiterm's hooks in it, nothing. Old event files go. True when the hooks are in.
pub fn install() -> bool {
    if !cursor_dir().exists() {
        return false;
    }
    let other = other_copy();
    FOLDER.set(other.clone());
    if let Some(dir) = other {
        tracing::info!("cursor hooks: Cursor runs those of the Orbiterm in {}, read from there", dir.display());
        return true;
    }
    if let Err(e) = std::fs::create_dir_all(pid_dir()) {
        tracing::warn!("cursor hooks: cannot make {}: {e}", pid_dir().display());
        return false;
    }
    #[cfg(windows)]
    if let Err(e) = build() {
        tracing::warn!("cursor hooks: {e:#}");
        return false;
    }
    #[cfg(not(windows))]
    {
        let script = hook_file();
        if read_text(&script).as_deref() != Some(SCRIPT)
            && let Err(e) = crate::support::write_script(&script, SCRIPT) {
                tracing::warn!("cursor hooks: cannot write {}: {e}", script.display());
                return false;
            }
    }
    prune();
    match edit_object(&hooks_file(), true, add_hooks) {
        Ok(_) => installed(),
        Err(e) => {
            tracing::warn!("cursor hooks: cannot write {}: {e}", hooks_file().display());
            false
        }
    }
}

/// The app's hooks into Cursor's file; whether anything changed. What the user wrote as something else than hooks.json's
/// objects and lists stays theirs.
fn add_hooks(root: &mut Map<String, Value>) -> bool {
    if root.get("hooks").is_some_and(|h| !h.is_object()) {
        tracing::warn!("cursor hooks: the \"hooks\" in {} is no object, left as it is", hooks_file().display());
        return false;
    }
    // Ours for an event it no longer takes, or written differently (a permission hook an earlier build added must print
    // an answer; ours prints nothing), or one of an Orbiterm that is gone: out, the user's entries kept.
    let mut changed = take_out(root, |event, cmd| match owner(cmd) {
        Owner::Ours => !EVENTS.contains(&event) || cmd != command(event),
        Owner::Gone => true,
        _ => false,
    });
    let Some(hooks) = root.entry("hooks").or_insert_with(|| json!({})).as_object_mut() else { return false };
    for event in EVENTS {
        let Some(list) = hooks.entry(event).or_insert_with(|| json!([])).as_array_mut() else { continue };
        let cmd = command(event);
        if list.iter().any(|h| h.get("command").and_then(Value::as_str) == Some(cmd.as_str())) {
            continue;
        }
        list.push(json!({"command": cmd, "timeout": 5}));
        changed = true;
    }
    if changed && !root.contains_key("version") {
        root.insert("version".into(), json!(1));
    }
    changed
}

/// Takes the hooks `which` picks (event, command) out, an event with them when nothing else is left in it.
fn take_out(root: &mut Map<String, Value>, which: impl Fn(&str, &str) -> bool) -> bool {
    let Some(Value::Object(hooks)) = root.get_mut("hooks") else { return false };
    let mut changed = false;
    let names: Vec<String> = hooks.keys().cloned().collect();
    for event in names {
        let Some(list) = hooks.get_mut(&event).and_then(Value::as_array_mut) else { continue };
        let had = list.len();
        list.retain(|h| !h.get("command").and_then(Value::as_str).is_some_and(|c| which(&event, c)));
        if list.len() == had {
            continue;
        }
        changed = true;
        if list.is_empty() {
            hooks.shift_remove(&event);
        }
    }
    changed
}

/// Takes this copy's hooks out of hooks.json again, only them: the user's own entries, and the file, stay.
pub fn uninstall() {
    if let Err(e) = edit_object(&hooks_file(), false, |root| take_out(root, |_, cmd| ours(cmd))) {
        tracing::warn!("cursor hooks: cannot write {}: {e}", hooks_file().display());
    }
}

/// Whether the hooks this copy reads (its own, or another Orbiterm's) are in hooks.json now.
pub fn installed() -> bool {
    let Some(root) = read_object(&hooks_file()) else { return false };
    let Some(hooks) = root.get("hooks").and_then(Value::as_object) else { return false };
    let known = |cmd: &str| matches!(owner(cmd), Owner::Ours | Owner::Other(_));
    hooks.values().filter_map(Value::as_array).flatten().any(|h| h.get("command").and_then(Value::as_str).is_some_and(known))
}

/// When those hooks went into hooks.json (its last change, ms), None when they aren't there. A cursor-agent started before
/// that never read them.
pub fn installed_at() -> Option<f64> {
    if !installed() {
        return None;
    }
    mtime_ms(&hooks_file())
}

/// The offset of the first line of an event file from `since` (ms) on, the end when there is none: where a process that
/// resumed a chat begins reading, past what earlier processes wrote, but at its own turn when it is mid-turn.
pub fn offset(path: &Path, since: f64) -> u64 {
    let Ok(mut fh) = std::fs::File::open(path) else { return 0 };
    let Ok(size) = fh.metadata().map(|m| m.len()) else { return 0 };
    let from = size.saturating_sub(2 << 20);
    if fh.seek(SeekFrom::Start(from)).is_err() {
        return size;
    }
    let mut data = Vec::new();
    if (&mut fh).take(size - from).read_to_end(&mut data).is_err() {
        return size;
    }
    let (mut pos, mut first) = (from, from > 0);
    for line in data.split(|&b| b == b'\n') {
        let start = pos;
        pos += line.len() as u64 + 1;
        if first {
            first = false;
            continue;
        }
        if serde_json::from_slice::<Value>(line).ok().and_then(|j| j.get("t").and_then(Value::as_f64)).is_some_and(|t| t >= since) {
            return start;
        }
    }
    size
}

/// The conversation a cursor-agent process (`pid`, started at `since` ms) is in, from its last pointer.
pub fn conversation(pid: u32, since: f64) -> Option<String> {
    let path = pid_dir().join(pid.to_string());
    if mtime_ms(&path)? < since - 5000.0 {
        return None;
    }
    let id = read_text(&path)?.trim().to_owned();
    // It becomes a file name: only what an id is made of.
    let ok = !id.is_empty() && id.len() <= 128 && id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    ok.then_some(id)
}

/// A conversation's event file.
pub fn log(conversation: &str) -> PathBuf {
    dir().join(format!("{conversation}.jsonl"))
}
