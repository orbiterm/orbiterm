//! An env file's text as lines: variables, comments and what isn't either, and back again byte for byte.
use super::*;

/// The most characters all the quoted values of a file may take to look for their ends (a file of unclosed quotes).
pub(super) const QUOTE_BUDGET: i64 = 4 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Blank,
    Comment,
    Pair,
    Other,
}

#[derive(Clone, PartialEq)]
pub struct Line {
    pub id: u64,
    pub kind: LineKind,
    /// The text as it was read: written back as it is while the line isn't changed.
    pub raw: String,
    pub key: String,
    pub value: String,
    /// A `# KEY=value` line is a variable switched off.
    pub enabled: bool,
    pub export: bool,
    pub quote: Option<char>,
    /// What stands between the name and the value (`=`, ` = `, `: `).
    pub sep: String,
    /// What follows the value: a comment on the same line.
    pub trailing: String,
    /// This line's own end of line ("\n" or "\r\n"); "" for a line made here and for a last line that had none (the file's own
    /// is used once another line follows).
    pub eol: String,
    pub changed: bool,
}

pub(super) static LINE_IDS: AtomicU64 = AtomicU64::new(1);

impl Line {
    pub fn new(kind: LineKind, raw: &str, eol: &str) -> Line {
        Line {
            id: LINE_IDS.fetch_add(1, Ordering::Relaxed),
            kind,
            raw: raw.to_owned(),
            key: String::new(),
            value: String::new(),
            enabled: true,
            export: false,
            quote: None,
            sep: "=".into(),
            trailing: String::new(),
            eol: eol.to_owned(),
            changed: false,
        }
    }

    /// A variable line made here (written as `KEY=value` in the style the value needs).
    pub fn pair(key: &str) -> Line {
        let mut l = Line::new(LineKind::Pair, "", "");
        l.key = key.to_owned();
        l
    }
}

/// Swift's `CharacterSet.whitespaces`: a tab and the spaces of Unicode (not line ends).
pub(super) fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}')
}

pub(super) fn trim_blank(s: &str) -> &str {
    s.trim_matches(is_blank)
}

pub(super) fn is_key(s: &str) -> bool {
    let mut it = s.chars();
    match it.next() {
        Some(f) if f.is_ascii_alphabetic() || f == '_' => {}
        _ => return false,
    }
    it.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

pub fn valid_key(s: &str) -> bool {
    is_key(s)
}

/// Uppercase words that start a comment (`# TODO: ...`), never a switched-off variable.
pub(super) const COMMENT_TAGS: [&str; 8] = ["TODO", "FIXME", "NOTE", "WARNING", "HACK", "XXX", "BUG", "OPTIMIZE"];

/// The text's lines. A quoted value of a variable may run over several lines: one line here. Every line is looked at once, so
/// the time is that of the text's size.
pub fn parse(text: &str) -> Vec<Line> {
    let mut raws: Vec<&str> = text.split('\n').collect();
    let ended = raws.last() == Some(&"");
    if ended {
        raws.pop();
    }
    // A line's text and the end it had (the last one may have none: a \r left there is its own).
    let cut = |n: usize| match raws[n].strip_suffix('\r') {
        _ if !ended && n + 1 == raws.len() => (raws[n], ""),
        Some(r) => (r, "\r\n"),
        None => (raws[n], "\n"),
    };
    let mut lines = Vec::new();
    let mut i = 0;
    let mut budget = QUOTE_BUDGET;
    let mut unclosed: HashSet<char> = HashSet::new();
    while i < raws.len() {
        let (first, mut eol) = cut(i);
        let mut raw = first.to_owned();
        i += 1;
        let trimmed = trim_blank(first.trim_end_matches('\r')).to_owned();
        let plain = |r: &str| Line::new(if trimmed.starts_with('#') { LineKind::Comment } else { LineKind::Other }, r, eol);
        if trimmed.is_empty() {
            lines.push(Line::new(LineKind::Blank, &raw, eol));
            continue;
        }
        let Some(Named { name, enabled, export, sep, rest }) = named(&trimmed) else {
            lines.push(plain(&raw));
            continue;
        };
        let mut quote = None;
        let (value, trailing): (String, String);
        match rest.chars().next() {
            Some(q) if q == '"' || q == '\'' => {
                quote = Some(q);
                let closed = if unclosed.contains(&q) { None } else { quoted(q, &rest[1..], &raws, i, &mut budget, &mut unclosed) };
                let Some((inner, after, used)) = closed else {
                    lines.push(plain(&raw));
                    continue;
                };
                // A commented line is one line: other programs read the lines under it as live ones, so a switched-off quote
                // never takes them in (and never hides live variables under it).
                if !enabled && used > 0 {
                    lines.push(plain(&raw));
                    continue;
                }
                let after_trim = trim_blank(&after);
                if !(after_trim.is_empty() || after_trim.starts_with('#')) {
                    lines.push(plain(&raw));
                    continue;
                }
                // Each after the end the one before it had: unchanged, it is written back byte for byte.
                for k in 0..used {
                    raw.push_str(eol);
                    let (next, end) = cut(i + k);
                    raw.push_str(next);
                    eol = end;
                }
                i += used;
                value = inner;
                trailing = if after_trim.is_empty() { String::new() } else { format!(" {after_trim}") };
            }
            _ => {
                (value, trailing) = unquoted(rest);
            }
        }
        let mut l = Line::new(LineKind::Pair, &raw, eol);
        l.key = name;
        l.value = value;
        l.enabled = enabled;
        l.export = export;
        l.quote = quote.take();
        l.sep = sep;
        l.trailing = trailing;
        lines.push(l);
    }
    lines
}

/// A line up to its value: `NAME = `, `export NAME=`, `# NAME=` (switched off) or `NAME: `.
struct Named<'a> {
    name: String,
    enabled: bool,
    export: bool,
    sep: String,
    rest: &'a str,
}

