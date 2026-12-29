//! How a chat is opened: the rules (new, resume, already running somewhere) and the exact command line of each AI.
//!
//! A chat's command is a list of words, as the Swift app's `claudeArgs`: `[]` is a new Claude, `["--resume", id]` goes on with a
//! Claude conversation, and a list that starts with `codex`, `agy` or `cursor-agent` is that tool's own command line. `None` is a
//! plain terminal. Neither app has a setting for extra flags of an AI tool, so no flag is added to any of these lines.

use crate::accounts::{ClaudeAccount, ClaudeAccounts};
use crate::input::{ChatItem, SessionBrief};
use crate::util::{clip, find_program, is_dir, ps_quote, quote, shell_quote, tildify};
use orbiterm_base::{paths, t, tp};
use std::path::PathBuf;

/// The AI tools a terminal can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Claude,
    Codex,
    /// Antigravity's `agy`.
    Agy,
    Cursor,
}

impl Tool {
    /// The tool as the snapshot names it: "claude", "codex", "agy", "cursor".
    pub fn key(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
            Tool::Agy => "agy",
            Tool::Cursor => "cursor",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        Some(match k {
            "claude" => Tool::Claude,
            "codex" => Tool::Codex,
            "agy" => Tool::Agy,
            "cursor" => Tool::Cursor,
            _ => return None,
        })
    }

    /// The tool of a saved chat (`ChatItem.tool`): "antigravity" is `agy`.
    pub fn from_item(tool: &str) -> Self {
        match tool {
            "codex" => Tool::Codex,
            "antigravity" => Tool::Agy,
            "cursor" => Tool::Cursor,
            _ => Tool::Claude,
        }
    }

    /// Its name as the restore note says it.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Claude => "Claude",
            Tool::Codex => "Codex",
            Tool::Agy => "Antigravity",
            Tool::Cursor => "Cursor",
        }
    }

    /// What `claude --resume ` and the others are, for saying how to resume one by hand.
    pub fn resume_prefix(self) -> &'static str {
        match self {
            Tool::Claude => "claude --resume ",
            Tool::Codex => "codex resume ",
            Tool::Agy => "agy --conversation ",
            Tool::Cursor => "cursor-agent --resume ",
        }
    }

    /// The words that go on with the conversation `id` (a Claude's after `claude`, the others' whole command).
    pub fn resume_args(self, id: &str) -> Vec<String> {
        let v: &[&str] = match self {
            Tool::Claude => &["--resume"],
            Tool::Codex => &["codex", "resume"],
            Tool::Agy => &["agy", "--conversation"],
            Tool::Cursor => &["cursor-agent", "--resume"],
        };
        v.iter().map(|s| (*s).to_owned()).chain([id.to_owned()]).collect()
    }

    /// A new chat of the tool: Claude's is `claude` alone, the others' their own program.
    pub fn new_args(self) -> Vec<String> {
        match self {
            Tool::Claude => Vec::new(),
            Tool::Codex => vec!["codex".into()],
            Tool::Agy => vec!["agy".into()],
            Tool::Cursor => vec!["cursor-agent".into()],
        }
    }
}

/// A new chat in a folder with the AI the new-worktree sheet picked: "claude", "codex", "agy", "cursor", or "terminal" (none: a
/// plain terminal, `None`).
pub fn new_chat_args(ai: &str) -> Option<Vec<String>> {
    match ai {
        "codex" => Some(Tool::Codex.new_args()),
        "agy" => Some(Tool::Agy.new_args()),
        "cursor" => Some(Tool::Cursor.new_args()),
        "terminal" => None,
        _ => Some(Vec::new()),
    }
}

/// Whether the command is another tool's own (Antigravity's, Codex's or Cursor's), not Claude's.
pub fn is_other_ai(args: &[String]) -> bool {
    args.first().is_some_and(|a| ["agy", "codex", "cursor-agent"].contains(&a.as_str()))
}

/// The conversation a chat is opened to resume, for the snapshot until its AI shows under the shell (a copy, `--fork-session`, is a
/// new conversation: unknown yet).
pub fn resuming(args: Option<&[String]>) -> Option<(Tool, String)> {
    let args = args?;
    if args.iter().any(|a| a == "--fork-session") {
        return None;
    }
    let w: Vec<&str> = args.iter().map(String::as_str).collect();
    match w.as_slice() {
        ["--resume", id] => Some((Tool::Claude, (*id).into())),
        ["codex", "resume", id] => Some((Tool::Codex, (*id).into())),
        ["agy", "--conversation", id] => Some((Tool::Agy, (*id).into())),
        ["cursor-agent", "--resume", id] => Some((Tool::Cursor, (*id).into())),
        _ => None,
    }
}

