//! What the ship sheets show and do: the Create PR page, the merge check, the delete page, and the work itself (commit,
//! push, pull request, local merge, delete). Never `--force`: no force push, no `worktree remove --force`, no `branch -D`
//! of anything but the branch the user asked to delete (GitShip.swift, windows/src/gitship.js).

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

// ---------- what the sheets show ----------

/// A commit of the branch.
#[derive(Debug, Clone, Serialize)]
pub struct ShipCommit {
    pub hash: String,
    pub subject: String,
    pub body: String,
}

/// The branch's commits not in the base, oldest first (at most 100).
pub fn commits(s: &WorktreeStatus) -> Vec<ShipCommit> {
    if s.base_rev.is_empty() {
        return vec![];
    }
    let range = format!("{}..HEAD", s.base_ref());
    let raw = read(&s.top, &["log", "--reverse", "-n", "100", "--format=%h%x1f%s%x1f%b%x1e", &range]).unwrap_or_default();
    raw.split('\x1e')
        .filter_map(|rec| {
            let f: Vec<&str> = rec.trim().split('\x1f').collect();
            (f.len() >= 2 && !f[0].is_empty()).then(|| ShipCommit { hash: f[0].into(), subject: f[1].into(), body: if f.len() > 2 { f[2..].join("\x1f").trim().to_string() } else { String::new() } })
        })
        .collect()
}

/// The repo's pull request template, when it has one (a plain file under 20 KB).
pub fn template(top: &str) -> Option<String> {
    for rel in [
        ".github/pull_request_template.md",
        ".github/PULL_REQUEST_TEMPLATE.md",
        "docs/pull_request_template.md",
        "docs/PULL_REQUEST_TEMPLATE.md",
        "pull_request_template.md",
        "PULL_REQUEST_TEMPLATE.md",
    ] {
        let p = format!("{top}/{rel}");
        if let Ok(md) = std::fs::symlink_metadata(&p)
            && md.is_file()
            && md.len() < 20_000
            && let Ok(s) = std::fs::read_to_string(&p)
        {
            return Some(s.trim().to_string());
        }
    }
    None
}

/// The branches a pull request can go into (the remote's), the base first; a note when the base isn't on the remote.
pub fn into_branches(s: &WorktreeStatus) -> (Vec<String>, Option<String>) {
    let Some(r) = &s.remote else { return (vec![s.base.clone()], None) };
    let prefix = format!("{}/", r.name);
    let refs = read(&s.top, &["for-each-ref", "--format=%(refname:short)", &format!("refs/remotes/{}", r.name)]);
    let mut all: Vec<String> = refs.unwrap_or_default().lines().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).filter(|x| *x != r.name && *x != format!("{prefix}HEAD") && x.starts_with(&prefix)).map(|x| x[prefix.len()..].to_string()).collect();
    if all.is_empty() {
        return (vec![s.base.clone()], None);
    }
    let order = ["main", "master", "develop"];
    let rank = |x: &String| if *x == s.base { -1 } else { order.iter().position(|o| o == x).map_or(99, |p| p as i32) };
    all.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.cmp(b)));
    let mut note = None;
    if !all.contains(&s.base) {
        let def = text(&s.top, &["symbolic-ref", "-q", &format!("refs/remotes/{}/HEAD", r.name)]).replace(&format!("refs/remotes/{prefix}"), "");
        let first = if all.contains(&def) { def } else { all[0].clone() };
        all.retain(|x| *x != first);
        all.insert(0, first.clone());
        note = Some(tp("gitship.note.baseMissing", &[("base", &s.base), ("remote", &r.name), ("first", &first)]));
    }
    (all, note)
}

/// A file name that looks like it holds a secret (keys, tokens, .env files that aren't examples).
pub fn looks_secret(p: &str) -> bool {
    let n = fsx::leaf(p).to_lowercase();
    if n.starts_with(".env") {
        return ![".example", ".sample", ".template", ".dist"].iter().any(|x| n.ends_with(x));
    }
    if [".pem", ".p12", ".pfx", ".key", ".keystore", ".jks", ".ppk"].iter().any(|x| n.ends_with(x)) {
        return true;
    }
    ["secret", "credential", "id_rsa", "id_ed25519", "id_ecdsa", "service-account", "serviceaccount", ".npmrc", ".pypirc", ".netrc", "token"].iter().any(|x| n.contains(x))
}

