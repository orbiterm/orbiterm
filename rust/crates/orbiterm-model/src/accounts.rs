//! One Claude subscription Orbiterm can start Claude Code with. The default one is Claude Code's own folder (no CLAUDE_CONFIG_DIR
//! set); the others live in `~/.claude-accounts/<id>`, each with its own sign-in, which Claude Code keeps itself: Orbiterm never
//! reads, copies or stores a token, and sets nothing but `CLAUDE_CONFIG_DIR`.
//!
//! The accounts file (`claude-accounts.json` in the app's data folder): `{accounts: [...], projects: {<repo top>: id}}`. No file
//! means one default account and nothing visible anywhere. `projects` is what earlier builds kept (the account last used per repo);
//! it is carried through as it is, and read once into the picks.

use crate::util::{exists, folder_key, keep_aside, quote, read_object, run_bounded};
use crate::worktree;
use orbiterm_base::{now_ms, paths, prefs, t};
use parking_lot::{Mutex, ReentrantMutex};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const HUES: [&str; 4] = ["255, 176, 87", "224, 132, 156", "255, 122, 69", "233, 196, 106"];
pub const DEFAULT_ID: &str = "default";
const PICKED_KEY: &str = "claudeAccountsLastPicked";
const REPO_KEY: &str = "claudeAccountsRepoPicks";
/// Files shared with the default account's folder, as links.
const SHARED: [&str; 6] = ["projects", "settings.json", "CLAUDE.md", "skills", "agents", "plugins"];

#[derive(Clone, Debug, PartialEq)]
pub struct ClaudeAccount {
    pub id: String,
    /// None: the default account.
    pub dir: Option<String>,
    pub email: String,
    pub org_id: String,
    pub org_name: String,
    pub plan: String,
    pub label: String,
    pub initial: String,
    /// "r, g, b", from the warm set.
    pub hue: String,
}

impl ClaudeAccount {
    pub fn is_default(&self) -> bool {
        self.dir.is_none()
    }

    /// What Claude Code calls this folder for its environment: nothing for the default one.
    pub fn env_dir(&self) -> Option<&str> {
        self.dir.as_deref()
    }

    /// For the pages: Settings and the popover.
    pub fn json(&self) -> Value {
        json!({"id": self.id, "label": self.label, "initial": self.initial, "hue": self.hue, "email": self.email,
               "orgId": self.org_id, "orgName": self.org_name, "plan": self.plan, "isDefault": self.is_default()})
    }
}

