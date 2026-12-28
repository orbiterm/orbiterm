//! A release's notes as lines, the ones for this platform, the ones you voted for first (whatsnew.js), and the tips.

use orbiterm_base::t;
use orbiterm_cloud::feed::ReleaseNotes;

/// Whether "What's new" and the tips exist here: the Mac app only (the Windows app shows the plain notes before an update).
pub const ON: bool = !cfg!(windows);

/// The highlights: the corner's note and the window show these first.
pub const TOP: usize = 3;

/// What a `(...)` mark says about a platform: "windows", "mac", else None. "(Windows only)", "(yalnızca Windows)", "(Mac)"…
fn mark(inner: &str) -> Option<&'static str> {
    let s = inner.trim().to_lowercase();
    let s = s.strip_prefix("yalnızca ").or_else(|| s.strip_prefix("sadece ")).unwrap_or(&s);
    let s = s.strip_suffix(" only").unwrap_or(s).trim();
    match s {
        "windows" => Some("windows"),
        "mac" | "macos" => Some("mac"),
        _ => None,
    }
}

/// The `(...)` groups of a line with their byte ranges.
fn groups(line: &str) -> Vec<(std::ops::Range<usize>, &'static str)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(open) = line[at..].find('(') {
        let open = at + open;
        let Some(close) = line[open..].find(')') else { break };
        let close = open + close;
        if let Some(m) = mark(&line[open + 1..close]) {
            out.push((open..close + 1, m));
        }
        at = close + 1;
    }
    out
}

/// One note's lines as shown: the other platform's gone ("Windows: …", "(Windows only)"), a mark for this one dropped.
pub fn lines(notes: &str) -> Vec<String> {
    notes
        .split('\n')
        .map(|l| l.trim_start().trim_start_matches(['-', '•', '*']).trim().to_owned())
        .filter(|l| !l.is_empty())
        .filter(|l| {
            let lower = l.to_lowercase();
            let windows_first = lower.strip_prefix("windows").is_some_and(|r| r.trim_start().starts_with(':'));
            !(ON && (windows_first || groups(l).iter().any(|(_, m)| *m == "windows")))
        })
        .map(|l| {
            if !ON {
                return l;
            }
            let mut s = l.clone();
            for (range, m) in groups(&l).into_iter().rev() {
                if m == "mac" {
                    // The space before the mark goes with it.
                    let start = s[..range.start].trim_end().len();
                    s.replace_range(start..range.end, "");
                }
            }
            s.trim().to_owned()
        })
        .collect()
}

/// Plain lines, for the Windows app's update window.
pub fn plain(notes: &str) -> Vec<String> {
    notes.split('\n').map(|l| l.trim_start().trim_start_matches(['-', '•', '*']).trim().to_owned()).filter(|l| !l.is_empty()).collect()
}

/// One short line for the corner: no credits, up to the first full stop or semicolon.
pub fn short(line: &str) -> String {
    let lower = line.to_lowercase();
    let cut = ["thanks to", "teşekkürler"].iter().filter_map(|w| lower.find(w)).min().unwrap_or(line.len());
    let line = line.get(..cut).unwrap_or(line).trim_end().trim_end_matches('.');
    let mut end = line.len();
    let bytes: Vec<(usize, char)> = line.char_indices().collect();
    for w in bytes.windows(2) {
        if matches!(w[0].1, '.' | ';') && w[1].1.is_whitespace() {
            end = w[0].0;
            break;
        }
    }
    line[..end].trim().to_owned()
}

/// "0.21.0", "0.21", "v0.21.0-staging" are one version.
pub fn norm(v: &str) -> String {
    let mut s = v.trim().trim_start_matches(['v', 'V']);
    if let Some(i) = s.find('-') {
        s = &s[..i];
    }
    let mut s = s.to_owned();
    while let Some(r) = s.strip_suffix(".0") {
        s = r.to_owned();
    }
    s
}

/// Words to match a Roadmap feature with a line's topic.
fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 3).map(|w| w.strip_suffix('s').unwrap_or(w).to_owned()).collect()
}

/// "Codex" of "Codex: faster".
fn topic(line: &str) -> &str {
    match line.find(':') {
        Some(i) if (1..=40).contains(&line[..i].chars().count()) && line[i + 1..].starts_with(char::is_whitespace) => &line[..i],
        _ => "",
    }
}

pub struct Line {
    pub text: String,
    pub voted: bool,
}

