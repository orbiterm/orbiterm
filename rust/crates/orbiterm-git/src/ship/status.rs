//! Everything the header, the list and the sheets show of a linked worktree, looked up in one go.
use super::*;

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
    let (untracked, changed, ab) = read_status(&st.out_str(), &wi.branch, &mut s);
    if let Some((a, _)) = ab {
        s.unpushed = Some(a);
    }
    let Some(wts) = worktree_list(&dir) else { return if strict { None } else { known.cloned() } };
    s.locked = wts.iter().find(|w| same(&w.path, &dir)).is_some_and(|w| w.locked);

    let key = format!("{}\0{}", norm(&dir), s.branch);
    let b = base_of(&key, &dir, &wi.main, &s.branch);
    s.base = b.base.clone();
    s.base_rev = b.base_rev.clone();
    s.remote = b.remote.clone();
    s.push_remote = b.push_remote.clone();
    s.base_folder = wts.iter().find(|w| w.branch.as_deref() == Some(s.base.as_str())).map(|w| w.path.clone());

    if !s.base_rev.is_empty() {
        let b = between(&dir, &s, &wts);
        (s.merge_base, s.behind, s.ahead) = (b.merge_base, b.behind, b.ahead);
    }

    // +added -removed since the base: tracked files (committed or not) by numstat, new files by their lines (Source
    // Control's way); a new file's lines are counted once per change of its time and size.
    let mut files = 0;
    let sum = tracked_lines(&dir, &s, changed > 0);
    if let Some((f, add, del)) = sum {
        (files, s.add, s.del) = (f, s.add + add, s.del + del);
    }
    for rel in untracked.iter().take(200) {
        files += 1;
        s.add += new_lines(format!("{dir}/{rel}")).unwrap_or(0);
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
    github(&mut s);
    Some(s)
}

/// Reads `git status --porcelain=v2 --branch -z` into `s`: the new files, how many of git's own differ from the last commit, and
/// the commits ahead of and behind the upstream.
fn read_status(raw: &str, branch: &str, s: &mut WorktreeStatus) -> (Vec<String>, u32, Option<(u32, u32)>) {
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
            s.branch = if s.detached { branch.into() } else { v.into() };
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
    (untracked, changed, ab)
}

/// The base and the remote: found again every minute, not at every look.
fn base_of(key: &str, dir: &str, main: &str, branch: &str) -> Base {
    match with(|c| c.base.get(key).cloned()).filter(|b| now_ms() - b.at <= 60_000.0) {
        Some(b) => b,
        None => {
            let b = resolve_base(dir, main, branch);
            with(|c| {
                if c.base.len() > 200 {
                    c.base.clear();
                }
                c.base.insert(key.into(), b.clone());
            });
            b
        }
    }
}

/// How far the branch and its base are apart.
fn between(dir: &str, s: &WorktreeStatus, wts: &[Wt]) -> Between {
    let ask = |base: &str, head: &str| {
        let counts = text(dir, &["rev-list", "--left-right", "--count", &format!("{base}...{head}")]);
        let (behind, ahead) = counts.split_once('\t').unwrap_or_default();
        Between { merge_base: text(dir, &["merge-base", base, head]), behind: behind.parse().unwrap_or(0), ahead: ahead.parse().unwrap_or(0) }
    };
    // The list just named the commit a base with a folder is on: with the same two commits the answer is the same.
    let tip = wts.iter().find(|w| s.base_rev == s.base && w.branch.as_deref() == Some(s.base.as_str())).map(|w| w.head.clone()).filter(|h| !h.is_empty());
    match tip.map(|tip| (tip, s.local_sha.clone())) {
        Some(k) => with(|c| c.between.get(&k).cloned()).unwrap_or_else(|| {
            let b = ask(&k.0, &k.1);
            if !b.merge_base.is_empty() {
                with(|c| put(&mut c.between, k, b.clone()));
            }
            b
        }),
        None => ask(&s.base_ref(), "HEAD"),
    }
}

/// The files git keeps, and their lines added and removed since the base (`changed`: some differ from the last commit too).
fn tracked_lines(dir: &str, s: &WorktreeStatus, changed: bool) -> Option<(u32, u64, u64)> {
    let numstat = |of: &[&str]| {
        let mut sum = (0, 0, 0);
        let args: Vec<&str> = ["diff", "--numstat", "--no-ext-diff", "--no-textconv"].iter().chain(of).copied().collect();
        for l in lines(read(dir, &args)?.into()) {
            let c: Vec<&str> = l.split('\t').collect();
            if c.len() >= 3 {
                sum.0 += 1;
                sum.1 += c[0].parse::<u64>().unwrap_or(0);
                sum.2 += c[1].parse::<u64>().unwrap_or(0);
            }
        }
        Some(sum)
    };
    if changed {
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
    }
}

/// A new file's lines; none for a link, a large or a binary one.
fn new_lines(full: String) -> Option<u64> {
    let md = std::fs::symlink_metadata(&full).ok()?;
    if !md.is_file() || md.len() >= 1 << 20 {
        return None;
    }
    let mtime = md.modified().ok().and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    if let Some((m, sz, n)) = with(|c| c.lines.get(&full).copied())
        && m == mtime
        && sz == md.len()
    {
        return Some(n);
    }
    let data = std::fs::read(&full).ok()?;
    if data.contains(&0) {
        return None;
    }
    let n = fsx::count_lines(&data);
    with(|c| {
        if c.lines.len() > 2000 {
            c.lines.clear();
        }
        c.lines.insert(full, (mtime, md.len(), n));
    });
    Some(n)
}

/// Whether gh is there and signed in on the remote's host.
fn github(s: &mut WorktreeStatus) {
    let Some(gh) = gh_path() else { return };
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