fn named(line: &str) -> Option<Named<'_>> {
    let mut body = line;
    let mut enabled = true;
    if let Some(rest) = body.strip_prefix('#') {
        enabled = false;
        body = rest.trim_start_matches([' ', '\t']);
    }
    let mut export = false;
    if let Some(rest) = body.strip_prefix("export ") {
        body = rest.trim_start_matches([' ', '\t']);
        export = true;
    }
    // NAME, blanks, = (or : on a live line), blanks.
    let sep_at = body.find(['=', ':', ' ', '\t'])?;
    let name = &body[..sep_at];
    if !is_key(name) {
        return None;
    }
    // A commented `# KEY: v` is a switched-off variable only for a name written as env names are (not `# Note: ...`).
    if !enabled && COMMENT_TAGS.contains(&name) {
        return None;
    }
    let colon_ok = enabled || name.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    let after_name = &body[sep_at..];
    let blanks = after_name.len() - after_name.trim_start_matches([' ', '\t']).len();
    let mut j = sep_at + blanks;
    let sep_char = body[j..].chars().next();
    if !(sep_char == Some('=') || (sep_char == Some(':') && colon_ok)) {
        return None;
    }
    j += 1;
    let rest_all = &body[j..];
    let skip = rest_all.len() - rest_all.trim_start_matches([' ', '\t']).len();
    j += skip;
    let sep = body[sep_at..j].to_owned();
    Some(Named { name: name.to_owned(), enabled, export, sep, rest: &body[j..] })
}

/// A value without quotes, and the comment after it.
fn unquoted(rest: &str) -> (String, String) {
    let (mut s, mut trailing) = (rest, String::new());
    // `\s#`: a blank (any Unicode white space) and a hash.
    let mut prev_ws: Option<usize> = None;
    let mut cut: Option<usize> = None;
    for (pos, c) in s.char_indices() {
        if c == '#'
            && let Some(p) = prev_ws {
                cut = Some(p);
                break;
            }
        prev_ws = if c.is_whitespace() { Some(pos) } else { None };
    }
    if let Some(p) = cut {
        let ws_len = s[p..].chars().next().map_or(1, char::len_utf8);
        trailing = format!(" {}", &s[p + ws_len..]);
        s = &s[..p];
    }
    (trim_blank(s).to_owned(), trailing)
}

