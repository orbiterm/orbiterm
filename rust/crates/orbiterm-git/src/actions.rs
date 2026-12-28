//! What the Source Control page does: stage, unstage, discard, commit, push, pull, fetch, publish and sync, the changes
//! tree's order and groups, the commit and discard questions (Git.swift `answer`, git.js). Branches and stashes are
//! additions: neither the Mac nor the Windows app has them.

use std::cmp::Ordering;
use std::path::Path;

use orbiterm_base::{prefs, t, tp};
use serde::Serialize;

use crate::fsx;
use crate::repos::{self, Change, Repo};
use crate::run::{change, read, said, strs, Opts, exec};
use crate::trash::trash;

fn unknown(root: &str) -> Result<(), String> {
    if repos::is_listed(root) { Ok(()) } else { Err(t("gitNative.err.unknownRepo")) }
}

/// The paths of the request that are inside the repo.
fn inside_paths(root: &str, paths: &[String]) -> Vec<String> {
    paths.iter().filter(|p| fsx::inside(root, p).is_some()).cloned().collect()
}

fn done(r: Result<(), String>) -> Result<(), String> {
    repos::forget();
    r
}

/// Puts files in the index (`add -A`).
pub fn stage(root: &str, paths: &[String]) -> Result<(), String> {
    unknown(root)?;
    let p = inside_paths(root, paths);
    if p.is_empty() {
        return Err(t("gitNative.err.nothingStage"));
    }
    let mut a = strs(&["add", "-A", "--"]);
    a.extend(p);
    done(change(root, &a))
}

/// Takes files out of the index (`restore --staged`).
pub fn unstage(root: &str, paths: &[String]) -> Result<(), String> {
    unknown(root)?;
    let p = inside_paths(root, paths);
    if p.is_empty() {
        return Err(t("gitNative.err.nothingUnstage"));
    }
    let mut a = strs(&["restore", "--staged", "--"]);
    a.extend(p);
    done(change(root, &a))
}

/// Throws changes away: tracked files go back to their last commit, new (untracked) ones to the Trash.
pub fn discard(root: &str, paths: &[String]) -> Result<(), String> {
    unknown(root)?;
    let p = inside_paths(root, paths);
    if p.is_empty() {
        return Err(t("gitNative.err.nothingDiscard"));
    }
    let mut a = strs(&["status", "--porcelain=v1", "-z", "--untracked-files=all", "--"]);
    a.extend(p.iter().cloned());
    let refs: Vec<&str> = a.iter().map(|s| s.as_str()).collect();
    let status = read(root, &refs).unwrap_or_default();
    let untracked: Vec<String> = status.split('\0').filter_map(|e| e.strip_prefix("?? ").map(String::from)).collect();
    let tracked: Vec<String> = p.iter().filter(|x| !untracked.contains(x)).cloned().collect();
    let mut r = Ok(());
    if !tracked.is_empty() {
        let mut b = strs(&["restore", "--"]);
        b.extend(tracked);
        r = change(root, &b);
    }
    // New files go to the Trash, as VS Code does (they can be put back from there).
    if r.is_ok() {
        for f in p.iter().filter(|x| untracked.contains(x)) {
            if let Some(abs) = fsx::inside(root, f)
                && let Err(e) = trash(Path::new(&abs))
            {
                tracing::warn!("trash {abs}: {e}");
            }
        }
    }
    done(r)
}

/// How a commit goes on after it is made.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum CommitHow {
    Commit,
    /// Then push.
    Push,
    /// Then pull (when behind) and push.
    Sync,
}

/// Commits (with `add -A` first when nothing was staged and the user said so), then pushes when asked.
pub fn commit(root: &str, message: &str, all: bool, push: bool) -> Result<(), String> {
    unknown(root)?;
    let m = message.trim();
    if m.is_empty() {
        return Err(t("gitNative.err.writeMessage"));
    }
    if all {
        done(change(root, &strs(&["add", "-A"])))?;
    }
    let mut r = change(root, &strs(&["commit", "-m", m]));
    if r.is_ok() && push {
        r = change(root, &strs(&["push"]));
    }
    done(r)
}

/// The page's commit buttons: commit, commit and push, commit and sync.
pub fn commit_with(repo: &Repo, message: &str, all: bool, how: CommitHow) -> Result<(), String> {
    commit(&repo.root, message, all, how == CommitHow::Push)?;
    if how == CommitHow::Sync {
        sync(&repo.root, None)?;
    }
    Ok(())
}

