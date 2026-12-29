//! Words, and looking for a text, as Monaco does both.
use super::*;
use regex::{Captures, Regex, RegexBuilder};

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

pub(super) struct Search {
    re: Regex,
    word: bool,
    /// A pattern that speaks of the ends of lines; any other is looked for line by line.
    across: bool,
}

impl Search {
    /// Nothing when there is nothing to look for, or it isn't a pattern.
    pub(super) fn new(what: &str, how: How) -> Option<Search> {
        if what.is_empty() {
            return None;
        }
        let pattern = if how.regex { what.to_string() } else { regex::escape(what) };
        let across = what.contains('\n') || (how.regex && ["\\n", "\\r", "\\W"].iter().any(|end| what.contains(end)));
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
            let places = self.re.find_iter(part).map(|m| from + m.start()..from + m.end());
            out.extend(places.filter(|r| !r.is_empty() && (!self.word || whole(r))).take(MOST - out.len()));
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

    /// One of the places again, with the pattern's groups.
    pub(super) fn groups<'a>(&self, text: &'a str, at: &Range<usize>) -> Option<Captures<'a>> {
        self.re.captures_at(text, at.start)
    }
}
