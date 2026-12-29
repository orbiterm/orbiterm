//! What the ship sheets show and do: the Create PR page, the merge check, the delete page, and the work itself (commit,
//! push, pull request, local merge, delete). Never `--force`: no force push, no `worktree remove --force`, no `branch -D`
//! of anything but the branch the user asked to delete (GitShip.swift, windows/src/gitship.js).

mod pages;
mod proof;

pub use pages::{CreatePage, DeletePage, Leftover, MergePage, PrMergePage, ShipCommit, commits, create_page, delete_page, into_branches, leftovers, looks_secret, merge_check, pr_merge_page, template};
pub use proof::{CleanupProof, cleanup_proof, cleanup_proof_key};
use pages::*;

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::LazyLock;

use orbiterm_base::{t, tp};
use regex::Regex;
use serde::Serialize;

use crate::fsx;
use crate::run::{CancelToken, Opts, commit_of, exec, gh_path, git, merge_tree, no_hooks, parts, push_env, read, run_gh, said, strs, text};
use crate::ship::*;
use crate::trash::trash;
use crate::worktrees;

/// What kind of thing stopped the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FailKind {
    Nothing,
    Commit,
    Git,
    Gh,
    Conflict,
    Blocked,
    Middle,
    Changed,
    Nested,
    Locked,
    Working,
    Outside,
    End,
    Trash,
    Remove,
}

/// A failure told in plain words: a title, what is left, what git said, and how far it got.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Failure {
    pub kind: FailKind,
    pub title: String,
    pub text: String,
    pub git: String,
    /// Files committed before it failed.
    pub committed: u32,
    /// Whether the branch was pushed before it failed.
    pub pushed: bool,
}

pub fn failure(title: impl Into<String>, txt: impl Into<String>, kind: FailKind) -> Failure {
    Failure { kind, title: title.into(), text: txt.into(), git: String::new(), committed: 0, pushed: false }
}

impl Failure {
    fn git(mut self, g: String) -> Self {
        self.git = g;
        self
    }
    fn committed(mut self, n: u32) -> Self {
        self.committed = n;
        self
    }
    fn pushed(mut self) -> Self {
        self.pushed = true;
        self
    }
}

/// Where the platform's words differ.
fn os(key: &str) -> String {
    t(&format!("{key}.{}", if cfg!(windows) { "win" } else { "mac" }))
}

fn not_here(base: &str) -> String {
    tp(if cfg!(windows) { "gitship.err.notOnPc.title" } else { "gitship.err.notOnMac.title" }, &[("base", base)])
}

/// What a job reports as it goes and how it can be stopped.
pub struct Job<'a> {
    pub cancel: Option<CancelToken>,
    pub step: &'a mut dyn FnMut(&str),
}

impl Job<'_> {
    fn step(&mut self, name: &str) {
        (self.step)(name);
    }
    fn opts(&self, o: Opts) -> Opts {
        o.cancel(self.cancel.clone())
    }
}

// ---------- doing ----------

/// Commits what's left (hooks run: the user's commit) with `message`. None: done; else the failure.
fn commit_all(dir: &str, message: &str, job: &Job) -> Option<Failure> {
    let add = exec(dir, &strs(&["add", "-A"]), &job.opts(Opts::change(60)));
    if !add.as_ref().is_some_and(|a| a.ok()) {
        return Some(failure(t("gitship.err.commit.title"), t("gitship.err.nothingSent"), FailKind::Commit).git(said(add.as_ref())));
    }
    let r = exec(dir, &strs(&["commit", "-m", message]), &job.opts(Opts::change(120)));
    if !r.as_ref().is_some_and(|a| a.ok()) {
        return Some(failure(t("gitship.err.commit.title"), t("gitship.err.nothingSent"), FailKind::Commit).git(said(r.as_ref())));
    }
    None
}

/// How a pull request was made.
#[derive(Debug, Clone, Serialize)]
pub enum PrOutcome {
    /// Opened with gh.
    Done { url: String, number: u64 },
    /// Pushed; the host's form is to be opened in the browser.
    Browser { url: String },
    /// Pushed; this host has no form to open.
    PushedOnly,
    Failed(Failure),
}

