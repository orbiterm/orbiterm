//! The savers' hooks in the tools' settings: which are ours, which are the user's own.
use super::*;

/// What marks the app's rtk hooks (a word in the command that does nothing), so they come out again and nothing else does.
pub(super) const GUARD_MARK: &str = "atalay-terminal-rtk";

/// What marks the Swift and Electron apps' caveman hooks; this build's own is its folder (see `Savers::marks`).
pub(super) const OLD_MARK: &str = "atalay-terminal/caveman/";

/// Codex's hook on Windows runs through cmd.exe: nothing printed when rtk isn't on the PATH.
pub(super) const CODEX_GUARD: &str = "where /q rtk & if errorlevel 1 (more >nul) else (rtk hook codex)";

pub(super) const OLD_CODEX_GUARD: &str = "where /q rtk && rtk hook codex || more >nul";

/// Antigravity runs a hook as Go does a program, `cmd /c "<command>"` with each double quote in it as \": a command here
/// can't hold one. Nothing printed lets the command through to Antigravity's own permissions.
pub(super) const AGY_GUARD: &str = "where /q rtk & if errorlevel 1 (more >nul) else (rtk hook antigravity)";

pub(super) fn words(cmd: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let (mut quoted, mut any) = (false, false);
    for c in cmd.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            c => {
                word.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(word);
    }
    out
}

pub(super) fn is_codex_guard(cmd: Option<&str>) -> bool {
    matches!(cmd, Some(c) if c == CODEX_GUARD || c == OLD_CODEX_GUARD)
}

/// The app's rtk hook for Codex: the guard in `commandWindows` on Windows, the guarded command elsewhere.
pub(super) fn is_our_codex_rtk(h: &Value) -> bool {
    if cfg!(windows) { is_codex_guard(h.get("commandWindows").and_then(Value::as_str)) } else { command_of(h).contains(GUARD_MARK) }
}

pub(super) fn is_our_agy_rtk_cmd(cmd: &str) -> bool {
    if cfg!(windows) { cmd == AGY_GUARD } else { cmd.contains(GUARD_MARK) }
}

/// `rtk hook claude` (with or without its path, quoted or not) or the rewrite script older rtks set up; not the app's.
pub(super) fn is_rtk_hook(h: &Value) -> bool {
    let cmd = command_of(h);
    if cmd.contains(GUARD_MARK) || is_codex_guard(h.get("commandWindows").and_then(Value::as_str)) || cmd == AGY_GUARD {
        return false;
    }
    if cmd.contains("rtk-rewrite") {
        return true;
    }
    let w = words(cmd);
    w.len() >= 2 && orbiterm_base::folders::last_part(&w[0]).trim_end_matches(".exe").eq_ignore_ascii_case("rtk") && w[1] == "hook"
}

/// Without rtk on the PATH the guard prints nothing, which leaves the command to the tool's own permissions.
pub(super) fn guarded(tool: &str) -> String {
    format!("sh -c 'command -v rtk >/dev/null 2>&1 && exec rtk hook {tool}; cat >/dev/null' {GUARD_MARK}")
}

/// Every hook command `from` in every event becomes `to`; the same hook twice in one event goes once.
pub(super) fn rewrite(hooks: &mut Map<String, Value>, from: &str, to: &str) {
    let events: Vec<String> = hooks.keys().cloned().collect();
    for event in events {
        let Some(list) = hooks.get(&event).and_then(Value::as_array) else { continue };
        let mut seen: Vec<String> = Vec::new();
        let mut next: Vec<Value> = Vec::new();
        for entry in list {
            let Some(inner) = entry.get("hooks").and_then(Value::as_array) else {
                next.push(entry.clone());
                continue;
            };
            let matcher = entry.get("matcher").and_then(Value::as_str).unwrap_or("");
            let mut kept: Vec<Value> = Vec::new();
            for h in inner {
                let mut h = h.clone();
                if command_of(&h) == from {
                    h["command"] = json!(to);
                }
                // Only the app's own hook is taken out when it's there twice (rtk adds its plain one again beside it).
                if command_of(&h) == to {
                    let k = format!("{matcher}\n{to}");
                    if seen.contains(&k) {
                        continue;
                    }
                    seen.push(k);
                }
                kept.push(h);
            }
            if !kept.is_empty() || inner.is_empty() {
                let mut e = entry.clone();
                e["hooks"] = Value::Array(kept);
                next.push(e);
            }
        }
        if next.is_empty() && !list.is_empty() {
            hooks.shift_remove(&event);
        } else {
            hooks.insert(event, Value::Array(next));
        }
    }
}

