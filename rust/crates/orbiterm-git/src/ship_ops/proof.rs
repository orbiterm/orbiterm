//! Clean Up's question: is the worktree's work somewhere else?
use super::*;

/// What Clean Up knows of a worktree's work: `done` when everything in it is also in the base (`text` says how); else `text`
/// says what isn't, with the counts. `unknown`: it can't be told (no base, too many changes, git failed).
#[derive(Debug, Clone, Default, Serialize)]
pub struct CleanupProof {
    pub done: bool,
    pub unknown: bool,
    pub text: String,
    pub files: usize,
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

/// The worktree's changed paths as they are now.
struct Now {
    /// The blob of each.
    blobs: HashMap<String, String>,
    gone: Vec<String>,
    /// Those nothing can be said of.
    unproven: HashSet<String>,
}

/// Whether everything a worktree holds is in its base already, by content and not by commits: a squash merge leaves the
/// commits out of the base but every file's content in it. Reads only. Anything unclear is "not done".
pub fn cleanup_proof(top: &str, pr: Option<&Pr>) -> CleanupProof {
    let mut r = CleanupProof::default();
    let unknown = |text: String, key: String| CleanupProof { unknown: true, text, key, ..Default::default() };
    let cant = |base: &str| tp("gitship.proof.cantTell", &[("base", base)]);
    let Some(mut s) = worktree_status(top, None, true) else {
        return unknown(cant("main"), String::new());
    };
    s.pr = pr.cloned();
    let s = revalidate(s);
    let base = if s.base.is_empty() { "main".to_string() } else { s.base.clone() };
    if s.base_rev.is_empty() || s.merge_base.is_empty() {
        return unknown(cant(&base), String::new());
    }
    let list = |args: &[&str]| -> Option<Vec<String>> {
        let o = git(top, args, &Opts::read(60)).filter(|o| o.ok())?;
        Some(o.out_str().split('\0').filter(|x| !x.is_empty()).map(String::from).collect())
    };
    let (Some(tracked), Some(others)) = (
        list(&["diff", "--name-only", "-z", "--no-renames", "--no-ext-diff", "--no-textconv", &s.merge_base]),
        list(&["ls-files", "-z", "--others", "--exclude-standard"]),
    ) else {
        return unknown(cant(&base), String::new());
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
        return unknown(t("gitship.proof.tooMany"), r.key);
    }
    let Some(mut now) = blobs_now(top, &paths) else { return unknown(cant(&base), r.key) };
    let Some(kept) = still_in_base(&s, &now.gone) else { return unknown(cant(&s.base), r.key) };
    now.unproven.extend(kept);
    let Some(history) = base_history(&s, &base, &now.blobs) else { return unknown(cant(&base), r.key) };
    let mut missing: Vec<String> = now.unproven.into_iter().collect();
    for (p, oid) in &now.blobs {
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
        r.text = tp("gitship.proof.commits", &[("count", &s.ahead.to_string()), ("base", &base)]);
    }
    r
}

/// The blob each path has now (clean filters, line endings as git would store it). A name with a line break, or one that
/// starts with the quote git would undo, can't be sent one per line: it isn't proven. A folder (a nested repo) can't be
/// hashed either, and a link's blob is where it points, not what is there.
fn blobs_now(top: &str, paths: &[String]) -> Option<Now> {
    let mut current: HashMap<String, String> = HashMap::new();
    let mut unproven: HashSet<String> = HashSet::new();
    let (mut gone, mut on_disk): (Vec<String>, Vec<String>) = (vec![], vec![]);
    for p in paths {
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
        let h = git(top, &["hash-object", "--stdin-paths"], &Opts::read(120).input(format!("{}\n", on_disk.join("\n")).into_bytes())).filter(|h| h.ok())?;
        let oids: Vec<String> = h.out_str().lines().map(String::from).collect();
        if oids.len() == on_disk.len() {
            for (p, o) in on_disk.iter().zip(oids) {
                current.insert(p.clone(), o);
            }
        } else {
            unproven.extend(on_disk.iter().cloned());
        }
    }
    Some(Now { blobs: current, gone, unproven })
}

/// The deleted paths the base still has at its tip: a deletion is in the base when the file isn't there either.
fn still_in_base(s: &WorktreeStatus, gone: &[String]) -> Option<Vec<String>> {
    let mut kept = vec![];
    for part in parts(gone) {
        let base = s.base_ref();
        let mut a = vec!["ls-tree", "-r", "-z", "--name-only", "--full-tree", &base, "--"];
        a.extend(part.iter().map(|p| p.as_str()));
        let o = git(&s.main, &a, &Opts::read(60)).filter(|o| o.ok())?;
        kept.extend(o.out_str().split('\0').filter(|p| !p.is_empty()).map(String::from));
    }
    Some(kept)
}

/// The base's history of those paths: every blob each has had.
fn base_history(s: &WorktreeStatus, base: &str, blobs: &HashMap<String, String>) -> Option<HashMap<String, HashSet<String>>> {
    let mut history: HashMap<String, HashSet<String>> = HashMap::new();
    let mut revs = vec![s.base_ref()];
    if let Some(remote) = s.remote.as_ref().map(|r| r.name.clone()).filter(|n| !n.is_empty()) {
        let origin = format!("refs/remotes/{remote}/{base}");
        if !revs.contains(&origin) && commit_of(&s.main, &origin).is_some() {
            revs.push(origin);
        }
    }
    let wanted: Vec<String> = blobs.keys().cloned().collect();
    for rev in &revs {
        for part in parts(&wanted) {
            let mut a = strs(&["log", rev, "--raw", "--no-abbrev", "--no-renames", "-z", "--format=", "--"]);
            a.extend(part.iter().cloned());
            let o = exec(&s.main, &a, &Opts::read(120)).filter(|o| o.ok())?;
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
    Some(history)
}
