//! The token savers for the AI tools on this computer, both shipped in the app and on from its first launch that has them,
//! without asking; Settings turns each off (and on again).
//! - rtk (github.com/rtk-ai/rtk, Apache-2.0) shortens what commands print before Claude Code, Codex or Antigravity reads
//!   it: the app's copy goes to the app's folder (a path that outlives the app's updates) and sets itself up as `rtk init`
//!   does, a hook in Claude Code, its notes and hook in Codex, and its plugin in Antigravity. Off: `rtk init --uninstall`.
//! - caveman (github.com/JuliusBrussee/caveman, MIT) makes Claude Code, Codex and Antigravity answer tersely: its rules at
//!   the start of every session and a one-line reminder with every prompt (two hooks in Claude Code's settings that print
//!   the app's copies, no Node needed), the rules in Codex's AGENTS.md, and a plugin in Antigravity. Off: the hooks, the
//!   rules and the plugin go.
//!
//! One the user set up themselves (their own rtk hook, the caveman plugin or the hooks its installer wires) takes the
//! app's place and switches the same way: off takes it out of the tools' settings and keeps it, on puts it back as it was.
//! The app keeps it current too: an rtk older than the app's is replaced by it where it lies (rtk has no updater; one a
//! package manager keeps is theirs), and Claude Code updates the caveman plugin by itself (auto-update on for its
//! marketplace, as /plugin's "Enable auto-update" does).
//!
//! The Mac and Windows differ in where the hooks run (Claude Code's through `sh` on both, Codex's and Antigravity's through
//! `cmd.exe` on Windows, so each gets the guard in its own shell), in the rtk program's name and in how it is put on the
//! PATH (a link on the Mac, a copy on Windows).
//!
//! Savers another Orbiterm set up (`copies`; the installed app's, seen from a trial copy) are that copy's: they save tokens
//! in this one's terminals too, `auto_start` leaves them alone and `set` refuses, or each copy would put its own in the
//! other's place at every launch.

use crate::copies;
use crate::support::{self, edit_object, read_object, read_text, run_for_output, sh_quote, write_object};
use orbiterm_base::{paths, prefs};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Rtk,
    Caveman,
}

impl Kind {
    pub const ALL: [Kind; 2] = [Kind::Rtk, Kind::Caveman];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Rtk => "rtk",
            Kind::Caveman => "caveman",
        }
    }

    pub fn from_name(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == s)
    }

    /// Where the decision was kept before the decisions' file: a setting.
    fn legacy_key(self) -> &'static str {
        match self {
            Kind::Rtk => "tokenSavers",
            Kind::Caveman => "tokenSaverCaveman",
        }
    }
}

/// What the app ships.
#[derive(Clone, Debug, Default)]
pub struct Bundled {
    /// The rtk program.
    pub rtk: Option<PathBuf>,
    /// The folder with `rules.md`, `remind.json`, `LICENSE`.
    pub caveman: Option<PathBuf>,
}

/// What marks the app's rtk hooks (a word in the command that does nothing), so they come out again and nothing else does.
const GUARD_MARK: &str = "atalay-terminal-rtk";
/// What marks the Swift and Electron apps' caveman hooks; this build's own is its folder (see `Savers::marks`).
const OLD_MARK: &str = "atalay-terminal/caveman/";
const CODEX_START: &str = "<!-- atalay-terminal: caveman -->";
const CODEX_END: &str = "<!-- /atalay-terminal: caveman -->";
/// Codex's hook on Windows runs through cmd.exe: nothing printed when rtk isn't on the PATH.
const CODEX_GUARD: &str = "where /q rtk & if errorlevel 1 (more >nul) else (rtk hook codex)";
const OLD_CODEX_GUARD: &str = "where /q rtk && rtk hook codex || more >nul";
/// Antigravity runs a hook as Go does a program, `cmd /c "<command>"` with each double quote in it as \": a command here
/// can't hold one. Nothing printed lets the command through to Antigravity's own permissions.
const AGY_GUARD: &str = "where /q rtk & if errorlevel 1 (more >nul) else (rtk hook antigravity)";
const RTK: &str = if cfg!(windows) { "rtk.exe" } else { "rtk" };

pub struct Savers {
    bundled: Bundled,
    /// Every change to the tools' settings, one at a time.
    lock: parking_lot::Mutex<()>,
}

/// The installed app's data folder, once this app has its place: what that one set up is this app's to keep current and turn off.
fn replaced() -> Option<PathBuf> {
    option_env!("ORBITERM_RELEASE").and_then(|_| support::installed_data())
}

// MARK: Settings files

fn is_obj(v: &Value) -> bool {
    v.is_object()
}

/// Every hook object (one with a `command`) in a settings file: Claude Code's, Codex's hooks.json or Antigravity's
/// hooks.json under `key`.
fn hooks_of(file: &Path, key: &str) -> Vec<Value> {
    let Some(root) = read_object(file) else { return Vec::new() };
    let Some(hooks) = root.get(key).and_then(Value::as_object) else { return Vec::new() };
    hooks
        .values()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(|entry| entry.get("hooks").and_then(Value::as_array))
        .flatten()
        .filter(|h| h.get("command").is_some_and(Value::is_string))
        .cloned()
        .collect()
}

fn command_of(h: &Value) -> &str {
    h.get("command").and_then(Value::as_str).unwrap_or("")
}

/// A JSON settings file as `change` leaves it, written only when it says it changed something and it did
/// (`support::edit_object`: `change` may run more than once). A missing one is made only with `create`.
fn edit_json(file: &Path, create: bool, mut change: impl FnMut(&mut Map<String, Value>) -> bool) {
    let done = edit_object(file, create, |json| {
        let before = json.clone();
        change(json) && *json != before
    });
    if let Err(e) = done {
        tracing::warn!("savers: cannot write {}: {e}", file.display());
    }
}