/// Takes the hooks `matching` picks out of a settings file (Claude Code's, Codex's hooks.json or Antigravity's hooks.json,
/// laid out alike under `key`), an entry left with none going too, and returns each with where it was.
pub(super) fn take_out_hooks(file: &Path, key: &str, matching: &dyn Fn(&Value) -> bool) -> Vec<Value> {
    let mut taken: Vec<Value> = Vec::new();
    edit_json(file, false, |json| {
        taken.clear();
        let Some(Value::Object(hooks)) = json.get_mut(key) else { return false };
        let events: Vec<String> = hooks.keys().cloned().collect();
        for event in events {
            let Some(list) = hooks.get(&event).and_then(Value::as_array) else { continue };
            let mut left: Vec<Value> = Vec::new();
            for entry in list {
                let Some(all) = entry.get("hooks").and_then(Value::as_array) else {
                    left.push(entry.clone());
                    continue;
                };
                let picked: Vec<&Value> = all.iter().filter(|h| h.get("command").is_some_and(Value::is_string) && matching(h)).collect();
                if picked.is_empty() {
                    left.push(entry.clone());
                    continue;
                }
                for hook in &picked {
                    let mut r = json!({"file": file.to_string_lossy(), "key": key, "event": event, "hook": hook});
                    if let Some(m) = entry.get("matcher") {
                        r["matcher"] = m.clone();
                    }
                    taken.push(r);
                }
                let rest: Vec<Value> = all.iter().filter(|h| !picked.contains(h)).cloned().collect();
                if !rest.is_empty() {
                    let mut e = entry.clone();
                    e["hooks"] = Value::Array(rest);
                    left.push(e);
                }
            }
            if left.is_empty() && !list.is_empty() {
                hooks.shift_remove(&event);
            } else {
                hooks.insert(event, Value::Array(left));
            }
        }
        if hooks.is_empty() && !taken.is_empty() {
            json.shift_remove(key);
        }
        !taken.is_empty()
    });
    taken
}

pub(super) fn hook_word(s: &str) -> String {
    // Git Bash reads a Windows path with forward slashes as it is; single quotes keep spaces and the like in one word.
    if cfg!(windows) { shell_quote(&s.replace('\\', "/")) } else { shell_quote(s) }
}

/// A word for cmd.exe: what it would read as syntax escaped with ^.
pub(super) fn cmd_word(s: &str) -> String {
    s.chars()
        .flat_map(|c| if c.is_whitespace() || "^&()<>|,;=!'".contains(c) { vec!['^', c] } else { vec![c] })
        .collect()
}

impl Savers {
    /// What marks the app's caveman hooks: this build's folder, and the other builds' (they are the app's too).
    pub(super) fn has_mark(&self, cmd: &str) -> bool {
        let c = cmd.replace('\\', "/");
        c.contains(OLD_MARK) || c.contains(&format!("{}/", self.our_caveman().to_string_lossy().replace('\\', "/")))
    }

    pub(super) fn add_hook(&self, hooks: &mut Map<String, Value>, event: &str, command: &str) {
        self.remove_hook(hooks, event);
        // An event the user wrote as something else than a list stays theirs.
        if let Some(list) = hooks.entry(event).or_insert_with(|| json!([])).as_array_mut() {
            list.push(json!({"hooks": [{"type": "command", "command": command, "timeout": 5}]}));
        }
    }

    /// Takes the app's caveman hook out of an event, and the entry with it when nothing else is left in it.
    pub(super) fn remove_hook(&self, hooks: &mut Map<String, Value>, event: &str) {
        let Some(list) = hooks.get(event).and_then(Value::as_array).filter(|l| !l.is_empty()) else { return };
        let list: Vec<Value> = list
            .iter()
            .filter_map(|entry| {
                let Some(inner) = entry.get("hooks").and_then(Value::as_array) else { return Some(entry.clone()) };
                let kept: Vec<Value> = inner.iter().filter(|h| !self.has_mark(command_of(h))).cloned().collect();
                if kept.is_empty() && !inner.is_empty() {
                    return None;
                }
                let mut e = entry.clone();
                e["hooks"] = Value::Array(kept);
                Some(e)
            })
            .collect();
        if list.is_empty() {
            hooks.shift_remove(event);
        } else {
            hooks.insert(event.into(), Value::Array(list));
        }
    }

    /// Claude Code's settings with their hooks changed, the rest as they were (and the file untouched when nothing is).
    pub(super) fn edit_settings(&self, mut change: impl FnMut(&mut Map<String, Value>)) {
        edit_json(&self.settings_file(), true, |settings| {
            let had = settings.get("hooks").and_then(Value::as_object).is_some_and(|h| !h.is_empty());
            let Some(hooks) = settings.entry("hooks").or_insert_with(|| json!({})).as_object_mut() else {
                tracing::warn!("savers: the \"hooks\" in {} is no object, left as it is", self.settings_file().display());
                return false;
            };
            change(hooks);
            if hooks.is_empty() && had {
                settings.shift_remove("hooks");
            }
            settings.get("hooks").is_none_or(|h| had || h.as_object().is_some_and(|h| !h.is_empty()))
        });
    }
}