pub fn push(root: &str) -> Result<(), String> {
    unknown(root)?;
    done(change(root, &strs(&["push"])))
}

pub fn pull(root: &str) -> Result<(), String> {
    unknown(root)?;
    done(change(root, &strs(&["pull", "--ff-only"])))
}

pub fn fetch(root: &str) -> Result<(), String> {
    unknown(root)?;
    done(change(root, &strs(&["fetch"])))
}

/// Publishes the branch: `push -u origin HEAD`.
pub fn publish(root: &str) -> Result<(), String> {
    unknown(root)?;
    done(change(root, &strs(&["push", "-u", "origin", "HEAD"])))
}

/// Sync: pull when behind (or when the state isn't known), then push.
pub fn sync(root: &str, behind: Option<i64>) -> Result<(), String> {
    if behind.is_none_or(|b| b > 0) {
        pull(root)?;
    }
    push(root)
}

// ---------- the questions ----------

/// What the commit button does first (VS Code's smart commit).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum CommitStart {
    /// "write a commit message".
    NeedMessage(String),
    /// Nothing is staged and the user said "never" to staging everything.
    NothingStaged(String),
    /// Ask: `buttons` are Yes, Always, Never (Cancel is added by the screen).
    Ask { text: String, buttons: Vec<String> },
    /// Commit now; `all` stages everything first.
    Go { all: bool },
}

pub fn commit_start(repo: &Repo, message: &str) -> CommitStart {
    if message.trim().is_empty() {
        return CommitStart::NeedMessage(t("git.commit.needMessage"));
    }
    if repo.files.iter().any(|f| f.staged) {
        return CommitStart::Go { all: false };
    }
    match prefs::string("git.smartCommit").as_deref() {
        Some("never") => CommitStart::NothingStaged(t("git.commit.nothingStaged")),
        Some("always") => CommitStart::Go { all: true },
        _ => CommitStart::Ask { text: t("git.commit.smartAsk"), buttons: vec![t("git.commit.yes"), t("git.commit.always"), t("git.commit.never")] },
    }
}

/// The answer to the smart commit question: 0 yes, 1 always, 2 never, anything else cancelled. None: don't commit.
pub fn commit_answer(index: i32) -> Option<bool> {
    match index {
        0 => Some(true),
        1 => {
            prefs::set("git.smartCommit", "always");
            Some(true)
        }
        2 => {
            prefs::set("git.smartCommit", "never");
            None
        }
        _ => None,
    }
}

/// The question before files are thrown away: its text, its buttons (Cancel is added by the screen) and, for each button,
/// the files it discards.
#[derive(Debug, Clone, Serialize)]
pub struct DiscardPrompt {
    pub text: String,
    pub detail: String,
    pub buttons: Vec<String>,
    pub choices: Vec<Vec<String>>,
}

