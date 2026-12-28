//! Diffs: asking git for one, and the line model the diff editor shows (git-editor.js `parse`, `charDiff`, `align`,
//! `model`, `fold`, `facts`, `reveal`). Offsets of marks are UTF-8 byte offsets into the line's text.

use std::sync::OnceLock;

use orbiterm_base::{t, tp};
use regex::Regex;
use serde::Serialize;

use crate::fsx;
use crate::run::{read_max, Opts, git};

// ---------- asking git ----------

/// A commit hash as git prints it: 7 to 40 lowercase hex digits.
pub fn is_hash(s: &str) -> bool {
    (7..=40).contains(&s.len()) && s.chars().all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
}

/// What a diff request answers: the text of the diff, or a note why there is none.
#[derive(Debug, Clone, Default, Serialize)]
pub struct DiffText {
    /// The absolute path of the file.
    pub abs: String,
    pub diff: Option<String>,
    pub note: Option<String>,
    /// A new file git doesn't know yet: its diff was made here.
    pub untracked: bool,
}

/// The diff of a file in a repo: the work tree against the index, the index against HEAD (`staged`), or what a commit
/// changed in it. Whole file in one hunk (`-U1000000`). Err is a sentence for the screen.
pub fn diff(root: &str, file: &str, staged: bool, commit: &str) -> Result<DiffText, String> {
    let Some(abs) = fsx::inside(root, file) else { return Err(t("gitNative.err.outsideRepo")) };
    let mut d = DiffText { abs: abs.clone(), ..Default::default() };
    if !commit.is_empty() {
        if !is_hash(commit) {
            return Err(t("gitNative.err.badCommit"));
        }
        let shown = read_max(
            root,
            &["show", "--first-parent", "-m", "--no-color", "--no-ext-diff", "--no-textconv", "-U1000000", "--pretty=format:", commit, "--", file],
            32 << 20,
            None,
        );
        match shown {
            Some(s) if !s.is_empty() => d.diff = Some(s),
            _ => d.note = Some(t("gitNative.note.noDifferences")),
        }
        return Ok(d);
    }
    let mut args = vec!["diff"];
    if staged {
        args.push("--cached");
    }
    args.extend(["--no-color", "--no-ext-diff", "--no-textconv", "-U1000000", "--", file]);
    let out = read_max(root, &args, 32 << 20, None);
    if let Some(o) = out.as_ref().filter(|o| !o.is_empty()) {
        d.diff = Some(o.clone());
        return Ok(d);
    }
    // Untracked: the whole file is new.
    let Ok(md) = std::fs::metadata(&abs) else {
        d.note = Some(if out.is_none() { t("gitNative.note.noDiff") } else { t("gitNative.note.deleted") });
        return Ok(d);
    };
    if md.len() > 2 << 20 {
        d.note = Some(t("gitNative.note.tooLarge"));
        return Ok(d);
    }
    let Ok(data) = std::fs::read(&abs) else {
        d.note = Some(t("gitNative.note.noDiff"));
        return Ok(d);
    };
    if data.contains(&0) {
        d.note = Some(t("gitNative.note.binary"));
        return Ok(d);
    }
    let text = String::from_utf8_lossy(&data);
    let mut lines: Vec<&str> = text.split('\n').collect();
    if lines.last() == Some(&"") {
        lines.pop();
    }
    let body: Vec<String> = lines.iter().map(|l| format!("+{l}")).collect();
    d.diff = Some(format!("@@ -0,0 +1,{} @@\n{}\n", lines.len(), body.join("\n")));
    d.untracked = true;
    Ok(d)
}

// ---------- the line model ----------

/// One line of a parsed diff.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum DiffLine {
    /// The break between two hunks.
    Gap,
    Add { b: u32, text: String, cr: bool },
    Del { a: u32, text: String, cr: bool },
    Same { a: u32, b: u32, text: String, cr: bool },
}

