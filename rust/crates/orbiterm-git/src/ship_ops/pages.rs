//! What the sheets show before anything is done.
use super::*;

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

pub(super) const BIG_FILE: u64 = 50 << 20;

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
pub(super) fn uncommitted(dir: &str) -> Option<Vec<Leftover>> {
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
pub(super) fn changed_files(dir: &str) -> Option<Vec<String>> {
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
pub(super) fn conflict_files(out: &str) -> Vec<String> {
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