/// Commit what's left, push the branch, then the pull request: with gh when it's signed in, else the host's form in the
/// browser. `step` hears "commit", "push" and "pr" as each starts.
pub fn create_pr(top: &str, title: &str, body: &str, into: &str, job: &mut Job) -> PrOutcome {
    let fail = |f: Failure| PrOutcome::Failed(f);
    let Some(mut s) = worktree_status(top, None, false).filter(|s| !s.detached && s.branch != s.base) else {
        return fail(failure(t("gitship.err.nothingToSend.title"), t("gitship.err.noOwnBranch"), FailKind::Nothing));
    };
    let Some(remote) = s.remote.clone() else { return fail(failure(t("gitship.err.noRemote"), "", FailKind::Nothing)) };
    let title = title.trim();
    if title.is_empty() {
        return fail(failure(t("gitship.err.titleFirst"), "", FailKind::Nothing));
    }
    let into = if into.is_empty() { s.base.clone() } else { into.to_string() };
    let mut committed = 0;
    if s.dirty > 0 {
        // `add -A` takes everything: a file this big can't be pushed (GitHub stops at 100 MB), and it would stay in the commit.
        let Some(left) = uncommitted(&s.top) else { return fail(failure(t("gitship.err.deleteRead.title"), t("gitship.err.nothingSent"), FailKind::Nothing)) };
        if let Some(big) = left.into_iter().find(|x| x.big) {
            return fail(failure(tp("gitship.err.bigFile.title", &[("path", &big.path)]), t("gitship.err.bigFile.text"), FailKind::Nothing));
        }
        job.step("commit");
        committed = s.dirty;
        if let Some(f) = commit_all(&s.top, title, job) {
            return fail(f);
        }
        s = worktree_status(top, None, false).unwrap_or(s);
    }
    job.step("push");
    // The user's own ssh settings stay (several accounts, other keys); with no terminal and no credential window, a push
    // that needs a password fails at once instead of waiting.
    let push_name = s.push_remote.as_ref().map_or(remote.name.clone(), |p| p.name.clone());
    let push = exec(&s.top, &strs(&["push", "-u", &push_name, &format!("{0}:{0}", s.branch_ref())]), &job.opts(Opts::change(120).env(push_env(&s.top))));
    let sent_note = if committed > 0 { tp("gitship.sent.committed", &[("count", &committed.to_string())]) } else { t("gitship.err.nothingSent") };
    if !push.as_ref().is_some_and(|p| p.ok()) {
        let err = push.as_ref().map(|p| p.err_str()).unwrap_or_default();
        let last = said(push.as_ref());
        let b = &s.branch;
        if push.as_ref().is_some_and(|p| p.status == -1) {
            return fail(failure(t("gitship.err.pushSlow.title"), t("gitship.err.nothingElse"), FailKind::Git).committed(committed));
        }
        static AUTH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)could not read Username|Authentication failed|terminal prompts disabled|could not read Password|Logon failed|no credential").expect("a fixed pattern"));
        let f = if AUTH.is_match(&err) {
            failure(tp("gitship.err.push.title", &[("branch", b)]), tp(&format!("gitship.err.pushAuth.{}", if cfg!(windows) { "win" } else { "mac" }), &[("host", &remote.label()), ("sent", &sent_note)]), FailKind::Git).git(last)
        } else if err.contains("passphrase") {
            failure(tp("gitship.err.push.title", &[("branch", b)]), os("gitship.err.pushPassphrase"), FailKind::Git).git(last)
        } else if err.contains("Permission denied") || err.contains("Could not read from remote repository") {
            failure(tp("gitship.err.push.title", &[("branch", b)]), tp("gitship.err.pushDenied.text", &[("remote", &push_name), ("sent", &sent_note)]), FailKind::Git).git(last)
        } else if ["non-fast-forward", "fetch first", "[rejected]"].iter().any(|w| err.contains(w)) {
            failure(tp("gitship.err.pushRejected.title", &[("branch", b)]), tp("gitship.err.pushRejected.text", &[("branch", b), ("remote", &remote.name)]), FailKind::Git).git(last)
        } else {
            failure(tp("gitship.err.push.title", &[("branch", b)]), sent_note, FailKind::Git).git(last)
        };
        return fail(f.committed(committed));
    }
    job.step("pr");
    let repo = format!("{}/{}", remote.owner, remote.repo);
    // Pushed to a fork: the pull request names where the branch is.
    let head_ref = s.push_remote.as_ref().map_or(s.branch.clone(), |p| format!("{}:{}", p.owner, s.branch));
    let body = body.replace("\r\n", "\n");
    if let (true, Some(gh)) = (s.gh_signed_in, gh_path()) {
        let o = job.opts(Opts::read(60).input(body.clone().into_bytes()));
        let r = run_gh(&gh, &["pr", "create", "--repo", &repo, "--base", &into, "--head", &head_ref, "--title", title, "--body-file", "-"], Some(&s.top), &remote.host, &o);
        let out = r.as_ref().map(|r| format!("{}\n{}", r.out_str(), r.err_str())).unwrap_or_default();
        let url = out.split_whitespace().rfind(|w| w.starts_with("https://") && w.contains("/pull/")).map(String::from);
        if let (Some(url), Some(r)) = (&url, &r)
            && (r.ok() || out.contains("already exists"))
        {
            return PrOutcome::Done { number: url.rsplit('/').next().and_then(|n| n.parse().ok()).unwrap_or(0), url: url.clone() };
        }
        if r.as_ref().is_some_and(|r| r.status == -1) {
            return fail(failure(t("gitship.err.pr.title"), tp("gitship.err.pr.slow", &[("branch", &s.branch), ("remote", &remote.name)]), FailKind::Gh).pushed());
        }
        return fail(failure(t("gitship.err.pr.title"), tp("gitship.err.pr.text", &[("branch", &s.branch), ("remote", &remote.name)]), FailKind::Gh).git(said(r.as_ref())).pushed());
    }
    match browser_url(&remote, &head_ref, &into, title, &body) {
        Some(url) => PrOutcome::Browser { url },
        None => PrOutcome::PushedOnly,
    }
}