/// A release as it shows: what you voted for first, each marked, on the line about it or on one of its own; then the others.
/// Returns the highlights and the rest.
pub fn arrange(release: &ReleaseNotes, voted: &[String], on: bool) -> (Vec<Line>, Vec<Line>) {
    let mut rest: Vec<Line> = if on { lines(&release.notes) } else { plain(&release.notes) }.into_iter().map(|text| Line { text, voted: false }).collect();
    let mut first = Vec::new();
    for title in voted {
        let w = words(title);
        let at = rest.iter().position(|l| words(topic(&l.text)).iter().any(|x| w.contains(x)));
        match at {
            Some(i) => {
                let mut l = rest.remove(i);
                l.voted = true;
                first.push(l);
            }
            None => first.push(Line { text: title.clone(), voted: true }),
        }
    }
    let n = TOP.max(first.len());
    let mut all = first;
    all.extend(rest);
    let more = if all.len() > n { all.split_off(n) } else { Vec::new() };
    (all, more)
}

/// A version's release among the ones fetched: by build, else by number, else (a staging build) the newest one before it.
pub fn find<'a>(rs: &'a [ReleaseNotes], version: &str, build: i64) -> Option<&'a ReleaseNotes> {
    let v = norm(version);
    rs.iter().find(|r| build != 0 && r.build == build).or_else(|| rs.iter().find(|r| norm(&r.version) == v)).or_else(|| if build != 0 { rs.iter().find(|r| r.build < build) } else { None })
}

/// A tip: the feature it is about, the control it sits beside on the dashboard (None: only in the list), the shortcut it names.
pub struct Tip {
    pub id: &'static str,
    pub at: Option<&'static str>,
    pub key: Option<&'static str>,
    /// Without its keys the tip says nothing.
    pub need: bool,
}

pub const TIPS: [Tip; 8] = [
    Tip { id: "wheel", at: Some("newchat"), key: Some("shortcutsWheel"), need: false },
    Tip { id: "notes", at: Some("notes"), key: None, need: false },
    Tip { id: "streamer", at: Some("streamer"), key: None, need: false },
    Tip { id: "copyReply", at: None, key: Some("copyReply"), need: true },
    Tip { id: "undoClose", at: None, key: Some("undoClose"), need: true },
    Tip { id: "tile", at: None, key: None, need: false },
    Tip { id: "themes", at: Some("themes"), key: None, need: false },
    Tip { id: "keys", at: None, key: Some("keyboardShortcuts"), need: false },
];

/// The shortcuts as the user set them: a shortcut's id and its label ("⇧⌘C"), "" for keys taken off; `fingers` is the Ring's
/// trackpad click (4, 3 or 0).
#[derive(Clone, Default)]
pub struct Keys {
    pub labels: Vec<(String, String)>,
    pub fingers: Option<u8>,
}

impl Keys {
    fn of(&self, id: &str) -> Option<&str> {
        self.labels.iter().find(|(k, _)| k == id).map(|(_, v)| v.as_str())
    }
}

pub fn tip_title(tip: &Tip) -> String {
    t(&format!("whatsnew.tip.{}.title", tip.id))
}

/// A tip as it reads with those keys; None when the keys it names were taken off.
pub fn tip_text(tip: &Tip, keys: &Keys) -> Option<String> {
    let default = |id: &str| match id {
        "shortcutsWheel" => t("whatsnew.key.ring"),
        "copyReply" => "⇧⌘C".into(),
        "undoClose" => "⇧⌘T".into(),
        _ => String::new(),
    };
    let k = tip.key.map(|id| keys.of(id).map_or_else(|| default(id), str::to_owned)).unwrap_or_default();
    let fingers = keys.fingers.unwrap_or(4);
    let p = |key: &str, params: &[(&str, &str)]| orbiterm_base::tp(key, params);
    match tip.id {
        "wheel" => {
            if fingers == 0 && k.is_empty() {
                return None;
            }
            let f = t(if fingers == 3 { "whatsnew.tip.three" } else { "whatsnew.tip.four" });
            Some(if fingers != 0 {
                p(if k.is_empty() { "whatsnew.tip.wheel.fingers" } else { "whatsnew.tip.wheel.fingersKeys" }, &[("fingers", &f), ("keys", &k)])
            } else {
                p("whatsnew.tip.wheel.keys", &[("keys", &k)])
            })
        }
        "notes" | "streamer" | "tile" | "themes" => Some(t(&format!("whatsnew.tip.{}.text", tip.id))),
        "keys" => Some(if k.is_empty() {
            p("whatsnew.tip.keys.textNoKey", &[("path", &format!("{} › {}", t("menu.title.help"), t("menu.keyboardShortcuts")))])
        } else {
            p("whatsnew.tip.keys.text", &[("keys", &k)])
        }),
        id => {
            if tip.need && k.is_empty() {
                return None;
            }
            Some(p(&format!("whatsnew.tip.{id}.text"), &[("keys", &k)]))
        }
    }
}
