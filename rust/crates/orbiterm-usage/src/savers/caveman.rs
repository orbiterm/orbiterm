//! Caveman: its rules in each tool.
use super::*;

pub(super) const CODEX_START: &str = "<!-- atalay-terminal: caveman -->";

pub(super) const CODEX_END: &str = "<!-- /atalay-terminal: caveman -->";

impl Savers {
    pub(super) fn agy_plugin_enabled(&self, name: &str) -> bool {
        if !self.agy_plugins().join(name).join("plugin.json").exists() {
            return false;
        }
        let config = read_object(&self.agy_config()).unwrap_or_default();
        config.get("plugins").and_then(|p| p.get(name)).and_then(|e| e.get("enabled")).and_then(Value::as_bool) != Some(false)
    }

    pub(super) fn set_agy_plugin(&self, name: &str, on: bool) -> bool {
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

    pub(super) fn our_agy_caveman(&self) -> bool {
        let root = read_object(&self.agy_caveman().join("hooks.json")).unwrap_or_default();
        root.get("caveman")
            .and_then(|c| c.get("PreInvocation"))
            .and_then(Value::as_array)
            .is_some_and(|l| l.iter().any(|h| self.has_mark(command_of(h))))
    }

    pub(super) fn codex_notes(&self) -> String {
        read_text(&paths::codex().join("AGENTS.md")).unwrap_or_default()
    }

    pub(super) fn install_caveman(&self) {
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
            self.add_hook(hooks, "SessionStart", &format!("cat {}", hook_word(&rules.to_string_lossy())));
            self.add_hook(hooks, "UserPromptSubmit", &format!("cat {}", hook_word(&remind.to_string_lossy())));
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
    pub(super) fn install_agy_caveman(&self, rules: &str, remind: &Path) {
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
            format!("cat {}", hook_word(&agy_remind.to_string_lossy()))
        };
        write_json(plugin.join("hooks.json"), json!({"caveman": {"PreInvocation": [{"type": "command", "command": command, "timeout": 5}]}}));
        self.set_agy_plugin("caveman", true);
    }

    pub(super) fn uninstall_caveman(&self) {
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

    /// Codex's AGENTS.md without the app's caveman notes, then with `block` at its end. One that can't be read as text stays
    /// as it is.
    pub(super) fn edit_codex_notes(&self, block: Option<&str>) {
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
}