/// How a local merge ended.
#[derive(Debug, Clone, Serialize)]
pub enum MergeOutcome {
    Done { base: String, commits: u32, base_folder: String },
    Conflict { conflicts: Vec<String>, committed: u32 },
    Blocked { blocked: Vec<String>, committed: u32 },
    Middle { committed: u32 },
    Failed(Failure),
}

/// `git merge` of the branch into the base: in the base's folder when it has one, else by moving the base's ref without
/// touching any folder. A conflict found at the last moment is undone at once.
pub fn merge_local(top: &str, message: &str, job: &mut Job) -> MergeOutcome {
    let fail = |f: Failure| MergeOutcome::Failed(f);
    let Some(mut s) = worktree_status(top, None, false).filter(|s| !s.detached && s.branch != s.base && !s.base_rev.is_empty()) else {
        return fail(failure(t("gitship.err.nothingToMerge"), "", FailKind::Nothing));
    };
    let mut committed = 0;
    if s.dirty > 0 {
        job.step("commit");
        committed = s.dirty;
        let msg = message.trim();
        if msg.is_empty() {
            return fail(failure(tp("gitship.err.writeMessage", &[("count", &s.dirty.to_string())]), "", FailKind::Nothing));
        }
        if let Some(f) = commit_all(&s.top, msg, job) {
            return fail(f);
        }
        s = worktree_status(top, None, false).unwrap_or(s);
    }
    let check = merge_check(&s);
    if !check.conflicts.is_empty() {
        return MergeOutcome::Conflict { conflicts: check.conflicts, committed };
    }
    if !check.blocked.is_empty() {
        return MergeOutcome::Blocked { blocked: check.blocked, committed };
    }
    if check.in_middle {
        return MergeOutcome::Middle { committed };
    }
    let before = s.ahead;
    job.step("merge");
    let branch = s.branch.clone();
    let nothing = || t("gitship.err.nothingChanged");
    if let Some(bf) = s.base_folder.clone().filter(|b| Path::new(b).exists()) {
        // It was on the base a moment ago; a switch since would put the merge on another branch.
        if text(&bf, &["symbolic-ref", "-q", "HEAD"]) != s.base_ref() {
            return fail(failure(tp("gitship.err.baseMoved.title", &[("base", &s.base)]), nothing(), FailKind::Git).committed(committed));
        }
        let (Some(sha), Some(old)) = (commit_of(&bf, &s.branch_ref()), commit_of(&bf, "HEAD")) else {
            return fail(failure(t("gitship.err.branchesRead"), nothing(), FailKind::Git).committed(committed));
        };
        // Git's own message names the branch by its short name, but a tag of that name would be merged instead of it.
        let mut a = strs(&["merge", "--no-edit", "--no-overwrite-ignore"]);
        if commit_of(&bf, &branch).as_ref() == Some(&sha) {
            a.extend(["--".into(), branch.clone()]);
        } else {
            a.extend(["-m".into(), format!("Merge branch '{branch}' into {}", s.base), "--".into(), s.branch_ref()]);
        }
        let r = exec(&bf, &a, &job.opts(Opts::change(120)));
        if !r.as_ref().is_some_and(|r| r.ok()) {
            // Undone only when it is this merge: one the user began in that folder meanwhile is theirs.
            if commit_of(&bf, "HEAD") == Some(old) && commit_of(&bf, "MERGE_HEAD") == Some(sha) {
                let undone = exec(&bf, &strs(&["merge", "--abort"]), &Opts::change(30));
                if !undone.as_ref().is_some_and(|u| u.ok()) {
                    return fail(failure(tp("gitship.err.merge.title", &[("branch", &branch)]), "", FailKind::Middle).git(said(undone.as_ref())).committed(committed));
                }
                return fail(failure(tp("gitship.err.baseMoved.title", &[("base", &s.base)]), nothing(), FailKind::Git).git(said(r.as_ref())).committed(committed));
            }
            return fail(failure(tp("gitship.err.merge.title", &[("branch", &branch)]), nothing(), FailKind::Git).git(said(r.as_ref())).committed(committed));
        }
    } else {
        if s.base_rev != s.base {
            return fail(failure(not_here(&s.base), t("gitship.err.createPrInstead"), FailKind::Nothing));
        }
        // Moving the ref under a worktree that has the base checked out (its folder missing: a drive that isn't there)
        // would leave that worktree's files and index behind it.
        let Some(list) = worktree_list(&s.top) else { return fail(failure(t("gitship.err.branchesRead"), nothing(), FailKind::Git).committed(committed)) };
        if let Some(w) = list.into_iter().find(|x| x.branch.as_deref() == Some(s.base.as_str())) {
            return fail(failure(tp("gitship.err.baseFolderGone.title", &[("base", &s.base)]), tp("gitship.err.baseFolderGone.text", &[("path", &w.path)]), FailKind::Nothing));
        }
        let (Some(base_sha), Some(branch_sha)) = (commit_of(&s.top, &s.base_ref()), commit_of(&s.top, &s.branch_ref())) else {
            return fail(failure(t("gitship.err.branchesRead"), nothing(), FailKind::Git).committed(committed));
        };
        let anc = git(&s.top, &["merge-base", "--is-ancestor", &base_sha, &branch_sha], &Opts::read(10));
        let mut target = branch_sha.clone();
        if !anc.is_some_and(|a| a.ok()) {
            let mt = merge_tree(&s.top, &["--no-messages", &base_sha, &branch_sha]);
            let Some(mt) = mt.filter(|m| m.ok()) else {
                return fail(failure(tp("gitship.err.baseMoved.title", &[("base", &s.base)]), nothing(), FailKind::Git).committed(committed));
            };
            let tree = mt.out_str().lines().next().unwrap_or("").trim().to_string();
            let c = exec(&s.top, &strs(&["commit-tree", &tree, "-p", &base_sha, "-p", &branch_sha, "-m", &format!("Merge branch '{branch}' into {}", s.base)]), &job.opts(Opts::change(30)));
            let Some(c) = c.as_ref().filter(|c| c.ok()) else {
                return fail(failure(t("gitship.err.mergeCommit"), nothing(), FailKind::Git).git(said(c.as_ref())).committed(committed));
            };
            target = c.out_str().trim().to_string();
        }
        let u = exec(&s.top, &strs(&["update-ref", "-m", &format!("orbiterm: merge {branch}"), &format!("refs/heads/{}", s.base), &target, &base_sha]), &job.opts(Opts::change(10)));
        if !u.as_ref().is_some_and(|u| u.ok()) {
            return fail(failure(tp("gitship.err.baseMoved.title", &[("base", &s.base)]), nothing(), FailKind::Git).git(said(u.as_ref())).committed(committed));
        }
    }
    MergeOutcome::Done { base: s.base.clone(), commits: before, base_folder: s.base_folder.clone().unwrap_or_default() }
}

