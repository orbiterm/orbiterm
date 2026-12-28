//! The git side of a worktree's next step: the remote, the base, the status of a linked worktree, its pull request
//! (GitShip.swift, windows/src/gitship.js). Reads only; the work (push, merge, delete) is in `ship_ops`.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use orbiterm_base::now_ms;
use parking_lot::Mutex;
use serde::Serialize;

use crate::fsx;
use crate::run::{Opts, gh_path, git, read, run_gh, text, without_password};
use crate::worktrees::{self, WorktreeInfo};

// ---------- the remote ----------

/// The kind of host a remote is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteKind {
    Github,
    /// GitHub Enterprise: a host gh is signed in on that isn't github.com.
    Ghe,
    Gitlab,
    Bitbucket,
    Azure,
    Gitea,
    Other,
}

impl RemoteKind {
    /// The host's name for people ("GitHub").
    pub fn label(self) -> Option<&'static str> {
        match self {
            RemoteKind::Github | RemoteKind::Ghe => Some("GitHub"),
            RemoteKind::Gitlab => Some("GitLab"),
            RemoteKind::Bitbucket => Some("Bitbucket"),
            RemoteKind::Azure => Some("Azure DevOps"),
            RemoteKind::Gitea => Some("Gitea"),
            RemoteKind::Other => None,
        }
    }
}

/// A remote's address taken apart.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GitRemote {
    pub name: String,
    /// Without the password an https address can carry; never sent to a page.
    #[serde(skip)]
    pub url: String,
    pub host: String,
    pub kind: RemoteKind,
    pub owner: String,
    pub repo: String,
}

impl GitRemote {
    /// "GitHub", or the host's own name.
    pub fn label(&self) -> String {
        self.kind.label().map(String::from).unwrap_or_else(|| self.host.clone())
    }
}

/// The name of a host for a sentence ("the host" when there is no remote).
pub fn remote_label(r: Option<&GitRemote>) -> String {
    match r {
        Some(r) if r.kind.label().is_some() || !r.host.is_empty() => r.label(),
        _ => orbiterm_base::t("ship.theHost"),
    }
}

/// https, ssh://, git@host:path and a local path all come out as host + owner + repo, with the kind of host.
pub fn parse_remote(name: &str, url: &str) -> GitRemote {
    let (mut host, mut p) = (String::new(), String::new());
    if let Some(scheme) = url.find("://") {
        let rest = &url[scheme + 3..];
        let slash = rest.find('/').unwrap_or(rest.len());
        let mut h = rest[..slash].to_string();
        p = rest.get(slash + 1..).unwrap_or("").to_string();
        if let Some(at) = h.rfind('@') {
            h = h[at + 1..].to_string();
        }
        if let Some(c) = h.find(':') {
            h.truncate(c);
        }
        host = h;
    } else if !url.starts_with('/') && !is_drive(url) && !url.starts_with("\\\\") && url.contains(':') {
        // scp-like git@host:path (a drive letter, C:\..., is a local path).
        let c = url.find(':').unwrap_or(0);
        let mut h = url[..c].to_string();
        if let Some(at) = h.rfind('@') {
            h = h[at + 1..].to_string();
        }
        host = h;
        p = url[c + 1..].to_string();
    }
    host = host.to_lowercase();
    // An SSH alias for several accounts (github.com-work, gitlab.com-me) is still that host.
    for h in ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"] {
        if host.starts_with(&format!("{h}-")) {
            host = h.to_string();
        }
    }
    let p = p.trim_matches('/').to_string();
    let p = p.strip_suffix(".git").map(String::from).unwrap_or(p);
    let comps: Vec<&str> = p.split('/').filter(|c| !c.is_empty()).collect();
    let mut r = GitRemote {
        name: name.into(),
        url: without_password(url),
        host: host.clone(),
        kind: RemoteKind::Other,
        owner: if comps.is_empty() { String::new() } else { comps[..comps.len() - 1].join("/") },
        repo: comps.last().map(|s| s.to_string()).unwrap_or_default(),
    };
    r.kind = if host.is_empty() {
        RemoteKind::Other
    } else if host == "github.com" {
        RemoteKind::Github
    } else if host.contains("gitlab") {
        RemoteKind::Gitlab
    } else if host == "bitbucket.org" {
        RemoteKind::Bitbucket
    } else if host == "dev.azure.com" || host == "ssh.dev.azure.com" || host.ends_with(".visualstudio.com") {
        RemoteKind::Azure
    } else if host == "codeberg.org" || host.starts_with("gitea.") || host.starts_with("forgejo.") {
        RemoteKind::Gitea
    } else {
        RemoteKind::Other
    };
    if r.kind == RemoteKind::Azure {
        // https://dev.azure.com/org/project/_git/repo, or git@ssh.dev.azure.com:v3/org/project/repo
        let mut c: Vec<&str> = comps.clone();
        if c.first() == Some(&"v3") {
            c.remove(0);
        }
        c.retain(|x| *x != "_git");
        if c.len() >= 3 {
            r.owner = format!("{}/{}", c[0], c[1]);
            r.repo = c[2].into();
        }
    }
    r
}

