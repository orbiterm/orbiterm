//! History: the commits git logs, one commit's files, and VS Code's graph lanes (Git.swift `log`/`show`, git.js `graphRows`).

use std::collections::HashMap;

use orbiterm_base::{t, tp};
use serde::Serialize;

use crate::diff::is_hash;
use crate::repos::numstat;
use crate::run::{commit_of, read, text};

/// A commit as the log prints it.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    /// ISO 8601, as `--date=iso-strict`.
    pub date: String,
    pub subject: String,
    /// git's full decorations ("HEAD -> refs/heads/main", "tag: v1", "refs/remotes/origin/main").
    pub refs: Vec<String>,
}

/// The log of a repo with the places the graph colours.
#[derive(Debug, Clone, Serialize, Default)]
pub struct Log {
    pub commits: Vec<Commit>,
    pub head: Option<String>,
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub upstream_rev: Option<String>,
    pub merge_base: Option<String>,
    pub base: Option<String>,
    pub base_rev: Option<String>,
}

fn line(root: &str, args: &[&str]) -> Option<String> {
    read(root, args).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// The history VS Code's graph shows (its "Auto"): the current branch and its upstream and its base, newest first, each
/// commit with its parents and its refs (full names); `all` shows every branch. `n` commits (1 to 1000).
pub fn log(root: &str, n: usize, all: bool) -> Log {
    let n = n.clamp(1, 1000);
    let head = line(root, &["rev-parse", "HEAD"]);
    let branch = line(root, &["symbolic-ref", "-q", "HEAD"]);
    let upstream = branch.as_ref().and_then(|_| line(root, &["rev-parse", "--symbolic-full-name", "@{u}"]));
    let upstream_rev = upstream.as_ref().and_then(|u| commit_of(root, u));
    let merge_base = upstream_rev.as_ref().and_then(|u| line(root, &["merge-base", "HEAD", u]));
    // The branch's base, as the git extension finds it: the one VS Code noted when the branch was made, else the remote's
    // default branch.
    let short = branch.as_ref().map(|b| b.replace("refs/heads/", ""));
    let mut base = short
        .and_then(|s| line(root, &["config", "--get", &format!("branch.{s}.vscode-merge-base")]))
        // `rev-parse` gives an option back as it is, and `git log --output=<file>` writes that file.
        .filter(|b| !b.starts_with('-'))
        .and_then(|b| line(root, &["rev-parse", "--symbolic-full-name", "--end-of-options", &b]))
        .filter(|b| b.starts_with("refs/"))
        .or_else(|| line(root, &["symbolic-ref", "-q", "refs/remotes/origin/HEAD"]));
    if base == branch || base == upstream {
        base = None;
    }
    let base_rev = base.as_ref().and_then(|b| commit_of(root, b));
    let mut refs: Vec<String> = vec![];
    if all {
        refs.push("--all".into());
    } else {
        refs.push("HEAD".into());
        if let Some(u) = &upstream {
            refs.push(u.clone());
        }
        if base_rev.is_some()
            && let Some(b) = &base
        {
            refs.push(b.clone());
        }
    }
    let mut out = String::new();
    if head.is_some() {
        let nn = format!("-n{n}");
        let mut args: Vec<&str> = vec!["log", "--topo-order", &nn, "--decorate=full", "--date=iso-strict", "--pretty=format:%H%x1f%P%x1f%an%x1f%ae%x1f%ad%x1f%s%x1f%D"];
        args.extend(refs.iter().map(|s| s.as_str()));
        out = read(root, &args).unwrap_or_default();
    }
    let commits = out
        .split('\n')
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\u{1f}').collect();
            (f.len() >= 7).then(|| Commit {
                hash: f[0].into(),
                parents: f[1].split(' ').filter(|s| !s.is_empty()).map(String::from).collect(),
                author: f[2].into(),
                email: f[3].into(),
                date: f[4].into(),
                subject: f[5].into(),
                refs: if f[6].is_empty() { vec![] } else { f[6].split(", ").map(String::from).collect() },
            })
        })
        .collect();
    Log { commits, head, branch, upstream, upstream_rev, merge_base, base: base_rev.as_ref().and(base), base_rev }
}