/// "Push develop": the base branch itself, whatever the folders are on (never a bare `git push`).
pub fn push_base(top: &str, job: &Job) -> Result<(), Failure> {
    let Some(s) = worktree_status(top, None, false) else { return Err(failure(t("gitship.err.noRemote"), "", FailKind::Nothing)) };
    let Some(remote) = s.remote.clone() else { return Err(failure(t("gitship.err.noRemote"), "", FailKind::Nothing)) };
    if s.base_rev != s.base {
        return Err(failure(not_here(&s.base), "", FailKind::Nothing));
    }
    let dir = s.base_folder.clone().filter(|b| Path::new(b).exists()).unwrap_or_else(|| s.main.clone());
    let has_up = !text(&dir, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", &format!("{}@{{u}}", s.base_ref())]).is_empty();
    let mut a = strs(&["push"]);
    if !has_up {
        a.push("-u".into());
    }
    a.extend([remote.name.clone(), format!("refs/heads/{0}:refs/heads/{0}", s.base)]);
    let r = exec(&dir, &a, &job.opts(Opts::change(120).env(push_env(&dir))));
    if !r.as_ref().is_some_and(|r| r.ok()) {
        return Err(failure(tp("gitship.err.pushBase.title", &[("base", &s.base)]), "", FailKind::Git).git(said(r.as_ref())));
    }
    Ok(())
}

/// Merges the open PR on GitHub with gh, refused by GitHub when its head moved since the sheet showed it. Ok(queued).
pub fn merge_pr(top: &str, number: u64, sha: &str, method: &str, job: &Job) -> Result<bool, Failure> {
    let s = worktree_status(top, None, false);
    let (Some(s), Some(gh)) = (s, gh_path()) else { return Err(failure(t("gitship.err.noGh"), "", FailKind::Nothing)) };
    let Some(remote) = s.remote.clone() else { return Err(failure(t("gitship.err.noGh"), "", FailKind::Nothing)) };
    let repo = format!("{}/{}", remote.owner, remote.repo);
    let flag = match method {
        "squash" => "--squash",
        "rebase" => "--rebase",
        _ => "--merge",
    };
    let n = number.to_string();
    let mut args = vec!["pr", "merge", n.as_str(), "--repo", repo.as_str(), flag];
    if !sha.is_empty() {
        args.extend(["--match-head-commit", sha]);
    }
    let r = run_gh(&gh, &args, Some(&s.top), &remote.host, &job.opts(Opts::read(60)));
    let out = r.as_ref().map(|r| format!("{}\n{}", r.out_str(), r.err_str())).unwrap_or_default();
    if !r.as_ref().is_some_and(|r| r.ok()) {
        let low = out.to_lowercase();
        if low.contains("head branch was modified") || out.contains("match-head-commit") {
            return Err(failure(tp("gitship.err.changedSince.title", &[("branch", &s.branch)]), t("gitship.err.lookAgainMerge"), FailKind::Gh).git(said(r.as_ref())));
        }
        return Err(failure(t("gitship.err.ghMerge.title"), "", FailKind::Gh).git(said(r.as_ref())));
    }
    Ok(out.contains("merge queue") || out.contains("will be automatically merged") || out.contains("auto-merge"))
}

/// What stops a delete (None: nothing): looked at before any chat ends, and again before anything is moved.
pub fn delete_check(top: &str, delete_branch: bool, force: bool, expect: &str, known: Option<&WorktreeStatus>) -> Option<Failure> {
    may_delete(top, delete_branch, force, expect, known).err()
}

/// The worktree as it is now, when nothing stops its delete. A fresh look is needed: with an old state a commit made since
/// could go with the branch.
fn may_delete(top: &str, delete_branch: bool, force: bool, expect: &str, known: Option<&WorktreeStatus>) -> Result<WorktreeStatus, Failure> {
    let unread = || failure(t("gitship.err.deleteRead.title"), t("gitship.err.deleteRead.text"), FailKind::Nothing);
    worktrees::forget();
    let mut s = worktree_status(top, known, true).ok_or_else(unread)?;
    // `top` goes to the Trash as it is given: it has to be the worktree that was looked at, not a folder inside it.
    if !same(&s.top, top) && worktrees::real_up(&s.top) != worktrees::real_up(top) {
        return Err(unread());
    }
    s.pr = known.and_then(|k| k.pr.clone());
    // The sheet showed one state of the branch; commits that came since weren't looked at by the user.
    if !expect.is_empty() && s.local_sha != expect {
        return Err(failure(tp("gitship.err.changedSince.title", &[("branch", &s.branch)]), t("gitship.err.lookAgainDecide"), FailKind::Changed));
    }
    let page = delete_page(&s);
    if page.unknown {
        return Err(unread());
    }
    if let Some(first) = page.nested.first() {
        return Err(failure(t("gitship.err.nested.title"), tp("gitship.err.nested.text", &[("path", first)]), FailKind::Nested));
    }
    if page.orphans > 0 {
        let n = page.orphans.to_string();
        let sha = if page.orphan_sha.is_empty() { "HEAD" } else { page.orphan_sha.as_str() };
        return Err(failure(tp("gitship.err.orphans.title", &[("count", &n)]), tp("gitship.err.orphans.text", &[("count", &n), ("sha", sha)]), FailKind::Changed));
    }
    if delete_branch && !s.detached && !page.safe && !force {
        return Err(failure(tp("gitship.err.unsaved.title", &[("branch", &s.branch)]), t("gitship.err.lookAgainDecide"), FailKind::Changed));
    }
    if s.locked {
        return Err(failure(tp("gitship.err.locked.title", &[("branch", &s.branch)]), tp("gitship.err.locked.text", &[("top", top)]), FailKind::Locked));
    }
    Ok(s)
}

/// A delete that went through.
#[derive(Debug, Clone, Serialize)]
pub struct Deleted {
    pub branch: String,
    pub sha: String,
    pub branch_kept: bool,
    /// Why the branch stayed, when the folder went but the branch couldn't.
    pub branch_error: Option<String>,
}

/// The folder to the Trash (Recycle Bin), its record out of git, and the branch when asked (the caller ended the chats and
/// checked that the branch is safe or that the user knows it isn't). The first failure stops it, saying what is left.
pub fn delete_worktree(top: &str, delete_branch: bool, force: bool, expect: &str, known: Option<&WorktreeStatus>, job: &mut Job) -> Result<Deleted, Failure> {
    let s = may_delete(top, delete_branch, force, expect, known)?;
    let with = |rest: &[&str]| -> Vec<String> { no_hooks().into_iter().chain(rest.iter().map(|s| s.to_string())).collect() };
    // The branch as it was looked at: gone with the folder only while it still is that commit.
    let tip = if s.detached { None } else { commit_of(&s.main, &s.branch_ref()) };
    let sha = if s.detached { String::new() } else { text(&s.main, &["rev-parse", "--short", &s.branch_ref()]) };
    job.step("trash");
    let leaf = fsx::leaf(top);
    if Path::new(top).exists() {
        if cfg!(windows) && (top.starts_with("\\\\") || top.starts_with("//")) {
            // A network share has no Recycle Bin: never sent there (it would only fail), never deleted for good.
            return Err(failure(t("gitship.err.noBin.win"), t("gitship.err.noTrash.text"), FailKind::Trash));
        }
        if let Err(e) = trash(Path::new(top)) {
            let msg = e.said;
            if e.no_trash {
                return Err(failure(t("gitship.err.noTrash.mac"), t("gitship.err.noTrash.text"), FailKind::Trash));
            }
            if cfg!(windows) {
                if msg.to_lowercase().contains("abort") {
                    return Err(failure(t("gitship.err.bin.win"), t("gitship.err.bin.text.win"), FailKind::Trash));
                }
                // Windows locks a file a program has open: a dev server holding node_modules, an editor.
                if Path::new(top).exists() {
                    return Err(failure(tp("gitship.err.inUse.title", &[("folder", &leaf)]), t("gitship.err.inUse.text"), FailKind::Trash).git(msg));
                }
                return Err(failure(t("gitship.err.bin.fail.win"), t("gitship.err.nothingDeleted"), FailKind::Trash).git(msg));
            }
            return Err(failure(t("gitship.err.trash.mac"), t("gitship.err.nothingDeleted"), FailKind::Trash).git(msg));
        }
        // Some of it may be left (a file locked half way): its record stays, and the user is told.
        if cfg!(windows) && Path::new(top).exists() {
            return Err(failure(tp("gitship.err.inUse.title", &[("folder", &leaf)]), t("gitship.err.inUse.partial"), FailKind::Trash));
        }
    }
    // The folder is gone, so a cancel comes too late from here on: git only forgets its record (never `prune`: another
    // worktree on a drive that isn't there keeps its own).
    let rm = exec(&s.main, &with(&["worktree", "remove", "--", top]), &Opts::change(60));
    if !rm.as_ref().is_some_and(|r| r.ok()) {
        // Its record may already be gone (another git did it): fine, as long as the folder isn't registered any more.
        if worktree_list(&s.main).is_none_or(|l| l.iter().any(|w| same(&w.path, top) || worktrees::real_up(&w.path) == worktrees::real_up(top))) {
            return Err(failure(t("gitship.err.forget.title"), os("gitship.err.forget"), FailKind::Remove).git(said(rm.as_ref())));
        }
    }
    let mut kept = !delete_branch;
    let mut was = sha.clone();
    if delete_branch && !s.detached {
        job.step("branch");
        let moved = tip.is_none() || commit_of(&s.main, &s.branch_ref()) != tip;
        if moved {
            finish(top);
            let why = tp("gitship.err.changedSince.title", &[("branch", &s.branch)]);
            return Ok(Deleted { branch: s.branch.clone(), sha, branch_kept: true, branch_error: Some(why) });
        }
        let r = exec(&s.main, &with(&["branch", "-D", "--", &s.branch]), &Opts::change(30));
        match r.as_ref().filter(|r| r.ok()) {
            Some(r) => {
                let out = r.out_str();
                if let Some(w) = out.find("was ") {
                    let hex: String = out[w + 4..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
                    if !hex.is_empty() {
                        was = hex;
                    }
                }
                kept = false;
            }
            None => {
                finish(top);
                return Ok(Deleted { branch: s.branch.clone(), sha, branch_kept: true, branch_error: Some(said(r.as_ref())) });
            }
        }
    }
    finish(top);
    Ok(Deleted { branch: s.branch.clone(), sha: was, branch_kept: kept, branch_error: None })
}

fn finish(top: &str) {
    worktrees::forget();
    forget_ship(top);
    crate::repos::forget();
}
