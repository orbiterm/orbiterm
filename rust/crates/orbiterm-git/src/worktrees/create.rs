//! Making a worktree, step by step.
use super::*;

/// Why a worktree wasn't made: the kind tells the sheet where to show it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AddKind {
    Repo,
    Name,
    Branch,
    Folder,
    Permission,
    Commits,
    Git,
}

#[derive(Debug, Clone, Serialize)]
pub struct AddError {
    pub kind: AddKind,
    /// In plain words, in the app's language.
    pub error: String,
}

/// A worktree that was made.
#[derive(Debug, Clone, Serialize)]
pub struct Added {
    pub path: String,
    /// Where the AI starts: the same folder inside it as the one picked.
    pub open: String,
    pub branch: String,
    /// What to copy into it.
    pub copy: Vec<String>,
    /// The folder the files are copied from.
    pub source: String,
}

pub(super) fn add_err(kind: AddKind, error: String) -> AddError {
    AddError { kind, error }
}

pub(super) fn branch_exists(top: &str, name: &str) -> bool {
    exec(top, &strs(&["show-ref", "--verify", "--quiet", &format!("refs/heads/{name}")]), &Opts::read(10)).is_some_and(|r| r.ok())
}

/// `git worktree add` for the folder `raw_dir` is in: a new branch `name` from its HEAD, in the folder next to the repo.
/// No hooks in any call: a repo that came in a zip can't run one of its own. The repo's filters stay. Nothing is pruned.
/// When git fails half way, what it made is removed again.
pub fn add_worktree(raw_dir: &str, name: &str) -> Result<Added, AddError> {
    let dir = fsx::expand(raw_dir);
    let Some(info) = info(&dir) else { return Err(add_err(AddKind::Repo, t("gitNative.wt.err.noRepo"))) };
    if name == "HEAD" {
        return Err(add_err(AddKind::Name, t("gitNative.wt.err.headName")));
    }
    if let Err(bad) = validate(name) {
        return Err(add_err(AddKind::Name, t(&format!("gitNative.wt.err.{}", bad.key()))));
    }
    let top = info.top.clone();
    let shape = || add_err(AddKind::Name, t("gitNative.wt.err.shape"));
    match exec(&top, &strs(&["check-ref-format", "--branch", name]), &Opts::read(10)) {
        Some(r) if r.ok() => {}
        _ => return Err(shape()),
    }
    if branch_exists(&top, name) {
        return Err(add_err(AddKind::Branch, tp("gitNative.wt.err.branchExists", &[("name", name)])));
    }
    let (leaf, parent) = home(&info.main);
    let folder_path = folder(&info.main, name);
    let taken = || add_err(AddKind::Folder, tp("gitNative.wt.err.folderExists", &[("folder", &fsx::leaf(&folder_path))]));
    if std::fs::symlink_metadata(&folder_path).is_ok() {
        return Err(taken());
    }
    if !writable(&parent) {
        return Err(add_err(AddKind::Permission, tp("gitNative.wt.err.noPermission", &[("leaf", &leaf)])));
    }
    let Some(head) = commit_of(&top, "HEAD") else { return Err(add_err(AddKind::Commits, t("gitNative.wt.err.noCommits"))) };
    // Made here and empty, so what is taken away after a failure is never a folder somebody else made meanwhile.
    match std::fs::create_dir(&folder_path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(taken()),
        Err(_) => return Err(add_err(AddKind::Permission, tp("gitNative.wt.err.noPermission", &[("leaf", &leaf)]))),
    }
    let safe = no_hooks();
    let with = |rest: &[&str]| -> Vec<String> { safe.iter().cloned().chain(rest.iter().map(|s| s.to_string())).collect() };
    let r = exec(&top, &with(&["worktree", "add", "-b", name, "--", &folder_path, &head]), &Opts::change(120));
    if !r.as_ref().is_some_and(|r| r.ok()) {
        let mut why = said(r.as_ref());
        // An old record of a worktree at this path (its folder deleted by hand): not overridden.
        let stale = r.as_ref().is_some_and(|r| r.err_str().contains("already registered"));
        if stale {
            why = t("gitNative.wt.err.staleRecord");
        }
        // What this run made is taken away again; nothing else is touched. A stale record isn't this run's: it stays.
        if !stale {
            let _ = exec(&top, &with(&["worktree", "remove", "--force", "--", &folder_path]), &Opts::change(60));
        }
        if std::fs::symlink_metadata(&folder_path).is_ok()
            && let Err(e) = std::fs::remove_dir_all(&folder_path)
        {
            tracing::warn!("{folder_path} stays after a failed worktree: {e}");
        }
        // Only while it still is at the commit it was made from.
        if branch_exists(&top, name) {
            let _ = exec(&top, &with(&["update-ref", "-d", &format!("refs/heads/{name}"), &head]), &Opts::change(10));
        }
        forget();
        return Err(add_err(if stale { AddKind::Folder } else { AddKind::Git }, why));
    }
    // Where it was made from, kept as VS Code keeps it: the PR, merge and delete pages read it back as the branch this
    // work goes into.
    let from = text(&top, &["symbolic-ref", "--short", "-q", "HEAD"]);
    if !from.is_empty() {
        let _ = exec(&top, &strs(&["config", &format!("branch.{name}.vscode-merge-base"), &from]), &Opts::change(10));
    }
    forget();
    // Anything remembered about a worktree of this name (it was removed outside the app and made again) is old.
    crate::ship::forget_ship(&folder_path);
    crate::ship::forget_ship(&real(&folder_path));
    let mut open = folder_path.clone();
    if !info.sub.is_empty() && fsx::is_dir(&format!("{folder_path}/{}", info.sub)) {
        open = format!("{folder_path}/{}", info.sub);
    }
    let (copy, _) = copy_list(&top);
    Ok(Added { path: folder_path, open, branch: name.to_string(), copy, source: top })
}

