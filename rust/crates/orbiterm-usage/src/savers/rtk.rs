//! RTK: the program, its newest version, and its hooks.
use super::*;

impl Savers {
    /// The rtk binary a user's hook runs: its path, or for a plain `rtk` the first of the places installers put it (rtk's
    /// own installer: ~/.local/bin).
    pub(super) fn rtk_binary(&self, bin: &str) -> Option<PathBuf> {
        let expanded = match bin.strip_prefix("~/").or_else(|| bin.strip_prefix("~\\")) {
            Some(rest) => self.home().join(rest),
            None => PathBuf::from(bin),
        };
        let name = expanded.file_name()?.to_string_lossy().to_lowercase();
        if name != "rtk" && !(cfg!(windows) && name == "rtk.exe") {
            return None;
        }
        if expanded.is_absolute() {
            if program::runs(&expanded) {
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
        program::find(&named, usual)
    }

    /// An rtk older than the app's, replaced by the app's where it lies, as rtk's installer updates it. Not one a package
    /// manager keeps (a link, Homebrew's Cellar, winget, Scoop, Chocolatey), nor the app's own.
    pub(super) fn refresh_rtk(&self, path: &Path) {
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

    pub(super) fn rtk_version(&self, bin: &Path) -> Option<Vec<u64>> {
        parse_version(&self.run(&["--version"], Some(bin)))
    }

    /// Claude Code updates a plugin by itself only from a marketplace with auto-update on: Anthropic's own by default, the
    /// rest once /plugin's "Enable auto-update" is chosen. This turns it on for the caveman plugin's, in the user's
    /// settings, where that switch writes it too. One the user turned off stays off.
    pub(super) fn auto_update(&self, name: &str) {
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

    /// Without rtk on the PATH the hook does nothing at all (guarded), and commands run as they are. The app's terminals
    /// have the app's folder on theirs; `~/.local/bin` gets a link to it (Windows: a copy) unless an rtk is there already.
    pub(super) fn place_rtk(&self, src: &Path) {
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
    pub(super) fn our_local_rtk(&self) -> bool {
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

    pub(super) fn remove_local_rtk(&self) {
        if self.our_local_rtk() {
            let _ = std::fs::remove_file(self.local_rtk());
        }
        let _ = std::fs::remove_file(self.local_mark());
    }

    /// Mac: the link in ~/.local/bin, when it is the app's.
    pub(super) fn remove_local_link(&self) {
        let link = self.local_rtk();
        if std::fs::read_link(&link).is_ok_and(|to| to == self.our_rtk()) {
            let _ = std::fs::remove_file(link);
        }
    }

    pub(super) fn install_rtk(&self) {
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

    pub(super) fn uninstall_rtk(&self) {
        if !program::runs(&self.our_rtk()) {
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
    pub(super) fn rewrite_rtk_hooks(&self, guarding: bool) {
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
    pub(super) fn run(&self, args: &[&str], bin: Option<&Path>) -> String {
        let mut cmd = std::process::Command::new(bin.map_or_else(|| self.our_rtk(), Path::to_path_buf));
        cmd.args(args)
            .env("CLAUDE_CONFIG_DIR", paths::claude())
            .env("CODEX_HOME", paths::codex())
            .env("HOME", self.home())
            .env("USERPROFILE", self.home());
        program::output(cmd, Duration::from_secs(30)).map(|(_, out)| String::from_utf8_lossy(&out).into_owned()).unwrap_or_default()
    }
}