struct Cache {
    mtime: f64,
    /// The file is there and doesn't read: it is kept aside before it is written.
    broken: bool,
    list: Vec<ClaudeAccount>,
    projects: BTreeMap<String, String>,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
/// Reading, changing and writing the file happens one at a time (Claude's status comes back on another thread).
static IO: LazyLock<ReentrantMutex<()>> = LazyLock::new(|| ReentrantMutex::new(()));
/// Accounts Claude Code itself said are signed out, in this run only (written nowhere), and when each was last asked.
type SignedOut = (HashSet<String>, HashMap<String, f64>);
static SIGNED_OUT: LazyLock<Mutex<SignedOut>> = LazyLock::new(Mutex::default);

/// `~/.claude-accounts`.
pub fn root() -> PathBuf {
    paths::home().join(".claude-accounts")
}

pub fn file_path() -> PathBuf {
    paths::data().join("claude-accounts.json")
}

fn mtime() -> f64 {
    crate::util::modified_ms(&file_path()).unwrap_or(-1.0)
}

/// "r, g, b" with three numbers up to 255, nothing else.
pub fn valid_hue(s: &str) -> bool {
    let p: Vec<&str> = s.split(',').map(str::trim).collect();
    p.len() == 3 && p.iter().all(|x| !x.is_empty() && x.len() <= 3 && x.bytes().all(|b| b.is_ascii_digit()) && x.parse::<u16>().is_ok_and(|n| n <= 255))
}

fn placeholder() -> ClaudeAccount {
    ClaudeAccount {
        id: DEFAULT_ID.into(),
        dir: None,
        email: String::new(),
        org_id: String::new(),
        org_name: String::new(),
        plan: String::new(),
        label: "Claude".into(),
        initial: "C".into(),
        hue: HUES[0].into(),
    }
}

fn read() -> (Vec<ClaudeAccount>, BTreeMap<String, String>) {
    let m = mtime();
    if let Some(c) = CACHE.lock().as_ref().filter(|c| c.mtime == m) {
        return (c.list.clone(), c.projects.clone());
    }
    let mut list = Vec::new();
    let mut projects = BTreeMap::new();
    let file = read_object(&file_path());
    let broken = file.as_ref().is_none_or(|j| !j.is_empty() && !j.get("accounts").is_some_and(Value::is_array));
    if let Some(j) = file {
        let s = |a: &Value, k: &str| a.get(k).and_then(Value::as_str).filter(|v| !v.is_empty()).map(str::to_owned);
        for a in j.get("accounts").and_then(Value::as_array).into_iter().flatten() {
            let Some(id) = s(a, "id") else { continue };
            // The colour goes into the pages' styles: only "r, g, b" is taken from the file.
            let hue = s(a, "hue").filter(|h| valid_hue(h)).unwrap_or_else(|| HUES[0].into());
            let label = s(a, "label").unwrap_or_else(|| id.clone());
            list.push(ClaudeAccount {
                dir: s(a, "dir"),
                email: s(a, "email").unwrap_or_default(),
                org_id: s(a, "orgId").unwrap_or_default(),
                org_name: s(a, "orgName").unwrap_or_default(),
                plan: s(a, "plan").unwrap_or_default(),
                initial: s(a, "initial").unwrap_or_else(|| label.chars().take(1).collect::<String>().to_uppercase()),
                label,
                hue,
                id,
            });
        }
        if let Some(Value::Object(p)) = j.get("projects") {
            projects = p.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect();
        }
    }
    if !list.iter().any(ClaudeAccount::is_default) {
        list.insert(0, placeholder());
    }
    *CACHE.lock() = Some(Cache { mtime: m, broken, list: list.clone(), projects: projects.clone() });
    (list, projects)
}

fn write(list: &[ClaudeAccount], projects: &BTreeMap<String, String>) {
    let accounts: Vec<Value> = list
        .iter()
        .map(|a| {
            let mut d = a.json();
            if let Value::Object(m) = &mut d {
                m.remove("isDefault");
                m.insert("dir".into(), a.dir.clone().map_or(Value::Null, Value::String));
            }
            d
        })
        .collect();
    let out = json!({"accounts": accounts, "projects": projects});
    // What it could not read is not written over: the accounts in it would be lost.
    read();
    let broken = CACHE.lock().as_ref().is_some_and(|c| c.broken);
    if broken && !keep_aside(&file_path()) {
        return;
    }
    match serde_json::to_vec_pretty(&out) {
        Ok(bytes) => {
            if let Err(e) = paths::write_private(&file_path(), &bytes) {
                tracing::warn!("cannot save the accounts: {e}");
            }
        }
        Err(e) => tracing::warn!("cannot write the accounts: {e}"),
    }
    *CACHE.lock() = None;
}

pub struct ClaudeAccounts;

impl ClaudeAccounts {
    // ---------- reading ----------

    pub fn all() -> Vec<ClaudeAccount> {
        read().0
    }

    pub fn multiple() -> bool {
        Self::all().len() > 1
    }

    pub fn account(id: Option<&str>) -> Option<ClaudeAccount> {
        let id = id?;
        Self::all().into_iter().find(|a| a.id == id)
    }

    pub fn default_account() -> ClaudeAccount {
        Self::all().into_iter().find(ClaudeAccount::is_default).unwrap_or_else(placeholder)
    }