// ---------- the shell and its command ----------

/// The user's login shell (asked once: `getpwuid` answers in one buffer for every thread).
pub fn user_shell() -> String {
    static SHELL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    SHELL.get_or_init(read_shell).clone()
}

fn read_shell() -> String {
    #[cfg(unix)]
    {
        // SAFETY: getpwuid returns a pointer into libc's own buffer (or null); it is read at once, before another call.
        let pw = unsafe { libc::getpwuid(libc::getuid()) };
        if !pw.is_null() {
            // SAFETY: pw_shell is a NUL-terminated string while the entry is valid.
            let sh = unsafe { std::ffi::CStr::from_ptr((*pw).pw_shell) }.to_string_lossy().into_owned();
            if !sh.is_empty() && is_executable(&sh) {
                return sh;
            }
        }
        "/bin/zsh".into()
    }
    #[cfg(windows)]
    {
        windows_shell().to_string_lossy().into_owned()
    }
}

#[cfg(unix)]
fn is_executable(p: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

/// Windows: PowerShell 7 when it's there, else Windows PowerShell.
pub fn windows_shell() -> PathBuf {
    find_program("pwsh", &[]).unwrap_or_else(|| {
        PathBuf::from(std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe")
    })
}

/// Where Claude Code's own program is: the installers' folders too (the app may have started with a PATH that doesn't have it yet).
pub fn claude_program() -> Option<PathBuf> {
    let home = paths::home();
    let mut extra = vec![home.join(".local").join("bin")];
    if let Some(app) = std::env::var_os("APPDATA") {
        extra.push(PathBuf::from(app).join("npm"));
    }
    find_program("claude", &extra)
}

/// What to start for a terminal: the program and its arguments, and the folder (a Mac login shell is told by `cd` in its command,
/// Windows' gets it from the process).
#[derive(Clone, Debug, PartialEq)]
pub struct ShellLaunch {
    pub file: String,
    pub args: Vec<String>,
}

/// The user's shell in `cwd`. With `claude_args` it runs the AI first and stays when the AI exits; without, it is a plain terminal
/// (where an AI can be started or resumed by hand). A Claude of another account: its folder is set on the command itself (the
/// shell's rc files run after our environment and may set their own), and a key in the environment that would override the
/// account's sign-in is dropped.
pub fn shell_launch(cwd: &str, claude_args: Option<&[String]>, account: Option<&str>) -> ShellLaunch {
    let dir = ClaudeAccounts::account(account).and_then(|a| a.dir);
    shell_launch_for(cwd, claude_args, dir.as_deref())
}

/// `shell_launch` with the account's folder given.
pub fn shell_launch_for(cwd: &str, claude_args: Option<&[String]>, account_dir: Option<&str>) -> ShellLaunch {
    if cfg!(windows) {
        let file = windows_shell().to_string_lossy().into_owned();
        let Some(args) = claude_args else { return ShellLaunch { file, args: vec!["-NoLogo".into()] } };
        let other = is_other_ai(args);
        // A sign-in uses the path found for it, PATH or not; chats keep the name the user's shell resolves.
        let program = if !other && args.first().map(String::as_str) == Some("auth") {
            claude_program().map_or_else(|| "claude".to_owned(), |p| format!("& {}", ps_quote(&p.to_string_lossy())))
        } else {
            "claude".to_owned()
        };
        let words: Vec<String> = if other {
            args.iter().enumerate().map(|(i, a)| if i == 0 { a.clone() } else { ps_quote(a) }).collect()
        } else {
            std::iter::once(program).chain(args.iter().map(|a| ps_quote(a))).collect()
        };
        let prefix = if other { String::new() } else { windows_account_prefix(account_dir) };
        return ShellLaunch { file, args: vec!["-NoLogo".into(), "-NoExit".into(), "-Command".into(), format!("{prefix}{}", words.join(" "))] };
    }
    let shell = user_shell();
    let Some(args) = claude_args else { return ShellLaunch { file: shell, args: vec!["-il".into()] } };
    let other = is_other_ai(args);
    let mut words: Vec<String> = Vec::new();
    if !other {
        if let Some(dir) = account_dir {
            words.extend(["env", "-u", "ANTHROPIC_API_KEY", "-u", "ANTHROPIC_AUTH_TOKEN"].map(str::to_owned));
            words.push(format!("CLAUDE_CONFIG_DIR={dir}"));
        }
        words.push("claude".into());
    }
    words.extend(args.iter().cloned());
    let cmd = words.iter().map(|w| shell_quote(w)).collect::<Vec<_>>().join(" ");
    let a = vec!["-ilc".into(), format!("cd -- {} && {cmd}; exec {} -il", shell_quote(cwd), shell_quote(&shell))];
    ShellLaunch { file: shell, args: a }
}

/// What goes before `claude` on its own command line for another account on Windows: its folder, and no key or token.
fn windows_account_prefix(dir: Option<&str>) -> String {
    dir.map(|d| format!("Remove-Item Env:ANTHROPIC_API_KEY, Env:ANTHROPIC_AUTH_TOKEN -ErrorAction SilentlyContinue; $env:CLAUDE_CONFIG_DIR = {}; ", ps_quote(d))).unwrap_or_default()
}

/// The renderer the user picked in Claude Code (`/tui`, "tui" in its settings.json): "fullscreen", "default" or None.
pub fn claude_tui() -> Option<String> {
    let bytes = std::fs::read(paths::claude().join("settings.json")).ok()?;
    serde_json::from_slice::<serde_json::Value>(&bytes).ok()?.get("tui")?.as_str().map(str::to_owned)
}

/// The environment of a terminal: the app's, minus anything that would make Claude think it runs inside another terminal or another
/// Claude. `account_dir`: another Claude account's folder becomes CLAUDE_CONFIG_DIR, and a key that would override its sign-in
/// (ANTHROPIC_API_KEY, ANTHROPIC_AUTH_TOKEN) is left out. `extra_path`: a folder the shells find programs in after their own (the
/// app's rtk).
pub fn child_environment(account_dir: Option<&str>, extra_path: Option<&str>) -> Vec<(String, String)> {
    // One that isn't Unicode is left out (`vars` would end the app over it).
    let mut env: Vec<(String, String)> = std::env::vars_os().filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?))).collect();
    let up = |k: &str| k.to_uppercase();
    if let Some(dir) = account_dir {
        env.retain(|(k, _)| !["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CONFIG_DIR"].contains(&up(k).as_str()));
        env.push(("CLAUDE_CONFIG_DIR".into(), dir.to_owned()));
    }
    // Started from a Codex command (a staging build it launched), the app had Codex's tool environment: NO_COLOR turned every chat's
    // Claude white, and its C.UTF-8 locale and pagers reached the shells. On the Mac the login shell sets whatever the user really
    // wants again; Windows has none, so the user's own Codex home and Git Bash path stay there.
    env.retain(|(k, _)| {
        let k = up(k);
        if cfg!(windows) && (k == "CODEX_HOME" || k == "CLAUDE_CODE_GIT_BASH_PATH") {
            return true;
        }
        let drop = k.starts_with("ITERM_")
            || k.starts_with("CLAUDECODE")
            || k.starts_with("CLAUDE_CODE_")
            || k.starts_with("CODEX_")
            || (cfg!(windows) && k.starts_with("WT_"))
            || ["TERM_SESSION_ID", "LC_TERMINAL", "LC_TERMINAL_VERSION", "TERM_PROGRAM_VERSION", "OLDPWD", "NO_COLOR", "LC_ALL", "LC_CTYPE", "GIT_PAGER", "GH_PAGER", "ORBITERM_SESSION", "CLAUDE_PID"].contains(&k.as_str());
        !drop
    });
    // Claude's full-screen renderer keeps the whole conversation scrollable inside Claude; the classic one redraws by clearing the
    // screen, which takes the top of a long conversation out of the terminal's scrollback. A user who chose the classic one
    // (/tui default) keeps it.
    let mut set = |k: &str, v: &str| {
        env.retain(|(n, _)| if cfg!(windows) { !n.eq_ignore_ascii_case(k) } else { n != k });
        env.push((k.to_owned(), v.to_owned()));
    };
    if claude_tui().as_deref() != Some("default") {
        set("CLAUDE_CODE_NO_FLICKER", "1");
    }
    set("TERM", "xterm-256color");
    set("COLORTERM", "truecolor");
    set("TERM_PROGRAM", if cfg!(windows) { "Orbiterm" } else { "AtalaysTerminal" });
    if !env.iter().any(|(k, _)| k == "LANG") && !cfg!(windows) {
        env.push(("LANG".into(), "en_US.UTF-8".into()));
    }
    if !env.iter().any(|(k, _)| up(k) == "HOME") && !cfg!(windows) {
        env.push(("HOME".into(), paths::home().to_string_lossy().into_owned()));
    }
    // The app's rtk, last, so one of the user's own comes first.
    if let Some(extra) = extra_path {
        let sep = if cfg!(windows) { ";" } else { ":" };
        match env.iter_mut().find(|(k, _)| up(k) == "PATH") {
            Some((_, v)) => *v = if v.is_empty() { extra.to_owned() } else { format!("{v}{sep}{extra}") },
            None => env.push(("PATH".into(), format!("/usr/bin:/bin:/usr/sbin:/sbin{sep}{extra}"))),
        }
    }
    env
}