/// One file a commit changed.
#[derive(Debug, Clone, Serialize)]
pub struct CommitFile {
    pub status: String,
    pub path: String,
    pub add: Option<u64>,
    pub del: Option<u64>,
}

/// One commit: its message, author and the files it changed, with their counts.
#[derive(Debug, Clone, Serialize)]
pub struct CommitInfo {
    pub hash: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub date: String,
    pub message: String,
    pub files: Vec<CommitFile>,
}

pub fn show(root: &str, hash: &str) -> Result<CommitInfo, String> {
    if !is_hash(hash) {
        return Err(t("gitNative.err.unknownCommit"));
    }
    let head = read(root, &["show", "-s", "--date=iso-strict", "--pretty=format:%H%x1f%P%x1f%an%x1f%ae%x1f%ad%x1f%B", hash]).ok_or_else(|| t("gitNative.err.noSuchCommit"))?;
    let f: Vec<&str> = head.split('\u{1f}').collect();
    if f.len() < 6 {
        return Err(t("gitNative.err.noSuchCommit"));
    }
    let of = |what: &str| read(root, &["show", "--first-parent", "-m", what, "-z", "--no-ext-diff", "--no-textconv", "--pretty=format:", hash]);
    let names = of("--name-status").unwrap_or_default();
    let counts = numstat(of("--numstat").as_deref());
    // A letter, then its file; for a rename or a copy the old name, then the new.
    let mut files = vec![];
    let mut fields = names.split('\0');
    while let Some(code) = fields.next().map(|c| c.trim_start_matches('\n')) {
        let Some(letter) = code.chars().next() else { continue };
        let Some(path) = fields.nth(usize::from(matches!(letter, 'R' | 'C'))) else { break };
        let c = counts.get(path);
        files.push(CommitFile { status: letter.to_string(), path: path.into(), add: c.and_then(|c| c.0), del: c.and_then(|c| c.1) });
    }
    Ok(CommitInfo {
        hash: f[0].into(),
        parents: f[1].split(' ').filter(|s| !s.is_empty()).map(String::from).collect(),
        author: f[2].into(),
        email: f[3].into(),
        date: f[4].into(),
        message: f[5..].join("\u{1f}").trim().to_string(),
        files,
    })
}

// ---------- the graph ----------

/// The colour of a lane or a badge: names the screen maps to its palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum LaneColor {
    Amber,
    Orange,
    Green,
    Sky,
    Magenta,
    /// The current branch (the brand colour).
    Ref,
    /// Its upstream.
    Remote,
    /// Its base branch.
    Base,
}

const LANES: [LaneColor; 5] = [LaneColor::Amber, LaneColor::Orange, LaneColor::Green, LaneColor::Sky, LaneColor::Magenta];
const INCOMING: &str = "scm-graph-incoming-changes";
const OUTGOING: &str = "scm-graph-outgoing-changes";

/// Row height, lane width, curve radius and node radius of the graph's drawing (VS Code's scmHistory).
pub const GRAPH_H: f32 = 22.0;
pub const GRAPH_W: f32 = 11.0;
pub const GRAPH_CURVE: f32 = 5.0;
pub const GRAPH_R: f32 = 4.0;

/// What kind of ref a badge is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RefIcon {
    Tag,
    Branch,
    Remote,
    /// The current branch's badge (VS Code's target icon).
    Target,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct GraphRef {
    pub id: String,
    pub name: String,
    pub icon: RefIcon,
    pub color: Option<LaneColor>,
}

/// The refs git's full decorations name: branches, remote branches and tags (HEAD itself isn't one).
pub fn refs_of(c: &Commit) -> Vec<GraphRef> {
    let mut out = vec![];
    for r in &c.refs {
        let mut r = r.as_str();
        if let Some(x) = r.strip_prefix("HEAD -> ") {
            r = x;
        }
        if r == "HEAD" || r.ends_with("/HEAD") {
            continue;
        }
        if let Some(tag) = r.strip_prefix("tag: ") {
            out.push(GraphRef { id: tag.into(), name: tag.strip_prefix("refs/tags/").unwrap_or(tag).into(), icon: RefIcon::Tag, color: None });
        } else if let Some(n) = r.strip_prefix("refs/heads/") {
            out.push(GraphRef { id: r.into(), name: n.into(), icon: RefIcon::Branch, color: None });
        } else if let Some(n) = r.strip_prefix("refs/remotes/") {
            out.push(GraphRef { id: r.into(), name: n.into(), icon: RefIcon::Remote, color: None });
        }
    }
    out
}