pub fn discard_prompt(list: &[Change]) -> Option<DiscardPrompt> {
    if list.is_empty() {
        return None;
    }
    let untracked: Vec<&Change> = list.iter().filter(|f| f.status == "U").collect();
    let tracked: Vec<&Change> = list.iter().filter(|f| f.status != "U").collect();
    let name = |f: &Change| format!("'{}'", basename(&f.path));
    let paths = |v: &[&Change]| v.iter().map(|f| f.path.clone()).collect::<Vec<_>>();
    let n = |v: usize| v.to_string();
    let trash_text = |c: usize| {
        let text = if c == 1 { tp("git.discard.trashOne", &[("name", &name(untracked[0]))]) } else { tp("git.discard.trashMany", &[("count", &n(c))]) };
        (text, t(if c == 1 { "git.discard.trashOneDetail" } else { "git.discard.trashManyDetail" }))
    };
    if untracked.is_empty() {
        let restore = tracked.iter().all(|f| f.status == "D");
        let one = tracked.len() == 1;
        let text = if restore {
            if one { tp("git.discard.restoreOne", &[("name", &name(tracked[0]))]) } else { tp("git.discard.restoreAll", &[("count", &n(tracked.len()))]) }
        } else if one {
            tp("git.discard.discardOne", &[("name", &name(tracked[0]))])
        } else {
            format!("{}\n\n{}", tp("git.discard.discardAll", &[("count", &n(tracked.len()))]), t("git.discard.irreversible"))
        };
        let button = if restore {
            if one { t("git.discard.restoreFile") } else { tp("git.discard.restoreAllBtn", &[("count", &n(tracked.len()))]) }
        } else if one {
            t("git.discard.discardFile")
        } else {
            tp("git.discard.discardAllBtn", &[("count", &n(tracked.len()))])
        };
        return Some(DiscardPrompt { text, detail: String::new(), buttons: vec![button], choices: vec![paths(&tracked)] });
    }
    let (text, detail) = trash_text(untracked.len());
    if tracked.is_empty() {
        return Some(DiscardPrompt { text, detail, buttons: vec![t("git.discard.toTrash")], choices: vec![paths(&untracked)] });
    }
    let more = if tracked.len() == 1 { tp("git.discard.discardOne", &[("name", &name(tracked[0]))]) } else { tp("git.discard.discardAll", &[("count", &n(tracked.len()))]) };
    Some(DiscardPrompt {
        text: format!("{text} {detail}\n\n{more}\n\n{}", t("git.discard.irreversible")),
        detail: String::new(),
        buttons: vec![
            if tracked.len() == 1 { t("git.discard.trackedOne") } else { tp("git.discard.trackedAll", &[("count", &n(tracked.len()))]) },
            tp("git.discard.discardAllBtn", &[("count", &n(list.len()))]),
        ],
        choices: vec![paths(&tracked), list.iter().map(|f| f.path.clone()).collect()],
    })
}

// ---------- the changes tree ----------

pub fn basename(p: &str) -> String {
    p.rsplit('/').next().unwrap_or(p).to_string()
}

pub fn dirname(p: &str) -> String {
    p.rfind('/').map(|i| p[..i].to_string()).unwrap_or_default()
}

