//! A note as Markdown and back: what an AI reads and writes, what a copy gives and a paste takes (notes.js `toText`,
//! `fromText`, `fromLine`), and the links in a block's text (a link is kept in the note as Markdown, `[words](https://where)`).

use crate::document::{Block, level};
use crate::util::Walk;
use fancy_regex::{Captures, Regex};
use std::sync::LazyLock;

fn rx(p: &str) -> Regex {
    Regex::new(p).unwrap_or_else(|e| panic!("bad pattern {p}: {e}"))
}

static TODO: LazyLock<Regex> = LazyLock::new(|| rx(r"^(?:[-*]\s+)?\[( |x|X)?\]\s+"));
static BULLET: LazyLock<Regex> = LazyLock::new(|| rx(r"^[-*•]\s+"));
static NUM: LazyLock<Regex> = LazyLock::new(|| rx(r"^\d+[.)]\s+"));
static HEAD: LazyLock<Regex> = LazyLock::new(|| rx(r"^(#{1,3})\s+"));
static QUOTE: LazyLock<Regex> = LazyLock::new(|| rx(r"^>\s?"));
static RULE: LazyLock<Regex> = LazyLock::new(|| rx(r"^(?:-{3,}|_{3,}|\*{3,})$"));

/// A line of plain text as a block: Markdown's marker at its start says which ("- [ ]", "- ", "1. ", "# ", "> ", "---").
pub fn from_line(line: &str) -> Block {
    let lead = line.len() - line.trim_start_matches(' ').len();
    let s = &line[lead..];
    let indent = level(lead as f64 / 2.0);
    if let Ok(Some(c)) = TODO.captures(s) {
        let mut b = Block::new("todo", &s[c[0].len()..]).with_indent(indent);
        b.checked = c.get(1).is_some_and(|m| m.as_str() != " ");
        return b;
    }
    if let Ok(Some(m)) = BULLET.find(s) {
        return Block::new("bullet", &s[m.end()..]).with_indent(indent);
    }
    if let Ok(Some(m)) = NUM.find(s) {
        return Block::new("num", &s[m.end()..]).with_indent(indent);
    }
    if let Ok(Some(c)) = HEAD.captures(s) {
        return Block::new(&format!("h{}", c[1].len()), &s[c[0].len()..]);
    }
    if let Ok(Some(m)) = QUOTE.find(s) {
        return Block::new("quote", &s[m.end()..]);
    }
    if RULE.is_match(s).unwrap_or(false) {
        return Block::new("divider", "");
    }
    Block::new("p", line)
}

/// Plain text as blocks, a line each, and what's between two ``` lines as one block of code.
pub fn from_text(text: &str) -> Vec<Block> {
    let mut out = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    for line in text.split('\n') {
        if line.trim_start().starts_with("```") {
            if let Some(c) = code.take() {
                out.push(Block::new("code", &c.join("\n")));
            } else {
                code = Some(vec![]);
            }
        } else if let Some(c) = code.as_mut() {
            c.push(line);
        } else {
            out.push(from_line(line));
        }
    }
    if let Some(c) = code {
        out.push(Block::new("code", &c.join("\n")));
    }
    out
}

/// The blocks as Markdown: what a copy of all of them gives, and what pasting it back makes into the same blocks. Those from
/// `from` on: the ones before only count, so a numbered list's items keep the numbers they show.
pub fn to_text(list: &[Block], from: usize) -> String {
    let mut counts: Vec<usize> = Vec::new();
    let mut lines: Vec<Option<String>> = Vec::new();
    for b in list {
        // A block from a newer Orbiterm isn't text: it's left out (it stays in the note).
        if !crate::document::is_known(&b.kind) && b.kind != "file" {
            lines.push(None);
            continue;
        }
        let ind = b.indent as usize;
        let pad = "  ".repeat(ind);
        if b.kind == "num" {
            counts.resize(ind + 1, 0);
            counts[ind] += 1;
        } else {
            counts.truncate(if b.is_list() { ind } else { 0 });
        }
        lines.push(Some(match b.kind.as_str() {
            "h1" | "h2" | "h3" => format!("{} {}", "#".repeat(b.kind[1..].parse().unwrap_or(1)), b.text),
            "todo" => format!("{pad}- [{}] {}", if b.checked { 'x' } else { ' ' }, b.text),
            "bullet" => format!("{pad}- {}", b.text),
            "num" => format!("{pad}{}. {}", counts[ind], b.text),
            "quote" => b.text.split('\n').map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n"),
            "code" => format!("```\n{}\n```", b.text),
            "divider" => "---".to_owned(),
            "file" => format!("[file: {}]", b.file().and_then(|f| f.get("name")).and_then(|n| n.as_str()).filter(|n| !n.is_empty()).unwrap_or("file")),
            _ => format!("{pad}{}", b.text),
        }));
    }
    lines.into_iter().skip(from).flatten().collect::<Vec<_>>().join("\n")
}

// ---------- links ----------

