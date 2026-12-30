//! Words, and looking for a text, as Monaco does both.
use super::*;
use fancy_regex::{Regex, RegexBuilder};

/// What parts words from one another, besides spaces and the ends of lines (`editor.wordSeparators`).
const SEPARATORS: &str = "`~!@#$%^&*()-=+[{]}\\|;:'\",.<>/?";
/// More places than this aren't looked for.
pub(super) const MOST: usize = 19_999;

pub fn is_word(c: char) -> bool {
    !c.is_whitespace() && !SEPARATORS.contains(c)
}

/// The word the cursor is in or touches.
pub(super) fn word_at(text: &str, at: usize) -> Option<Range<usize>> {
    let at = at.min(text.len());
    if !text.is_char_boundary(at) {
        return None;
    }
    let start = text[..at].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(at, |(i, _)| i);
    let end = text[at..].find(|c: char| !is_word(c)).map_or(text.len(), |i| at + i);
    (start < end).then_some(start..end)
}

/// What is looked for, and how.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct How {
    pub(super) case: bool,
    pub(super) word: bool,
    pub(super) regex: bool,
}

/// One place, with the pattern's groups.
pub(super) type Found<'a> = fancy_regex::Captures<'a, str>;

pub(super) struct Search {
    re: Regex,
    word: bool,
    /// A pattern that speaks of the ends of lines; any other is looked for line by line.
    across: bool,
}

/// A JavaScript pattern as this library reads one, and whether it speaks of the ends of lines: `\w` and `\d` are ASCII's, and a
/// bracket or a doubled sign in a class means itself.
fn from_js(what: &str) -> (String, bool) {
    let (mut out, mut across, mut class, mut last) = (String::new(), what.contains('\n'), false, None);
    let mut rest = what.chars().peekable();
    while let Some(c) = rest.next() {
        let before = last.replace(c);
        match c {
            '\\' => {
                last = None;
                let next = rest.next();
                across |= matches!(next, Some('n' | 'r' | 'W'));
                let named = match next {
                    Some('w') => "[:word:]",
                    Some('W') => "[:^word:]",
                    Some('d') => "[:digit:]",
                    Some('D') => "[:^digit:]",
                    _ => {
                        out.push(c);
                        out.extend(next);
                        continue;
                    }
                };
                out += &if class { named.to_string() } else { format!("[{named}]") };
            }
            '[' if class => out += "\\[",
            '[' => {
                class = true;
                out.push(c);
                if rest.next_if_eq(&'^').is_some() {
                    out.push('^');
                }
                // Anything at all.
                if out.ends_with('^') && rest.next_if_eq(&']').is_some() {
                    (class, out) = (false, out[..out.len() - 2].to_string() + "(?s:.)");
                }
            }
            ']' => {
                class = false;
                out.push(c);
            }
            '&' | '-' | '~' if class && before == Some(c) => out.extend(['\\', c]),
            _ => out.push(c),
        }
    }
    (out, across)
}

impl Search {
    /// Nothing when there is nothing to look for, or it isn't a pattern.
    pub(super) fn new(what: &str, how: How) -> Option<Search> {
        if what.is_empty() {
            return None;
        }
        let (pattern, across) = if how.regex { from_js(what) } else { (regex::escape(what), what.contains('\n')) };
        let re = RegexBuilder::new(&pattern).case_insensitive(!how.case).multi_line(true).build().ok()?;
        Some(Search { re, word: how.word, across })
    }

    /// Where it is in the text, in order.
    pub(super) fn all(&self, text: &str) -> Vec<Range<usize>> {
        let whole = |r: &Range<usize>| {
            let parts = |c: Option<char>| c.is_none_or(|c| !is_word(c));
            let within = text[r.clone()].chars().next().zip(text[r.clone()].chars().next_back());
            let (first, last) = (parts(within.map(|w| w.0)), parts(within.map(|w| w.1)));
            (first || parts(text[..r.start].chars().next_back())) && (last || parts(text[r.end..].chars().next()))
        };
        let mut out = vec![];
        let mut look = |part: &str, from: usize| {
            let (mut at, mut last) = (0, None);
            while out.len() < MOST {
                let Ok(Some(found)) = self.re.find_from_pos(part, at) else { return };
                let r = found.range();
                if last.as_ref() == Some(&r) {
                    // Nothing, in the same place again (`x*`, `$`): on by a letter.
                    let Some(c) = part[r.end..].chars().next() else { return };
                    at = r.end + c.len_utf8();
                    continue;
                }
                let place = from + r.start..from + r.end;
                if !self.word || whole(&place) {
                    out.push(place);
                }
                if r.end == part.len() {
                    return;
                }
                (at, last) = (r.end, Some(r));
            }
        };
        if self.across {
            look(text, 0);
            return out;
        }
        let mut from = 0;
        for line in text.split('\n') {
            look(line.strip_suffix('\r').unwrap_or(line), from);
            from += line.len() + 1;
        }
        out
    }

    /// One of the places again, with the pattern's groups; looked for in what `all` found it in, or it would run on into the lines
    /// below. What a group says is right, where it stands is counted from there.
    pub(super) fn groups<'a>(&self, text: &'a str, at: &Range<usize>) -> Option<Found<'a>> {
        if self.across {
            return self.re.captures_from_pos(text, at.start).ok()?;
        }
        let from = text[..at.start].rfind('\n').map_or(0, |i| i + 1);
        let line = text[from..].split('\n').next()?;
        self.re.captures_from_pos(line.strip_suffix('\r').unwrap_or(line), at.start - from).ok()?
    }
}
