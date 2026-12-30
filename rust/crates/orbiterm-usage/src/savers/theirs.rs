//! The user's own RTK or Caveman: found, set aside while ours is on, and put back.
use super::*;

impl Savers {
    /// The data folder of another Orbiterm whose saver of this kind is the one set up in the tools' settings.
    pub(super) fn other_copy(&self, kind: Kind) -> Option<PathBuf> {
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
    pub(super) fn linked_copy(&self) -> Option<PathBuf> {
        let to = std::fs::read_link(self.local_rtk()).ok().filter(|to| to.ends_with(Path::new("bin").join(RTK)))?;
        let dir = to.parent()?.parent()?;
        copies::is_data_folder(dir).then(|| dir.to_path_buf())
    }

    /// The data folder of another Orbiterm whose caveman hook this command is (both files the app keeps there are).
    pub(super) fn other_caveman(&self, cmd: &str) -> Option<PathBuf> {
        let file = copies::path_in(cmd, "caveman/rules.md").or_else(|| copies::path_in(cmd, "caveman/remind.json"))?;
        let folder = file.parent()?;
        let there = exists(&folder.join("rules.md")) && exists(&folder.join("remind.json"));
        (there && !copies::same_path(folder, &self.our_caveman())).then(|| folder.parent().map(Path::to_path_buf)).flatten()
    }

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

    pub(super) fn is_their_caveman(&self, h: &Value) -> bool {
        let cmd = command_of(h);
        cmd.contains("caveman") && !self.has_mark(cmd) && self.other_caveman(cmd).is_none()
    }

    /// The app's own, beside the user's: only what is the app's goes (rtk's own uninstall would take the user's RTK.md
    /// along).
    pub(super) fn remove_ours(&self, kind: Kind) {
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

    /// The user's own out of the tools' settings, and what it takes to put it back: their rtk hooks (Claude Code's, Codex's
    /// and Antigravity's), the caveman plugin turned off as `claude plugin disable` leaves it, or its installer's hooks.
    pub(super) fn take_out(&self, kind: Kind) -> Value {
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

    pub(super) fn put_back(&self, kept: &Map<String, Value>) {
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
    pub(super) fn keep_current(&self, kind: Kind, theirs: &str) {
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
}
