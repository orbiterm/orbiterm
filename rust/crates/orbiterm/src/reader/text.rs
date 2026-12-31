//! A reply's markdown, or what is selected in a terminal, as the words the reader shows, and the letter that stands on the middle line.

use fancy_regex::Regex;
use gpui::SharedString;
use std::sync::LazyLock;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Style {
    Normal,
    Bold,
    Code,
}

#[derive(Clone, PartialEq, Debug)]
pub(super) struct Word {
    pub(super) text: SharedString,
    pub(super) style: Style,
    /// The next word starts a new paragraph, a line of code or a table's cell.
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
static QUOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(>\s?)+").unwrap());
static NUMBERED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+[.)]\s+").unwrap());
static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!?\[([^\]]*)\]\([^)]*\)").unwrap());
pub(super) static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+([.,]\d+)*$").unwrap());

/// What a pattern matches at the start of a line, and the rest of it.
fn cut<'a>(re: &Regex, s: &'a str) -> Option<(&'a str, &'a str)> {
    re.find(s).ok().flatten().map(|m| s.split_at(m.end()))
}

/// The word before ends its paragraph.
fn end(out: &mut [Word]) {
    if let Some(w) = out.last_mut() {
        w.ends = true;
    }
}

/// A line's words as they are written.
fn plain(line: &str, style: Style, out: &mut Vec<Word>) {
    out.extend(line.split_whitespace().map(|w| Word { text: w.to_owned().into(), style, ends: false, marker: false }));
}

/// A fence's opening line: its mark, how many of them, and the language after it. ```like this``` on one line is a code span.
fn fence(line: &str) -> Option<(char, usize, String)> {
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let rest = line.trim_start_matches(mark);
    let length = line.len() - rest.len();
    let opens = length >= 3 && (mark == '~' || !rest.contains('`'));
    opens.then(|| (mark, length, rest.split_whitespace().next().unwrap_or_default().to_lowercase()))
}

/// A reply's markdown as the words to show, nothing of it left out.
pub(super) fn words(markdown: &str) -> Vec<Word> {
    let mut out = Vec::new();
    block(&markdown.lines().map(str::trim).collect::<Vec<_>>(), 0, &mut out);
    out
}

/// `deep`: how many quotes and markdown blocks it is in.
fn block(lines: &[&str], deep: usize, out: &mut Vec<Word>) {
    let mut lines = lines.iter().copied().peekable();
    while let Some(line) = lines.next() {
        if let Some((mark, length, tag)) = fence(line) {
            // The same mark alone on its line, at least as long, closes it: a longer fence can hold shorter ones.
            let inside: Vec<&str> = lines.by_ref().take_while(|l| l.len() < length || !l.chars().all(|c| c == mark)).collect();
            end(out);
            if matches!(tag.as_str(), "md" | "markdown") && deep < 8 {
                block(&inside, deep + 1, out);
            } else {
                // Without a language it is text to copy, not code.
                let style = if matches!(tag.as_str(), "" | "text" | "txt" | "plain" | "plaintext") { Style::Normal } else { Style::Code };
                for l in inside {
                    plain(l, style, out);
                    end(out);
                }
            }
            end(out);
            continue;
        }
        // A quote (a draft is often one) is read as a text of its own: its lists, headings and tables too.
        if line.starts_with('>') && deep < 8 {
            let bare = |l| cut(&QUOTE, l).map_or(l, |(_, rest)| rest.trim());
            let mut inside = vec![bare(line)];
            while let Some(l) = lines.next_if(|l| l.starts_with('>')) {
                inside.push(bare(l));
            }
            end(out);
            block(&inside, deep + 1, out);
            end(out);
            continue;
        }
        if line.is_empty() || line.len() >= 3 && line.chars().all(|c| "-*_= ".contains(c)) {
            end(out);
            continue;
        }
        if line.starts_with('|') {
            end(out);
            // Cell by cell; the line under the headings has no words.
            if !line.chars().all(|c| "|:- \t".contains(c)) {
                for cell in line.replace("\\|", "\u{1}").split('|') {
                    inline(&cell.replace('\u{1}', "|"), false, out);
                    end(out);
                }
            }
            continue;
        }
        let (mut body, mut bold) = (line, false);
        if let Some((_, rest)) = cut(&HEADING, line) {
            end(out);
            (body, bold) = (rest, true);
        } else if let Some((_, rest)) = cut(&BULLET, line) {
            end(out);
            body = rest;
        } else if let Some((number, rest)) = cut(&NUMBERED, line) {
            end(out);
            out.push(Word { text: number.trim().to_owned().into(), style: Style::Normal, ends: false, marker: true });
            body = rest;
        }
        inline(body, bold, out);
        if bold {
            end(out);
        }
    }
}

/// What is selected in a terminal as the words to show: the AI has drawn it already, so nothing in it is markdown. Lines run on (the
/// AI wraps its own), an empty line or a list's item starts a paragraph, frames and bullets are left out.
pub(super) fn selection(text: &str) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            end(&mut out);
            continue;
        }
        let framed = |w: &&str| w.chars().all(|c| matches!(c, '\u{2500}'..='\u{259f}'));
        let mut words = line.split_whitespace().filter(|w| !framed(w)).peekable();
        let number = |w: &str| w.strip_suffix(['.', ')']).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if words.next_if(|w| matches!(*w, "-" | "*" | "+" | "•" | "●" | "⏺" | "⎿")).is_some() {
            end(&mut out);
        } else if let Some(n) = words.next_if(|w| number(w)) {
            end(&mut out);
            out.push(Word { text: n.to_owned().into(), style: Style::Normal, ends: false, marker: true });
        }
        for w in words {
            plain(w, Style::Normal, &mut out);
        }
    }
    out
}

/// One line's words: emphasis, code marks and links' addresses taken off, bold kept.
fn inline(s: &str, mut bold: bool, out: &mut Vec<Word>) {
    let text = LINK.replace_all(s, "$1");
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

/// The words `chunk` at a time; the end of a paragraph ends a group early.
pub(super) fn units(words: &[Word], chunk: usize) -> Vec<Unit> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let mut j = i + 1;
        while j - i < chunk && !words[j - 1].ends && j < words.len() {
            j += 1;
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