    /// The folder Claude Code keeps this account's files in.
    pub fn dir_of(id: Option<&str>) -> PathBuf {
        Self::account(id).and_then(|a| a.dir).map_or_else(|| paths::claude().to_path_buf(), PathBuf::from)
    }

    /// The account a folder (a registry's parent) belongs to.
    pub fn id_of_dir(dir: &Path) -> String {
        let real = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        for a in Self::all() {
            let d = a.dir.map_or_else(|| paths::claude().to_path_buf(), PathBuf::from);
            if d == dir || d.canonicalize().is_ok_and(|r| r == real) {
                return a.id;
            }
        }
        DEFAULT_ID.into()
    }

    /// Every account's folder, the default's first: where the engine looks for live sessions.
    pub fn dirs() -> Vec<(String, PathBuf)> {
        Self::all().into_iter().map(|a| (a.id, a.dir.map_or_else(|| paths::claude().to_path_buf(), PathBuf::from))).collect()
    }

    // ---------- the account new terminals start with ----------

    /// What a folder's own pick is kept under: its repo's main folder (a worktree goes with its repo), else the folder.
    /// None on Windows for a network folder: looking there sends its computer the user's sign-in.
    fn memory_key(dir: &str) -> Option<String> {
        if !Path::new(dir).is_absolute() || (cfg!(windows) && dir.starts_with(['\\', '/'])) {
            return None;
        }
        if let Some(w) = worktree::source().info(dir) {
            return Some(if cfg!(windows) { folder_key(&w.main) } else { w.main });
        }
        let real = Path::new(dir).canonicalize().unwrap_or_else(|_| PathBuf::from(dir)).to_string_lossy().into_owned();
        Some(folder_key(real.strip_prefix(r"\\?\").unwrap_or(&real)))
    }

    /// The picks per repo or folder. The first time, what earlier builds kept per repo (`projects` in the accounts file) comes along,
    /// except the default account: they wrote down whatever the picker showed, so there it meant "nothing picked here".
    /// In the order they were picked, the last one last.
    fn repo_picks() -> Vec<(String, String)> {
        if let Some(Value::Object(m)) = prefs::get(REPO_KEY) {
            return m.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_owned()))).collect();
        }
        let (list, projects) = read();
        let old: Vec<(String, String)> = projects.into_iter().filter(|(_, id)| list.iter().any(|a| &a.id == id && !a.is_default())).collect();
        prefs::set(REPO_KEY, strings(&old));
        old
    }

    /// The user picked this account for a terminal in `dir`: in the new-terminal picker, in the worktree sheet, or by switching a
    /// terminal to it. New terminals in that repo or folder start with it from now on, and so do new terminals anywhere without a
    /// pick of their own.
    pub fn picked(id: &str, dir: Option<&str>) {
        if !Self::multiple() || Self::account(Some(id)).is_none() {
            return;
        }
        if prefs::string(PICKED_KEY).as_deref() != Some(id) {
            prefs::set(PICKED_KEY, id);
        }
        if let Some(key) = dir.and_then(Self::memory_key) {
            let _io = IO.lock();
            let mut m = Self::repo_picks();
            if !m.iter().any(|(k, v)| *k == key && v == id) {
                m.retain(|(k, _)| *k != key);
                m.push((key, id.to_owned()));
                // Kept small (the settings file is written whole on every change): past 200 folders, the one changed longest ago goes.
                let from = m.len().saturating_sub(200);
                prefs::set(REPO_KEY, strings(&m[from..]));
            }
        }
        // Picked on purpose: what Claude Code said about its sign-in before is asked again.
        let mut s = SIGNED_OUT.lock();
        s.0.remove(id);
        s.1.remove(id);
    }

