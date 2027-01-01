//! A reply's markdown as the words the reader shows, and the letter that stands on the middle line.

use fancy_regex::Regex;
use gpui::SharedString;
use orbiterm_base::tp;
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Style {
    Normal,
    Bold,
    Code,
    /// A block of code or a table: only named.
    Card,
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Word {
    pub(super) text: SharedString,
    pub(super) style: Style,
    /// The next word starts a new paragraph.
    pub(super) ends: bool,
    /// A list's number: it never pauses.
    pub(super) marker: bool,
}

/// What is shown at once: words `start..end`.
pub(super) struct Unit {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) text: String,
    pub(super) style: Style,
}

static HEADING: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^#{1,6}\s+").unwrap());
static BULLET: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[-*+]\s+").unwrap());
static QUOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^>\s?").unwrap());
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+[.)]\s+").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap());
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+|www\.\S+|\[\d+\]").unwrap());
pub(super) static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+([.,]\d+)*$").unwrap());

/// What a pattern matches at the start of a line, and the rest of it.
fn cut<'a>(re: &Regex, s: &'a str) -> Option<(&'a str, &'a str)> {
    re.find(s).ok().flatten().map(|m| s.split_at(m.end()))
}

/// A reply's markdown as the words to show.
pub(super) fn words(markdown: &str) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    let end = |out: &mut Vec<Word>| {
        if let Some(w) = out.last_mut() {
            w.ends = true;
        }
    };
    let card = |out: &mut Vec<Word>, text: String| out.push(Word { text: text.into(), style: Style::Card, ends: true, marker: false });
    let mut lines = markdown.lines().map(str::trim).peekable();
    while let Some(line) = lines.next() {
        if line.starts_with("```") || line.starts_with("~~~") {
            let fence = &line[..3];
            let n = lines.by_ref().take_while(|l| !l.starts_with(fence)).count();
            end(&mut out);
            card(&mut out, tp("chat.reader.code", &[("count", &n.to_string())]));
            continue;
        }
        if line.is_empty() || line.len() >= 3 && line.chars().all(|c| "-*_= ".contains(c)) {
            end(&mut out);
            continue;
        }
        if line.starts_with('|') {
            let full = |l: &str| usize::from(!l.trim_matches(|c| "|: -\t".contains(c)).is_empty());
            let mut rows = full(line);
            while let Some(l) = lines.next_if(|l| l.starts_with('|')) {
                rows += full(l);
            }
            end(&mut out);
            card(&mut out, tp("chat.reader.table", &[("count", &rows.to_string())]));
            continue;
        }
        let (mut body, mut bold) = (line, false);
        if let Some((_, rest)) = cut(&HEADING, line) {
            end(&mut out);
            (body, bold) = (rest, true);
        } else if let Some((_, rest)) = cut(&BULLET, line) {
            end(&mut out);
            body = rest;
        } else if let Some((_, rest)) = cut(&QUOTE, line) {
            body = rest;
        } else if let Some((number, rest)) = cut(&NUMBERED, line) {
            end(&mut out);
            out.push(Word { text: number.trim().to_owned().into(), style: Style::Normal, ends: false, marker: true });
            body = rest;
        }
        inline(body, bold, &mut out);
        if bold {
            end(&mut out);
        }
    }
    out
}

/// One line's words: emphasis, code marks and links' addresses taken off, bold kept.
fn inline(s: &str, mut bold: bool, out: &mut Vec<Word>) {
    let text = LINK.replace_all(s, "$1");
    let text = ADDRESS.replace_all(&text, "");
    let (mut code, mut word) = (false, String::new());
    fn flush(word: &mut String, code: bool, bold: bool, out: &mut Vec<Word>) {
        let taken = std::mem::take(word);
        let w = if code { taken.as_str() } else { taken.trim_matches(|c| "*_~".contains(c)) };
        if !w.is_empty() {
            let style = if code { Style::Code } else if bold { Style::Bold } else { Style::Normal };
            out.push(Word { text: w.to_owned().into(), style, ends: false, marker: false });
        }
    }
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '`' {
            flush(&mut word, code, bold, out);
            code = !code;
        } else if ch.is_whitespace() {
            flush(&mut word, code, bold, out);
        } else if !code && matches!(ch, '*' | '_') && chars.peek() == Some(&ch) {
            chars.next();
            flush(&mut word, code, bold, out);
            bold = !bold;
        } else {
            word.push(ch);
        }
    }
    flush(&mut word, code, bold, out);
}

/// The words `chunk` at a time; the end of a paragraph ends a group early, a card is alone.
pub(super) fn units(words: &[Word], chunk: usize) -> Vec<Unit> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut j = i + 1;
        if words[i].style != Style::Card {
            while j - i < chunk && !words[j - 1].ends && j < words.len() && words[j].style != Style::Card {
                j += 1;
            }
        }
        let text = words[i..j].iter().map(|w| w.text.as_ref()).collect::<Vec<_>>().join(" ");
        out.push(Unit { start: i, end: j, text, style: if j - i == 1 { words[i].style } else { Style::Normal } });
        i = j;
    }
    out
}

/// The text before the letter on the middle line, that letter, and what follows: the middle one of the letters.
pub(super) fn focus(text: &str) -> (&str, &str, &str) {
    let letters: Vec<(usize, char)> = text.char_indices().filter(|(_, c)| !c.is_whitespace()).collect();
    let Some((at, ch)) = letters.get(letters.len() / 2) else { return (text, "", "") };
    (&text[..*at], &text[*at..at + ch.len_utf8()], &text[at + ch.len_utf8()..])
}