/// A lane of the graph: the commit it waits for and its colour.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Lane {
    pub id: String,
    pub color: LaneColor,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct GraphItem {
    pub id: String,
    pub parent_ids: Vec<String>,
    pub author: String,
    pub email: String,
    pub date: String,
    pub subject: String,
    pub references: Vec<GraphRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum RowKind {
    Head,
    Node,
    Incoming,
    Outgoing,
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphRow {
    pub item: GraphItem,
    pub kind: RowKind,
    pub input: Vec<Lane>,
    pub output: Vec<Lane>,
}

impl GraphRow {
    /// The lane the commit sits on.
    pub fn lane(&self) -> usize {
        self.input.iter().position(|l| l.id == self.item.id).unwrap_or(self.input.len())
    }
    /// The commit's own colour.
    pub fn color(&self) -> LaneColor {
        let r = self.lane();
        if r < self.output.len() {
            self.output[r].color
        } else if r < self.input.len() {
            self.input[r].color
        } else {
            LaneColor::Ref
        }
    }
    /// Width of the lanes' drawing in lane widths.
    pub fn lanes_wide(&self) -> usize {
        self.input.len().max(self.output.len()).max(1) + 1
    }
}

/// A place of the history: the current branch, its upstream or its base.
#[derive(Debug, Clone)]
pub struct Place {
    pub id: Option<String>,
    pub name: String,
    pub revision: Option<String>,
}

/// The graph's data for a log: the lanes of VS Code's history graph and its incoming and outgoing rows.
pub fn graph(log: &Log, all_refs_current_icon: bool) -> Vec<GraphRow> {
    let items: Vec<GraphItem> = log
        .commits
        .iter()
        .map(|c| GraphItem {
            id: c.hash.clone(),
            parent_ids: c.parents.clone(),
            author: c.author.clone(),
            email: c.email.clone(),
            date: c.date.clone(),
            subject: c.subject.clone(),
            // The current branch's badge has VS Code's target icon.
            references: refs_of(c).into_iter().map(|r| if all_refs_current_icon && Some(&r.id) == log.branch.as_ref() { GraphRef { icon: RefIcon::Target, ..r } } else { r }).collect(),
        })
        .collect();
    let current = log.head.as_ref().map(|h| Place { id: log.branch.clone(), name: log.branch.clone().unwrap_or_default().replace("refs/heads/", ""), revision: Some(h.clone()) });
    let remote = log.upstream.as_ref().map(|u| Place { id: Some(u.clone()), name: u.replace("refs/remotes/", ""), revision: log.upstream_rev.clone() });
    let base = log.base.as_ref().map(|b| Place { id: Some(b.clone()), name: b.replace("refs/remotes/", "").replace("refs/heads/", ""), revision: log.base_rev.clone() });
    let mut colors: HashMap<String, LaneColor> = HashMap::new();
    if let Some(id) = current.as_ref().and_then(|c| c.id.clone()) {
        colors.insert(id, LaneColor::Ref);
        if let Some(r) = &remote {
            colors.insert(r.id.clone().unwrap_or_default(), LaneColor::Remote);
        }
        if let Some(b) = &base {
            colors.insert(b.id.clone().unwrap_or_default(), LaneColor::Base);
        }
    }
    graph_rows(items, &colors, current.as_ref(), remote.as_ref(), base.as_ref(), log.merge_base.as_deref())
}

fn ref_color(item: &GraphItem, colors: &HashMap<String, LaneColor>) -> Option<LaneColor> {
    if item.id == INCOMING {
        return Some(LaneColor::Remote);
    }
    if item.id == OUTGOING {
        return Some(LaneColor::Ref);
    }
    item.references.iter().find_map(|r| colors.get(&r.id).copied())
}

fn graph_rows(items: Vec<GraphItem>, colors: &HashMap<String, LaneColor>, current: Option<&Place>, remote: Option<&Place>, base: Option<&Place>, merge_base: Option<&str>) -> Vec<GraphRow> {
    let mut color_index: i64 = -1;
    let mut rows: Vec<GraphRow> = vec![];
    for item in &items {
        let kind = if current.and_then(|c| c.revision.as_deref()) == Some(item.id.as_str()) { RowKind::Head } else { RowKind::Node };
        let input: Vec<Lane> = rows.last().map(|r| r.output.clone()).unwrap_or_default();
        let mut output: Vec<Lane> = vec![];
        let mut first = false;
        if !item.parent_ids.is_empty() {
            for lane in &input {
                if lane.id == item.id {
                    if !first {
                        output.push(Lane { id: item.parent_ids[0].clone(), color: ref_color(item, colors).unwrap_or(lane.color) });
                        first = true;
                    }
                    continue;
                }
                output.push(lane.clone());
            }
        }
        for i in usize::from(first)..item.parent_ids.len() {
            let color = if i == 0 {
                ref_color(item, colors)
            } else {
                items.iter().find(|x| x.id == item.parent_ids[i]).and_then(|p| ref_color(p, colors))
            };
            let color = color.unwrap_or_else(|| {
                color_index = (color_index + 1) % LANES.len() as i64;
                LANES[color_index as usize]
            });
            output.push(Lane { id: item.parent_ids[i].clone(), color });
        }
        let mut references: Vec<GraphRef> = item.references.iter().map(|r| GraphRef { color: colors.get(&r.id).copied(), ..r.clone() }).collect();
        let rank = |r: &GraphRef| {
            if current.is_some_and(|c| c.id.as_deref() == Some(r.id.as_str())) {
                1
            } else if remote.is_some_and(|c| c.id.as_deref() == Some(r.id.as_str())) {
                2
            } else if base.is_some_and(|c| c.id.as_deref() == Some(r.id.as_str())) {
                3
            } else if r.color.is_some() {
                4
            } else {
                99
            }
        };
        references.sort_by_key(rank);
        rows.push(GraphRow { item: GraphItem { references, ..item.clone() }, kind, input, output });
    }
    // Incoming changes (the upstream ahead of us) and outgoing ones (us ahead of it), as VS Code adds them.
    let cur_rev = current.and_then(|c| c.revision.as_deref());
    let rem_rev = remote.and_then(|c| c.revision.as_deref());
    if cur_rev != rem_rev
        && let Some(mb) = merge_base
    {
        if let Some(rm) = remote.filter(|r| r.revision.as_deref() != Some(mb)) {
            let r = rows.iter().rposition(|row| row.output.iter().any(|l| l.id == mb));
            let a = rows.iter().position(|x| x.item.id == mb);
            if let (Some(r), Some(a)) = (r, a)
                && !(rows[r].item.parent_ids.len() == 2 && rows[r].item.parent_ids.iter().any(|p| p == mb))
            {
                let swap = |l: &Lane| if l.id == mb && l.color == LaneColor::Remote { Lane { id: INCOMING.into(), color: l.color } } else { l.clone() };
                rows[r].input = rows[r].input.iter().map(swap).collect();
                rows[r].output = rows[r].output.iter().map(swap).collect();
                let item = GraphItem { id: INCOMING.into(), parent_ids: vec![mb.into()], author: rm.name.clone(), email: String::new(), date: String::new(), subject: t("git.incoming"), references: vec![] };
                let row = GraphRow { item, kind: RowKind::Incoming, input: rows[r].output.clone(), output: rows[a].input.clone() };
                rows.insert(a, row);
            }
        }
        if let (Some(cur), Some(cr)) = (current, cur_rev)
            && cr != mb
            && let Some(r) = rows.iter().position(|x| x.kind == RowKind::Head && x.item.id == cr)
        {
            let item = GraphItem { id: OUTGOING.into(), parent_ids: vec![cr.into()], author: cur.name.clone(), email: String::new(), date: String::new(), subject: t("git.outgoing"), references: vec![] };
            let input = rows[r].input.clone();
            let mut output = input.clone();
            output.push(Lane { id: cr.into(), color: LaneColor::Ref });
            rows.insert(r, GraphRow { item, kind: RowKind::Outgoing, input, output });
            rows[r + 1].input.push(Lane { id: cr.into(), color: LaneColor::Ref });
        }
    }
    rows
}

/// A commit's badges as the graph shows them: the first coloured ref with its name, the others one per colour and icon.
#[derive(Debug, Clone, Serialize)]
pub struct Badge {
    pub color: LaneColor,
    pub icon: RefIcon,
    /// How many refs it stands for (a count shows above 1).
    pub count: usize,
    /// The name, for the first badge only.
    pub name: Option<String>,
}

pub fn badges(refs: &[GraphRef]) -> Vec<Badge> {
    let mut rest: Vec<&GraphRef> = refs.iter().collect();
    let mut out = vec![];
    if let Some(f) = rest.first().filter(|r| r.color.is_some()) {
        out.push(Badge { color: f.color.expect("checked"), icon: f.icon, count: 1, name: Some(f.name.clone()) });
        rest.remove(0);
    }
    // One badge per colour and icon, in the order first met.
    let mut groups: Vec<(LaneColor, RefIcon, usize)> = vec![];
    for r in rest {
        let Some(c) = r.color else { continue };
        match groups.iter_mut().find(|g| g.0 == c && g.1 == r.icon) {
            Some(g) => g.2 += 1,
            None => groups.push((c, r.icon, 1)),
        }
    }
    // The page groups by colour first, then by icon.
    let mut colors: Vec<LaneColor> = vec![];
    for g in &groups {
        if !colors.contains(&g.0) {
            colors.push(g.0);
        }
    }
    for c in colors {
        for g in groups.iter().filter(|g| g.0 == c) {
            out.push(Badge { color: g.0, icon: g.1, count: g.2, name: None });
        }
    }
    out
}

/// "now", "5m", "3d"... in the graph's own short style, for a commit's ISO date.
pub fn ago_short(iso: &str) -> String {
    let Some(ms) = parse_iso_ms(iso) else { return String::new() };
    let s = ((orbiterm_base::now_ms() - ms) / 1000.0).max(0.0);
    let n = |v: f64| (v.floor() as i64).to_string();
    if s < 60.0 {
        t("git.ago.now")
    } else if s < 3600.0 {
        tp("git.ago.min", &[("count", &n(s / 60.0))])
    } else if s < 86400.0 {
        tp("git.ago.hr", &[("count", &n(s / 3600.0))])
    } else if s < 86400.0 * 7.0 {
        tp("git.ago.day", &[("count", &n(s / 86400.0))])
    } else if s < 86400.0 * 30.0 {
        tp("git.ago.wk", &[("count", &n(s / 86400.0 / 7.0))])
    } else if s < 86400.0 * 365.0 {
        tp("git.ago.mo", &[("count", &n(s / 86400.0 / 30.0))])
    } else {
        tp("git.ago.yr", &[("count", &n(s / 86400.0 / 365.0))])
    }
}

/// An ISO 8601 time with an offset ("2026-12-28T10:00:00+03:00") as milliseconds since 1970.
pub fn parse_iso_ms(iso: &str) -> Option<f64> {
    let b = iso.as_bytes();
    if b.len() < 19 {
        return None;
    }
    let num = |a: usize, z: usize| iso.get(a..z)?.parse::<i64>().ok();
    let (y, mo, d, h, mi, s) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?, num(17, 19)?);
    // Days since 1970 (civil from days, Howard Hinnant's algorithm).
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    let mut secs = days * 86400 + h * 3600 + mi * 60 + s;
    let tail = iso.get(19..)?;
    if let Some(sign) = tail.chars().next().filter(|c| *c == '+' || *c == '-') {
        let oh: i64 = tail.get(1..3)?.parse().ok()?;
        let om: i64 = tail.get(4..6).and_then(|x| x.parse().ok()).unwrap_or(0);
        let off = oh * 3600 + om * 60;
        secs -= if sign == '+' { off } else { -off };
    }
    Some(secs as f64 * 1000.0)
}

/// The branch (short name) git has checked out, for the header.
pub fn current_branch(root: &str) -> String {
    text(root, &["rev-parse", "--abbrev-ref", "HEAD"])
}