    /// A removed account is no longer anyone's pick: an account added later under the same name must not inherit it.
    fn forget_picks(id: &str) {
        let _io = IO.lock();
        if prefs::string(PICKED_KEY).as_deref() == Some(id) {
            prefs::remove(PICKED_KEY);
        }
        let mut m = Self::repo_picks();
        let before = m.len();
        m.retain(|(_, v)| v != id);
        if m.len() != before {
            prefs::set(REPO_KEY, strings(&m));
        }
        let mut s = SIGNED_OUT.lock();
        s.0.remove(id);
        s.1.remove(id);
    }

    /// The account a new terminal, tab or split in `dir` starts with: the one picked last in its repo or folder, else the one picked
    /// last anywhere, else the default one. A pick that can't be used any more (removed, signed out, its folder gone) is passed over
    /// without a word. `dir` None: the rule for a folder without a pick (Settings' "default" tag).
    pub fn for_new_terminal(dir: Option<&str>) -> ClaudeAccount {
        let list = Self::all();
        let fallback = list.iter().find(|a| a.is_default()).cloned().unwrap_or_else(placeholder);
        if list.len() <= 1 {
            return fallback;
        }
        for id in Self::picks(dir) {
            if let Some(a) = list.iter().find(|a| a.id == id).filter(|a| usable(a)) {
                return a.clone();
            }
        }
        fallback
    }

    /// The folder's own pick, then the last pick anywhere.
    fn picks(dir: Option<&str>) -> Vec<String> {
        [dir.and_then(Self::memory_key).and_then(|key| Self::repo_picks().into_iter().find(|(k, _)| *k == key).map(|(_, id)| id)), prefs::string(PICKED_KEY)].into_iter().flatten().collect()
    }

    /// What a new shell in `dir` is started with: None for the default account. Each use also asks, in the background, whether the
    /// remembered accounts are still signed in, for the next terminals.
    pub fn new_terminal_account(dir: Option<&str>) -> Option<String> {
        let a = Self::for_new_terminal(dir);
        let picks: HashSet<String> = Self::picks(dir).into_iter().collect();
        for id in picks {
            check(&id);
        }
        (!a.is_default()).then_some(a.id)
    }

    /// At launch: the account picked last, still signed in?
    pub fn check_picked() {
        if let Some(id) = prefs::string(PICKED_KEY) {
            check(&id);
        }
    }

    // ---------- the limits files (the status line script writes one per account) ----------

    /// The limits file of the default account, in the folder the status line's script writes to: the installed app's while its script
    /// is the one Claude Code runs, else this app's own.
    pub fn limits_file() -> PathBuf {
        orbiterm_usage::limits::path()
    }

    /// First 8 hex digits of the sha256 of the folder's path, as the status line script computes them.
    pub fn sha8(dir: &str) -> String {
        Sha256::digest(dir.as_bytes()).iter().take(4).map(|b| format!("{b:02x}")).collect()
    }

    pub fn limits_path(a: &ClaudeAccount) -> PathBuf {
        match &a.dir {
            None => Self::limits_file(),
            Some(dir) => Self::limits_file().with_file_name(format!("limits-claude-{}.json", Self::sha8(dir))),
        }
    }

    /// `{fiveHour, week, at}` for one account, as the status line wrote them (Limits.parse).
    pub fn limits(a: &ClaudeAccount) -> Option<Value> {
        let path = Self::limits_path(a);
        let mtime = crate::util::modified_ms(&path)?;
        let j: Value = serde_json::from_slice(&std::fs::read(&path).ok()?).ok()?;
        let rl = j.get("rate_limits")?.as_object()?;
        let window = |key: &str| -> Value {
            let Some(w) = rl.get(key) else { return Value::Null };
            let Some(pct) = w.get("used_percentage").and_then(Value::as_f64) else { return Value::Null };
            let reset = w.get("resets_at").and_then(Value::as_f64).unwrap_or(0.0);
            json!({"pct": pct, "resetsAt": if reset < 1e12 { reset * 1000.0 } else { reset }})
        };
        Some(json!({"fiveHour": window("five_hour"), "week": window("seven_day"), "at": mtime}))
    }

    // ---------- adding, naming, removing ----------