fn words(cmd: &str) -> Vec<String> {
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

fn basename(p: &str) -> &str {
    p.rsplit(['/', '\\']).next().unwrap_or(p)
}

fn is_codex_guard(cmd: Option<&str>) -> bool {
    matches!(cmd, Some(c) if c == CODEX_GUARD || c == OLD_CODEX_GUARD)
}

/// The app's rtk hook for Codex: the guard in `commandWindows` on Windows, the guarded command elsewhere.
fn is_our_codex_rtk(h: &Value) -> bool {
    if cfg!(windows) { is_codex_guard(h.get("commandWindows").and_then(Value::as_str)) } else { command_of(h).contains(GUARD_MARK) }
}

fn is_our_agy_rtk_cmd(cmd: &str) -> bool {
    if cfg!(windows) { cmd == AGY_GUARD } else { cmd.contains(GUARD_MARK) }
}

/// `rtk hook claude` (with or without its path, quoted or not) or the rewrite script older rtks set up; not the app's.
fn is_rtk_hook(h: &Value) -> bool {
    let cmd = command_of(h);
    if cmd.contains(GUARD_MARK) || is_codex_guard(h.get("commandWindows").and_then(Value::as_str)) || cmd == AGY_GUARD {
        return false;
    }
    if cmd.contains("rtk-rewrite") {
        return true;
    }
    let w = words(cmd);
    w.len() >= 2 && basename(&w[0]).trim_end_matches(".exe").eq_ignore_ascii_case("rtk") && w[1] == "hook"
}

/// Without rtk on the PATH the guard prints nothing, which leaves the command to the tool's own permissions.
fn guarded(tool: &str) -> String {
    format!("sh -c 'command -v rtk >/dev/null 2>&1 && exec rtk hook {tool}; cat >/dev/null' {GUARD_MARK}")
}

/// Every hook command `from` in every event becomes `to`; the same hook twice in one event goes once.
fn rewrite(hooks: &mut Map<String, Value>, from: &str, to: &str) {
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
fn take_out_hooks(file: &Path, key: &str, matching: &dyn Fn(&Value) -> bool) -> Vec<Value> {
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

fn shell_quote(s: &str) -> String {
    // Git Bash reads a Windows path with forward slashes as it is; single quotes keep spaces and the like in one word.
    if cfg!(windows) { sh_quote(&s.replace('\\', "/")) } else { sh_quote(s) }
}

/// A word for cmd.exe: what it would read as syntax escaped with ^.
fn cmd_word(s: &str) -> String {
    s.chars()
        .flat_map(|c| if c.is_whitespace() || "^&()<>|,;=!'".contains(c) { vec!['^', c] } else { vec![c] })
        .collect()
}

fn file_hash(p: &Path) -> Option<[u8; 32]> {
    Some(Sha256::digest(std::fs::read(p).ok()?).into())
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(x), Ok(y)) if x.len() == y.len() => file_hash(a).is_some() && file_hash(a) == file_hash(b),
        _ => false,
    }
}

fn exists(p: &Path) -> bool {
    p.exists()
}

fn write_text(path: &Path, text: &str) {
    if let Err(e) = support::write_text(path, text) {
        tracing::warn!("savers: cannot write {}: {e}", path.display());
    }
}

/// A program put in another's place in one step: a hook running now finishes on the old one, and one that starts meanwhile
/// finds a whole program. Windows won't replace a running program, but lets it be moved aside.
fn place(src: &Path, to: &Path) -> std::io::Result<()> {
    let next = PathBuf::from(format!("{}.atalay-terminal", to.display()));
    let _ = std::fs::remove_file(&next);
    let done = std::fs::copy(src, &next).and_then(|_| {
        make_executable(&next);
        // A downloaded app's files are quarantined; this one is the app's own and runs from the tools' hooks.
        clear_quarantine(&next);
        std::fs::rename(&next, to).or_else(|e| {
            if !cfg!(windows) {
                return Err(e);
            }
            std::fs::rename(to, format!("{}.old-{}", to.display(), orbiterm_base::now_ms() as u64))?;
            std::fs::rename(&next, to)
        })
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&next);
    }
    done
}

/// `rtk --version`'s numbers ("rtk 1.1.0").
fn parse_version(text: &str) -> Option<Vec<u64>> {
    let number = text.trim().strip_prefix("rtk ")?.split_whitespace().next()?;
    number.split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()).collect()
}

fn older(a: &[u64], b: &[u64]) -> bool {
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x < y;
        }
    }
    false
}

#[cfg(target_os = "macos")]
fn clear_quarantine(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    if let Ok(p) = std::ffi::CString::new(path.as_os_str().as_bytes()) {
        // SAFETY: both strings are NUL-ended and live through the call.
        unsafe { libc::removexattr(p.as_ptr(), c"com.apple.quarantine".as_ptr(), 0) };
    }
}

#[cfg(not(target_os = "macos"))]
fn clear_quarantine(_path: &Path) {}

impl Savers {
    pub fn new(bundled: Bundled) -> Self {
        Savers { bundled, lock: parking_lot::Mutex::new(()) }
    }

    // MARK: where things are

    fn home(&self) -> &Path {
        paths::home()
    }
    fn settings_file(&self) -> PathBuf {
        paths::claude().join("settings.json")
    }
    fn codex_hooks(&self) -> PathBuf {
        paths::codex().join("hooks.json")
    }
    fn codex(&self) -> bool {
        paths::codex().exists()
    }
    fn gemini(&self) -> PathBuf {
        self.home().join(".gemini")
    }
    fn agy(&self) -> bool {
        ["antigravity-cli", "antigravity", "antigravity-ide"].iter().any(|d| self.gemini().join(d).exists())
    }
    fn agy_config(&self) -> PathBuf {
        self.gemini().join("config").join("config.json")
    }
    fn agy_plugins(&self) -> PathBuf {
        self.gemini().join("config").join("plugins")
    }
    fn agy_rtk_hooks(&self) -> PathBuf {
        self.agy_plugins().join("rtk").join("hooks.json")
    }
    fn agy_caveman(&self) -> PathBuf {
        self.agy_plugins().join("caveman")
    }

    /// The app's own rtk folder: the terminals have it on their PATH.
    pub fn bin_dir(&self) -> PathBuf {
        paths::data().join("bin")
    }
    fn our_rtk(&self) -> PathBuf {
        self.bin_dir().join(RTK)
    }
    fn local_rtk(&self) -> PathBuf {
        self.home().join(".local").join("bin").join(RTK)
    }
    /// On Windows: the SHA-256 of the copy put in ~/.local/bin, to tell it from one the user put there.
    fn local_mark(&self) -> PathBuf {
        self.bin_dir().join("local-rtk.sha256")
    }
    fn our_caveman(&self) -> PathBuf {
        paths::data().join("caveman")
    }
    fn decisions_file(&self) -> PathBuf {
        paths::data().join("token-savers.json")
    }

    /// What marks the app's caveman hooks: this build's folder, and the other builds' (they are the app's too).
    fn has_mark(&self, cmd: &str) -> bool {
        let c = cmd.replace('\\', "/");
        c.contains(OLD_MARK) || c.contains(&format!("{}/", self.our_caveman().to_string_lossy().replace('\\', "/")))
    }