impl DiffLine {
    pub fn text(&self) -> &str {
        match self {
            DiffLine::Gap => "",
            DiffLine::Add { text, .. } | DiffLine::Del { text, .. } | DiffLine::Same { text, .. } => text,
        }
    }
    pub fn cr(&self) -> bool {
        match self {
            DiffLine::Gap => false,
            DiffLine::Add { cr, .. } | DiffLine::Del { cr, .. } | DiffLine::Same { cr, .. } => *cr,
        }
    }
}

fn hunk_head() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@").expect("hunk head"))
}

/// The lines of a unified diff, hunk after hunk (a `Gap` between hunks), with the line numbers of both sides.
pub fn parse(diff: &str) -> Vec<DiffLine> {
    let mut lines = vec![];
    let (mut a, mut b, mut hunks) = (0u32, 0u32, 0);
    for line in diff.split('\n') {
        if let Some(m) = hunk_head().captures(line) {
            if hunks > 0 {
                lines.push(DiffLine::Gap);
            }
            hunks += 1;
            a = m[1].parse().unwrap_or(0);
            b = m[2].parse().unwrap_or(0);
            continue;
        }
        if hunks == 0 || line.starts_with('\\') {
            continue;
        }
        let Some(c) = line.chars().next() else { continue };
        let cr = line.ends_with('\r');
        let text = line[c.len_utf8()..].trim_end_matches('\r').to_string();
        // Only one trailing CR is dropped, as the page's /\r$/ does.
        match c {
            '+' => {
                lines.push(DiffLine::Add { b, text, cr });
                b += 1;
            }
            '-' => {
                lines.push(DiffLine::Del { a, text, cr });
                a += 1;
            }
            ' ' => {
                lines.push(DiffLine::Same { a, b, text, cr });
                a += 1;
                b += 1;
            }
            _ => {}
        }
    }
    lines
}

fn words() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r"\s+|[\p{L}\p{N}_$]+|[^\s\p{L}\p{N}_$]").expect("words"))
}

/// A marked span of a line: byte offsets [start, end).
pub type Mark = (usize, usize);

fn add_mark(list: &mut Vec<Mark>, s: usize, e: usize) {
    if let Some(l) = list.last_mut()
        && l.1 == s
    {
        l.1 = e;
        return;
    }
    list.push((s, e));
}

fn lcs_table<T: PartialEq>(a: &[T], b: &[T]) -> Vec<Vec<u16>> {
    let (n, m) = (a.len(), b.len());
    let mut l = vec![vec![0u16; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            l[i][j] = if a[i] == b[j] { l[i + 1][j + 1] + 1 } else { l[i + 1][j].max(l[i][j + 1]) };
        }
    }
    l
}

/// What changed inside a changed line: word by word, as VS Code marks it (the whole differing middle beyond 400 words).
pub fn char_diff(x: &str, y: &str) -> (Vec<Mark>, Vec<Mark>) {
    let a: Vec<&str> = words().find_iter(x).map(|m| m.as_str()).collect();
    let b: Vec<&str> = words().find_iter(y).map(|m| m.as_str()).collect();
    if a.len() * b.len() > 160_000 {
        let (xb, yb) = (x.as_bytes(), y.as_bytes());
        let mut p = 0;
        while p < xb.len() && p < yb.len() && xb[p] == yb[p] {
            p += 1;
        }
        let mut s = 0;
        while s < xb.len() - p && s < yb.len() - p && xb[xb.len() - 1 - s] == yb[yb.len() - 1 - s] {
            s += 1;
        }
        // Never inside a character.
        while p > 0 && !x.is_char_boundary(p) {
            p -= 1;
        }
        while s > 0 && (!x.is_char_boundary(x.len() - s) || !y.is_char_boundary(y.len() - s)) {
            s -= 1;
        }
        return (vec![(p, x.len() - s)], vec![(p, y.len() - s)]);
    }
    let l = lcs_table(&a, &b);
    let (n, m) = (a.len(), b.len());
    let (mut ma, mut mb) = (vec![], vec![]);
    let (mut i, mut j, mut pa, mut pb) = (0, 0, 0, 0);
    while i < n || j < m {
        if i < n && j < m && a[i] == b[j] {
            pa += a[i].len();
            pb += b[j].len();
            i += 1;
            j += 1;
        } else if j < m && (i >= n || l[i][j + 1] >= l[i + 1][j]) {
            add_mark(&mut mb, pb, pb + b[j].len());
            pb += b[j].len();
            j += 1;
        } else {
            add_mark(&mut ma, pa, pa + a[i].len());
            pa += a[i].len();
            i += 1;
        }
    }
    (ma, mb)
}

