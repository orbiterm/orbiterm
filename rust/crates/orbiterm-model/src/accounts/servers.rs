//! The MCP servers in the accounts' configs.
use super::*;

impl ClaudeAccounts {
    /// Where Claude Code keeps an account's user-level MCP servers: `<CLAUDE_CONFIG_DIR>/.claude.json`; the default account's is
    /// `~/.claude.json` (or inside CLAUDE_CONFIG_DIR when the app itself was started with it set).
    pub fn config_file(a: &ClaudeAccount) -> PathBuf {
        if let Some(dir) = &a.dir {
            return Path::new(dir).join(".claude.json");
        }
        if std::env::var_os("CLAUDE_CONFIG_DIR").is_some_and(|v| !v.is_empty()) { paths::claude().join(".claude.json") } else { paths::home().join(".claude.json") }
    }

    /// Orbiterm's MCP servers (the Claude access, the notes and the helpers) follow the default account's config into every other account's:
    /// registered there, they are registered everywhere; taken out there, taken out everywhere (the default's own entries are only
    /// read). At launch, when an account is added, and when the app (un)registers them.
    pub fn sync_mcp(names: &[&str]) {
        let list = Self::all();
        let Some(def) = list.iter().find(|a| a.is_default()) else { return };
        if list.len() < 2 {
            return;
        }
        let _io = IO.lock();
        // Not readable just now (Claude writes it often): "none registered" would take them out of every account.
        let Some(mine) = servers_in(&Self::config_file(def)) else { return };
        for a in list.iter().filter(|a| !a.is_default()) {
            if !a.dir.as_deref().is_some_and(|d| Path::new(d).exists()) {
                continue;
            }
            edit_servers(&Self::config_file(a), |s| {
                for n in names {
                    if let Some(v) = mine.get(*n) {
                        s.insert((*n).to_owned(), v.clone());
                    } else if s.get(*n).is_some_and(|v| v.get("command").is_some()) {
                        s.remove(*n);
                    }
                }
            });
        }
    }

    /// After a new account's first sign-in: the user's own servers of the default account are added to it (those it doesn't have
    /// yet), as `claude mcp add --scope user` would. Their settings are copied as they are and never shown.
    pub fn copy_user_servers(a: &ClaudeAccount) {
        let Some(def) = Self::all().into_iter().find(ClaudeAccount::is_default) else { return };
        if a.is_default() {
            return;
        }
        let _io = IO.lock();
        let Some(mine) = servers_in(&Self::config_file(&def)).filter(|m| !m.is_empty()) else { return };
        edit_servers(&Self::config_file(a), |s| {
            for (k, v) in &mine {
                if !s.contains_key(k) {
                    s.insert(k.clone(), v.clone());
                }
            }
        });
    }
}

/// The servers in a config: none when there is no file, None when it can't be read.
fn servers_in(file: &Path) -> Option<Map<String, Value>> {
    let mut j = read_object(file)?;
    Some(match j.shift_remove("mcpServers") {
        Some(Value::Object(m)) => m,
        _ => Map::new(),
    })
}

/// Changes `mcpServers` in an account's config, every other key as it is (a link is written through). A file that can't be read or
/// is not JSON is left alone. Contents are never logged. Claude Code (running under that account) writes the same file often: the change is made
/// on a fresh read, the file is read once more right before it is replaced and, if Claude changed it meanwhile, the change is made
/// again on that; the new file is written beside it (0600 from the start) and renamed over it, so nothing ever sees half a file.
fn edit_servers(file: &Path, change: impl Fn(&mut Map<String, Value>)) {
    let real = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
    // A link to the default account's own config: that one is only ever read.
    if let Some(def) = ClaudeAccounts::all().iter().find(|a| a.is_default()) {
        let d = ClaudeAccounts::config_file(def);
        if real == d.canonicalize().unwrap_or(d) {
            return;
        }
    }
    for _ in 0..3 {
        let data = match std::fs::read(&real) {
            Ok(b) => Some(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            // It is there: written as an empty one, the account's own settings would be lost.
            Err(_) => return,
        };
        let mut root: Map<String, Value> = Map::new();
        if let Some(bytes) = &data {
            let Ok(Value::Object(j)) = serde_json::from_slice::<Value>(bytes) else { return };
            root = j;
        }
        let mut s = match root.get("mcpServers") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(m)) => m.clone(),
            Some(_) => return,
        };
        let before = s.clone();
        change(&mut s);
        if s == before {
            return;
        }
        root.insert("mcpServers".into(), Value::Object(s));
        let Ok(out) = serde_json::to_vec_pretty(&Value::Object(root)) else { return };
        // Changed while this was made: once more, on what is there now.
        if std::fs::read(&real).ok() != data {
            continue;
        }
        if let Err(e) = paths::write_private(&real, &out) {
            tracing::warn!("cannot change {}: {e}", real.display());
        }
        return;
    }
}