const BIG_FILE: u64 = 50 << 20;

/// A file nobody committed yet.
#[derive(Debug, Clone, Serialize)]
pub struct Leftover {
    pub path: String,
    pub size: u64,
    pub secret: bool,
    pub big: bool,
}

/// What isn't committed yet, as `add -A` would take it: path, size, and whether it looks like a secret or is too big. None
/// when git couldn't say: never taken for "nothing left".
fn uncommitted(dir: &str) -> Option<Vec<Leftover>> {
    Some(
        changed_files(dir)?
            .into_iter()
            .map(|path| {
                let size = std::fs::symlink_metadata(format!("{dir}/{path}")).map_or(0, |m| m.len());
                Leftover { secret: looks_secret(&path), big: size > BIG_FILE, path, size }
            })
            .collect(),
    )
}

/// The first 200 of them, and any after those that needs a warning.
pub fn leftovers(dir: &str) -> Option<Vec<Leftover>> {
    Some(uncommitted(dir)?.into_iter().enumerate().filter(|(i, f)| *i < 200 || f.secret || f.big).map(|(_, f)| f).collect())
}

/// The files `status` names (the new name of a renamed one).
fn changed_files(dir: &str) -> Option<Vec<String>> {
    let r = git(dir, &["status", "--porcelain=v1", "-z", "--untracked-files=all"], &Opts::read(30)).filter(|r| r.ok())?;
    let out = r.out_str();
    let mut entries = out.split('\0');
    let mut files = vec![];
    while let Some(e) = entries.next() {
        let Some(p) = e.get(3..).filter(|p| !p.is_empty()) else { continue };
        files.push(p.to_string());
        if e.starts_with(['R', 'C']) {
            entries.next();
        }
    }
    Some(files)
}

/// The Create PR sheet's data.
#[derive(Debug, Clone, Serialize)]
pub struct CreatePage {
    pub commits: Vec<ShipCommit>,
    pub body: String,
    pub into: Vec<String>,
    pub into_note: Option<String>,
    /// None: git couldn't say what is left (a sheet must not show that as nothing).
    pub leftovers: Option<Vec<Leftover>>,
    pub single_commit: String,
    /// A repo with workflows most likely runs checks on the PR: the done page says so.
    pub has_workflows: bool,
}

pub fn create_page(s: &WorktreeStatus) -> CreatePage {
    let cs = commits(s);
    let (into, note) = into_branches(s);
    let mut body = cs.iter().map(|c| format!("- {}", c.subject)).collect::<Vec<_>>().join("\n");
    let mut single = false;
    if cs.len() == 1 {
        body = cs[0].body.clone();
        single = true;
    }
    if let Some(tpl) = template(&s.top) {
        body = if body.is_empty() { tpl } else { format!("{tpl}\n\n{body}") };
    }
    CreatePage {
        single_commit: if single && !cs[0].subject.is_empty() { cs[0].subject.clone() } else { String::new() },
        commits: cs,
        body,
        into,
        into_note: note,
        leftovers: leftovers(&s.top),
        has_workflows: Path::new(&format!("{}/.github/workflows", s.top)).exists(),
    }
}

/// The files `merge-tree --name-only` says conflict (after the tree's line, until the empty line).
fn conflict_files(out: &str) -> Vec<String> {
    let mut files: Vec<String> = vec![];
    for l in out.split('\n').skip(1) {
        if l.is_empty() {
            break;
        }
        if !files.iter().any(|f| f == l) {
            files.push(l.to_string());
        }
    }
    files
}

/// The conflict check of a local merge.
#[derive(Debug, Clone, Serialize, Default)]
pub struct MergePage {
    pub conflicts: Vec<String>,
    /// Files in the base's folder with changes of their own that the merge would touch.
    pub blocked: Vec<String>,
    /// The base's folder is in the middle of a merge, rebase or cherry-pick.
    pub in_middle: bool,
    /// "nobase": nothing to merge into; or git's words.
    pub problem: Option<String>,
    pub changed: Option<usize>,
    pub new_commits: u32,
    pub commits: Vec<(String, String)>,
}

