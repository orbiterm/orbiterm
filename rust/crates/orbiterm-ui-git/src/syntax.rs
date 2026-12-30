//! What the editor asks of a buffer's language: its colours and folds, kept up line by line as it is typed in, its indentation,
//! the problems of a JSON file, and VS Code's keys that work on whole lines.

use crate::highlight::{self, Kind, LONG, Lang, State, better, lex_line};
use crate::languages::BRACKETS;
use gpui::*;
use gpui_base::input::{EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, Rope, RopeExt, TabSize};
use orbiterm_ui::code::{Bracket, Brackets};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// A line's colours, and its brackets that are code.
#[derive(Default)]
pub struct Line {
    pub runs: Vec<(Range<usize>, HighlightStyle)>,
    brackets: Vec<Bracket>,
    /// Where the line is a comment or a string: what is typed there brings no list of words (`quickSuggestions`).
    quiet: Vec<Range<usize>>,
}

impl Line {
    /// The runs, with the brackets in the colours of how deep they are.
    pub fn colored(self, plain: bool) -> Vec<(Range<usize>, HighlightStyle)> {
        let mut own = self.brackets.iter().filter_map(|b| Some((b.at..b.at + 1, b.color(plain)?))).peekable();
        let mut out = Vec::with_capacity(self.runs.len() + self.brackets.len());
        for (r, style) in self.runs {
            let mut from = r.start;
            while let Some((b, color)) = own.next_if(|(b, _)| b.start < r.end) {
                if from < b.start {
                    out.push((from..b.start, style));
                }
                let under = if r.start <= b.start { style } else { HighlightStyle::default() };
                from = from.max(b.end);
                out.push((b, HighlightStyle { color: Some(color), ..under }));
            }
            if from < r.end {
                out.push((from..r.end, style));
            }
        }
        out.extend(own.map(|(b, color)| (b, HighlightStyle { color: Some(color), ..Default::default() })));
        out
    }
}

/// How many lines below one that is drawn are read for the partners of its brackets.
const AHEAD: usize = 1500;

/// What was read of a text, from its first line down.
struct Read {
    /// What each line starts in (a comment, a string), and the one after the last that was read.
    starts: Vec<State>,
    brackets: Vec<Vec<Bracket>>,
    /// How many brackets are open where each line starts; shorter than those: they are to be joined again.
    depths: Vec<u32>,
}

impl Default for Read {
    fn default() -> Read {
        Read { starts: vec![State::Code], brackets: vec![], depths: vec![] }
    }
}

/// The colours of one buffer. Its lines are read only as far down as something is drawn, and again from a line that was changed until it
/// comes out as it was.
pub struct Syntax {
    lang: Option<&'static Lang>,
    text: Rope,
    /// How wide a tab is.
    pub tab: usize,
    read: RefCell<Read>,
}

impl Syntax {
    pub fn new(lang: Option<&'static Lang>) -> Syntax {
        Syntax { lang, text: Rope::new(), tab: 4, read: RefCell::default() }
    }

    pub fn set_text(&mut self, text: &Rope, edit: Option<InputEdit>) {
        self.text = text.clone();
        let read = self.read.get_mut();
        let Some(e) = edit else { return *read = Read::default() };
        let (first, old, new) = (e.start_position.row, e.old_end_position.row + 1, e.new_end_position.row + 1);
        let starts = if read.starts.len() > old { read.starts.split_off(old) } else { vec![] };
        let brackets = if read.brackets.len() > old { read.brackets.split_off(old) } else { vec![] };
        read.starts.truncate(first + 1);
        read.brackets.truncate(first);
        read.depths.clear();
        if let Some(state) = starts.first() {
            self.reach(new);
            let read = self.read.get_mut();
            if read.starts.last() == Some(state) {
                read.starts.pop();
                read.starts.extend(starts);
                read.brackets.extend(brackets);
            }
        }
    }

    /// Reads the lines above this one.
    fn reach(&self, row: usize) {
        let mut read = self.read.borrow_mut();
        while read.brackets.len() < row.min(self.text.lines_len()) {
            let i = read.brackets.len();
            let (line, next) = self.lex(&self.text.slice_line(i).to_string(), read.starts[i]);
            read.brackets.push(line.brackets);
            read.starts.push(next);
        }
    }

