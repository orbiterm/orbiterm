//! The git side of a worktree's next step: the remote, the base, the status of a linked worktree, its pull request
//! (GitShip.swift, windows/src/gitship.js). Reads only; the work (push, merge, delete) is in `ship_ops`.

mod remote;
mod status;

pub use status::worktree_status;
pub use remote::{GitRemote, RemoteKind, browser_url, enc, parse_remote};

use std::collections::{HashMap, HashSet};
use std::path::Path;

use orbiterm_base::now_ms;
use parking_lot::Mutex;
use serde::Serialize;

use crate::fsx;
use crate::run::{Opts, gh_path, git, read, run_gh, text, without_password};
use crate::worktrees::{self, WorktreeInfo};

// ---------- the status ----------

/// A pull request's checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChecksKind {
    None,
    Pass,
    Fail,
    Run,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Checks {
    pub kind: ChecksKind,
    pub passed: Vec<String>,
    pub failed: Vec<String>,
    pub running: Vec<String>,
}

impl Default for Checks {
    fn default() -> Self {
        Checks { kind: ChecksKind::None, passed: vec![], failed: vec![], running: vec![] }
    }
}

/// A branch's pull request. `state` is OPEN, MERGED, CLOSED, or STALE (a merged one this branch isn't what was merged of).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Pr {
    pub number: u64,
    pub url: String,
    pub title: String,
    pub state: String,
    pub draft: bool,
    pub mergeable: String,
    pub merge_state: String,
    pub review: String,
    pub review_by: String,
    pub head_sha: String,
    pub base: String,
    pub checks: Checks,
}

/// A linked worktree as the header, the list and the sheets need to know it.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct WorktreeStatus {
    pub top: String,
    pub main: String,
    pub branch: String,
    pub base: String,
    /// The ref the base is compared as (the branch or `origin/<branch>`); empty when it isn't a branch here.
    pub base_rev: String,
    pub local_sha: String,
    pub base_folder: Option<String>,
    pub push_remote: Option<GitRemote>,
    pub merge_base: String,
    pub ahead: u32,
    pub behind: u32,
    pub dirty: u32,
    pub dirty_files: Vec<String>,
    pub add: u64,
    pub del: u64,
    pub files: u32,
    pub upstream: Option<String>,
    /// Commits not on the upstream.
    pub unpushed: Option<u32>,
    /// The branch moved since it was made.
    pub ever_committed: bool,
    pub remote: Option<GitRemote>,
    pub gh_installed: bool,
    pub gh_signed_in: bool,
    pub gh_user: Option<String>,
    pub pr: Option<Pr>,
    pub locked: bool,
    pub detached: bool,
    pub gone: bool,
}

impl WorktreeStatus {
    /// The base as git takes it, in full: by its short name a tag called the same would win, and the work would be looked
    /// for (and "found") there.
    pub fn base_ref(&self) -> String {
        if self.base_rev == self.base { format!("refs/heads/{}", self.base) } else { format!("refs/remotes/{}", self.base_rev) }
    }
    pub fn branch_ref(&self) -> String {
        format!("refs/heads/{}", self.branch)
    }
}

/// The state, by the first rule that holds: gone, detached, merged, pr, work, nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Gone,
    Detached,
    Merged,
    Pr,
    Work,
    Nothing,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::Gone => "gone",
            Phase::Detached => "detached",
            Phase::Merged => "merged",
            Phase::Pr => "pr",
            Phase::Work => "work",
            Phase::Nothing => "nothing",
        }
    }
}

pub fn phase(s: &WorktreeStatus) -> Phase {
    if s.gone {
        return Phase::Gone;
    }
    if s.detached {
        return Phase::Detached;
    }
    if s.branch == s.base {
        return Phase::Nothing;
    }
    let pr_state = s.pr.as_ref().map(|p| p.state.as_str());
    // Merged only while nothing new is in the folder: uncommitted or untracked work after the merge is "work" again.
    if (pr_state == Some("MERGED") && s.dirty == 0) || (s.ever_committed && s.ahead == 0 && s.dirty == 0 && !s.base_rev.is_empty()) {
        return Phase::Merged;
    }
    if pr_state == Some("OPEN") {
        return Phase::Pr;
    }
    if s.ahead > 0 || s.dirty > 0 { Phase::Work } else { Phase::Nothing }
}

// ---------- caches ----------

#[derive(Clone)]
struct Base {
    base: String,
    base_rev: String,
    remote: Option<GitRemote>,
    push_remote: Option<GitRemote>,
    at: f64,
}