pub fn merge_check(s: &WorktreeStatus) -> MergePage {
    let mut o = MergePage::default();
    if s.base_rev.is_empty() || s.detached || s.branch == s.base {
        o.problem = Some("nobase".into());
        return o;
    }
    // Commits only: what isn't committed yet is committed first, then this runs again.
    let (base, branch) = (s.base_ref(), s.branch_ref());
    match merge_tree(&s.top, &["--name-only", "--no-messages", &base, &branch]) {
        None => o.problem = Some(t("gitNative.git.didntStart")),
        Some(r) if r.status == 1 => o.conflicts = conflict_files(&r.out_str()),
        Some(r) if r.status != 0 => o.problem = Some(said(Some(&r))),
        _ => {}
    }
    if let Some(bf) = s.base_folder.as_ref().filter(|b| Path::new(b.as_str()).exists()) {
        let range = format!("{base}...{branch}");
        let changed: HashSet<String> = read(bf, &["diff", "--name-only", "-z", "--no-ext-diff", "--no-textconv", &range]).unwrap_or_default().split('\0').filter(|f| !f.is_empty()).map(String::from).collect();
        o.changed = Some(changed.len());
        // A status that fails leaves this empty: git refuses by itself to merge over a changed file.
        o.blocked = changed_files(bf).unwrap_or_default().into_iter().filter(|f| changed.contains(f)).collect();
        let git_dir = text(bf, &["rev-parse", "--absolute-git-dir"]);
        if !git_dir.is_empty() {
            o.in_middle = ["MERGE_HEAD", "rebase-merge", "rebase-apply", "CHERRY_PICK_HEAD"].iter().any(|n| Path::new(&format!("{git_dir}/{n}")).exists());
        }
    }
    o.new_commits = s.ahead + u32::from(s.dirty > 0);
    o.commits = commits(s).into_iter().map(|c| (c.hash, c.subject)).collect();
    o
}

/// The merge-PR sheet's extra: the way GitHub merges here, and for a conflict, which files (no fetch: no network).
#[derive(Debug, Clone, Serialize)]
pub struct PrMergePage {
    /// "merge", "squash" or "rebase".
    pub method: String,
    pub conflicts: Vec<String>,
}

pub fn pr_merge_page(s: &WorktreeStatus) -> PrMergePage {
    let mut o = PrMergePage { method: "merge".into(), conflicts: vec![] };
    let (Some(remote), Some(gh), Some(pr)) = (&s.remote, gh_path(), &s.pr) else { return o };
    let repo = format!("{}/{}", remote.owner, remote.repo);
    let r = run_gh(&gh, &["repo", "view", &repo, "--json", "mergeCommitAllowed,squashMergeAllowed,rebaseMergeAllowed"], Some(&s.top), &remote.host, &Opts::read(20));
    if let Some(r) = r.filter(|r| r.ok())
        && let Ok(v) = serde_json::from_slice::<serde_json::Value>(&r.out)
    {
        if v["mergeCommitAllowed"] == true {
            o.method = "merge".into();
        } else if v["squashMergeAllowed"] == true {
            o.method = "squash".into();
        } else if v["rebaseMergeAllowed"] == true {
            o.method = "rebase".into();
        }
    }
    if pr.mergeable == "CONFLICTING"
        && !pr.base.is_empty()
        && let Some(mt) = merge_tree(&s.top, &["--name-only", "--no-messages", &format!("refs/remotes/{}/{}", remote.name, pr.base), &s.branch_ref()]).filter(|m| m.status == 1)
    {
        o.conflicts = conflict_files(&mt.out_str());
    }
    o
}