    /// Finds the partners of the brackets down to this line's.
    fn join(&self, row: usize) {
        self.reach(row + 1);
        if self.read.borrow().depths.len() > row {
            return;
        }
        self.reach(row + AHEAD);
        let mut read = self.read.borrow_mut();
        let whole = read.brackets.len() >= self.text.lines_len();
        read.depths = orbiterm_ui::code::join(&mut read.brackets, whole);
    }

    /// A line's runs, and what the next one starts in.
    fn lex(&self, line: &str, state: State) -> (Line, State) {
        if line.len() > LONG {
            return (Line::default(), state);
        }
        let (runs, next) = self.lang.map_or((vec![], State::Code), |l| lex_line(line, l, state));
        let tag = better(line, &runs);
        let kinds = self.lang.map_or(BRACKETS, Lang::brackets);
        let mut texts = runs.iter().filter(|(_, kind)| kind.is_text()).map(|(r, _)| r).peekable();
        let brackets = line.bytes().enumerate().filter(|(i, b)| {
            kinds.contains(b) && {
                while texts.next_if(|r| r.end <= *i).is_some() {}
                texts.peek().is_none_or(|r| *i < r.start)
            }
        });
        let brackets = brackets.map(|(i, b)| Bracket::new(i, b)).collect();
        let quiet = runs.iter().filter(|(_, kind)| matches!(kind, Kind::Comment | Kind::String)).map(|(r, _)| r.clone()).collect();
        let styled = |kind| tag.filter(|_| kind == Kind::Comment).unwrap_or(highlight::style(kind));
        (Line { runs: runs.into_iter().map(|(r, kind)| (r, styled(kind))).collect(), brackets, quiet }, next)
    }

    pub fn line(&self, row: usize) -> (String, Line) {
        self.reach(row);
        let line = self.text.slice_line(row).to_string();
        let start = self.read.borrow().starts[row];
        let out = self.lex(&line, start).0;
        (line, out)
    }

    /// A line's runs with its brackets in their colours.
    pub fn colored(&self, row: usize) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
        let (text, mut line) = self.line(row);
        line.brackets = self.brackets(row).on;
        (text, line.colored(self.lang.is_none()))
    }

    /// Whether a place of the text is in a comment or a string.
    pub fn quiet(&self, at: usize) -> bool {
        let row = self.text.offset_to_point(at.min(self.text.len())).row;
        let col = at - self.text.line_start_offset(row);
        self.line(row).1.quiet.iter().any(|r| r.start < col && col <= r.end)
    }

    pub fn brackets(&self, row: usize) -> Brackets {
        self.join(row);
        let read = self.read.borrow();
        Brackets { depth: read.depths.get(row).copied().unwrap_or(0), on: read.brackets.get(row).cloned().unwrap_or_default() }
    }

    /// The lines whose blocks a line is in, from the outside in.
    pub fn above(&self, row: usize) -> Vec<usize> {
        ancestors(&self.text, row, self.tab).into_iter().map(|a| a.0).collect()
    }

    /// Whether a line is no longer in the block that another one before it starts.
    pub fn ends(&self, block: usize, line: usize) -> bool {
        let depth = |row| indent_of(self.text.slice_line(row).chars(), self.tab);
        depth(line).is_some_and(|d| depth(block).is_some_and(|b| d <= b))
    }
}

/// The editor's hold on the colours of its buffer; the page looks at them too.
pub struct Shared(pub Rc<RefCell<Syntax>>);

impl InputHighlighter for Shared {
    fn language(&self) -> SharedString {
        self.0.borrow().lang.map_or("plaintext", |l| l.id).into()
    }

    fn update(&mut self, edit: Option<InputEdit>, text: &Rope, _: bool, _: &mut Window, _: &mut Context<EditorState>) {
        self.0.borrow_mut().set_text(text, edit);
    }

    fn styles(&self, range: &Range<usize>, _: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, HighlightStyle)> {
        let me = self.0.borrow();
        let end = range.end.min(me.text.len());
        let mut out = vec![];
        let mut at = range.start;
        let mut row = me.text.offset_to_point(at.min(end)).row;
        while at < end && row < me.text.lines_len() {
            let from = me.text.line_start_offset(row);
            if from >= end {
                break;
            }
            for (r, style) in me.colored(row).1 {
                let (s, e) = ((from + r.start).max(at), (from + r.end).min(end));
                if s < e {
                    if s > at {
                        out.push((at..s, HighlightStyle::default()));
                    }
                    out.push((s..e, style));
                    at = e;
                }
            }
            row += 1;
        }
        if at < range.end {
            out.push((at..range.end, HighlightStyle::default()));
        }
        out
    }