    /// A new account: its folder under ~/.claude-accounts (the path is never changed afterwards: Claude Code keys its sign-in to it),
    /// with the files that should be the same everywhere linked to the default's. Sign-in is a normal terminal
    /// (`claude auth login`), started by the caller. `mcp_names`: the names Orbiterm's two MCP servers are registered under.
    pub fn create(label: &str, hue: Option<&str>, mcp_names: &[&str]) -> Option<ClaudeAccount> {
        let _io = IO.lock();
        let (list, projects) = read();
        let name = clean_label(label);
        if name.is_empty() {
            return None;
        }
        // ASCII only: the folder's path is what Claude Code keys the sign-in to and what the status line script hashes.
        let slug: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let mut slug = slug.split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-");
        if slug.is_empty() || slug == DEFAULT_ID {
            slug = "account".into();
        }
        let (mut id, mut n) = (slug.clone(), 2);
        // Nor a folder that is there already (another copy of the app made it): its sign-in would be this account's.
        while list.iter().any(|a| a.id == id) || exists(&root().join(&id)) {
            id = format!("{slug}-{n}");
            n += 1;
        }
        let dir = root().join(&id);
        if make_private_dir(&root()).is_err() || make_private_dir(&dir).is_err() {
            return None;
        }
        // The shared chat history: one projects folder, so a chat can go on with another account.
        let claude = paths::claude();
        let _ = std::fs::create_dir_all(claude.join("projects"));
        for item in SHARED {
            let src = claude.join(item);
            let link = dir.join(item);
            if exists(&src) && !exists(&link) {
                link_item(&src, &link);
            }
        }
        let taken: HashSet<String> = list.iter().map(|a| a.initial.clone()).collect();
        let mut initial: String = name.chars().take(1).collect::<String>().to_uppercase();
        if taken.contains(&initial) {
            initial = name.to_uppercase().chars().find(|c| c.is_alphabetic() && !taken.contains(&c.to_string())).map_or(initial, |c| c.to_string());
        }
        let chosen = hue.filter(|h| valid_hue(h)).unwrap_or(HUES[list.len() % HUES.len()]).to_owned();
        let account = ClaudeAccount {
            id,
            dir: Some(dir.to_string_lossy().into_owned()),
            email: String::new(),
            org_id: String::new(),
            org_name: String::new(),
            plan: String::new(),
            label: name,
            initial,
            hue: chosen,
        };
        let mut all = list;
        all.push(account.clone());
        write(&all, &projects);
        Self::sync_mcp(mcp_names);
        Some(account)
    }

    pub fn update(id: &str, change: impl FnOnce(&mut ClaudeAccount)) {
        let _io = IO.lock();
        let (mut list, projects) = read();
        let Some(i) = list.iter().position(|a| a.id == id) else { return };
        change(&mut list[i]);
        write(&list, &projects);
    }

    pub fn rename(id: &str, label: &str) {
        let name = clean_label(label);
        if !name.is_empty() {
            Self::update(id, |a| a.label = name);
        }
    }

    /// Takes an account out: its sign-out, its links and its folder. Never through a link: a link is unlinked, never followed. The
    /// default account stays. Returns an error line, or None when done. The folder goes once Claude Code has signed it out, in the
    /// background. An account the installed app has too (its list was copied from there) only leaves this app's list: signed out and
    /// deleted, it would be gone in that one as well.
    pub fn remove(id: &str) -> Option<String> {
        let _io = IO.lock();
        let (current, saved) = read();
        let Some(a) = current.iter().find(|a| a.id == id) else { return Some(t("claudeAccounts.err.default")) };
        let Some(dir) = a.dir.clone() else { return Some(t("claudeAccounts.err.default")) };
        if !own_folder(&dir) {
            return Some(t("claudeAccounts.err.folder"));
        }
        // Out of the list first (nothing polls, hooks or syncs it any more); its folder goes once Claude Code has signed it out, so
        // the sign-out finds it and a later account with the same name can't start signed in to this one.
        let rest: Vec<ClaudeAccount> = current.iter().filter(|x| x.id != id).cloned().collect();
        write(&rest, &saved.into_iter().filter(|(_, v)| v != id).collect());
        Self::forget_picks(id);
        let limits = Self::limits_path(a);
        let shared = in_old_app(&dir);
        std::thread::spawn(move || {
            if !shared {
                run_claude("auth logout", Some(&dir), 25);
                delete_folder(&dir);
                // Named after the folder that is gone, so nobody else's. The installed app still reads the one of an account it has too.
                let _ = std::fs::remove_file(limits);
            }
        });
        None
    }