#[derive(Default)]
struct Caches {
    base: HashMap<String, Base>,
    ever: HashSet<String>,
    /// The commit a branch was at when its log held none of its own yet: asked again once it moves.
    never: HashMap<String, String>,
    /// What two commits have between them, by their names: it never changes.
    between: HashMap<(String, String), Between>,
    /// The files, lines added and lines removed from one commit to another.
    stat: HashMap<(String, String), (u32, u64, u64)>,
    lines: HashMap<String, (f64, u64, u64)>,
    auth: HashMap<String, (bool, Option<String>, f64)>,
}

/// Where a branch left its base, and the commits each has since.
#[derive(Debug, Clone, Default)]
struct Between {
    merge_base: String,
    behind: u32,
    ahead: u32,
}

/// `map` with one more, emptied first when it has grown large.
fn put<K: std::hash::Hash + Eq, V>(map: &mut HashMap<K, V>, k: K, v: V) {
    if map.len() > 500 {
        map.clear();
    }
    map.insert(k, v);
}

static C: Mutex<Option<Caches>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Caches) -> R) -> R {
    let mut g = C.lock();
    f(g.get_or_insert_with(Caches::default))
}

/// A path as compared (resolved, and whatever its case on Windows).
pub fn norm(p: &str) -> String {
    fsx::key(p)
}

pub fn same(a: &str, b: &str) -> bool {
    !a.is_empty() && !b.is_empty() && norm(a) == norm(b)
}

/// Whether `p` is `top` or inside it.
pub fn under(p: &str, top: &str) -> bool {
    let (a, t) = (norm(p), norm(top));
    a == t || a.starts_with(&format!("{}/", t.trim_end_matches('/')))
}

/// The base and the remote are looked at again a minute apart, or after something was done.
pub fn forget_ship(top: &str) {
    let k = format!("{}\0", norm(top));
    with(|c| {
        c.base.retain(|key, _| !key.starts_with(&k));
        c.ever.retain(|key| !key.starts_with(&k));
        c.never.retain(|key, _| !key.starts_with(&k));
    });
}

/// The repo's name: the main folder's last part (a bare repo kept as `proj/.bare` is `proj`).
pub fn repo_name(main: &str) -> String {
    worktrees::home(main).0
}

// ---------- gh ----------

/// Whether gh is signed in on `host` and as whom; kept five minutes.
pub fn gh_auth(gh: &str, host: &str, force: bool) -> (bool, Option<String>) {
    if !force
        && let Some((ok, user, at)) = with(|c| c.auth.get(host).cloned())
        && now_ms() - at < 300_000.0
    {
        return (ok, user);
    }
    let (mut ok, mut user) = (false, None);
    let o = Opts::read(15);
    let args: &[&str] = if host.is_empty() { &["auth", "status"] } else { &["auth", "status", "--hostname", host] };
    let r = run_gh(gh, args, None, host, &o);
    if r.as_ref().is_some_and(|r| r.ok()) {
        ok = true;
        let u = run_gh(gh, &["api", "user", "-q", ".login"], None, host, &o);
        if let Some(u) = u.filter(|u| u.ok()) {
            let l = u.out_str().trim().to_string();
            user = (!l.is_empty()).then_some(l);
        }
    }
    with(|c| c.auth.insert(host.to_string(), (ok, user.clone(), now_ms())));
    (ok, user)
}

// ---------- reading ----------

/// One worktree of a repo.
#[derive(Debug, Clone, Serialize)]
pub struct Wt {
    pub path: String,
    /// The commit it is on.
    pub head: String,
    pub branch: Option<String>,
    pub locked: bool,
    pub prunable: bool,
}

/// Every worktree's folder, branch and lock: `worktree list --porcelain`. None when git couldn't say.
pub fn worktree_list(dir: &str) -> Option<Vec<Wt>> {
    let mut out: Vec<Wt> = vec![];
    for raw in read(dir, &["worktree", "list", "--porcelain"])?.split('\n') {
        let l = raw.trim_end_matches('\r');
        if let Some(p) = l.strip_prefix("worktree ") {
            out.push(Wt { path: fsx::standard(p), head: String::new(), branch: None, locked: false, prunable: false });
        } else if let Some(cur) = out.last_mut() {
            if let Some(b) = l.strip_prefix("branch refs/heads/") {
                cur.branch = Some(b.into());
            } else if let Some(h) = l.strip_prefix("HEAD ") {
                cur.head = h.into();
            } else if l == "locked" || l.starts_with("locked ") {
                cur.locked = true;
            } else if l == "prunable" || l.starts_with("prunable ") {
                cur.prunable = true;
            }
        }
    }
    Some(out)
}