// ---------- opening a chat from the list ----------

/// Where the process of a live chat runs, as far as the window manager knows (Detached.sessionName and the windows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hosting {
    /// Not in a session of Orbiterm: another terminal (iTerm2, Terminal).
    Elsewhere,
    /// In a session of this app that a window (or one of its panes) shows now.
    Shown,
    /// In a session of this app whose tab or pane was closed with the AI running in it.
    Parked,
    /// In a session of this app that is a tab or pane of a window which shows it.
    ParentWindow,
    /// In a session of this app that no window shows.
    OwnHidden,
    /// In a session another build of the app owns (installed and staging side by side) that can be mirrored here.
    OtherBuildMirror,
    /// In a terminal another build of the app owns: nothing to attach to.
    OtherBuildOwn,
}

/// What the window manager knows when a chat is opened.
#[derive(Clone, Debug)]
pub struct OpenFacts {
    /// Where the live process of the chat's brief (the one found by its id, or by its conversation id) runs.
    pub hosting: Hosting,
    /// A window of ours already shows a session of this id (not exited).
    pub window_open: bool,
    /// The folder's existence as the caller saw it.
    pub cwd_exists: bool,
    /// What the user answered to the "elsewhere" question, once asked ("move", "copy" or "cancel").
    pub answer: Option<String>,
}

