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

mod caveman;
mod files;
mod hooks;
mod rtk;
mod theirs;

use caveman::*;
use files::*;
use hooks::*;

use crate::copies;
use crate::support::{self, edit_object, read_object, read_text, write_object};
use orbiterm_base::program;
use orbiterm_base::shell::shell_quote;
use orbiterm_base::text::hex;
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

    fn bundled_rtk(&self) -> Option<&Path> {
        self.bundled.rtk.as_deref().filter(|p| program::runs(p))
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

    fn our_agy_rtk(&self) -> bool {
        hooks_of(&self.agy_rtk_hooks(), "rtk-rewrite").iter().any(|h| is_our_agy_rtk_cmd(command_of(h)))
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

    // MARK: Settings

    /// For Settings: each saver's state, and what rtk saved so far (its `gain`):
    /// `{rtk: {available, on, saved?, pct?, commands?, other?}, caveman: {available, on, other?}}`; `other`: another Orbiterm set
    /// it up, and it is switched there. Without `savings` rtk isn't started: `gain` reads its whole history.
    pub fn state(&self, savings: bool) -> Value {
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
            if kind == Kind::Rtk && on && savings {
                let bin = theirs.as_deref().and_then(|t| self.rtk_binary(t)).or_else(|| {
                    let rtk = other.as_ref().map_or_else(|| self.our_rtk(), |d| d.join("bin").join(RTK));
                    program::runs(&rtk).then_some(rtk)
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