    fn fold_ranges(&self, text: &Rope) -> Vec<FoldRange> {
        folds(text, 0, vec![], usize::MAX, self.0.borrow().tab)
    }

    /// The blocks around the changed lines, and those that start on them: the editor dropped them all.
    fn fold_ranges_for_edit(&self, range: Range<usize>, text: &Rope) -> Vec<FoldRange> {
        let first = text.offset_to_point(range.start).row;
        let last = text.offset_to_point(range.end.min(text.len())).row;
        let tab = self.0.borrow().tab;
        folds(text, first, ancestors(text, first, tab), last, tab)
    }
}

/// The blocks (by indentation) that start on the lines `from..=to`, and those that are open there already. A fold's last line
/// stays in view.
fn folds(text: &Rope, from: usize, open: Vec<(usize, usize)>, to: usize, tab: usize) -> Vec<FoldRange> {
    let mut out = vec![];
    // The last: whether something is further in under it. Lines with only empty ones between them don't fold.
    let mut open: Vec<(usize, usize, bool)> = open.into_iter().map(|(row, depth)| (row, depth, true)).collect();
    let (mut row, mut last) = (from, from);
    // The line's indentation so far; None: its text began.
    let mut depth = Some(0);
    for chunk in text.slice(text.line_start_offset(from)..).chunks() {
        let mut rest = chunk.as_bytes();
        while let Some(&b) = rest.first() {
            match (b, depth) {
                (b'\n', _) => (row, depth) = (row + 1, Some(0)),
                (_, None) => {
                    rest = rest.iter().position(|b| *b == b'\n').map_or(&[], |n| &rest[n..]);
                    continue;
                }
                (b' ', Some(n)) => depth = Some(n + 1),
                (b'\t', Some(n)) => depth = Some(n + tab - n % tab),
                (b'\r', _) => {}
                (_, Some(n)) => {
                    while let Some((start, _, deeper)) = open.pop_if(|(_, d, _)| n <= *d) {
                        if deeper && row > start + 1 {
                            out.push(FoldRange::new(start, row));
                        }
                    }
                    if let Some(above) = open.last_mut() {
                        above.2 = true;
                    }
                    if row <= to {
                        open.push((row, n, false));
                    } else if open.is_empty() {
                        return out;
                    }
                    (last, depth) = (row, None);
                }
            }
            rest = &rest[1..];
        }
    }
    out.extend(open.into_iter().filter(|(start, _, deeper)| *deeper && last > start + 1).map(|(start, ..)| FoldRange::new(start, last)));
    out
}

/// The lines whose blocks a line is in, from the outside in, and how far in each is.
fn ancestors(text: &Rope, row: usize, tab: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut depth = (row..text.lines_len()).take(200).find_map(|r| indent_of(text.slice_line(r).chars(), tab)).unwrap_or(0);
    for r in (0..row).rev() {
        if depth == 0 {
            break;
        }
        if let Some(d) = indent_of(text.slice_line(r).chars(), tab).filter(|d| *d < depth) {
            out.push((r, d));
            depth = d;
        }
    }
    out.reverse();
    out
}

/// How far in a line's text starts, in columns; None for a blank line.
fn indent_of(chars: impl Iterator<Item = char>, tab: usize) -> Option<usize> {
    let mut n = 0;
    for ch in chars {
        match ch {
            ' ' => n += 1,
            '\t' => n += tab - n % tab,
            '\n' | '\r' => return None,
            _ => return Some(n),
        }
    }
    None
}

/// How the file is indented, worked out from its first lines as VS Code does; four spaces when they don't say.
pub fn indent(text: &Rope) -> TabSize {
    let (mut tabs, mut spaces, mut before) = (0, 0, 0);
    let mut steps = [0usize; 9];
    for line in text.iter_lines().take(10_000) {
        let lead: Vec<char> = line.chars().take_while(|c| matches!(c, ' ' | '\t')).take(200).collect();
        if indent_of(line.chars(), 1).is_none() {
            continue;
        }
        let n = lead.len();
        if lead.contains(&'\t') {
            tabs += 1;
        } else {
            spaces += usize::from(n > 1);
            let step = n.abs_diff(before);
            if (2..=8).contains(&step) {
                steps[step] += 1;
            }
            before = n;
        }
    }
    let mut size = 4;
    if tabs <= spaces {
        let mut best = 0;
        for n in [2, 4, 6, 8, 3, 5, 7] {
            if steps[n] > best {
                (best, size) = (steps[n], n);
            }
        }
        if size == 4 && steps[2] > 0 && steps[2] >= steps[4] / 2 {
            size = 2;
        }
    }
    TabSize { tab_size: size, hard_tabs: tabs > spaces }
}