    fn bundled_rtk(&self) -> Option<&Path> {
        self.bundled.rtk.as_deref().filter(|p| support::is_executable(p))
    }
    fn bundled_caveman(&self) -> Option<&Path> {
        self.bundled.caveman.as_deref().filter(|p| p.join("rules.md").exists())
    }

    // MARK: the decisions

    /// What the user decided for each, and what of their own the app took out when they turned it off. The Swift and
    /// Electron apps keep theirs in their own folder: read as a fallback, never written.
    fn record(&self, kind: Kind) -> Map<String, Value> {
        let from = |file: &Path| read_object(file).and_then(|m| m.get(kind.name()).and_then(Value::as_object).cloned());
        from(&self.decisions_file()).or_else(|| support::installed_data().and_then(|d| from(&d.join("token-savers.json")))).unwrap_or_default()
    }

    fn save_record(&self, kind: Kind, rec: Map<String, Value>) {
        let file = self.decisions_file();
        let Some(mut all) = read_object(&file) else { return };
        all.insert(kind.name().into(), Value::Object(rec));
        if let Err(e) = write_object(&file, &all) {
            tracing::warn!("savers: cannot save the decision: {e}");
        }
    }

    /// On or off as the user left it; None: not decided yet (the first launch that has it turns it on).
    fn decided(&self, kind: Kind) -> Option<bool> {
        self.record(kind).get("on").and_then(Value::as_bool).or_else(|| prefs::get(kind.legacy_key()).and_then(|v| v.as_bool()))
    }

    /// At a launch: each saver on unless the user turned it off. The user's own is kept current, and the app's goes out of
    /// its way (both would run). One another Orbiterm set up is left to it. Blocks: run it on a thread.
    pub fn auto_start(&self) {
        let _one = self.lock.lock();
        for kind in Kind::ALL {
            if !self.available_now(kind) {
                continue;
            }
            if let Some(dir) = self.other_copy(kind) {
                tracing::info!("savers: {} is set up by the Orbiterm in {}, left to it", kind.name(), dir.display());
                continue;
            }
            if let Some(theirs) = self.theirs(kind) {
                self.keep_current(kind, &theirs);
                if self.installed(kind) {
                    self.remove_ours(kind);
                }
            } else if self.decided(kind) != Some(false) && !self.synced(kind) {
                self.turn(kind, true);
            }
        }
    }

    pub fn available(&self, kind: Kind) -> bool {
        let _one = self.lock.lock();
        self.available_now(kind)
    }

    /// The data folder of another Orbiterm whose saver of this kind is the one set up in the tools' settings.
    fn other_copy(&self, kind: Kind) -> Option<PathBuf> {
        let claude = hooks_of(&self.settings_file(), "hooks");
        match kind {
            // Its hooks run the `rtk` on the PATH, so they are told by whose program is there.
            Kind::Rtk => {
                let set_up = claude.iter().any(|h| command_of(h).contains(GUARD_MARK)) || hooks_of(&self.codex_hooks(), "hooks").iter().any(is_our_codex_rtk);
                if !set_up || exists(&self.our_rtk()) {
                    return None;
                }
                let there = |d: &PathBuf| exists(&d.join("bin").join(RTK));
                self.linked_copy().filter(there).or_else(|| support::installed_data().filter(there))
            }
            Kind::Caveman => claude.iter().find_map(|h| self.other_caveman(command_of(h))),
        }
        .filter(|d| replaced().as_ref() != Some(d))
    }

    /// The data folder of the Orbiterm whose rtk ~/.local/bin links to, there or not.
    fn linked_copy(&self) -> Option<PathBuf> {
        let to = std::fs::read_link(self.local_rtk()).ok().filter(|to| to.ends_with(Path::new("bin").join(RTK)))?;
        let dir = to.parent()?.parent()?;
        copies::is_data_folder(dir).then(|| dir.to_path_buf())
    }

    /// The data folder of another Orbiterm whose caveman hook this command is (both files the app keeps there are).
    fn other_caveman(&self, cmd: &str) -> Option<PathBuf> {
        let file = copies::path_in(cmd, "caveman/rules.md").or_else(|| copies::path_in(cmd, "caveman/remind.json"))?;
        let folder = file.parent()?;
        let there = exists(&folder.join("rules.md")) && exists(&folder.join("remind.json"));
        (there && !copies::same_path(folder, &self.our_caveman())).then(|| folder.parent().map(Path::to_path_buf)).flatten()
    }

    fn available_now(&self, kind: Kind) -> bool {
        if self.theirs(kind).is_some() || self.record(kind).contains_key("kept") {
            return true;
        }
        match kind {
            Kind::Rtk => self.bundled_rtk().is_some(),
            Kind::Caveman => self.bundled_caveman().is_some(),
        }
    }

    /// Settings' switches. False, with nothing changed, when another Orbiterm set this one up: its own Settings turns it off
    /// (`state` says so: `other`). Blocks: run it on a thread.
    pub fn set(&self, kind: Kind, on: bool) -> bool {
        let _one = self.lock.lock();
        if self.other_copy(kind).is_some() {
            return false;
        }
        self.turn(kind, on);
        true
    }

    fn turn(&self, kind: Kind, on: bool) {
        let mut rec = self.record(kind);
        rec.insert("on".into(), json!(on));
        if on {
            // The user's own goes back as it was; without one, the app's.
            if let Some(Value::Object(kept)) = rec.remove("kept") {
                self.put_back(&kept);
            }
            if let Some(theirs) = self.theirs(kind) {
                self.keep_current(kind, &theirs);
            } else if !self.synced(kind) {
                self.install(kind);
            }
        } else if self.theirs(kind).is_some() {
            rec.insert("kept".into(), self.take_out(kind));
            if self.installed(kind) {
                self.remove_ours(kind);
            }
        } else if self.installed(kind) {
            if kind == Kind::Rtk && !self.our_agy_rtk() && self.set_agy_plugin("rtk", false) {
                rec.insert("kept".into(), json!({"agyPlugin": "rtk"}));
            } else if kind == Kind::Caveman && !self.our_agy_caveman() && self.set_agy_plugin("caveman", false) {
                rec.insert("kept".into(), json!({"agyPlugin": "caveman"}));
            }
            self.uninstall(kind);
        }
        self.save_record(kind, rec);
    }

    // MARK: what is set up