/// One line of the steps list.
#[derive(Debug, Clone, Serialize)]
pub struct Step {
    pub label: String,
    /// The folder's name, for the first.
    pub detail: String,
    pub state: StepState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum StepState {
    Todo,
    Now,
    Done,
    Warn,
}

/// The three steps (make, copy, open) with where the job is: `k` 0 making, 1 copying, 2 opening; `partial` after a copy
/// that left warnings.
pub fn steps(info: &Describe, name: &str, ai: &str, copy_count: usize, k: usize, partial: bool) -> Vec<Step> {
    let folder = format!("{}-{}", info.repo, name.replace('/', "-"));
    let labels = [
        (t(if k == 0 && !partial { "worktree.step.making" } else { "worktree.step.made" }), folder),
        (if copy_count > 0 { tp("worktree.step.copying", &[("count", &copy_count.to_string())]) } else { t("worktree.step.nothingToCopy") }, String::new()),
        (if ai == "terminal" { t("worktree.step.openTerminal") } else { tp("worktree.step.openAi", &[("ai", &ai_label(ai))]) }, String::new()),
    ];
    labels
        .into_iter()
        .enumerate()
        .map(|(i, (label, detail))| {
            let state = if partial {
                match i {
                    0 => StepState::Done,
                    1 => StepState::Warn,
                    _ => StepState::Todo,
                }
            } else if i < k {
                StepState::Done
            } else if i == k {
                StepState::Now
            } else {
                StepState::Todo
            };
            Step { label, detail, state }
        })
        .collect()
}

/// A problem line for a repo that can't make a worktree yet: (title, text).
pub fn problem_text(p: Problem, repo: &str) -> (String, String) {
    match p {
        Problem::NoCommits => (t("worktree.problem.noCommits"), t("worktree.problem.noCommitsHint")),
        Problem::NoPermission => (tp("worktree.problem.noPermission", &[("repo", repo)]), String::new()),
    }
}

/// How the sheet's job reports itself.
#[derive(Debug, Clone)]
pub enum WorktreeEvent {
    /// 1: git made the worktree; 2: the files are copied.
    Step(usize),
    Done(Result<Created, CreateFail>),
}

/// A worktree made and filled.
#[derive(Debug, Clone, Serialize)]
pub struct Created {
    pub path: String,
    pub open: String,
    pub branch: String,
    pub copied: usize,
    /// Copy problems: the worktree is there, the AI can still open in it ("Open anyway").
    pub warnings: Vec<String>,
}

/// A failure shaped for the sheet.
#[derive(Debug, Clone, Serialize)]
pub struct CreateFail {
    pub kind: AddKind,
    /// A field error (name, branch, folder), or the title of the call-out.
    pub title: String,
    pub text: String,
    /// What git said.
    pub git: String,
}

/// Makes the worktree on a thread and copies what git doesn't keep; progress and the end come over the channel. Remembers
/// the AI picked (`worktreeAI`).
pub fn create(dir: String, name: String, ai: String) -> async_channel::Receiver<WorktreeEvent> {
    let (tx, rx) = async_channel::unbounded();
    let ai = if AIS.contains(&ai.as_str()) { ai } else { "claude".into() };
    prefs::set(AI_PREF, ai);
    std::thread::spawn(move || {
        let end = match add_worktree(&dir, &name) {
            Ok(a) => {
                let _ = tx.send_blocking(WorktreeEvent::Step(1));
                let done = copy(&a.copy, &a.source, &a.path);
                let _ = tx.send_blocking(WorktreeEvent::Step(2));
                Ok(Created { path: a.path, open: a.open, branch: a.branch, copied: done.copied, warnings: done.warnings })
            }
            Err(e) => Err(match e.kind {
                AddKind::Git => CreateFail { kind: e.kind, title: t("worktree.err.gitFailed"), text: t("worktree.err.nothingChanged"), git: e.error },
                AddKind::Name | AddKind::Branch | AddKind::Folder => CreateFail { kind: e.kind, title: e.error, text: String::new(), git: String::new() },
                _ => CreateFail { kind: e.kind, title: e.error, text: String::new(), git: String::new() },
            }),
        };
        let _ = tx.send_blocking(WorktreeEvent::Done(end));
    });
    rx
}

/// The warning list's first line with its entry in code style: "entry: what happened" (split at the first ": ").
pub fn partial_summary(warnings: &[String]) -> (String, String, String) {
    let title = tp("worktree.partial.title", &[("count", &warnings.len().to_string())]);
    let more = if warnings.len() > 1 { tp("worktree.partial.more", &[("count", &(warnings.len() - 1).to_string())]) } else { String::new() };
    (title, warnings.first().cloned().unwrap_or_default(), more)
}