    // ---------- Claude Code's own commands, run with the account's folder ----------

    /// After a sign-in: `claude auth status --json` gives the email, the plan and the organization for the row and the column.
    /// True when Claude is signed in under the account. Blocks: call it off the main thread.
    pub fn refresh_status(id: &str, mcp_names: &[&str]) -> bool {
        let Some(a) = Self::account(Some(id)) else { return false };
        let Some(j) = auth_status(a.dir.as_deref()) else { return false };
        if j.get("loggedIn").and_then(Value::as_bool) == Some(false) {
            return false;
        }
        SIGNED_OUT.lock().0.remove(id);
        let first = a.email.is_empty();
        Self::update(id, |a| {
            let s = |k: &str| j.get(k).and_then(Value::as_str).map(str::to_owned);
            if let Some(v) = s("email") {
                a.email = v;
            }
            if let Some(v) = s("orgId") {
                a.org_id = v;
            }
            if let Some(v) = s("orgName") {
                a.org_name = v;
            }
            if let Some(v) = s("subscriptionType") {
                a.plan = v;
            }
        });
        if first && let Some(a) = Self::account(Some(id)).filter(|a| !a.email.is_empty()) {
            Self::copy_user_servers(&a);
            Self::sync_mcp(mcp_names);
        }
        true
    }

    // ---------- Claude Code's user-level MCP servers (each account's own .claude.json) ----------

    /// Where Claude Code keeps an account's user-level MCP servers: `<CLAUDE_CONFIG_DIR>/.claude.json`; the default account's is
    /// `~/.claude.json` (or inside CLAUDE_CONFIG_DIR when the app itself was started with it set).
    pub fn config_file(a: &ClaudeAccount) -> PathBuf {
        if let Some(dir) = &a.dir {
            return Path::new(dir).join(".claude.json");
        }
        if std::env::var_os("CLAUDE_CONFIG_DIR").is_some_and(|v| !v.is_empty()) { paths::claude().join(".claude.json") } else { paths::home().join(".claude.json") }
    }

    /// Orbiterm's two MCP servers (the Claude access and the notes) follow the default account's config into every other account's:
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

    // ---------- for the pages ----------