fn lines(s: Option<String>) -> Vec<String> {
    s.unwrap_or_default().lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// The branch the worktree came from and the remote a pull request goes to: VS Code's note of the base, gh's, the main
/// folder's branch, the remote's default branch, then main/master/develop; the first that is a branch here (or on the
/// remote). A fork's push remote apart.
fn resolve_base(dir: &str, main: &str, branch: &str) -> Base {
    let mut b = Base { base: String::new(), base_rev: String::new(), remote: None, push_remote: None, at: now_ms() };
    // Every setting in one go; the last of a name is the one that counts.
    let settings = read(dir, &["config", "--includes", "--list", "-z"]).unwrap_or_default();
    let settings: HashMap<&str, &str> = settings.split('\0').map(|e| e.split_once('\n').unwrap_or((e, ""))).collect();
    let get = |key: String| settings.get(key.as_str()).map(|v| v.trim().to_string()).unwrap_or_default();
    // A remote called "--exec=..." would be an option of git's push.
    let mut remote_names: Vec<&str> = settings.keys().filter_map(|k| k.strip_prefix("remote.")?.rsplit_once('.')).map(|k| k.0).filter(|n| !n.is_empty() && !n.starts_with('-')).collect();
    remote_names.sort_unstable();
    remote_names.dedup();
    let default_remote = if remote_names.contains(&"origin") {
        "origin"
    } else if let [one] = remote_names[..] {
        one
    } else {
        ""
    };
    let clean = |name: &str| {
        let mut n = name;
        for p in ["refs/heads/", "refs/remotes/"] {
            n = n.strip_prefix(p).unwrap_or(n);
        }
        for r in &remote_names {
            n = n.strip_prefix(r).and_then(|x| x.strip_prefix('/')).unwrap_or(n);
        }
        n.to_string()
    };
    let mut candidates: Vec<String> = ["vscode-merge-base", "gh-merge-base"].iter().map(|k| clean(&get(format!("branch.{branch}.{k}")))).collect();
    candidates.push(text(main, &["symbolic-ref", "--short", "-q", "HEAD"]));
    if !default_remote.is_empty() {
        candidates.push(clean(&text(dir, &["symbolic-ref", "-q", &format!("refs/remotes/{default_remote}/HEAD")])));
    }
    candidates.extend(["main", "master", "develop"].map(String::from));
    candidates.retain(|c| !c.is_empty() && c != branch);
    let local = |c: &str| format!("refs/heads/{c}");
    let there = |c: &str| format!("refs/remotes/{default_remote}/{c}");
    let mut ask = vec!["for-each-ref".to_string(), "--format=%(refname)".into()];
    for c in &candidates {
        ask.push(local(c));
        if !default_remote.is_empty() {
            ask.push(there(c));
        }
    }
    let refs = lines(read(dir, &ask.iter().map(|a| a.as_str()).collect::<Vec<_>>()));
    b.base = candidates.first().cloned().unwrap_or_else(|| "main".into());
    for c in &candidates {
        if refs.contains(&local(c)) {
            (b.base, b.base_rev) = (c.clone(), c.clone());
            break;
        }
        if !default_remote.is_empty() && refs.contains(&there(c)) {
            (b.base, b.base_rev) = (c.clone(), format!("{default_remote}/{c}"));
            break;
        }
    }
    let mut remote_name = default_remote.to_string();
    let br = get(format!("branch.{}.remote", b.base));
    if remote_names.contains(&br.as_str()) {
        remote_name = br;
    }
    if !remote_name.is_empty()
        && let Some(url) = read(dir, &["remote", "get-url", &remote_name])
    {
        b.remote = Some(parse_remote(&remote_name, url.trim()));
    }
    // A fork: the branch goes to its own push remote, the pull request to the base's.
    let mut push = get(format!("branch.{branch}.pushremote"));
    if push.is_empty() {
        push = get("remote.pushdefault".into());
    }
    if !push.is_empty()
        && push != remote_name
        && remote_names.contains(&push.as_str())
        && let Some(url) = read(dir, &["remote", "get-url", &push])
    {
        b.push_remote = Some(parse_remote(&push, url.trim()));
    }
    b
}

/// A merged PR counts only while this branch is what was merged: checked at every look.
pub fn revalidate(mut s: WorktreeStatus) -> WorktreeStatus {
    let Some(p) = s.pr.clone() else { return s };
    if (p.state != "MERGED" && p.state != "STALE") || s.gone || s.detached {
        return s;
    }
    let ok = !p.head_sha.is_empty() && git(&s.top, &["merge-base", "--is-ancestor", "HEAD", &p.head_sha], &Opts::read(10)).is_some_and(|r| r.ok());
    s.pr = Some(Pr { state: if ok { "MERGED".into() } else { "STALE".into() }, ..p });
    s
}

/// What `pr_status` found: the PR, and whether it could be told (false: offline or signed out, so keep the last answer).
pub struct PrStatus {
    pub pr: Option<Pr>,
    pub ok: bool,
}

fn s(v: &serde_json::Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

/// The branch's pull request (`gh pr view`), only when gh is signed in on the host and the branch is on the remote.
pub fn pr_status(st: &WorktreeStatus) -> PrStatus {
    let (Some(gh), Some(remote)) = (gh_path(), st.remote.as_ref()) else { return PrStatus { pr: None, ok: false } };
    if !st.gh_signed_in || st.detached || st.gone {
        return PrStatus { pr: None, ok: false };
    }
    if st.upstream.is_none() && st.pr.is_none() {
        return PrStatus { pr: None, ok: true };
    }
    let repo = format!("{}/{}", remote.owner, remote.repo);
    let fields = "number,url,title,state,isDraft,mergeable,mergeStateStatus,reviewDecision,latestReviews,statusCheckRollup,headRefOid,baseRefName";
    let head = st.push_remote.as_ref().map_or(st.branch.clone(), |p| format!("{}:{}", p.owner, st.branch));
    let Some(r) = run_gh(&gh, &["pr", "view", "--repo", &repo, "--json", fields, "--", &head], Some(&st.top), &remote.host, &Opts::read(30)) else {
        return PrStatus { pr: None, ok: false };
    };
    if !r.ok() {
        return PrStatus { pr: None, ok: r.err_str().contains("no pull requests found") };
    }
    let Ok(obj) = serde_json::from_slice::<serde_json::Value>(&r.out) else { return PrStatus { pr: None, ok: false } };
    let mut p = Pr {
        number: obj["number"].as_u64().unwrap_or(0),
        url: s(&obj["url"]),
        title: s(&obj["title"]),
        state: s(&obj["state"]),
        draft: obj["isDraft"].as_bool() == Some(true),
        mergeable: s(&obj["mergeable"]),
        merge_state: s(&obj["mergeStateStatus"]),
        review: s(&obj["reviewDecision"]),
        review_by: String::new(),
        head_sha: s(&obj["headRefOid"]),
        base: s(&obj["baseRefName"]),
        checks: Checks::default(),
    };
    for rev in obj["latestReviews"].as_array().into_iter().flatten() {
        let state = s(&rev["state"]);
        let login = s(&rev["author"]["login"]);
        if (state == "APPROVED" || state == "CHANGES_REQUESTED") && !login.is_empty() {
            p.review_by = login;
            if state == "CHANGES_REQUESTED" {
                break;
            }
        }
    }
    let c = &mut p.checks;
    for item in obj["statusCheckRollup"].as_array().into_iter().flatten() {
        let mut name = s(&item["name"]);
        if name.is_empty() {
            name = s(&item["context"]);
        }
        if name.is_empty() {
            name = "check".into();
        }
        if item["__typename"] == "StatusContext" {
            match s(&item["state"]).as_str() {
                "PENDING" | "EXPECTED" => c.running.push(name),
                "FAILURE" | "ERROR" => c.failed.push(name),
                _ => c.passed.push(name),
            }
        } else if s(&item["status"]) != "COMPLETED" {
            c.running.push(name);
        } else if ["FAILURE", "CANCELLED", "TIMED_OUT", "ACTION_REQUIRED", "STARTUP_FAILURE", "ERROR"].contains(&s(&item["conclusion"]).as_str()) {
            c.failed.push(name);
        } else {
            c.passed.push(name);
        }
    }
    c.kind = if !c.failed.is_empty() {
        ChecksKind::Fail
    } else if !c.running.is_empty() {
        ChecksKind::Run
    } else if !c.passed.is_empty() {
        ChecksKind::Pass
    } else {
        ChecksKind::None
    };
    // A merged PR of this name counts only when this branch IS what was merged (or sits inside it).
    if p.state == "MERGED" {
        let inside = !p.head_sha.is_empty() && git(&st.top, &["merge-base", "--is-ancestor", "HEAD", &p.head_sha], &Opts::read(10)).is_some_and(|r| r.ok());
        if !inside {
            p.state = "STALE".into();
        }
    }
    PrStatus { pr: Some(p), ok: true }
}