    /// What one the user set up themselves runs: their rtk hook's program, the caveman plugin, or "hooks" for the hooks
    /// caveman's installer wires into Claude Code's settings where its plugin wouldn't install.
    pub fn theirs(&self, kind: Kind) -> Option<String> {
        match kind {
            Kind::Rtk => {
                let own = hooks_of(&self.settings_file(), "hooks");
                if let Some(h) = own.iter().find(|h| is_rtk_hook(h)) {
                    return Some(words(command_of(h)).into_iter().next().unwrap_or_else(|| "rtk".into()));
                }
                if own.iter().any(|h| command_of(h).contains(GUARD_MARK)) {
                    return None;
                }
                let mut other = hooks_of(&self.codex_hooks(), "hooks");
                other.extend(hooks_of(&self.agy_rtk_hooks(), "rtk-rewrite"));
                other.iter().find(|h| is_rtk_hook(h)).map(|h| words(command_of(h)).into_iter().next().unwrap_or_else(|| "rtk".into()))
            }
            Kind::Caveman => {
                let root = read_object(&self.settings_file()).unwrap_or_default();
                if let Some(plugins) = root.get("enabledPlugins").and_then(Value::as_object)
                    && let Some(p) = plugins.iter().find(|(k, v)| k.starts_with("caveman@") && v.as_bool() == Some(true)) {
                        return Some(p.0.clone());
                    }
                hooks_of(&self.settings_file(), "hooks").iter().any(|h| self.is_their_caveman(h)).then(|| "hooks".to_owned())
            }
        }
    }

    fn is_their_caveman(&self, h: &Value) -> bool {
        let cmd = command_of(h);
        cmd.contains("caveman") && !self.has_mark(cmd) && self.other_caveman(cmd).is_none()
    }

    fn agy_plugin_enabled(&self, name: &str) -> bool {
        if !self.agy_plugins().join(name).join("plugin.json").exists() {
            return false;
        }
        let config = read_object(&self.agy_config()).unwrap_or_default();
        config.get("plugins").and_then(|p| p.get(name)).and_then(|e| e.get("enabled")).and_then(Value::as_bool) != Some(false)
    }

    fn set_agy_plugin(&self, name: &str, on: bool) -> bool {
        if !self.agy_plugins().join(name).join("plugin.json").exists() {
            return false;
        }
        let mut changed = false;
        edit_json(&self.agy_config(), true, |json| {
            if json.get("plugins").is_some_and(|p| !p.is_object()) {
                return false;
            }
            let mut plugins = json.get("plugins").and_then(Value::as_object).cloned().unwrap_or_default();
            let mut entry = plugins.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
            if entry.get("enabled").and_then(Value::as_bool).unwrap_or(true) == on {
                return false;
            }
            entry.insert("enabled".into(), json!(on));
            plugins.insert(name.into(), Value::Object(entry));
            json.insert("plugins".into(), Value::Object(plugins));
            changed = true;
            true
        });
        changed
    }

    fn our_agy_rtk(&self) -> bool {
        hooks_of(&self.agy_rtk_hooks(), "rtk-rewrite").iter().any(|h| is_our_agy_rtk_cmd(command_of(h)))
    }

    fn our_agy_caveman(&self) -> bool {
        let root = read_object(&self.agy_caveman().join("hooks.json")).unwrap_or_default();
        root.get("caveman")
            .and_then(|c| c.get("PreInvocation"))
            .and_then(Value::as_array)
            .is_some_and(|l| l.iter().any(|h| self.has_mark(command_of(h))))
    }

    fn codex_notes(&self) -> String {
        read_text(&paths::codex().join("AGENTS.md")).unwrap_or_default()
    }

    /// Whether the app's own is set up: its hook in Claude Code's settings, Codex's hooks or Antigravity's plugins.
    fn installed(&self, kind: Kind) -> bool {
        match kind {
            Kind::Rtk => {
                hooks_of(&self.settings_file(), "hooks").iter().any(|h| command_of(h).contains(GUARD_MARK))
                    || hooks_of(&self.codex_hooks(), "hooks").iter().any(is_our_codex_rtk)
                    || (self.our_agy_rtk() && self.agy_plugin_enabled("rtk"))
                    || (self.theirs(Kind::Rtk).is_none() && self.agy_plugin_enabled("rtk"))
            }
            Kind::Caveman => {
                hooks_of(&self.settings_file(), "hooks").iter().any(|h| self.has_mark(command_of(h)))
                    || self.codex_notes().contains(CODEX_START)
                    || (self.our_agy_caveman() && self.agy_plugin_enabled("caveman"))
                    || (self.theirs(Kind::Caveman).is_none() && self.agy_plugin_enabled("caveman"))
            }
        }
    }

    /// Whether the app's copy and every installed tool's hook/plugin are current (a tool installed later gets it too).
    fn synced(&self, kind: Kind) -> bool {
        let claude = hooks_of(&self.settings_file(), "hooks");
        let ours_in_claude = match kind {
            Kind::Rtk => claude.iter().any(|h| command_of(h).contains(GUARD_MARK)),
            Kind::Caveman => claude.iter().any(|h| self.has_mark(command_of(h))),
        };
        if !ours_in_claude {
            return false;
        }
        match kind {
            Kind::Rtk => {
                if let Some(src) = self.bundled_rtk() {
                    if !same_file(src, &self.our_rtk()) {
                        return false;
                    }
                    if cfg!(windows) && (!exists(&self.local_rtk()) || self.our_local_rtk()) && !same_file(src, &self.local_rtk()) {
                        return false;
                    }
                }
                if self.codex() && !hooks_of(&self.codex_hooks(), "hooks").iter().any(is_our_codex_rtk) {
                    return false;
                }
                if self.agy()
                    && ((!self.our_agy_rtk() && !self.agy_plugins().join("rtk").join("plugin.json").exists()) || !self.agy_plugin_enabled("rtk"))
                {
                    return false;
                }
                true
            }
            Kind::Caveman => {
                if let Some(src) = self.bundled_caveman()
                    && !same_file(&src.join("rules.md"), &self.our_caveman().join("rules.md")) {
                        return false;
                    }
                if self.codex() && !self.codex_notes().contains(CODEX_START) {
                    return false;
                }
                if self.agy() && (!self.agy_caveman().exists() || !self.agy_plugin_enabled("caveman")) {
                    return false;
                }
                true
            }
        }
    }

    fn install(&self, kind: Kind) {
        match kind {
            Kind::Rtk => self.install_rtk(),
            Kind::Caveman => self.install_caveman(),
        }
    }

    fn uninstall(&self, kind: Kind) {
        match kind {
            Kind::Rtk => self.uninstall_rtk(),
            Kind::Caveman => self.uninstall_caveman(),
        }
    }