/// Names compared as people read them: numbers by value, case ignored (Intl.Collator numeric, base sensitivity).
fn natural(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut n = String::new();
                while let Some(c) = x.peek().copied().filter(|c| c.is_ascii_digit()) {
                    n.push(c);
                    x.next();
                }
                let mut m = String::new();
                while let Some(c) = y.peek().copied().filter(|c| c.is_ascii_digit()) {
                    m.push(c);
                    y.next();
                }
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                let o = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// VS Code's order ("path"): folder by folder, a folder's own files before its subfolders.
pub fn compare_paths(a: &str, b: &str) -> Ordering {
    let (x, y): (Vec<&str>, Vec<&str>) = (a.split('/').collect(), b.split('/').collect());
    let mut i = 0;
    loop {
        let (last_x, last_y) = (i == x.len() - 1, i == y.len() - 1);
        if last_x && last_y {
            return natural(x[i], y[i]).then_with(|| x[i].cmp(y[i]));
        }
        if last_x {
            return Ordering::Less;
        }
        if last_y {
            return Ordering::Greater;
        }
        let c = natural(x[i], y[i]);
        if c != Ordering::Equal {
            return c;
        }
        i += 1;
    }
}

/// The name of a status letter in the user's language ("Modified", "Index Added"...).
pub fn status_label(staged: bool, letter: &str) -> String {
    let side = if staged { "index" } else { "work" };
    let key = format!("git.status.{side}.{letter}");
    let v = t(&key);
    if v == key { letter.to_string() } else { v }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum GroupKind {
    Index,
    Work,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileRow {
    pub change: Change,
    pub name: String,
    pub dir: String,
    /// "Modified", "Deleted"...
    pub label: String,
    pub strike: bool,
    /// An AI wrote it (the mark beside the name).
    pub edited: bool,
    /// The full path as the screen's tooltip writes it, with the label.
    pub tip: String,
    pub icon: String,
    /// Dir separator the path uses on this system.
    pub staged: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Group {
    pub kind: GroupKind,
    pub label: String,
    pub files: Vec<FileRow>,
}

/// The button under the message box: Commit while there are changes, else Sync Changes or Publish Branch.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub enum ActionButton {
    Commit { disabled: bool, label: String },
    Publish { label: String },
    Sync { label: String, ahead: i64, behind: i64 },
}

#[derive(Debug, Clone, Serialize)]
pub struct RepoChanges {
    pub repo: Repo,
    pub button: ActionButton,
    pub groups: Vec<Group>,
    /// The branch label with a `*` when there are changes.
    pub branch_label: String,
    pub branch_tip: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChangesView {
    pub repos: Vec<RepoChanges>,
    /// One repo shows without its own row.
    pub single: bool,
    /// The repo the list is scoped to (the one of the open file), if any.
    pub scoped: Option<String>,
    /// The words for an empty list.
    pub empty: Option<String>,
    /// The number the Source Control icon shows ("99+").
    pub badge: String,
}

fn button(r: &Repo) -> ActionButton {
    if !r.files.is_empty() {
        ActionButton::Commit { disabled: false, label: t("git.commit") }
    } else if r.ahead.is_none() {
        ActionButton::Publish { label: t("git.publishBranch") }
    } else if r.ahead.unwrap_or(0) > 0 || r.behind.unwrap_or(0) > 0 {
        ActionButton::Sync { label: t("git.syncBtn"), ahead: r.ahead.unwrap_or(0), behind: r.behind.unwrap_or(0) }
    } else {
        ActionButton::Commit { disabled: true, label: t("git.commit") }
    }
}

/// How many different files changed in all repos, for the icon's badge ("99+" above 99, empty for none).
pub fn badge(repos: &[Repo]) -> String {
    let n: usize = repos.iter().map(|r| r.files.iter().map(|f| f.path.as_str()).collect::<std::collections::HashSet<_>>().len()).sum();
    if n == 0 {
        String::new()
    } else if n > 99 {
        "99+".into()
    } else {
        n.to_string()
    }
}

/// The repo whose folder holds `file` (the deepest), when the list is scoped to the file shown last.
pub fn file_repo<'a>(repos: &'a [Repo], file: &str) -> Option<&'a Repo> {
    let f = if cfg!(windows) { fsx::standard(file).to_lowercase() } else { fsx::standard(file) };
    repos
        .iter()
        .filter(|r| {
            let root = if cfg!(windows) { r.root.to_lowercase() } else { r.root.clone() };
            f.starts_with(&format!("{root}/"))
        })
        .max_by_key(|r| r.root.len())
}

/// The tree Source Control's CHANGES pane shows: per repo the button and the two groups, files sorted VS Code's way (the
/// ones an AI edited first when the list is scoped to one repo).
pub fn changes_view(repos: &[Repo], scoped_file: Option<&str>, no_git: bool) -> ChangesView {
    let only = scoped_file.and_then(|f| file_repo(repos, f));
    let shown: Vec<&Repo> = match only {
        Some(o) => vec![o],
        None => repos.iter().collect(),
    };
    let mut out = vec![];
    for r in &shown {
        let mut groups = vec![];
        for (kind, label, staged) in [(GroupKind::Index, t("git.stagedChanges"), true), (GroupKind::Work, t("git.changes"), false)] {
            let mut list: Vec<&Change> = r.files.iter().filter(|f| f.staged == staged).collect();
            let edited = |f: &Change| u8::from(only.is_some() && !f.editors.is_empty());
            list.sort_by(|a, b| edited(b).cmp(&edited(a)).then_with(|| compare_paths(&a.path, &b.path)));
            if list.is_empty() {
                continue;
            }
            let files = list
                .into_iter()
                .map(|f| {
                    let label = status_label(staged, &f.status);
                    let full = if cfg!(windows) { format!("{}\\{}", r.path, f.path.replace('/', "\\")) } else { format!("{}/{}", r.path, f.path) };
                    FileRow {
                        change: f.clone(),
                        name: basename(&f.path),
                        dir: dirname(&f.path),
                        strike: f.status == "D",
                        edited: !f.editors.is_empty(),
                        tip: format!("{full} • {label}"),
                        label,
                        icon: crate::file_icons::icon_for(&f.path).to_string(),
                        staged,
                    }
                })
                .collect();
            groups.push(Group { kind, label, files });
        }
        let dirty = if r.files.is_empty() { "" } else { "*" };
        out.push(RepoChanges {
            repo: (*r).clone(),
            button: button(r),
            groups,
            branch_label: format!("{}{dirty}", r.branch),
            branch_tip: if dirty.is_empty() { r.branch.clone() } else { tp("git.branchDirtyTip", &[("branch", &r.branch)]) },
        });
    }
    ChangesView {
        single: shown.len() <= 1,
        scoped: only.map(|o| o.root.clone()),
        empty: repos.is_empty().then(|| t(if no_git { "git.noGit" } else { "git.noRepos" })),
        badge: badge(repos),
        repos: out,
    }
}

// ---------- branches and stashes (additions) ----------

/// A local branch.
#[derive(Debug, Clone, Serialize)]
pub struct Branch {
    pub name: String,
    pub current: bool,
    pub upstream: Option<String>,
    pub sha: String,
    pub subject: String,
}

pub fn branches(root: &str) -> Vec<Branch> {
    let out = read(root, &["for-each-ref", "--format=%(refname:short)%1f%(HEAD)%1f%(upstream:short)%1f%(objectname:short)%1f%(subject)", "refs/heads"]).unwrap_or_default();
    out.lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\u{1f}').collect();
            (f.len() >= 5).then(|| Branch {
                name: f[0].into(),
                current: f[1] == "*",
                upstream: (!f[2].is_empty()).then(|| f[2].into()),
                sha: f[3].into(),
                subject: f[4].into(),
            })
        })
        .collect()
}