fn is_drive(u: &str) -> bool {
    let b = u.as_bytes();
    b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/')
}

/// Percent-encoding of everything but A-Z a-z 0-9 - . _ ~
pub fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn enc_path(p: &str) -> String {
    p.split('/').map(|x| enc(x).replace("%3A", ":")).collect::<Vec<_>>().join("/")
}

/// The page of the host where the pull request form is, with what can be filled in (https only; None when the host has none).
pub fn browser_url(r: &GitRemote, branch: &str, into: &str, title: &str, body: &str) -> Option<String> {
    if r.host.is_empty() || r.kind == RemoteKind::Other {
        return None;
    }
    let h = if r.host == "ssh.dev.azure.com" { "dev.azure.com" } else { r.host.as_str() };
    let p = if r.owner.is_empty() { r.repo.clone() } else { format!("{}/{}", r.owner, r.repo) };
    match r.kind {
        RemoteKind::Github | RemoteKind::Ghe => {
            // GitHub's own quick_pull parameters; a long body is cut (the URL must stay under what browsers and servers take).
            let make = |b: &str| format!("https://{h}/{}/compare/{}...{}?quick_pull=1&title={}&body={}", enc_path(&p), enc_path(into), enc_path(branch), enc(title), enc(b));
            let mut b: Vec<char> = body.chars().collect();
            let mut url = make(&b.iter().collect::<String>());
            while url.chars().count() > 7000 && b.len() > 20 {
                b.truncate(b.len() * 8 / 10);
                b.push('…');
                url = make(&b.iter().collect::<String>());
            }
            Some(url)
        }
        RemoteKind::Gitlab => {
            let desc: String = body.chars().take(3000).collect();
            Some(format!(
                "https://{h}/{}/-/merge_requests/new?merge_request%5Bsource_branch%5D={}&merge_request%5Btarget_branch%5D={}&merge_request%5Btitle%5D={}&merge_request%5Bdescription%5D={}",
                enc_path(&p),
                enc(branch),
                enc(into),
                enc(title),
                enc(&desc)
            ))
        }
        RemoteKind::Bitbucket => Some(format!("https://{h}/{}/pull-requests/new?source={}&dest={}&t=1", enc_path(&p), enc(branch), enc(into))),
        RemoteKind::Azure => {
            let parts: Vec<&str> = r.owner.split('/').collect();
            if parts.len() != 2 {
                return None;
            }
            Some(format!("https://dev.azure.com/{}/{}/_git/{}/pullrequestcreate?sourceRef={}&targetRef={}", enc(parts[0]), enc(parts[1]), enc(&r.repo), enc(branch), enc(into)))
        }
        RemoteKind::Gitea => Some(format!("https://{h}/{}/compare/{}...{}", enc_path(&p), enc_path(into), enc_path(branch))),
        RemoteKind::Other => None,
    }
}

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