    /// The app's own, beside the user's: only what is the app's goes (rtk's own uninstall would take the user's RTK.md
    /// along).
    fn remove_ours(&self, kind: Kind) {
        match kind {
            Kind::Caveman => self.uninstall_caveman(),
            Kind::Rtk => {
                take_out_hooks(&self.settings_file(), "hooks", &|h| command_of(h).contains(GUARD_MARK));
                take_out_hooks(&self.codex_hooks(), "hooks", &is_our_codex_rtk);
                if self.our_agy_rtk() {
                    let _ = std::fs::remove_dir_all(self.agy_plugins().join("rtk"));
                }
                if cfg!(windows) {
                    let user_bin = self.theirs(Kind::Rtk).and_then(|t| self.rtk_binary(&t));
                    if user_bin.is_none_or(|b| b != self.local_rtk()) {
                        self.remove_local_rtk();
                    }
                } else {
                    self.remove_local_link();
                }
            }
        }
    }

    // MARK: The user's own

    /// The user's own out of the tools' settings, and what it takes to put it back: their rtk hooks (Claude Code's, Codex's
    /// and Antigravity's), the caveman plugin turned off as `claude plugin disable` leaves it, or its installer's hooks.
    fn take_out(&self, kind: Kind) -> Value {
        match kind {
            Kind::Rtk => {
                let mut hooks = take_out_hooks(&self.settings_file(), "hooks", &is_rtk_hook);
                hooks.extend(take_out_hooks(&self.codex_hooks(), "hooks", &is_rtk_hook));
                hooks.extend(take_out_hooks(&self.agy_rtk_hooks(), "rtk-rewrite", &is_rtk_hook));
                let mut out = json!({"hooks": hooks});
                if self.set_agy_plugin("rtk", false) {
                    out["agyPlugin"] = json!("rtk");
                }
                out
            }
            Kind::Caveman => {
                let mut plugins: Vec<String> = Vec::new();
                edit_json(&self.settings_file(), false, |json| {
                    let mut enabled = json.get("enabledPlugins").and_then(Value::as_object).cloned().unwrap_or_default();
                    plugins = enabled.iter().filter(|(k, v)| k.starts_with("caveman@") && v.as_bool() == Some(true)).map(|(k, _)| k.clone()).collect();
                    for p in &plugins {
                        enabled.insert(p.clone(), json!(false));
                    }
                    json.insert("enabledPlugins".into(), Value::Object(enabled));
                    !plugins.is_empty()
                });
                let hooks = take_out_hooks(&self.settings_file(), "hooks", &|h| self.is_their_caveman(h));
                let mut out = json!({"plugins": plugins, "hooks": hooks});
                if !self.our_agy_caveman() && self.set_agy_plugin("caveman", false) {
                    out["agyPlugin"] = json!("caveman");
                }
                out
            }
        }
    }

    fn put_back(&self, kept: &Map<String, Value>) {
        if let Some(plugin) = kept.get("agyPlugin").and_then(Value::as_str) {
            self.set_agy_plugin(plugin, true);
        }
        if let Some(plugins) = kept.get("plugins").and_then(Value::as_array).filter(|p| !p.is_empty()) {
            edit_json(&self.settings_file(), false, |json| {
                if json.get("enabledPlugins").is_some_and(|p| !p.is_object()) {
                    return false;
                }
                let mut enabled = json.get("enabledPlugins").and_then(Value::as_object).cloned().unwrap_or_default();
                for p in plugins.iter().filter_map(Value::as_str) {
                    enabled.insert(p.into(), json!(true));
                }
                json.insert("enabledPlugins".into(), Value::Object(enabled));
                true
            });
        }
        let mut by_file: Vec<(String, Vec<&Value>)> = Vec::new();
        for r in kept.get("hooks").and_then(Value::as_array).into_iter().flatten().filter(|r| is_obj(r)) {
            let Some(file) = r.get("file").and_then(Value::as_str).filter(|f| !f.is_empty()) else { continue };
            match by_file.iter_mut().find(|(f, _)| f == file) {
                Some((_, list)) => list.push(r),
                None => by_file.push((file.to_owned(), vec![r])),
            }
        }
        for (file, taken) in by_file {
            edit_json(Path::new(&file), true, |json| {
                for r in &taken {
                    let key = r.get("key").and_then(Value::as_str).unwrap_or("hooks");
                    if json.get(key).is_some_and(|h| !h.is_object()) {
                        continue;
                    }
                    let mut all = json.get(key).and_then(Value::as_object).cloned().unwrap_or_default();
                    let (Some(event), Some(hook)) = (r.get("event").and_then(Value::as_str), r.get("hook").filter(|h| h.is_object())) else { continue };
                    let Some(cmd) = hook.get("command").and_then(Value::as_str) else { continue };
                    let mut entries = all.get(event).and_then(Value::as_array).cloned().unwrap_or_default();
                    // Set up again by the user meanwhile: not twice.
                    if entries.iter().any(|e| e.get("hooks").and_then(Value::as_array).is_some_and(|h| h.iter().any(|h| command_of(h) == cmd))) {
                        continue;
                    }
                    let mut entry = json!({"hooks": [hook]});
                    if let Some(m) = r.get("matcher").filter(|m| !m.is_null()) {
                        entry["matcher"] = m.clone();
                    }
                    entries.push(entry);
                    all.insert(event.into(), Value::Array(entries));
                    json.insert(key.into(), Value::Object(all));
                }
                true
            });
        }
    }

    /// The user's own, current.
    fn keep_current(&self, kind: Kind, theirs: &str) {
        match kind {
            Kind::Rtk => {
                if let Some(bin) = self.rtk_binary(theirs) {
                    self.refresh_rtk(&bin);
                }
            }
            Kind::Caveman => {
                if let Some((_, marketplace)) = theirs.rsplit_once('@') {
                    self.auto_update(marketplace);
                }
            }
        }
    }

    /// The rtk binary a user's hook runs: its path, or for a plain `rtk` the first of the places installers put it (rtk's
    /// own installer: ~/.local/bin).
    fn rtk_binary(&self, bin: &str) -> Option<PathBuf> {
        let expanded = match bin.strip_prefix("~/").or_else(|| bin.strip_prefix("~\\")) {
            Some(rest) => self.home().join(rest),
            None => PathBuf::from(bin),
        };
        let name = expanded.file_name()?.to_string_lossy().to_lowercase();
        if name != "rtk" && !(cfg!(windows) && name == "rtk.exe") {
            return None;
        }
        if expanded.is_absolute() {
            if support::is_executable(&expanded) {
                return Some(expanded);
            }
            let with_exe = PathBuf::from(format!("{}.exe", expanded.display()));
            return (cfg!(windows) && !name.ends_with(".exe") && with_exe.exists()).then_some(with_exe);
        }
        let places = [
            self.home().join(".local").join("bin"),
            self.home().join(".cargo").join("bin"),
            PathBuf::from("/opt/homebrew/bin"),
            PathBuf::from("/usr/local/bin"),
        ];
        let usual = if cfg!(windows) { &places[..2] } else { &places[..] };
        let named = [RTK];
        support::find_program(&named, usual)
    }