/// A row of the diff as the editor shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Row {
    /// A break; `n` hidden lines when it folds unchanged ones away, 0 for a break between hunks.
    Gap { n: usize },
    /// The same on both sides (or equal but for outer spaces).
    Eq { a: u32, b: u32, ta: String, tb: String },
    /// A changed line, with the changed words of each side.
    Mod { a: u32, b: u32, ta: String, tb: String, ma: Vec<Mark>, mb: Vec<Mark> },
    Del { a: u32, ta: String },
    Ins { b: u32, tb: String },
}

impl Row {
    pub fn is_change(&self) -> bool {
        !matches!(self, Row::Eq { .. } | Row::Gap { .. })
    }
}

fn pair_up(del: &[(u32, &str)], add: &[(u32, &str)], rows: &mut Vec<Row>) {
    for i in 0..del.len().max(add.len()) {
        match (del.get(i), add.get(i)) {
            (Some(d), Some(p)) => {
                let (ma, mb) = char_diff(d.1, p.1);
                rows.push(Row::Mod { a: d.0, b: p.0, ta: d.1.into(), tb: p.1.into(), ma, mb });
            }
            (Some(d), None) => rows.push(Row::Del { a: d.0, ta: d.1.into() }),
            (None, Some(p)) => rows.push(Row::Ins { b: p.0, tb: p.1.into() }),
            _ => {}
        }
    }
}