/// What opening a chat does.
#[derive(Clone, Debug, PartialEq)]
pub enum OpenPlan {
    Nothing,
    /// A window already shows it: bring it to the front (and focus the pane the process runs in).
    Show { focus_pid: Option<i32> },
    /// A tab or pane closed with the AI running in it comes back.
    ReopenParked,
    /// A window of ours opens on a session that exists already (`attach`).
    Attach { attach: String, cwd: String, title: String, mirror: bool, resume_title: bool },
    /// A new terminal in the folder with this command.
    Start { cwd: String, args: Vec<String>, session_id: Option<String>, title: String, account: AccountPick, origin_pid: Option<i32> },
    /// The folder is gone: say so.
    FolderMissing { cwd: String, text: String },
    /// The conversation runs in another terminal: ask (move it here / open a copy / cancel). `busy`: it is answering now.
    AskElsewhere { title: String, busy: bool, move_start: Option<Box<OpenPlan>>, copy: Box<OpenPlan> },
    /// Another build of the app runs it in a terminal of its own: say where.
    OtherApp { title: String, pid: i32 },
}

/// Which Claude account a new terminal starts with.
#[derive(Clone, Debug, PartialEq)]
pub enum AccountPick {
    /// Nobody chose one: the rule of ClaudeAccounts (the last pick in the repo or folder, else the last anywhere).
    Rule,
    /// One chosen (a moved chat goes on with the account it ran with).
    Id(String),
    /// No Claude account applies (another AI's own chat).
    NoAccount,
}

/// The first non-empty of the texts.
fn first_text(c: &[Option<&str>]) -> Option<String> {
    c.iter().flatten().find(|s| !s.is_empty()).map(|s| (*s).to_owned())
}