/// What is wrong in a JSON file: where, whether it is an error (else a warning), and the text that says it.
pub type Problem = (Range<usize>, bool, &'static str);

/// Checks a JSON file as VS Code does "JSON with Comments": comments are fine, a comma before a closing bracket is a warning.
/// The first error ends it: what follows one is mostly its echo.
pub fn json_problems(text: &str) -> Vec<Problem> {
    let b = text.as_bytes();
    let mut out: Vec<Problem> = vec![];
    // What is open: an object or an array.
    let mut open: Vec<u8> = vec![];
    #[derive(PartialEq, Clone, Copy)]
    enum Want {
        Value,
        /// A property's name, or the end of the object.
        Name,
        Colon,
        /// A comma, or the end of what is open.
        Next,
    }
    let mut want = Want::Value;
    let mut comma: Option<usize> = None;
    let mut i = 0;
    loop {
        // Blanks and comments.
        while i < b.len() {
            if b[i].is_ascii_whitespace() {
                i += 1;
            } else if b[i..].starts_with(b"//") {
                i += b[i..].iter().position(|c| *c == b'\n').unwrap_or(b.len() - i);
            } else if b[i..].starts_with(b"/*") {
                match text[i + 2..].find("*/") {
                    Some(n) => i += n + 4,
                    None => return [out, vec![(i..b.len(), true, "editor.json.comment")]].concat(),
                }
            } else {
                break;
            }
        }
        let Some(&ch) = b.get(i) else {
            if !(open.is_empty() && (want == Want::Next || out.is_empty() && b.iter().all(u8::is_ascii_whitespace))) {
                let key = match want {
                    Want::Value => "editor.json.value",
                    Want::Colon => "editor.json.colon",
                    _ => "editor.json.end",
                };
                let from = text[..b.len()].char_indices().next_back().map_or(0, |x| x.0);
                out.push((from..b.len(), true, key));
            }
            return out;
        };
        let start = i;
        let one = |i: usize| i..i + text[i..].chars().next().map_or(1, char::len_utf8);
        if matches!(ch, b'}' | b']') && open.last() == Some(&(ch - 2)) && (want == Want::Next || want == Want::Name || (ch == b']' && want == Want::Value)) {
            if let Some(at) = comma.take() {
                out.push((at..at + 1, false, "editor.json.trailingComma"));
            }
            open.pop();
            (want, i) = (Want::Next, i + 1);
            continue;
        }
        if want == Want::Next {
            if open.is_empty() {
                out.push((one(i), true, "editor.json.endOfFile"));
                return out;
            }
            if ch != b',' {
                out.push((one(i), true, "editor.json.comma"));
                return out;
            }
            comma = Some(i);
            want = if open.last() == Some(&b'{') { Want::Name } else { Want::Value };
            i += 1;
            continue;
        }
        if want == Want::Colon {
            if ch != b':' {
                out.push((one(i), true, "editor.json.colon"));
                return out;
            }
            (want, i) = (Want::Value, i + 1);
            continue;
        }
        if ch == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            if b.get(i) != Some(&b'"') {
                out.push((start..i.min(b.len()), true, "editor.json.string"));
                return out;
            }
            i += 1;
            want = if want == Want::Name { Want::Colon } else { Want::Next };
        } else if want == Want::Name {
            out.push((one(i), true, "editor.json.name"));
            return out;
        } else if matches!(ch, b'{' | b'[') {
            open.push(ch);
            want = if ch == b'{' { Want::Name } else { Want::Value };
            i += 1;
        } else {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || matches!(b[i], b'+' | b'-' | b'.' | b'_')) {
                i += 1;
            }
            let word = &text[start..i];
            let number = word.starts_with(|c: char| c == '-' || c.is_ascii_digit()) && serde_json::from_str::<serde_json::Number>(word).is_ok();
            if !number && !matches!(word, "true" | "false" | "null") {
                out.push((if word.is_empty() { one(start) } else { start..i }, true, "editor.json.value"));
                return out;
            }
            want = Want::Next;
        }
        comma = None;
    }
}