/// A block of removed and inserted lines, as rows: lines equal but for their outer spaces stay together (VS Code's
/// ignoreTrimWhitespace), the rest pairs up (changed lines) or stands alone (removed, inserted).
pub fn align(del: &[(u32, &str)], add: &[(u32, &str)], ignore_trim: bool) -> Vec<Row> {
    let mut rows = vec![];
    if !ignore_trim || del.len() * add.len() > 250_000 {
        pair_up(del, add, &mut rows);
        return rows;
    }
    let a: Vec<&str> = del.iter().map(|l| l.1.trim()).collect();
    let b: Vec<&str> = add.iter().map(|l| l.1.trim()).collect();
    let l = lcs_table(&a, &b);
    let (n, m) = (a.len(), b.len());
    let (mut i, mut j, mut si, mut sj) = (0, 0, 0, 0);
    while i < n && j < m {
        if a[i] == b[j] {
            pair_up(&del[si..i], &add[sj..j], &mut rows);
            rows.push(Row::Eq { a: del[i].0, b: add[j].0, ta: del[i].1.into(), tb: add[j].1.into() });
            i += 1;
            j += 1;
            si = i;
            sj = j;
        } else if l[i + 1][j] >= l[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    pair_up(&del[si.min(n)..], &add[sj.min(m)..], &mut rows);
    rows
}

/// The rows of a parsed diff.
pub fn model(lines: &[DiffLine], ignore_trim: bool) -> Vec<Row> {
    let mut rows = vec![];
    let mut k = 0;
    while k < lines.len() {
        match &lines[k] {
            DiffLine::Same { a, b, text, .. } => {
                rows.push(Row::Eq { a: *a, b: *b, ta: text.clone(), tb: text.clone() });
                k += 1;
            }
            DiffLine::Gap => {
                rows.push(Row::Gap { n: 0 });
                k += 1;
            }
            _ => {
                let (mut del, mut add) = (vec![], vec![]);
                while let Some(DiffLine::Del { a, text, .. }) = lines.get(k) {
                    del.push((*a, text.as_str()));
                    k += 1;
                }
                while let Some(DiffLine::Add { b, text, .. }) = lines.get(k) {
                    add.push((*b, text.as_str()));
                    k += 1;
                }
                rows.extend(align(&del, &add, ignore_trim));
            }
        }
    }
    rows
}

/// Long runs of unchanged lines folded away, three kept on each side of a change (VS Code's "collapse unchanged regions").
pub fn fold(rows: &[Row]) -> Vec<Row> {
    let mut near = vec![false; rows.len()];
    for (i, r) in rows.iter().enumerate() {
        if !matches!(r, Row::Eq { .. }) {
            for n in near.iter_mut().take((i + 3).min(rows.len() - 1) + 1).skip(i.saturating_sub(3)) {
                *n = true;
            }
        }
    }
    let mut out = vec![];
    let mut i = 0;
    while i < rows.len() {
        if near[i] {
            out.push(rows[i].clone());
            i += 1;
        } else {
            let mut j = i;
            while j < rows.len() && !near[j] {
                j += 1;
            }
            out.push(Row::Gap { n: j - i });
            i = j;
        }
    }
    out
}

/// How the diff is laid out: one side alone (a new or a deleted file), two sides, or one inline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum ViewMode {
    Single,
    Split,
    Inline,
}

/// The toggles the diff editor remembers (`git.ignoreTrim` on by default, `git.collapse`, `git.inline`).
#[derive(Debug, Clone, Copy, Serialize)]
pub struct DiffToggles {
    pub ignore_trim: bool,
    pub collapse: bool,
    pub inline: bool,
}

impl DiffToggles {
    pub fn load() -> Self {
        let on = |k: &str, d: bool| orbiterm_base::prefs::bool(k, d);
        DiffToggles { ignore_trim: on("git.ignoreTrim", true), collapse: on("git.collapse", false), inline: on("git.inline", false) }
    }
    pub fn save(&self) {
        use orbiterm_base::prefs::set;
        set("git.ignoreTrim", self.ignore_trim);
        set("git.collapse", self.collapse);
        set("git.inline", self.inline);
    }
}

/// A diff ready to draw.
#[derive(Debug, Clone, Serialize)]
pub struct DiffView {
    pub abs: String,
    pub rows: Vec<Row>,
    pub mode: ViewMode,
    /// For a single-sided file: which side it is ('a' deleted, 'b' new).
    pub single: char,
    /// The row numbers where a changed block starts (previous/next change).
    pub starts: Vec<usize>,
    pub facts: Facts,
    /// Lines of each side by number (index = line number, 0 unused), for highlighting and sticky scroll.
    pub side_a: Vec<String>,
    pub side_b: Vec<String>,
    pub toggles: DiffToggles,
}

/// The file's layout for the status bar.
#[derive(Debug, Clone, Serialize)]
pub struct Facts {
    /// "Spaces: 4" or "Tab Size: 4", in the app's language.
    pub indent: String,
    /// "CRLF" or "LF".
    pub eol: &'static str,
}

/// A side's text as lines by number.
pub fn sides(lines: &[DiffLine]) -> (Vec<String>, Vec<String>) {
    let (mut a, mut b): (Vec<String>, Vec<String>) = (vec![], vec![]);
    let put = |v: &mut Vec<String>, n: u32, text: &str| {
        let n = n as usize;
        if v.len() <= n {
            v.resize(n + 1, String::new());
        }
        v[n] = text.to_string();
    };
    for l in lines {
        match l {
            DiffLine::Del { a: n, text, .. } => put(&mut a, *n, text),
            DiffLine::Add { b: n, text, .. } => put(&mut b, *n, text),
            DiffLine::Same { a: x, b: y, text, .. } => {
                put(&mut a, *x, text);
                put(&mut b, *y, text);
            }
            DiffLine::Gap => {}
        }
    }
    (a, b)
}

/// How the file is laid out: its indent (tabs or the most common step of spaces, 2 to 8, else 4) and its line ends.
pub fn facts(lines: &[DiffLine]) -> Facts {
    let (mut tabs, mut spaces) = (0, 0);
    let mut steps: Vec<(usize, u32)> = vec![];
    let mut prev = 0usize;
    for l in lines {
        let text = l.text();
        if text.trim().is_empty() {
            continue;
        }
        let lead: String = text.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        if lead.starts_with('\t') {
            tabs += 1;
        } else if !lead.is_empty() {
            spaces += 1;
            let d = lead.len().abs_diff(prev);
            if (2..=8).contains(&d) {
                match steps.iter_mut().find(|s| s.0 == d) {
                    Some(s) => s.1 += 1,
                    None => steps.push((d, 1)),
                }
            }
        }
        if !lead.starts_with('\t') {
            prev = lead.len();
        }
    }
    // The most used step; the first met wins a tie (a Map's order).
    let mut best: Option<(usize, u32)> = None;
    for s in &steps {
        if best.is_none_or(|b| s.1 > b.1) {
            best = Some(*s);
        }
    }
    let step = best.map_or(4, |b| b.0);
    let indent = if tabs > spaces { tp("git.ed.tabSize", &[("n", "4")]) } else { tp("git.ed.spaces", &[("n", &step.to_string())]) };
    Facts { indent, eol: if lines.iter().any(|l| l.cr()) { "CRLF" } else { "LF" } }
}

/// The row numbers where a changed block starts: the places "next change" and "previous change" go to.
pub fn reveal_starts(rows: &[Row]) -> Vec<usize> {
    let mut out = vec![];
    for (i, r) in rows.iter().enumerate() {
        if r.is_change() && !(i > 0 && rows[i - 1].is_change()) {
            out.push(i);
        }
    }
    out
}

/// Where "next change" (step 1) or "previous" (-1) goes: the index into `starts`; `first` opens the first.
pub fn reveal(starts: &[usize], at: Option<usize>, step: i64, first: bool) -> Option<usize> {
    if starts.is_empty() {
        return None;
    }
    if first {
        return Some(0);
    }
    let n = starts.len() as i64;
    Some((((at.map_or(-1, |a| a as i64)) + step + n) % n) as usize)
}

/// The model of a parsed diff as the editor lays it out with the remembered toggles.
pub fn view(abs: &str, diff: &str, toggles: DiffToggles) -> DiffView {
    let lines = parse(diff);
    let (side_a, side_b) = sides(&lines);
    let mut rows = model(&lines, toggles.ignore_trim);
    if toggles.collapse || rows.len() > 6000 {
        rows = fold(&rows);
    }
    let adds = rows.iter().any(|r| matches!(r, Row::Ins { .. } | Row::Mod { .. }));
    let dels = rows.iter().any(|r| matches!(r, Row::Del { .. } | Row::Mod { .. }));
    let same = rows.iter().any(|r| matches!(r, Row::Eq { .. }));
    // A new file opens alone, a deleted one too (the git extension opens no diff for them).
    let mode = if (adds != dels) && !same {
        ViewMode::Single
    } else if toggles.inline {
        ViewMode::Inline
    } else {
        ViewMode::Split
    };
    DiffView { abs: abs.into(), starts: reveal_starts(&rows), facts: facts(&lines), rows, mode, single: if adds { 'b' } else { 'a' }, side_a, side_b, toggles }
}

/// Asks git and lays the diff out: one call for a screen.
pub fn open(root: &str, file: &str, staged: bool, commit: &str) -> Result<DiffOpened, String> {
    let d = diff(root, file, staged, commit)?;
    match d.diff.as_deref() {
        Some(text) if !text.is_empty() => Ok(DiffOpened::View(Box::new(view(&d.abs, text, DiffToggles::load())))),
        _ => Ok(DiffOpened::Note { abs: d.abs, note: d.note.unwrap_or_else(|| t("git.ed.noChanges")) }),
    }
}

/// What opening a file's diff gives.
#[derive(Debug, Clone, Serialize)]
pub enum DiffOpened {
    View(Box<DiffView>),
    /// No diff to show: why.
    Note { abs: String, note: String },
}

// ---------- blame ----------

/// Who last changed a line (GitLens's blame).
#[derive(Debug, Clone, Serialize)]
pub struct Blame {
    pub hash: String,
    pub author: String,
    pub mail: String,
    /// Seconds since 1970.
    pub time: f64,
    pub summary: String,
    /// The user's own name in git's config.
    pub me: String,
    pub uncommitted: bool,
    /// "You" or the author.
    pub who: String,
    /// "now", "3 days ago".
    pub when: String,
    /// "You, now • Uncommitted changes" or "Ann, 3 days ago • the summary".
    pub line: String,
}

/// "just now", "5 minutes ago", ... for a time in milliseconds since 1970.
pub fn ago(ms: f64) -> String {
    let s = ((orbiterm_base::now_ms() - ms) / 1000.0).max(0.0);
    let unit = |count: f64, w: &str| tp(&format!("git.ed.ago.{w}"), &[("count", &(count as i64).to_string())]);
    if s < 60.0 {
        t("git.ed.ago.justNow")
    } else if s < 3600.0 {
        unit((s / 60.0).floor(), "minute")
    } else if s < 86400.0 {
        unit((s / 3600.0).floor(), "hour")
    } else if s < 86400.0 * 30.0 {
        unit((s / 86400.0).floor(), "day")
    } else if s < 86400.0 * 365.0 {
        unit((s / 86400.0 / 30.0).floor(), "month")
    } else {
        unit((s / 86400.0 / 365.0).floor(), "year")
    }
}

/// Who last changed a line, and when and why: in the work tree, or as of a commit.
pub fn blame(root: &str, file: &str, line: u32, commit: &str) -> Result<Blame, String> {
    if fsx::inside(root, file).is_none() || line == 0 {
        return Err(t("gitNative.err.badLine"));
    }
    if !commit.is_empty() && !is_hash(commit) {
        return Err(t("gitNative.err.badCommit"));
    }
    let l = format!("{line},{line}");
    let mut args = vec!["blame", "--no-textconv", "--porcelain", "-L", l.as_str()];
    if !commit.is_empty() {
        args.push(commit);
    }
    args.extend(["--", file]);
    let out = crate::run::read(root, &args).unwrap_or_default();
    let (mut hash, mut author, mut mail, mut time, mut summary) = (None, None, String::new(), 0.0, String::new());
    for (i, l) in out.split('\n').enumerate() {
        if i == 0 {
            hash = l.split(' ').next().map(|s| s.to_string());
        } else if let Some(r) = l.strip_prefix("author ") {
            author = Some(r.to_string());
        } else if let Some(r) = l.strip_prefix("author-mail ") {
            mail = r.to_string();
        } else if let Some(r) = l.strip_prefix("author-time ") {
            time = r.parse().unwrap_or(0.0);
        } else if let Some(r) = l.strip_prefix("summary ") {
            summary = r.to_string();
        }
    }
    let (Some(hash), Some(author)) = (hash.filter(|h| !h.is_empty()), author) else { return Err(t("gitNative.err.noBlame")) };
    let me = crate::run::text(root, &["config", "user.name"]);
    let uncommitted = hash.chars().all(|c| c == '0');
    let who = if uncommitted || author == me { t("git.ed.you") } else { author.clone() };
    let when = if uncommitted { t("git.ed.now") } else { ago(time * 1000.0) };
    let line = if uncommitted { format!("{who}, {when} • {}", t("git.ed.uncommitted")) } else { format!("{who}, {when} • {summary}") };
    Ok(Blame { hash, author, mail, time, summary, me, uncommitted, who, when, line })
}

// ---------- hunks (an addition: neither the Mac nor the Windows app can stage a hunk) ----------

/// One hunk of a normal (three lines of context) diff of a file.
#[derive(Debug, Clone, Serialize)]
pub struct Hunk {
    pub index: usize,
    /// "@@ -1,3 +1,4 @@ context"
    pub header: String,
    pub old_start: u32,
    pub new_start: u32,
    pub lines: Vec<String>,
    pub added: u32,
    pub removed: u32,
}

/// The file's diff split into its header and hunks (three lines of context, the way `git add -p` offers them).
pub fn hunks(root: &str, file: &str, staged: bool) -> Result<(String, Vec<Hunk>), String> {
    fsx::inside(root, file).ok_or_else(|| t("gitNative.err.outsideRepo"))?;
    let mut args = vec!["diff"];
    if staged {
        args.push("--cached");
    }
    args.extend(["--no-color", "--no-ext-diff", "--no-textconv", "-U3", "--", file]);
    let out = read_max(root, &args, 32 << 20, None).unwrap_or_default();
    Ok(split_hunks(&out))
}

/// The header (up to the first hunk) and the hunks of a diff.
pub fn split_hunks(diff: &str) -> (String, Vec<Hunk>) {
    let mut header = String::new();
    let mut hunks: Vec<Hunk> = vec![];
    for line in diff.split('\n') {
        if let Some(m) = hunk_head().captures(line) {
            hunks.push(Hunk {
                index: hunks.len(),
                header: line.to_string(),
                old_start: m[1].parse().unwrap_or(0),
                new_start: m[2].parse().unwrap_or(0),
                lines: vec![],
                added: 0,
                removed: 0,
            });
        } else if let Some(h) = hunks.last_mut() {
            if line.starts_with('+') {
                h.added += 1;
            } else if line.starts_with('-') {
                h.removed += 1;
            }
            h.lines.push(line.to_string());
        } else {
            header.push_str(line);
            header.push('\n');
        }
    }
    // The split's last empty piece after the final newline.
    if let Some(h) = hunks.last_mut()
        && h.lines.last().is_some_and(|l| l.is_empty())
    {
        h.lines.pop();
    }
    (header, hunks)
}

/// A patch of the chosen hunks only.
pub fn patch_of(header: &str, hunks: &[Hunk], chosen: &[usize]) -> String {
    let mut p = header.to_string();
    for h in hunks.iter().filter(|h| chosen.contains(&h.index)) {
        p.push_str(&h.header);
        p.push('\n');
        for l in &h.lines {
            p.push_str(l);
            p.push('\n');
        }
    }
    p
}

/// What to do with chosen hunks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HunkAction {
    /// Into the index.
    Stage,
    /// Out of the index.
    Unstage,
    /// Back to the index's version in the work tree.
    Discard,
}

/// Stages, unstages or discards some hunks of a file (`git apply` on a patch of just those hunks).
pub fn apply_hunks(root: &str, file: &str, chosen: &[usize], action: HunkAction) -> Result<(), String> {
    let staged = action == HunkAction::Unstage;
    let (header, all) = hunks(root, file, staged)?;
    if chosen.is_empty() || !chosen.iter().all(|i| *i < all.len()) {
        return Err(t("gitNative.err.nothingStage"));
    }
    let patch = patch_of(&header, &all, chosen);
    let mut args = vec!["apply", "--recount"];
    match action {
        HunkAction::Stage => args.push("--cached"),
        HunkAction::Unstage => args.extend(["--cached", "--reverse"]),
        HunkAction::Discard => args.push("--reverse"),
    }
    args.push("-");
    match git(root, &args, &Opts::change(60).input(patch.into_bytes())) {
        None => Err(t("gitNative.git.didntStart")),
        Some(r) if r.ok() => {
            crate::repos::forget();
            Ok(())
        }
        Some(r) => Err(crate::run::said(Some(&r))),
    }
}