/// The rules by which a chat is opened (MainWindowController.openSession): a saved one is resumed in its own tool's way, a running
/// one is shown where it runs, one that runs in another terminal is asked about.
pub fn plan_open(sid: &str, fork: bool, item: Option<&ChatItem>, brief: Option<&SessionBrief>, live_conv_brief: Option<&SessionBrief>, facts: &OpenFacts) -> OpenPlan {
    // Another AI tool (Codex...) running has no conversation to resume or copy here: a click opens the pane it runs in, when that's
    // one of ours.
    if sid.starts_with("ai:") {
        let Some(b) = brief.filter(|b| b.live && b.pid.is_some() && !fork) else { return OpenPlan::Nothing };
        let pid = b.pid;
        if b.tab.is_some() && facts.window_open {
            return OpenPlan::Show { focus_pid: pid };
        }
        return match facts.hosting {
            Hosting::Elsewhere => OpenPlan::Nothing,
            Hosting::Shown | Hosting::ParentWindow => OpenPlan::Show { focus_pid: pid },
            Hosting::Parked => OpenPlan::ReopenParked,
            Hosting::OtherBuildOwn => OpenPlan::OtherApp { title: clip(if b.title.is_empty() { &b.name } else { &b.title }, 60), pid: pid.unwrap_or(0) },
            Hosting::OwnHidden | Hosting::OtherBuildMirror => OpenPlan::Attach {
                attach: String::new(),
                cwd: b.cwd.clone(),
                title: if b.title.is_empty() { b.name.clone() } else { b.title.clone() },
                mirror: facts.hosting == Hosting::OtherBuildMirror,
                resume_title: false,
            },
        };
    }
    // An Antigravity or Codex chat running is shown by its live id.
    if !fork && let Some(live) = live_conv_brief {
        return plan_open(&live.id, false, item, Some(live), None, facts);
    }
    if !fork {
        if let Some(b) = brief.filter(|b| b.live && b.pid.is_some()) {
            // A live chat opens the window its process runs in: on the pane it runs in. Another window here can hold an older copy of
            // the same conversation (a `claude --resume` that didn't fork); that one isn't it.
            let pid = b.pid;
            if b.tab.is_some() && facts.window_open {
                return OpenPlan::Show { focus_pid: pid };
            }
            match facts.hosting {
                Hosting::Shown | Hosting::ParentWindow => return OpenPlan::Show { focus_pid: pid },
                Hosting::Parked => return OpenPlan::ReopenParked,
                _ => {}
            }
        } else if facts.window_open {
            return OpenPlan::Show { focus_pid: None };
        }
    }
    let cwd = first_text(&[item.map(|i| i.cwd.as_str()), brief.map(|b| b.cwd.as_str())]).unwrap_or_default();
    if cwd.is_empty() || !facts.cwd_exists {
        let text = if cwd.is_empty() { t("dialog.unknownFolder") } else { tildify(&cwd) };
        return OpenPlan::FolderMissing { cwd, text };
    }
    let title = first_text(&[brief.map(|b| b.title.as_str()), item.map(|i| i.title.as_str()), item.map(|i| i.last_prompt.as_str()), brief.map(|b| b.name.as_str())])
        .unwrap_or_else(|| sid.chars().take(8).collect());
    let start = |args: Vec<String>, session_id: Option<String>, title: String, account: AccountPick, origin_pid: Option<i32>| OpenPlan::Start { cwd: cwd.clone(), args, session_id, title, account, origin_pid };
    // A saved conversation of another tool is resumed by that tool's own command (a copy of one isn't offered).
    if let Some(tool) = item.map(|i| Tool::from_item(&i.tool)).filter(|t| *t != Tool::Claude) {
        if fork {
            return OpenPlan::Nothing;
        }
        return start(tool.resume_args(sid), Some(sid.to_owned()), title, AccountPick::NoAccount, None);
    }
    let resume = Tool::Claude.resume_args(sid);
    let forked = || {
        let mut a = resume.clone();
        a.push("--fork-session".into());
        a
    };
    let original = brief.filter(|b| b.live).and_then(|b| b.pid);
    if fork {
        return start(forked(), None, format!("\u{2442} {title}"), AccountPick::Rule, original);
    }
    let Some(b) = brief.filter(|b| b.live && b.host.as_deref() == Some("term") && b.pid.is_some()) else {
        return start(resume, Some(sid.to_owned()), title, AccountPick::Rule, None);
    };
    let pid = b.pid.unwrap_or(0);
    match facts.hosting {
        // One of our sessions whose window is gone: show it again, nothing to move.
        Hosting::OwnHidden | Hosting::Shown | Hosting::ParentWindow | Hosting::Parked => {
            return OpenPlan::Attach { attach: String::new(), cwd, title, mirror: false, resume_title: true };
        }
        // Running in another Orbiterm: a mirror here, a second screen on the same chat. Closing the mirror leaves the chat running
        // there, End Session ends it there too.
        Hosting::OtherBuildMirror => return OpenPlan::Attach { attach: String::new(), cwd, title: format!("\u{29c9} {title}"), mirror: true, resume_title: true },
        Hosting::OtherBuildOwn => return OpenPlan::OtherApp { title: clip(&title, 60), pid },
        Hosting::Elsewhere => {}
    }
    // The conversation is running in another terminal (e.g. iTerm2). Moved, not new: it goes on with the account it ran with there.
    let busy = b.status == "busy";
    let own = if b.account.is_empty() { crate::accounts::DEFAULT_ID.to_owned() } else { b.account.clone() };
    let copy = Box::new(start(forked(), None, format!("\u{2442} {title}"), AccountPick::Rule, Some(pid)));
    let move_start = (!busy).then(|| Box::new(start(resume, Some(sid.to_owned()), title.clone(), AccountPick::Id(own), None)));
    OpenPlan::AskElsewhere { title: clip(&title, 60), busy, move_start, copy }
}