/// Everything the header, the list and the sheets need to know about a linked worktree, from git alone (no network but
/// gh's sign-in check, kept five minutes). `known`: what was known before (a folder that's gone keeps it, and a status that
/// fails keeps it, unless `strict`). None: not a linked worktree.
pub fn worktree_status(top: &str, known: Option<&WorktreeStatus>, strict: bool) -> Option<WorktreeStatus> {
    if !Path::new(top).exists() {
        return known.map(|k| WorktreeStatus { gone: true, ..k.clone() });
    }
    let wi: WorktreeInfo = worktrees::info(top).filter(|w| w.linked)?;
    let dir = wi.top.clone();
    let mut s = WorktreeStatus { top: wi.top.clone(), main: wi.main.clone(), ..Default::default() };

    // One status for the branch, the upstream and every changed file. One that fails or times out (a huge worktree) is
    // unknown, never "clean": the last known state stays.
    let st = git(&dir, &["status", "--porcelain=v2", "--branch", "--ahead-behind", "-z", "--untracked-files=all"], &Opts::read(30));
    let Some(st) = st.filter(|st| st.ok()) else { return if strict { None } else { known.cloned() } };
    let raw = st.out_str();
    let raw: Vec<&str> = raw.split('\0').collect();
    let mut untracked: Vec<String> = vec![];
    // Files git keeps that differ from the last commit.
    let mut changed = 0;
    let mut ab: Option<(u32, u32)> = None;
    let mut i = 0;
    while i < raw.len() {
        let e = raw[i];
        i += 1;
        if let Some(v) = e.strip_prefix("# branch.oid ") {
            s.local_sha = v.into();
        } else if let Some(v) = e.strip_prefix("# branch.head ") {
            s.detached = v == "(detached)";
            s.branch = if s.detached { wi.branch.clone() } else { v.into() };
        } else if let Some(v) = e.strip_prefix("# branch.upstream ") {
            s.upstream = Some(v.into());
        } else if let Some(v) = e.strip_prefix("# branch.ab ") {
            let p: Vec<&str> = v.split(' ').collect();
            if p.len() == 2 {
                ab = Some((p[0].trim_start_matches('+').parse().unwrap_or(0), p[1].trim_start_matches('-').parse().unwrap_or(0)));
            }
        } else if e.len() >= 2 && matches!(e.as_bytes()[0], b'1' | b'2' | b'u' | b'?') && e.as_bytes()[1] == b' ' {
            let file;
            if let Some(f) = e.strip_prefix("? ") {
                file = f.to_string();
                untracked.push(file.clone());
            } else {
                let n = if e.starts_with("1 ") {
                    8
                } else if e.starts_with("2 ") {
                    9
                } else {
                    10
                };
                let f: Vec<&str> = e.split(' ').collect();
                changed += 1;
                file = if f.len() > n { f[n..].join(" ") } else { String::new() };
                if e.starts_with("2 ") {
                    i += 1;
                }
            }
            s.dirty += 1;
            if s.dirty_files.len() < 3 {
                s.dirty_files.push(file);
            }
        }
    }
    if let Some((a, _)) = ab {
        s.unpushed = Some(a);
    }
    let Some(wts) = worktree_list(&dir) else { return if strict { None } else { known.cloned() } };
    s.locked = wts.iter().find(|w| same(&w.path, &dir)).is_some_and(|w| w.locked);

    // The base and the remote: found again every minute, not at every look.
    let key = format!("{}\0{}", norm(&dir), s.branch);
    let b = match with(|c| c.base.get(&key).cloned()).filter(|b| now_ms() - b.at <= 60_000.0) {
        Some(b) => b,
        None => {
            let b = resolve_base(&dir, &wi.main, &s.branch);
            with(|c| {
                if c.base.len() > 200 {
                    c.base.clear();
                }
                c.base.insert(key.clone(), b.clone());
            });
            b
        }
    };
    s.base = b.base.clone();
    s.base_rev = b.base_rev.clone();
    s.remote = b.remote.clone();
    s.push_remote = b.push_remote.clone();
    s.base_folder = wts.iter().find(|w| w.branch.as_deref() == Some(s.base.as_str())).map(|w| w.path.clone());

    if !s.base_rev.is_empty() {
        let ask = |base: &str, head: &str| {
            let counts = text(&dir, &["rev-list", "--left-right", "--count", &format!("{base}...{head}")]);
            let (behind, ahead) = counts.split_once('\t').unwrap_or_default();
            Between { merge_base: text(&dir, &["merge-base", base, head]), behind: behind.parse().unwrap_or(0), ahead: ahead.parse().unwrap_or(0) }
        };
        // The list just named the commit a base with a folder is on: with the same two commits the answer is the same.
        let tip = wts.iter().find(|w| s.base_rev == s.base && w.branch.as_deref() == Some(s.base.as_str())).map(|w| w.head.clone()).filter(|h| !h.is_empty());
        let b = match tip.map(|tip| (tip, s.local_sha.clone())) {
            Some(k) => with(|c| c.between.get(&k).cloned()).unwrap_or_else(|| {
                let b = ask(&k.0, &k.1);
                if !b.merge_base.is_empty() {
                    with(|c| put(&mut c.between, k, b.clone()));
                }
                b
            }),
            None => ask(&s.base_ref(), "HEAD"),
        };
        (s.merge_base, s.behind, s.ahead) = (b.merge_base, b.behind, b.ahead);
    }

    // +added -removed since the base: tracked files (committed or not) by numstat, new files by their lines (Source
    // Control's way); a new file's lines are counted once per change of its time and size.
    let mut files = 0;
    let numstat = |of: &[&str]| {
        let mut sum = (0, 0, 0);
        let args: Vec<&str> = ["diff", "--numstat", "--no-ext-diff", "--no-textconv"].iter().chain(of).copied().collect();
        for l in lines(read(&dir, &args)?.into()) {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() >= 3 {
                sum.0 += 1;
                sum.1 += c[0].parse::<u64>().unwrap_or(0);
                sum.2 += c[1].parse::<u64>().unwrap_or(0);
            }
        }
        Some(sum)
    };
    let sum = if changed > 0 {
        numstat(&[if s.merge_base.is_empty() { "HEAD" } else { &s.merge_base }])
    } else if s.merge_base.is_empty() || s.merge_base == s.local_sha {
        None
    } else {
        // Nothing but commits: from one to the other, asked once.
        let k = (s.merge_base.clone(), s.local_sha.clone());
        with(|c| c.stat.get(&k).copied()).or_else(|| {
            let sum = numstat(&[&k.0, &k.1])?;
            with(|c| put(&mut c.stat, k, sum));
            Some(sum)
        })
    };
    if let Some((f, add, del)) = sum {
        (files, s.add, s.del) = (f, s.add + add, s.del + del);
    }
    for rel in untracked.iter().take(200) {
        files += 1;
        let full = format!("{dir}/{rel}");
        let Ok(md) = std::fs::symlink_metadata(&full) else { continue };
        if !md.is_file() || md.len() >= 1 << 20 {
            continue;
        }
        let mtime = md.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
        if let Some((m, sz, n)) = with(|c| c.lines.get(&full).copied())
            && m == mtime
            && sz == md.len()
        {
            s.add += n;
            continue;
        }
        let Ok(data) = std::fs::read(&full) else { continue };
        if data.contains(&0) {
            continue;
        }
        let n = fsx::count_lines(&data);
        s.add += n;
        with(|c| {
            if c.lines.len() > 2000 {
                c.lines.clear();
            }
            c.lines.insert(full.clone(), (mtime, md.len(), n));
        });
    }
    s.files = files;

    if !s.detached {
        let (ever, never) = with(|c| (c.ever.contains(&key), c.never.get(&key) == Some(&s.local_sha)));
        s.ever_committed = ever || (!never && text(&dir, &["rev-list", "-g", "--count", &s.branch_ref()]).parse::<u64>().unwrap_or(0) > 1);
        if s.ever_committed {
            with(|c| c.ever.insert(key));
        } else {
            with(|c| put(&mut c.never, key, s.local_sha.clone()));
        }
    }
    if let Some(gh) = gh_path() {
        s.gh_installed = true;
        if let Some(r) = s.remote.clone()
            && (r.kind == RemoteKind::Github || (r.kind == RemoteKind::Other && !r.host.is_empty()))
        {
            let (ok, user) = gh_auth(&gh, &r.host, false);
            // A host gh is signed in on that isn't github.com is a GitHub Enterprise one.
            if r.kind == RemoteKind::Other && ok
                && let Some(rr) = s.remote.as_mut()
            {
                rr.kind = RemoteKind::Ghe;
            }
            let kind = s.remote.as_ref().map(|r| r.kind);
            s.gh_signed_in = ok && matches!(kind, Some(RemoteKind::Github | RemoteKind::Ghe));
            s.gh_user = if s.gh_signed_in { user } else { None };
        }
    }
    Some(s)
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
