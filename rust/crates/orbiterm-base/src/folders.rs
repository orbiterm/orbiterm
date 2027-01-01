//! How a folder is written and named on every screen.

use std::collections::{HashMap, HashSet};

use crate::paths;

/// What stands between two parts of a path as the screens write it.
pub const SEP: &str = if cfg!(windows) { "\\" } else { "/" };

pub fn is_sep(c: char) -> bool {
    c == '/' || (cfg!(windows) && c == '\\')
}

/// The last part of a path written with either separator.
pub fn last_part(p: &str) -> &str {
    p.rsplit(['/', '\\']).find(|s| !s.is_empty()).unwrap_or("")
}

/// `~/x` for a path under the home folder (on Windows in any case and with either slash); not for a folder whose name only starts with the home folder's.
pub fn tildify(p: &str) -> String {
    let home = paths::home().to_string_lossy();
    let home = home.trim_end_matches(is_sep);
    let (Some(head), Some(rest)) = (p.get(..home.len()), p.get(home.len()..)) else { return p.to_owned() };
    let plain = |s: &str| s.replace('/', "\\").to_lowercase();
    let same = if cfg!(windows) { plain(head) == plain(home) } else { head == home };
    if same && !home.is_empty() && (rest.is_empty() || rest.starts_with(is_sep)) { format!("~{rest}") } else { p.to_owned() }
}

fn path_parts(p: &str) -> Vec<&str> {
    p.split(is_sep).filter(|s| !s.is_empty()).collect()
}

/// The last two parts of a folder's path ("repo/sub").
pub fn project_label(cwd: &str) -> String {
    let shown = tildify(cwd);
    let parts = path_parts(&shown);
    parts[parts.len().saturating_sub(2)..].join(SEP)
}

/// Shortest path suffix that tells projects apart: "05_AI" twice becomes "0019_F1Reels/…/05_AI" and
/// "0020_SecondReels/…/05_AI". At least `least` of the path's last parts.
pub fn distinct_labels(cwds: &[String], least: usize) -> HashMap<String, String> {
    let shown: HashMap<&str, String> = cwds.iter().map(|c| (c.as_str(), tildify(c))).collect();
    let parts: HashMap<&str, Vec<&str>> = shown.iter().map(|(c, s)| (*c, path_parts(s))).collect();
    let mut out = HashMap::with_capacity(parts.len());
    let mut pending: Vec<&str> = parts.keys().copied().collect();
    pending.sort_unstable();
    let mut k = least.max(1);
    while !pending.is_empty() {
        let mut seen: HashMap<String, Vec<&str>> = HashMap::new();
        for cwd in &pending {
            let p = &parts[cwd];
            let tail = &p[p.len().saturating_sub(k)..];
            let label = if tail.len() <= 2 { tail.join(SEP) } else { format!("{}{SEP}…{SEP}{}", tail[0], tail[tail.len() - 1]) };
            seen.entry(label).or_default().push(cwd);
        }
        let mut done: HashSet<&str> = HashSet::new();
        for (label, owners) in &seen {
            if owners.len() == 1 || owners.iter().all(|o| parts[o].len() <= k) {
                for o in owners {
                    out.insert((*o).to_owned(), if owners.len() == 1 { label.clone() } else { shown[o].clone() });
                    done.insert(o);
                }
            }
        }
        pending.retain(|c| !done.contains(c));
        k += 1;
    }
    out
}