/// The "elsewhere" question's buttons, in the order they are asked (the answer is read by position, not by the translated label):
/// (Move It Here,) Open a Copy, Cancel.
pub fn elsewhere_buttons(busy: bool) -> Vec<String> {
    let mut b = vec![t("dialog.elsewhere.copy"), t("common.cancel")];
    if !busy {
        b.insert(0, t("dialog.elsewhere.move"));
    }
    b
}

/// What a button of the "elsewhere" question means: "move", "copy" or "cancel".
pub fn elsewhere_answer(busy: bool, index: usize) -> &'static str {
    let order: &[&str] = if busy { &["copy", "cancel"] } else { &["move", "copy", "cancel"] };
    order.get(index).copied().unwrap_or("cancel")
}

/// The question's text.
pub fn elsewhere_text(busy: bool) -> (String, String) {
    (
        t(if busy { "dialog.elsewhere.busy" } else { "dialog.elsewhere.idle" }) + &t("dialog.elsewhere.copyNote"),
        t("dialog.elsewhere.failed.body"),
    )
}

/// Where a new chat of a pick's account starts: the pick, else the rule's, as the window asks for it.
pub fn account_for(pick: &AccountPick, ai_args: &[String], cwd: &str) -> Option<String> {
    match pick {
        AccountPick::Id(id) => Some(id.clone()),
        AccountPick::NoAccount => None,
        AccountPick::Rule => if is_other_ai(ai_args) { None } else { ClaudeAccounts::new_terminal_account(Some(cwd)) },
    }
}

/// A Claude account's id as the chat's state keeps it ("" is the default's).
pub fn account_id(brief_account: &str) -> String {
    if brief_account.is_empty() { crate::accounts::DEFAULT_ID.to_owned() } else { brief_account.to_owned() }
}

/// A folder that has to exist before a chat or terminal starts: None when it does, else the alert's two lines.
pub fn folder_problem(cwd: &str) -> Option<(String, String)> {
    // Windows also says what may have happened to it.
    let text = || if cfg!(windows) { tp("dialog.folderMoved", &[("path", &tildify(cwd))]) } else { tildify(cwd) };
    (!is_dir(cwd)).then(|| (t("dialog.folderNotFound"), text()))
}

/// The default account when nothing is known of a chat's.
pub fn default_account() -> ClaudeAccount {
    ClaudeAccounts::default_account()
}

/// The text of a quoted word for this computer's shell (for the notes that tell how to start something by hand).
pub fn shell_word(s: &str) -> String {
    quote(s)
}

/// How a chat's tool is told in the dialog "restored": its name by key.
pub fn tool_name(key: &str) -> String {
    Tool::from_key(key).map_or_else(|| "AI".to_owned(), |t| t.name().to_owned())
}

/// The note that says what a restored session resumes (kept here with the rules that decide it, see session.rs).
pub fn resuming_note(tool: &str) -> String {
    tp("dialog.restored.resuming", &[("ai", &tool_name(tool))])
}