    /// The accounts with what they have left, for Settings and the popover: `{accounts: [...], multiple}`.
    pub fn web_json() -> Value {
        let list = Self::all();
        let next = Self::for_new_terminal(None).id;
        let accounts: Vec<Value> = list
            .iter()
            .map(|a| {
                let mut d = a.json();
                if let Value::Object(m) = &mut d {
                    m.insert("limits".into(), Self::limits(a).unwrap_or(Value::Null));
                    // Signed in once `claude auth status` has told an email (the default one is Claude Code's own, as it was).
                    m.insert("signedIn".into(), Value::Bool(a.is_default() || !a.email.is_empty()));
                    // The one new terminals start with where nothing else was picked: always exactly one.
                    m.insert("forNew".into(), Value::Bool(a.id == next));
                    // Windows without the right to link a file: the settings were copied, and changes to them don't come along.
                    if a.dir.as_deref().is_some_and(|d| std::fs::symlink_metadata(Path::new(d).join("settings.json")).is_ok_and(|s| s.is_file())) {
                        m.insert("note".into(), t("claudeAccounts.copyNote").into());
                    }
                }
                d
            })
            .collect();
        json!({"multiple": list.len() > 1, "accounts": accounts})
    }
}

/// An account's name as it is kept: at most 24 characters.
fn clean_label(label: &str) -> String {
    label.trim().chars().take(24).collect::<String>().trim_end().to_owned()
}

/// Whether the installed app has an account in this folder (true too when its list is there and can't be read).
fn in_old_app(dir: &str) -> bool {
    let Some(file) = paths::legacy_data().map(|d| d.join("claude-accounts.json")) else { return false };
    let Some(j) = read_object(&file) else { return true };
    let real = |p: &str| folder_key(&Path::new(p).canonicalize().unwrap_or_else(|_| PathBuf::from(p)).to_string_lossy());
    j.get("accounts").and_then(Value::as_array).into_iter().flatten().filter_map(|a| a.get("dir")?.as_str()).any(|d| !d.is_empty() && real(d) == real(dir))
}

fn strings(m: &[(String, String)]) -> Value {
    Value::Object(m.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect::<Map<_, _>>())
}

/// The default account always; another while it is signed in, as far as is known without asking Claude Code.
fn usable(a: &ClaudeAccount) -> bool {
    if a.is_default() {
        return true;
    }
    let Some(dir) = a.dir.as_deref() else { return false };
    if a.email.is_empty() || !Path::new(dir).exists() || SIGNED_OUT.lock().0.contains(&a.id) {
        return false;
    }
    // A sign-out (`claude auth logout`, /logout) takes `oauthAccount` out of the folder's .claude.json: a file read, so the very
    // next terminal already knows, before the check has run. No token is read, no Keychain.
    match std::fs::read(Path::new(dir).join(".claude.json")) {
        Ok(data) => data.windows(14).any(|w| w == b"\"oauthAccount\""),
        Err(_) => true,
    }
}

/// Asks Claude Code whether an account is still signed in (`claude auth status`, a local command, off the main thread, given up
/// after 25 s): at most once a minute per account. A sign-in that is gone sends new terminals past it until it is back; no answer
/// changes nothing. The default account is never asked about.
fn check(id: &str) {
    let Some(dir) = ClaudeAccounts::account(Some(id)).and_then(|a| a.dir) else { return };
    let now = now_ms() / 1000.0;
    {
        let mut s = SIGNED_OUT.lock();
        if now - s.1.get(id).copied().unwrap_or(0.0) <= 60.0 {
            return;
        }
        s.1.insert(id.to_owned(), now);
    }
    let id = id.to_owned();
    std::thread::spawn(move || {
        let Some(j) = auth_status(Some(&dir)) else { return };
        let Some(on) = j.get("loggedIn").and_then(Value::as_bool) else { return };
        let mut s = SIGNED_OUT.lock();
        if on {
            s.0.remove(&id);
        } else {
            s.0.insert(id);
        }
    });
}

/// `claude auth status --json` as JSON: the user's shell may print lines of its own before and after it.
fn auth_status(dir: Option<&str>) -> Option<Value> {
    json_in(&run_claude("auth status --json", dir, 25)?)
}

/// The first JSON object in a text that has other things around it.
fn json_in(text: &str) -> Option<Value> {
    text.match_indices('{').find_map(|(at, _)| serde_json::Deserializer::from_str(&text[at..]).into_iter::<Value>().next()?.ok().filter(|v| v.as_object().is_some_and(|m| !m.is_empty())))
}

/// Runs `claude <args>` and returns what it printed, given up after `timeout` seconds. On the Mac through the user's login shell
/// (where `claude` is on the PATH); another account's folder is also set on the command itself, as in its terminals: the shell's rc
/// files run after our environment and may set their own, and a sign-out or a status must reach this account and no other.
pub fn run_claude(args: &str, dir: Option<&str>, timeout: u64) -> Option<String> {
    use std::process::Command;
    // A key in the environment would answer for the account's sign-in, the default one's too.
    let mut env = crate::launch::child_environment(dir, None);
    env.retain(|(k, _)| !["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN"].iter().any(|n| k.eq_ignore_ascii_case(n)));
    let mut cmd;
    if cfg!(windows) {
        // npm's claude.cmd too: std gives it to cmd.exe with its arguments quoted for it.
        cmd = Command::new(crate::launch::claude_program()?);
        cmd.args(args.split_whitespace());
    } else {
        cmd = Command::new(crate::launch::user_shell());
        cmd.arg("-ilc").arg(claude_line(args, dir));
    }
    cmd.env_clear().envs(env).current_dir(paths::home());
    let out = run_bounded(&mut cmd, std::time::Duration::from_secs(timeout), true)?;
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// The Mac login shell's line for one of Claude's own commands.
fn claude_line(args: &str, dir: Option<&str>) -> String {
    let prefix = dir.map(|d| format!("env -u ANTHROPIC_API_KEY -u ANTHROPIC_AUTH_TOKEN CLAUDE_CONFIG_DIR={} ", quote(d))).unwrap_or_default();
    format!("{prefix}claude {args}")
}

fn make_private_dir(p: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(p)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// A link from `dest` to `src`. Windows: a junction for a folder (no right needed); a file link needs Developer Mode there, else
/// the file is copied.
fn link_item(src: &Path, dest: &Path) {
    #[cfg(unix)]
    {
        if let Err(e) = std::os::unix::fs::symlink(src, dest) {
            tracing::warn!("cannot link {}: {e}", dest.display());
        }
    }
    #[cfg(windows)]
    {
        if src.is_dir() {
            use std::os::windows::process::CommandExt;
            // Both paths always in quotes: cmd takes an & in a user's name for the end of the command. (A quote can't be in a path.)
            let mut mklink = std::process::Command::new("cmd");
            mklink.raw_arg(format!("/D /S /C \"mklink /J \"{}\" \"{}\"\"", dest.display(), src.display()));
            mklink.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            crate::util::no_window(&mut mklink);
            if !mklink.status().is_ok_and(|s| s.success()) {
                tracing::warn!("cannot link {}", dest.display());
            }
        } else if std::os::windows::fs::symlink_file(src, dest).is_err() && std::fs::copy(src, dest).is_err() {
            tracing::warn!("cannot link or copy {}", dest.display());
        }
    }
}

/// An account folder Orbiterm made: `~/.claude-accounts/<one name>`, a real folder (not a link), and not the default's folder, the
/// home folder or anything in them by another way.
fn own_folder(dir: &str) -> bool {
    let p = Path::new(dir);
    let Ok(rest) = p.strip_prefix(root()) else { return false };
    let mut parts = rest.components();
    let (Some(name), None) = (parts.next(), parts.next()) else { return false };
    if matches!(name.as_os_str().to_str(), None | Some("" | "." | "..")) {
        return false;
    }
    // symlink_metadata doesn't follow a link at the end of the path.
    let Ok(meta) = std::fs::symlink_metadata(p) else { return false };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return false;
    }
    let real = |x: &Path| x.canonicalize().unwrap_or_else(|_| x.to_path_buf());
    let (r, claude, home) = (real(p), real(paths::claude()), real(paths::home()));
    r != home && r != claude && !r.starts_with(&claude) && !claude.starts_with(&r)
}

/// Deletes an account folder: each entry in it is removed without following a link (the shared history, settings, skills... are
/// unlinked, never emptied); then the folder. Checked again right before.
fn delete_folder(dir: &str) {
    let _io = IO.lock();
    // An account added again under the same name while the sign-out ran owns the folder now.
    if !own_folder(dir) || ClaudeAccounts::all().iter().any(|a| a.dir.as_deref() == Some(dir)) {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let _ = crate::util::remove_item(&e.path());
        }
    }
    let _ = std::fs::remove_dir(dir);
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
