//! What is lit in the text because of where the cursor is: the places of its word, and those of the selected text.
use super::search::{How, Search, word_at};
use super::*;

/// A text longer than this isn't looked through.
const BIG: usize = 4_000_000;
/// No more places than these are lit, from the text's start (Monaco's `LIMIT_FIND_COUNT`).
const MOST: usize = 999;

fn places(search: Option<Search>, text: &Rope) -> Vec<Range<usize>> {
    let mut all = search.filter(|_| text.len() <= BIG).map_or(vec![], |s| s.all(&text.to_string()));
    all.truncate(MOST);
    all
}

/// The line a place of the text is on, without its end, and where it starts; none for a line of a minified file, which isn't copied
/// at every move of the cursor.
fn line_of(text: &Rope, at: usize) -> Option<(String, usize)> {
    let row = text.offset_to_point(at).row;
    let (from, to) = (text.line_start_offset(row), text.line_end_offset(row));
    (to - from <= 5000).then(|| (text.slice(from..to).to_string(), from))
}

/// The word at the start of the selection, when that lies inside it.
pub(super) fn word_of(text: &Rope, sel: &Range<usize>) -> Option<(String, Range<usize>)> {
    let (line, from) = line_of(text, sel.start)?;
    let word = word_at(&line, sel.start - from)?;
    let at = from + word.start..from + word.end;
    (sel.end <= at.end).then(|| (line[word].to_string(), at))
}

/// Every place of the word the cursor was put in (`occurrencesHighlight`). They stay while the cursor goes from one of them to
/// another.
#[derive(Default)]
pub(super) struct Words(pub(super) Vec<Range<usize>>);

impl Words {
    /// The user put the cursor somewhere.
    pub(super) fn look(&mut self, text: &Rope, sel: &Range<usize>, cursor: usize) {
        let Some((word, _)) = word_of(text, sel) else { return self.0.clear() };
        if self.0.iter().any(|r| r.start <= cursor && cursor <= r.end) {
            return;
        }
        self.0 = places(Search::new(&word, How { case: true, word: true, regex: false }), text);
    }
}

/// The places of the selected text (`selectionHighlight`), looked for again only when it is another or the text was changed.
#[derive(Default)]
pub(super) struct Same {
    what: String,
    how: How,
    rev: u64,
    found: Vec<Range<usize>>,
}

impl Same {
    /// `sel`: every selection; `rev`: changes with each edit; `shown`: what the find bar shows by itself.
    pub(super) fn look(&mut self, text: &Rope, sel: &[Range<usize>], how: How, rev: u64, shown: Option<(&str, How)>) {
        let what = Self::selected(text, sel, how.case).filter(|what| {
            let eq = |a: &str| if how.case { a == what } else { a.to_lowercase() == what.to_lowercase() };
            !shown.is_some_and(|(find, by)| by == how && eq(find))
        });
        let Some(what) = what else {
            *self = Same::default();
            return;
        };
        if self.what == what && self.how == how && self.rev == rev {
            return;
        }
        self.found = places(Search::new(&what, how), text);
        (self.what, self.how, self.rev) = (what, how, rev);
    }

    /// One line, at most 200 characters and not only blanks; more than one selection: the same text in each.
    fn selected(text: &Rope, sel: &[Range<usize>], case: bool) -> Option<String> {
        let mut of = sel.iter().map(|r| {
            let fine = !r.is_empty() && r.len() <= 800 && text.offset_to_point(r.start).row == text.offset_to_point(r.end).row;
            fine.then(|| text.slice(r.clone()).to_string())
        });
        let what = of.next()??;
        if what.encode_utf16().count() > 200 || what.chars().all(|c| c == ' ' || c == '\t') {
            return None;
        }
        let same = |other: Option<String>| other.is_some_and(|o| if case { o == what } else { o.to_lowercase() == what.to_lowercase() });
        of.all(same).then_some(what)
    }

    /// Those that are lit: not where the text is selected.
    pub(super) fn others<'a>(&'a self, sel: &'a [Range<usize>]) -> impl Iterator<Item = &'a Range<usize>> {
        self.found.iter().filter(|r| !sel.iter().any(|s| r.start < s.end && s.start < r.end))
    }
}