/// A quoted value's end: on its first line (`first`, what follows the opening quote) or on a later one (`raws` from `from`),
/// however many, up to 64 KB. The value, what follows the closing quote, and how many more lines it took; None when it
/// doesn't close in time (`unclosed` then remembers a quote that reached the end of the text: no later one can close either).
/// Each character is looked at once; `budget` bounds all the looking in one text.
pub(super) fn quoted(q: char, first: &str, raws: &[&str], from: usize, budget: &mut i64, unclosed: &mut HashSet<char>) -> Option<(String, String, usize)> {
    let mut value = String::new();
    let mut escaped = false;
    let mut used = 0usize;
    let mut line = first.to_owned();
    loop {
        for (i, c) in line.char_indices() {
            if escaped {
                escaped = false;
            } else if c == '\\' && q == '"' {
                escaped = true;
            } else if c == q {
                value.push_str(&line[..i]);
                return Some((value, line[i + c.len_utf8()..].to_owned(), used));
            }
        }
        *budget -= line.len() as i64 + 1;
        if *budget < 0 {
            unclosed.insert(q);
            return None;
        }
        if from + used >= raws.len() {
            unclosed.insert(q);
            return None;
        }
        value.push_str(&line);
        value.push('\n');
        if value.len() > MAX_VALUE_CHARS {
            return None;
        }
        escaped = false;
        line = raws[from + used].strip_suffix('\r').unwrap_or(raws[from + used]).to_owned();
        used += 1;
    }
}

/// The line as it is written: as read while unchanged, else `KEY=value` in the style it had.
pub fn serialize(l: &Line) -> String {
    if !(l.changed || (l.kind == LineKind::Pair && l.raw.is_empty())) {
        return l.raw.clone();
    }
    match l.kind {
        LineKind::Pair => {
            let mut q = l.quote;
            let mut v = l.value.clone();
            if q.is_none() && needs_quotes(&v) {
                q = Some('"');
            }
            if q == Some('\'') && v.contains('\'') {
                q = Some('"');
            }
            if q == Some('"') {
                v = escape_quotes(&v);
            }
            let value = match q {
                Some(c) => format!("{c}{v}{c}"),
                None => v,
            };
            let body = format!("{}{}{}{}{}", if l.export { "export " } else { "" }, l.key, l.sep, value, l.trailing);
            if l.enabled { body } else { format!("# {body}") }
        }
        _ => l.raw.clone(),
    }
}