static LK_MD: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)\[([^\[\]\n]+)\]\(((?:https?://|mailto:)[^\s()]+)\)"));
static LK_URL: LazyLock<Regex> = LazyLock::new(|| rx(r#"(?i)(?:https?://|www\.)[^\s<>"'`\[\]]+"#));

/// A link in a text: its place `s..e` (UTF-16 units), `md` for a named one, with the words' place `ts..te`, and the address.
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub s: usize,
    pub e: usize,
    pub md: bool,
    pub ts: usize,
    pub te: usize,
    pub href: String,
}

/// The address a link goes to, or None when it's not one the notes open (only http, https and mailto).
pub fn safe_href(s: &str) -> Option<String> {
    let full = if s.get(..4).is_some_and(|w| w.eq_ignore_ascii_case("www.")) { format!("https://{s}") } else { s.to_owned() };
    let u = url::Url::parse(&full).ok()?;
    match u.scheme() {
        "http" | "https" if u.host_str().is_some_and(|h| !h.is_empty()) => Some(u.as_str().to_owned()),
        "mailto" if !u.path().is_empty() => Some(u.as_str().to_owned()),
        _ => None,
    }
}

/// What was typed in the link box, made an address: "example.com" is https, "a@b.co" a mail; anything else but http, https and
/// mailto is refused. Spaces and brackets are escaped so the Markdown stays one piece.
pub fn address_of(s: &str) -> Option<String> {
    let mut s = s.trim().to_owned();
    let low = s.to_ascii_lowercase();
    let has_scheme = low.starts_with("http:") || low.starts_with("https:") || low.starts_with("mailto:");
    if s.is_empty() || (s.contains(char::is_whitespace) && !has_scheme) {
        return None;
    }
    // "example.com:8080/x" is an address with a port, not a scheme named "example.com".
    static OTHER_SCHEME: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)^[a-z][a-z0-9+.-]*:(?!\d)"));
    static MAIL: LazyLock<Regex> = LazyLock::new(|| rx(r"^[^\s@/]+@[^\s@/]+\.[^\s@/]+$"));
    if !has_scheme && !OTHER_SCHEME.is_match(&s).unwrap_or(false) {
        s = if MAIL.is_match(&s).unwrap_or(false) { format!("mailto:{s}") } else { format!("https://{s}") };
    }
    safe_href(&s)?;
    Some(s.replace(char::is_whitespace, "%20").replace('(', "%28").replace(')', "%29"))
}

/// The links in a text, in order. `[words](address)` ones, then bare addresses (not inside the named ones).
pub fn scan(text: &str) -> Vec<Link> {
    let mut out: Vec<Link> = Vec::new();
    let mut named: Vec<(usize, usize)> = Vec::new();
    let mut walk = Walk::new(text);
    for c in LK_MD.captures_iter(text).map_while(Result::ok) {
        let (Some(m), Some(words), Some(addr)) = (c.get(0), c.get(1), c.get(2)) else { continue };
        if let Some(href) = safe_href(addr.as_str()) {
            let (s, te) = (walk.u16_of(m.start()), walk.u16_of(words.end()));
            out.push(Link { s, e: walk.u16_of(m.end()), md: true, ts: s + 1, te, href });
            named.push((m.start(), m.end()));
        }
    }
    // The rest is searched with the named links blanked out, so an address inside one is not a second link.
    let mut rest = text.to_owned();
    for (s, e) in named.iter().rev() {
        rest.replace_range(*s..*e, &" ".repeat(e - s));
    }
    for m in LK_URL.find_iter(&rest).map_while(Result::ok) {
        if m.start() > 0
            && let Some(prev) = rest[..m.start()].chars().next_back()
                && (prev.is_ascii_alphanumeric() || matches!(prev, '_' | '@' | '/' | '.' | '-')) {
                    continue;
                }
        let mut s = m.as_str();
        while let Some(c) = s.chars().next_back() {
            let open = if c == ')' { s.matches('(').count() } else { 0 };
            if ".,;:!?'\"*_~".contains(c) || (c == ')' && s.matches(')').count() > open) {
                s = &s[..s.len() - c.len_utf8()];
            } else {
                break;
            }
        }
        let bare = s.to_ascii_lowercase();
        if bare == "http://" || bare == "https://" || bare == "www." {
            continue;
        }
        if let Some(after) = bare.strip_prefix("www.") {
            let dot = after.find('.');
            let ok1 = dot.is_some_and(|d| d > 0 && after.len() > d + 1);
            let ok2 = after.chars().take_while(|c| *c != '.' && *c != '/').count() >= 2;
            if !ok1 && !ok2 {
                continue;
            }
        }
        if let Some(href) = safe_href(s) {
            let a = walk.u16_of(m.start());
            out.push(Link { s: a, e: a + crate::util::len16(s), md: false, ts: 0, te: 0, href });
        }
    }
    out.sort_by_key(|l| l.s);
    out
}

/// Where the named links without words are (`[](address)`: the words were deleted).
pub fn empty_links(text: &str) -> Vec<(usize, usize)> {
    static EMPTY: LazyLock<Regex> = LazyLock::new(|| rx(r"(?i)\[\]\((?:https?://|mailto:)[^\s()]*\)"));
    let mut walk = Walk::new(text);
    EMPTY.find_iter(text).map_while(Result::ok).map(|m| (walk.u16_of(m.start()), walk.u16_of(m.end()))).collect()
}

/// `[words](address)` turned into its words (a note's name shows no Markdown).
pub fn unlink(s: &str) -> String {
    replace_with(&LK_MD, s, |c| c[1].to_owned())
}

/// The links drawn as links: not one with a secret in it, which stays plain text with the secret as dots.
pub fn links_in(text: &str, masks: &[crate::secrets::Run]) -> Vec<Link> {
    scan(text).into_iter().filter(|k| !masks.iter().any(|x| k.s < x.e && k.e > x.s)).collect()
}

/// Replaces every match with what `f` makes of it; a pattern that gives up (too much backtracking) leaves the rest as it is.
fn replace_with(re: &Regex, text: &str, mut f: impl FnMut(&Captures<'_, str>) -> String) -> String {
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for caps in re.captures_iter(text) {
        let Ok(caps) = caps else { break };
        let Some(m) = caps.get(0) else { continue };
        out.push_str(&text[last..m.start()]);
        out.push_str(&f(&caps));
        last = m.end();
    }
    out.push_str(&text[last..]);
    out
}