fn valid_ref(name: &str) -> Result<(), String> {
    crate::worktrees::validate(name).map(|_| ()).map_err(|e| t(&format!("gitNative.wt.err.{}", e.key())))
}

/// Makes a branch from HEAD and switches to it.
pub fn create_branch(root: &str, name: &str) -> Result<(), String> {
    unknown(root)?;
    valid_ref(name)?;
    done(change(root, &strs(&["switch", "-c", name])))
}

/// Switches to a branch.
pub fn checkout(root: &str, name: &str) -> Result<(), String> {
    unknown(root)?;
    if name.starts_with('-') {
        return Err(t("gitNative.wt.err.shape"));
    }
    done(change(root, &strs(&["switch", name])))
}

/// Deletes a branch that is merged (`branch -d`).
pub fn delete_branch(root: &str, name: &str) -> Result<(), String> {
    unknown(root)?;
    if name.starts_with('-') {
        return Err(t("gitNative.wt.err.shape"));
    }
    done(change(root, &strs(&["branch", "-d", "--", name])))
}

/// One entry of the stash.
#[derive(Debug, Clone, Serialize)]
pub struct Stash {
    pub index: usize,
    /// "stash@{0}"
    pub name: String,
    pub message: String,
    pub sha: String,
}

pub fn stashes(root: &str) -> Vec<Stash> {
    let out = read(root, &["stash", "list", "--format=%gd%x1f%H%x1f%gs"]).unwrap_or_default();
    out.lines()
        .enumerate()
        .filter_map(|(i, l)| {
            let f: Vec<&str> = l.split('\u{1f}').collect();
            (f.len() >= 3).then(|| Stash { index: i, name: f[0].into(), sha: f[1].into(), message: f[2].into() })
        })
        .collect()
}

/// Stashes the changes (with untracked files when asked).
pub fn stash_push(root: &str, message: &str, untracked: bool) -> Result<(), String> {
    unknown(root)?;
    let mut a = strs(&["stash", "push"]);
    if untracked {
        a.push("-u".into());
    }
    if !message.trim().is_empty() {
        a.extend(strs(&["-m", message.trim()]));
    }
    done(change(root, &a))
}

fn stash_do(root: &str, verb: &str, index: usize) -> Result<(), String> {
    unknown(root)?;
    done(change(root, &["stash".into(), verb.into(), format!("stash@{{{index}}}")]))
}

pub fn stash_pop(root: &str, index: usize) -> Result<(), String> {
    stash_do(root, "pop", index)
}

pub fn stash_apply(root: &str, index: usize) -> Result<(), String> {
    stash_do(root, "apply", index)
}

pub fn stash_drop(root: &str, index: usize) -> Result<(), String> {
    stash_do(root, "drop", index)
}

/// Runs git for a screen that wants its own words for a failure.
pub fn run_said(root: &str, args: &[&str]) -> Result<String, String> {
    let r = exec(root, &strs(args), &Opts::change(60));
    match r {
        Some(r) if r.ok() => Ok(r.out_str()),
        r => Err(said(r.as_ref())),
    }
}

/// The name of a folder's repo for display.
pub fn repo_name(root: &str) -> String {
    fsx::project_name(root)
}