/// A line's value as a program reads it, for syncing: inside double quotes a `\"` is a `"` and a `\\` is a `\`; every other text
/// is as written. (`Line.value` is the raw text between the quotes, kept so a line that isn't changed is written back as it was.)
pub fn canonical(l: &Line) -> String {
    if l.quote != Some('"') || !l.value.contains('\\') {
        return l.value.clone();
    }
    let mut out = String::new();
    let mut escaped = false;
    for c in l.value.chars() {
        if escaped {
            if c != '"' && c != '\\' {
                out.push('\\');
            }
            out.push(c);
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else {
            out.push(c);
        }
    }
    if escaped {
        out.push('\\');
    }
    out
}

/// Sets a line's value from a canonical one (what `canonical` gives back), in a style that holds the value exactly as a program
/// reads it (dotenv: single quotes are literal; double quotes expand `\n` and `\r` but never unescape `\"` or `\\`, so a `"` or
/// a doubled backslash can't live in them). The line's own style is kept when it holds the value; else plain, then single
/// quotes (a value with a `"` or a `\`), then double quotes. Real line breaks go only inside quotes; a bare CR never goes in.
/// Returns false, and leaves the line as it was, when no style holds the value (`'` and `"` together, a CR ...): the caller
/// raises a band instead of writing something else.
pub fn set_value(l: &mut Line, v: &str, enabled: bool) -> bool {
    let nl = v.contains('\n');
    // A switched-off value is written after `# `, which covers its first line only: a real line break would put the rest on
    // a live line of its own (dotenv reads it as a variable, `source` runs it). Never written; the caller raises a band.
    if !enabled && (nl || v.contains('\r')) {
        return false;
    }
    let dq = v.contains('"');
    let esc_seq = v.contains("\\n") || v.contains("\\r"); // a backslash and an n: a PEM key, a JSON string
    let mut cands: Vec<Option<char>> = vec![l.quote, None];
    if nl {
        cands.extend([Some('\''), Some('"')]);
    } else if esc_seq && !dq {
        cands.extend([Some('"'), Some('\'')]);
    } else if v.contains('\\') || dq {
        cands.extend([Some('\''), Some('"')]);
    } else {
        cands.extend([Some('"'), Some('\'')]);
    }
    // `K= # note` reads the note as the value.
    let noted = v.is_empty() && !l.trailing.is_empty();
    let Some(q) = cands.into_iter().find(|q| holds(*q, v) && !(noted && q.is_none())) else { return false };
    l.quote = q;
    l.value = if q == Some('"') { escape_all(v) } else { v.to_owned() };
    l.enabled = enabled;
    l.changed = true;
    true
}

/// Whether a line written in style `q` is read back as exactly `v`, by this parser and by dotenv.
pub(super) fn holds(q: Option<char>, v: &str) -> bool {
    // `parse` drops blanks at the end of a quoted value's first line.
    if v.contains('\r') || v.split_once('\n').is_some_and(|(first, _)| first.ends_with(is_blank)) {
        return false;
    }
    let (nl, dq, sq) = (v.contains('\n'), v.contains('"'), v.contains('\''));
    match q {
        None => !nl && !needs_quotes(v),
        // A `\` right before the closing quote reads as an escaped quote to dotenv's pattern.
        Some('\'') => !sq && !v.ends_with('\\'),
        Some('"') => {
            if dq || escape_all(v) != v {
                return false;
            }
            // A real line break and a `\n` sequence both read as a line break: no telling them apart.
            !(nl && (v.contains("\\n") || v.contains("\\r")))
        }
        _ => false,
    }
}

/// A value that can't stand bare after the `=`.
pub(super) fn needs_quotes(v: &str) -> bool {
    v.chars().any(|c| matches!(c, ' ' | '\t' | '#' | '\'' | '"' | '\n' | '\r')) || v.starts_with('`') || v.starts_with([' ', '\t']) || v.ends_with([' ', '\t'])
}

/// `"` always gets a backslash; a `\` only when it comes before `"`, `\` or the end (any other `\x` already reads as written).
pub(super) fn escape_all(s: &str) -> String {
    let cs: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, &c) in cs.iter().enumerate() {
        if c == '"' {
            out.push_str("\\\"");
        } else if c == '\\' {
            if i + 1 == cs.len() || cs[i + 1] == '"' || cs[i + 1] == '\\' {
                out.push_str("\\\\");
            } else {
                out.push(c);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A `"` that a backslash doesn't protect gets one.
pub(super) fn escape_quotes(s: &str) -> String {
    let mut out = String::new();
    let mut escaped = false;
    for c in s.chars() {
        if escaped {
            out.push(c);
            escaped = false;
            continue;
        }
        if c == '\\' {
            out.push(c);
            escaped = true;
            continue;
        }
        if c == '"' {
            out.push_str("\\\"");
        } else {
            out.push(c);
        }
    }
    out
}

/// The whole text, each line with its own end of line (`crlf`: the one for a line that has none) and the final one the file had.
/// An unchanged line is its `raw` as read, the ends inside a value of several lines included.
pub fn text_of(lines: &[Line], crlf: bool, final_newline: bool) -> String {
    let mut out = String::new();
    for (n, l) in lines.iter().enumerate() {
        let eol = if l.eol.is_empty() {
            if crlf { "\r\n" } else { "\n" }
        } else {
            l.eol.as_str()
        };
        let s = serialize(l);
        if !l.changed && s == l.raw {
            out.push_str(&s);
        } else {
            out.push_str(&s.replace("\r\n", "\n").replace('\n', eol));
        }
        if n + 1 < lines.len() || final_newline {
            out.push_str(eol);
        }
    }
    out
}

/// A line's text is a secret: Debug shows its kind and name only.
impl fmt::Debug for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Line").field("kind", &self.kind).field("key", &self.key).finish()
    }
}