/// The Delete sheet's data: is the branch's work saved somewhere else, how many commits are only here, commits only a
/// detached HEAD holds (they go with the folder), and worktrees inside this one.
#[derive(Debug, Clone, Serialize)]
pub struct DeletePage {
    pub safe: bool,
    /// "pr", "base" or "origin".
    pub safe_reason: String,
    pub only_here: u32,
    pub orphans: u64,
    pub orphan_sha: String,
    pub nested: Vec<String>,
    /// Git couldn't say what is in here: nothing may be deleted on it.
    pub unknown: bool,
}

pub fn delete_page(s: &WorktreeStatus) -> DeletePage {
    let ancestor = |a: &str, b: &str| git(&s.main, &["merge-base", "--is-ancestor", a, b], &Opts::read(10)).is_some_and(|r| r.ok());
    let branch_ref = s.branch_ref();
    let mut unknown = false;
    let mut reason = "";
    if s.detached {
    } else if s.pr.as_ref().is_some_and(|p| p.state == "MERGED" && !p.head_sha.is_empty() && ancestor(&branch_ref, &p.head_sha)) {
        reason = "pr";
    } else if !s.base_rev.is_empty() && ancestor(&branch_ref, &s.base_ref()) {
        reason = "base";
    } else if s.upstream.is_some() && s.unpushed == Some(0) {
        reason = "origin";
    }
    let only = if s.upstream.is_none() { s.ahead } else { s.unpushed.unwrap_or(s.ahead) };
    let mut orphans = 0;
    if s.detached && !s.gone {
        match text(&s.top, &["rev-list", "--count", "HEAD", "--not", "--branches", "--remotes"]).parse() {
            Ok(n) => orphans = n,
            Err(_) => unknown = true,
        }
    }
    let list = worktree_list(&s.main);
    unknown |= list.is_none();
    let nested = list.unwrap_or_default().into_iter().map(|w| w.path).filter(|p| !same(p, &s.top) && under(p, &s.top)).collect();
    DeletePage {
        safe: !reason.is_empty(),
        safe_reason: reason.into(),
        only_here: if s.detached { 0 } else { only },
        orphans,
        orphan_sha: s.local_sha.chars().take(7).collect(),
        nested,
        unknown,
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

// ---------- Clean Up: is the worktree's work somewhere else? ----------

/// What Clean Up knows of a worktree's work: `done` when everything in it is also in the base (`text` says how); else `text`
/// says what isn't, with the counts. `unknown`: it can't be told (no base, too many changes, git failed).
#[derive(Debug, Clone, Default, Serialize)]
pub struct CleanupProof {
    pub done: bool,
    pub unknown: bool,
    pub text: String,
    pub files: usize,
    pub commits: u32,
    /// What the proof was made from, to keep it for ten minutes.
    pub key: String,
}

/// What a worktree's proof is made from: its commit, its index and what `status` says is changed.
pub fn cleanup_proof_key(top: &str) -> String {
    use std::hash::{Hash, Hasher};
    let head = text(top, &["rev-parse", "HEAD"]);
    let git_dir = text(top, &["rev-parse", "--absolute-git-dir"]);
    let mtime = |p: &str| std::fs::symlink_metadata(p).ok().and_then(|m| m.modified().ok()).and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok());
    let index_time = mtime(&format!("{git_dir}/index")).map_or(0, |d| d.as_secs());
    // Every changed or new file with its time and size: editing one changes the key.
    let mut paths: HashSet<String> = HashSet::new();
    for args in [&["ls-files", "-z", "--modified", "--others", "--exclude-standard"][..], &["diff", "--cached", "--name-only", "-z", "--no-renames"][..]] {
        for p in read(top, args).unwrap_or_default().split('\0').filter(|p| !p.is_empty()) {
            paths.insert(p.to_string());
        }
    }
    let mut sorted: Vec<&String> = paths.iter().collect();
    sorted.sort();
    let mut sig = String::new();
    for p in sorted.into_iter().take(3000) {
        match std::fs::symlink_metadata(format!("{top}/{p}")) {
            Ok(m) => {
                let d = m.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).unwrap_or_default();
                sig.push_str(&format!("{p}:{}.{}:{};", d.as_secs(), d.subsec_nanos(), m.len()));
            }
            Err(_) => sig.push_str(&format!("{p}:gone;")),
        }
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    sig.hash(&mut h);
    format!("{top}\0{head}\0{index_time}\0{}\0{}", paths.len(), h.finish())
}

/// Whether everything a worktree holds is in its base already, by content and not by commits: a squash merge leaves the
/// commits out of the base but every file's content in it. Reads only. Anything unclear is "not done".
pub fn cleanup_proof(top: &str, pr: Option<&Pr>) -> CleanupProof {
    let mut r = CleanupProof::default();
    let cant = |base: &str| tp("gitship.proof.cantTell", &[("base", base)]);
    let Some(mut s) = worktree_status(top, None, true) else {
        r.unknown = true;
        r.text = cant("main");
        return r;
    };
    s.pr = pr.cloned();
    let s = revalidate(s);
    let base = if s.base.is_empty() { "main".to_string() } else { s.base.clone() };
    if s.base_rev.is_empty() || s.merge_base.is_empty() {
        r.unknown = true;
        r.text = cant(&base);
        return r;
    }
    let list = |args: &[&str]| -> Option<Vec<String>> {
        let o = git(top, args, &Opts::read(60)).filter(|o| o.ok())?;
        Some(o.out_str().split('\0').filter(|x| !x.is_empty()).map(String::from).collect())
    };
    let (Some(tracked), Some(others)) = (
        list(&["diff", "--name-only", "-z", "--no-renames", "--no-ext-diff", "--no-textconv", &s.merge_base]),
        list(&["ls-files", "-z", "--others", "--exclude-standard"]),
    ) else {
        r.unknown = true;
        r.text = cant(&base);
        return r;
    };
    let mut paths: Vec<String> = vec![];
    let mut seen = HashSet::new();
    for p in tracked.iter().chain(others.iter()) {
        if seen.insert(p.clone()) {
            paths.push(p.clone());
        }
    }
    r.key = cleanup_proof_key(top);
    // Merged (a PR, or the base holds every commit) is only the answer when nothing changed since.
    let merged_text = match pr {
        Some(p) if p.state == "MERGED" && p.number > 0 => tp("gitship.proof.mergedPr", &[("number", &p.number.to_string())]),
        _ => tp("gitship.proof.allIn", &[("base", &base)]),
    };
    if phase(&s) == Phase::Merged {
        r.done = true;
        r.text = merged_text;
        return r;
    }
    if paths.is_empty() && s.ahead == 0 {
        r.done = true;
        r.text = t("gitship.proof.noChanges");
        return r;
    }
    if paths.len() > 2000 {
        r.unknown = true;
        r.text = t("gitship.proof.tooMany");
        return r;
    }
    // The blob each path has now (clean filters, line endings as git would store it). A name with a line break, or one that
    // starts with the quote git would undo, can't be sent one per line: it isn't proven. A folder (a nested repo) can't be
    // hashed either, and a link's blob is where it points, not what is there.
    let mut current: HashMap<String, String> = HashMap::new();
    let mut unproven: HashSet<String> = HashSet::new();
    let (mut gone, mut on_disk): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for p in &paths {
        if p.contains('\n') || p.starts_with('"') {
            unproven.insert(p.clone());
            continue;
        }
        match std::fs::symlink_metadata(format!("{top}/{p}")) {
            Err(_) => gone.push(p.clone()),
            Ok(m) if m.is_symlink() => {
                let to = std::fs::read_link(format!("{top}/{p}")).ok().map(|l| l.as_os_str().as_encoded_bytes().to_vec());
                let oid = to.and_then(|to| git(top, &["hash-object", "--stdin"], &Opts::read(10).input(to))).filter(|h| h.ok()).map(|h| h.out_str().trim().to_string());
                match oid {
                    Some(o) => drop(current.insert(p.clone(), o)),
                    None => drop(unproven.insert(p.clone())),
                }
            }
            Ok(m) if !m.is_file() => {
                unproven.insert(p.clone());
            }
            Ok(_) => on_disk.push(p.clone()),
        }
    }
    if !on_disk.is_empty() {
        let h = git(top, &["hash-object", "--stdin-paths"], &Opts::read(120).input(format!("{}\n", on_disk.join("\n")).into_bytes())).filter(|h| h.ok());
        let Some(h) = h else {
            r.unknown = true;
            r.text = cant(&base);
            return r;
        };
        let oids: Vec<String> = h.out_str().lines().map(String::from).collect();
        if oids.len() == on_disk.len() {
            for (p, o) in on_disk.iter().zip(oids) {
                current.insert(p.clone(), o);
            }
        } else {
            unproven.extend(on_disk.iter().cloned());
        }
    }
    // A deleted path is in the base's way of things when the base doesn't have the file at its tip either.
    for part in parts(&gone) {
        let base = s.base_ref();
        let mut a = vec!["ls-tree", "-r", "-z", "--name-only", "--full-tree", &base, "--"];
        a.extend(part.iter().map(|p| p.as_str()));
        let Some(o) = git(&s.main, &a, &Opts::read(60)).filter(|o| o.ok()) else {
            r.unknown = true;
            r.text = cant(&s.base);
            return r;
        };
        unproven.extend(o.out_str().split('\0').filter(|p| !p.is_empty()).map(String::from));
    }
    // The base's history of those paths: every blob each has had.
    let mut history: HashMap<String, HashSet<String>> = HashMap::new();
    let mut revs = vec![s.base_ref()];
    if let Some(remote) = s.remote.as_ref().map(|r| r.name.clone()).filter(|n| !n.is_empty()) {
        let origin = format!("refs/remotes/{remote}/{base}");
        if !revs.contains(&origin) && commit_of(&s.main, &origin).is_some() {
            revs.push(origin);
        }
    }
    let wanted: Vec<String> = current.keys().cloned().collect();
    for rev in &revs {
        for part in parts(&wanted) {
            let mut a = strs(&["log", rev, "--raw", "--no-abbrev", "--no-renames", "-z", "--format=", "--"]);
            a.extend(part.iter().cloned());
            let Some(o) = exec(&s.main, &a, &Opts::read(120)).filter(|o| o.ok()) else {
                r.unknown = true;
                r.text = cant(&base);
                return r;
            };
            // :<mode> <mode> <old> <new> <letter> NUL <path> NUL; the gaps between commits aren't records.
            let out = o.out_str();
            let tokens: Vec<&str> = out.split('\0').filter(|x| !x.is_empty()).collect();
            let mut k = 0;
            while k < tokens.len() {
                if tokens[k].starts_with(':') && k + 1 < tokens.len() {
                    let f: Vec<&str> = tokens[k].split(' ').filter(|x| !x.is_empty()).collect();
                    if f.len() >= 5 {
                        history.entry(tokens[k + 1].to_string()).or_default().insert(f[3].to_string());
                    }
                    k += 2;
                } else {
                    k += 1;
                }
            }
        }
    }
    let mut missing: Vec<String> = unproven.into_iter().collect();
    for (p, oid) in &current {
        if !history.get(p).is_some_and(|h| h.contains(oid)) {
            missing.push(p.clone());
        }
    }
    if missing.is_empty() {
        r.done = true;
        r.text = if phase(&s) == Phase::Merged { merged_text } else { tp("gitship.proof.allIn", &[("base", &base)]) };
        return r;
    }
    // Not committed: new files, files changed since the last commit or staged.
    let mut dirty: HashSet<String> = others.iter().cloned().collect();
    dirty.extend(list(&["ls-files", "-z", "--modified"]).unwrap_or_default());
    dirty.extend(list(&["diff", "--cached", "--name-only", "-z", "--no-renames", "--no-ext-diff", "--no-textconv"]).unwrap_or_default());
    let uncommitted = missing.iter().any(|m| dirty.contains(m));
    if uncommitted || s.ahead == 0 {
        r.files = missing.len();
        r.text = tp("gitship.proof.files", &[("count", &missing.len().to_string()), ("base", &base)]);
    } else {
        r.commits = s.ahead;
        r.text = tp("gitship.proof.commits", &[("count", &s.ahead.to_string()), ("base", &base)]);
    }
    r
}