    /// An rtk older than the app's, replaced by the app's where it lies, as rtk's installer updates it. Not one a package
    /// manager keeps (a link, Homebrew's Cellar, winget, Scoop, Chocolatey), nor the app's own.
    fn refresh_rtk(&self, path: &Path) {
        let Some(src) = self.bundled_rtk() else { return };
        if path == self.our_rtk() {
            return;
        }
        let text = path.to_string_lossy().replace('\\', "/");
        if text.contains("/Cellar/") || (cfg!(windows) && ["/winget/", "/scoop/", "/chocolatey/"].iter().any(|m| text.to_lowercase().contains(m))) {
            return;
        }
        if !std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
            return;
        }
        let Some(dir) = path.parent() else { return };
        if !cfg!(windows) && !dir_writable(dir) {
            return;
        }
        // What an earlier update moved aside (it was running, so it couldn't be deleted then) goes now.
        let aside = format!("{}.old-", path.file_name().unwrap_or_default().to_string_lossy());
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with(&aside) {
                let _ = std::fs::remove_file(e.path());
            }
        }
        let (Some(theirs), Some(ours)) = (self.rtk_version(path), self.rtk_version(src)) else { return };
        if !older(&theirs, &ours) {
            return;
        }
        if let Err(e) = place(src, path) {
            tracing::warn!("savers: cannot update {}: {e}", path.display());
        }
    }

    fn rtk_version(&self, bin: &Path) -> Option<Vec<u64>> {
        parse_version(&self.run(&["--version"], Some(bin)))
    }

    /// Claude Code updates a plugin by itself only from a marketplace with auto-update on: Anthropic's own by default, the
    /// rest once /plugin's "Enable auto-update" is chosen. This turns it on for the caveman plugin's, in the user's
    /// settings, where that switch writes it too. One the user turned off stays off.
    fn auto_update(&self, name: &str) {
        let known = read_object(&paths::claude().join("plugins").join("known_marketplaces.json")).and_then(|m| m.get(name).cloned());
        if known.as_ref().and_then(|k| k.get("autoUpdate")).is_some() {
            return;
        }
        edit_json(&self.settings_file(), false, |json| {
            if json.get("extraKnownMarketplaces").is_some_and(|m| !m.is_object()) {
                return false;
            }
            let mut all = json.get("extraKnownMarketplaces").and_then(Value::as_object).cloned().unwrap_or_default();
            let mut entry = all.get(name).and_then(Value::as_object).cloned().unwrap_or_default();
            if !entry.contains_key("source") {
                // Recorded only by Claude Code (an older install): declared here too, from the same source.
                let Some(source) = known.as_ref().and_then(|k| k.get("source")) else { return false };
                entry.insert("source".into(), source.clone());
            }
            if entry.contains_key("autoUpdate") {
                return false;
            }
            entry.insert("autoUpdate".into(), json!(true));
            all.insert(name.into(), Value::Object(entry));
            json.insert("extraKnownMarketplaces".into(), Value::Object(all));
            true
        });
    }

    // MARK: rtk

    /// Without rtk on the PATH the hook does nothing at all (guarded), and commands run as they are. The app's terminals
    /// have the app's folder on theirs; `~/.local/bin` gets a link to it (Windows: a copy) unless an rtk is there already.
    fn place_rtk(&self, src: &Path) {
        let bin = self.bin_dir();
        let _ = std::fs::create_dir_all(&bin);
        if cfg!(windows) {
            for e in std::fs::read_dir(&bin).into_iter().flatten().flatten() {
                if e.file_name().to_string_lossy().starts_with("rtk.exe.old-") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        let ours = self.our_rtk();
        let update_local = cfg!(windows) && (!exists(&self.local_rtk()) || self.our_local_rtk());
        if !same_file(src, &ours) {
            if let Err(e) = place(src, &ours) {
                tracing::warn!("savers: cannot copy rtk: {e}");
            }
            if let Some(licence) = src.parent().map(|d| d.join("rtk-LICENSE")).filter(|l| l.exists()) {
                let _ = std::fs::copy(licence, bin.join("rtk-LICENSE"));
            }
        }
        if update_local {
            let local = self.local_rtk();
            let Some(dir) = local.parent() else { return };
            let _ = std::fs::create_dir_all(dir);
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if e.file_name().to_string_lossy().starts_with("rtk.exe.old-") {
                    let _ = std::fs::remove_file(e.path());
                }
            }
            if !same_file(&ours, &local)
                && let Err(e) = place(&ours, &local) {
                    tracing::warn!("savers: cannot copy rtk to {}: {e}", local.display());
                }
            if let Some(h) = file_hash(&local) {
                write_text(&self.local_mark(), &format!("{}\n", hex(&h)));
            }
        }
    }

    /// Windows: whether ~/.local/bin/rtk.exe is the copy the app placed there (tracked by its SHA-256, or matching ours).
    fn our_local_rtk(&self) -> bool {
        let local = self.local_rtk();
        if !exists(&local) {
            return false;
        }
        let old = || read_text(&replaced()?.join("bin").join("local-rtk.sha256"));
        if let Some(mark) = read_text(&self.local_mark()).or_else(old).map(|m| m.trim().to_owned()).filter(|m| !m.is_empty()) {
            return file_hash(&local).map(|h| hex(&h)) == Some(mark);
        }
        exists(&self.our_rtk()) && same_file(&local, &self.our_rtk())
    }

    fn remove_local_rtk(&self) {
        if self.our_local_rtk() {
            let _ = std::fs::remove_file(self.local_rtk());
        }
        let _ = std::fs::remove_file(self.local_mark());
    }

    /// Mac: the link in ~/.local/bin, when it is the app's.
    fn remove_local_link(&self) {
        let link = self.local_rtk();
        if std::fs::read_link(&link).is_ok_and(|to| to == self.our_rtk()) {
            let _ = std::fs::remove_file(link);
        }
    }

    fn install_rtk(&self) {
        let Some(src) = self.bundled_rtk().map(Path::to_path_buf) else { return };
        self.place_rtk(&src);
        // rtk knows its hook only as it writes it: plain while it looks, or it puts a second one in.
        self.rewrite_rtk_hooks(false);
        self.run(&["init", "-g", "--auto-patch"], None);
        if self.codex() {
            self.run(&["init", "-g", "--codex"], None);
        }
        if self.agy() {
            if !self.agy_plugins().join("rtk").join("plugin.json").exists() || self.our_agy_rtk() {
                self.run(&["init", "-g", "--agent", "antigravity"], None);
            }
            self.set_agy_plugin("rtk", true);
        }
        #[cfg(unix)]
        {
            let link = self.local_rtk();
            // One left by an Orbiterm that is gone, or to the one this app takes the place of.
            if self.linked_copy().is_some_and(|d| !exists(&link) || replaced() == Some(d)) {
                let _ = std::fs::remove_file(&link);
            }
            if std::fs::symlink_metadata(&link).is_err() {
                if let Some(dir) = link.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Err(e) = std::os::unix::fs::symlink(self.our_rtk(), &link) {
                    tracing::warn!("savers: cannot link rtk into {}: {e}", link.display());
                }
            }
        }
        self.rewrite_rtk_hooks(true);
    }

    fn uninstall_rtk(&self) {
        if !support::is_executable(&self.our_rtk()) {
            return self.remove_ours(Kind::Rtk);
        }
        let had_our_agy = self.our_agy_rtk();
        // rtk takes out the hooks it knows, the plain ones.
        self.rewrite_rtk_hooks(false);
        self.run(&["init", "-g", "--uninstall"], None);
        if self.codex() {
            self.run(&["init", "-g", "--codex", "--uninstall"], None);
        }
        if had_our_agy {
            self.run(&["init", "-g", "--agent", "antigravity", "--uninstall"], None);
        }
        if cfg!(windows) {
            self.remove_local_rtk();
        } else {
            self.remove_local_link();
        }
    }

    /// rtk's hooks in Claude Code's settings, Codex's hooks.json and Antigravity's rtk plugin, guarded (`guarding`) or plain
    /// again.
    fn rewrite_rtk_hooks(&self, guarding: bool) {
        let swap = |hooks: &mut Map<String, Value>, tool: &str, safe: &str| {
            let plain = format!("rtk hook {tool}");
            if guarding { rewrite(hooks, &plain, safe) } else { rewrite(hooks, safe, &plain) }
        };
        edit_json(&self.settings_file(), false, |json| {
            let Some(Value::Object(hooks)) = json.get_mut("hooks") else { return false };
            swap(hooks, "claude", &guarded("claude"));
            true
        });
        if cfg!(windows) {
            // Codex reads `commandWindows` on Windows, beside the plain command.
            edit_json(&self.codex_hooks(), false, |json| {
                let Some(Value::Object(hooks)) = json.get_mut("hooks") else { return false };
                for entry in hooks.values_mut().filter_map(Value::as_array_mut).flatten() {
                    for h in entry.get_mut("hooks").and_then(Value::as_array_mut).into_iter().flatten() {
                        if command_of(h) != "rtk hook codex" {
                            continue;
                        }
                        if guarding {
                            h["commandWindows"] = json!(CODEX_GUARD);
                        } else if is_codex_guard(h.get("commandWindows").and_then(Value::as_str))
                            && let Some(o) = h.as_object_mut() {
                                o.shift_remove("commandWindows");
                            }
                    }
                }
                true
            });
        } else {
            edit_json(&self.codex_hooks(), false, |json| {
                let Some(Value::Object(hooks)) = json.get_mut("hooks") else { return false };
                swap(hooks, "codex", &guarded("codex"));
                true
            });
        }
        edit_json(&self.agy_rtk_hooks(), false, |json| {
            let Some(Value::Object(hooks)) = json.get_mut("rtk-rewrite") else { return false };
            let safe = if cfg!(windows) { AGY_GUARD.to_owned() } else { guarded("antigravity") };
            swap(hooks, "antigravity", &safe);
            true
        });
    }

    /// Runs the app's rtk (or `bin`) with these arguments; what it printed. Nothing can hold it for longer than 30 s.
    fn run(&self, args: &[&str], bin: Option<&Path>) -> String {
        let mut cmd = std::process::Command::new(bin.map_or_else(|| self.our_rtk(), Path::to_path_buf));
        cmd.args(args)
            .env("CLAUDE_CONFIG_DIR", paths::claude())
            .env("CODEX_HOME", paths::codex())
            .env("HOME", self.home())
            .env("USERPROFILE", self.home());
        run_for_output(cmd, Duration::from_secs(30)).map(|(_, out)| String::from_utf8_lossy(&out).into_owned()).unwrap_or_default()
    }

    // MARK: caveman

    fn install_caveman(&self) {
        let Some(src) = self.bundled_caveman().map(Path::to_path_buf) else { return };
        let ours = self.our_caveman();
        let _ = std::fs::create_dir_all(&ours);
        for name in ["rules.md", "remind.json", "LICENSE"] {
            match std::fs::read_to_string(src.join(name)) {
                Ok(text) => write_text(&ours.join(name), &text),
                Err(e) => tracing::warn!("savers: cannot copy {name}: {e}"),
            }
        }
        let rules = ours.join("rules.md");
        let remind = ours.join("remind.json");
        self.edit_settings(|hooks| {
            self.add_hook(hooks, "SessionStart", &format!("cat {}", shell_quote(&rules.to_string_lossy())));
            self.add_hook(hooks, "UserPromptSubmit", &format!("cat {}", shell_quote(&remind.to_string_lossy())));
        });
        let text = read_text(&rules).map(|t| t.trim().to_owned());
        if self.codex()
            && let Some(text) = &text {
                let block = format!("{CODEX_START}\n{text}\n{CODEX_END}\n");
                self.edit_codex_notes(Some(&block));
            }
        if self.agy()
            && let Some(text) = &text {
                self.install_agy_caveman(text, &remind);
            }
    }

    /// Antigravity's caveman plugin: its rules at the start of every session, its skill, and the one-line reminder before
    /// every prompt (`PreInvocation`). One the user installed themselves stays theirs.
    fn install_agy_caveman(&self, rules: &str, remind: &Path) {
        let plugin = self.agy_caveman();
        if plugin.exists() && !self.our_agy_caveman() {
            self.set_agy_plugin("caveman", true);
            return;
        }
        let agy_remind = self.our_caveman().join("agy-remind.json");
        let prompt = read_object(remind)
            .and_then(|r| r.get("hookSpecificOutput")?.get("additionalContext")?.as_str().map(str::to_owned));
        if let Some(prompt) = prompt {
            write_text(&agy_remind, &format!("{}\n", json!({"injectSteps": [{"ephemeralMessage": prompt}]})));
        }
        let rules_dir = plugin.join("rules");
        let skill_dir = plugin.join("skills").join("caveman");
        let _ = std::fs::create_dir_all(&rules_dir);
        let _ = std::fs::create_dir_all(&skill_dir);
        let desc = "Terse caveman responses that cut output tokens while keeping full technical accuracy.";
        let write_json = |path: PathBuf, v: Value| {
            if let Value::Object(m) = v
                && let Err(e) = write_object(&path, &m) {
                    tracing::warn!("savers: cannot write {}: {e}", path.display());
                }
        };
        write_json(
            plugin.join("plugin.json"),
            json!({"name": "caveman", "version": "1.0.0", "description": desc, "repository": "https://github.com/JuliusBrussee/caveman"}),
        );
        write_text(&rules_dir.join("AGENTS.md"), &format!("{CODEX_START}\n{rules}\n{CODEX_END}\n"));
        write_text(&skill_dir.join("SKILL.md"), &format!("---\nname: caveman\ndescription: {desc}\n---\n\n{rules}\n"));
        // On Windows no quotes around the path (AGY_GUARD says why): its spaces escaped, read by `more`, as `type` won't
        // take those.
        let command = if cfg!(windows) {
            format!("more < {}", cmd_word(&agy_remind.to_string_lossy()))
        } else {
            format!("cat {}", shell_quote(&agy_remind.to_string_lossy()))
        };
        write_json(plugin.join("hooks.json"), json!({"caveman": {"PreInvocation": [{"type": "command", "command": command, "timeout": 5}]}}));
        self.set_agy_plugin("caveman", true);
    }

    fn uninstall_caveman(&self) {
        self.edit_settings(|hooks| {
            for event in ["SessionStart", "UserPromptSubmit"] {
                self.remove_hook(hooks, event);
            }
        });
        self.edit_codex_notes(None);
        if self.our_agy_caveman() {
            let _ = std::fs::remove_dir_all(self.agy_caveman());
        }
        let _ = std::fs::remove_dir_all(self.our_caveman());
    }

    fn add_hook(&self, hooks: &mut Map<String, Value>, event: &str, command: &str) {
        self.remove_hook(hooks, event);
        // An event the user wrote as something else than a list stays theirs.
        if let Some(list) = hooks.entry(event).or_insert_with(|| json!([])).as_array_mut() {
            list.push(json!({"hooks": [{"type": "command", "command": command, "timeout": 5}]}));
        }
    }

    /// Takes the app's caveman hook out of an event, and the entry with it when nothing else is left in it.
    fn remove_hook(&self, hooks: &mut Map<String, Value>, event: &str) {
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
    fn edit_settings(&self, mut change: impl FnMut(&mut Map<String, Value>)) {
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

    /// Codex's AGENTS.md without the app's caveman notes, then with `block` at its end. One that can't be read as text stays
    /// as it is.
    fn edit_codex_notes(&self, block: Option<&str>) {
        let file = paths::codex().join("AGENTS.md");
        let old = match std::fs::read_to_string(&file) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return tracing::warn!("savers: cannot read {}, left as it is: {e}", file.display()),
        };
        let mut text = old.clone();
        if let Some(a) = text.find(CODEX_START)
            && let Some(b) = text[a..].find(CODEX_END).map(|b| a + b) {
                // The notes go with the line break put before them and the one after.
                let (mut lo, mut hi) = (a, b + CODEX_END.len());
                if text[..lo].ends_with('\n') {
                    lo -= 1;
                }
                if text[..lo].ends_with('\r') {
                    lo -= 1;
                }
                if text[hi..].starts_with('\r') {
                    hi += 1;
                }
                if text[hi..].starts_with('\n') {
                    hi += 1;
                }
                text.replace_range(lo..hi, "");
            }
        let next = block.map_or_else(|| text.clone(), |b| format!("{text}\n{b}"));
        if next == old {
            return;
        }
        // A file only the app's notes were in goes with them (a link stays, to an empty file).
        if next.trim().is_empty() && !std::fs::symlink_metadata(&file).is_ok_and(|m| m.is_symlink()) {
            let _ = std::fs::remove_file(&file);
            return;
        }
        write_text(&file, &next);
    }

    // MARK: Settings

    /// For Settings: each saver's state, and what rtk saved so far (its `gain`):
    /// `{rtk: {available, on, saved?, pct?, commands?, other?}, caveman: {available, on, other?}}`; `other`: another Orbiterm set
    /// it up, and it is switched there.
    pub fn state(&self) -> Value {
        let _one = self.lock.lock();
        let mut out = Map::new();
        for kind in Kind::ALL {
            let theirs = self.theirs(kind);
            let other = self.other_copy(kind);
            let on = theirs.is_some() || other.is_some() || self.installed(kind);
            let mut s = json!({"available": other.is_some() || self.available_now(kind), "on": on});
            if other.is_some() {
                s["other"] = json!(true);
            }
            if kind == Kind::Rtk && on {
                let bin = theirs.as_deref().and_then(|t| self.rtk_binary(t)).or_else(|| {
                    let rtk = other.as_ref().map_or_else(|| self.our_rtk(), |d| d.join("bin").join(RTK));
                    support::is_executable(&rtk).then_some(rtk)
                });
                if let Some(bin) = bin {
                    let text = self.run(&["gain", "--format", "json"], Some(&bin));
                    if let Some(sum) = serde_json::from_str::<Value>(&text).ok().and_then(|j| j.get("summary").cloned()) {
                        s["saved"] = sum.get("total_saved").cloned().unwrap_or(Value::Null);
                        s["pct"] = sum.get("avg_savings_pct").cloned().unwrap_or(Value::Null);
                        s["commands"] = sum.get("total_commands").cloned().unwrap_or(Value::Null);
                    }
                }
            }
            out.insert(kind.name().into(), s);
        }
        Value::Object(out)
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn make_executable(p: &Path) {
    support::make_executable(p);
}

#[cfg(unix)]
fn dir_writable(dir: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    std::ffi::CString::new(dir.as_os_str().as_bytes())
        // SAFETY: the string is NUL-ended and lives through the call.
        .is_ok_and(|p| unsafe { libc::access(p.as_ptr(), libc::W_OK) } == 0)
}

#[cfg(not(unix))]
fn dir_writable(_dir: &Path) -> bool {
    true
}
