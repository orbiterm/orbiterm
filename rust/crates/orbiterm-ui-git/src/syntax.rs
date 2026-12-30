//! What the editor asks of a buffer's language: its colours and folds, kept up line by line as it is typed in, its indentation,
//! and VS Code's keys that work on whole lines.

use crate::highlight::{self, Kind, LONG, Lang, Run, State, better, lex_line};
use crate::languages::BRACKETS;
use gpui::*;
use gpui_base::input::{EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, Rope, RopeExt, TabSize};
use orbiterm_ui::code::{Bracket, Brackets};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// A line's colours, and its brackets that are code.
#[derive(Default)]
pub struct Line {
    pub runs: Vec<(Range<usize>, HighlightStyle)>,
    brackets: Vec<Bracket>,
    /// Where the line is a comment (true) or a string: what is typed there brings no list of words (`quickSuggestions`).
    quiet: Vec<(Range<usize>, bool)>,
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

/// Where a line is a comment (true) or a string, with what is written in it by a backslash or a percent sign.
fn quiet(line: &str, runs: &[Run]) -> Vec<(Range<usize>, bool)> {
    let mut out: Vec<(Range<usize>, bool)> = vec![];
    for (r, kind) in runs {
        let in_string = || line[r.clone()].starts_with(['\\', '%']) && !line[r.clone()].ends_with('(') && out.last().is_some_and(|(before, comment)| before.end == r.start && !comment);
        match kind {
            Kind::Comment => out.push((r.clone(), true)),
            Kind::String => out.push((r.clone(), false)),
            Kind::Keyword if in_string() => out.push((r.clone(), false)),
            _ => {}
        }
    }
    out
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
    /// How far a step goes in, and what it is made of.
    pub indent: TabSize,
    read: RefCell<Read>,
    /// What was found in the long lines (`LENGTHY`), each with the state it starts in: a picture of the page asks for the same ones again.
    lengthy: RefCell<HashMap<usize, (State, Vec<Run>, State)>>,
}

/// A line that takes long enough to read that it is worth keeping.
const LENGTHY: usize = 1000;

impl Syntax {
    pub fn new(lang: Option<&'static Lang>) -> Syntax {
        Syntax { lang, text: Rope::new(), indent: TabSize { tab_size: 4, hard_tabs: false }, read: RefCell::default(), lengthy: RefCell::default() }
    }

    pub fn set_text(&mut self, text: &Rope, edit: Option<InputEdit>) {
        self.text = text.clone();
        self.lengthy.get_mut().clear();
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
            let (line, next) = self.lex(i, &self.text.slice_line(i).to_string(), read.starts[i]);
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

    /// What a line is made of, and what the next one starts in.
    fn runs(&self, row: usize, line: &str, state: State) -> (Vec<Run>, State) {
        let Some(lang) = self.lang else { return (vec![], State::Code) };
        if line.len() < LENGTHY {
            return lex_line(line, lang, state);
        }
        let mut kept = self.lengthy.borrow_mut();
        if let Some((_, runs, next)) = kept.get(&row).filter(|k| k.0 == state) {
            return (runs.clone(), *next);
        }
        let (runs, next) = lex_line(line, lang, state);
        // Of a file full of them only the last ones.
        if kept.len() > 100 {
            kept.clear();
        }
        kept.insert(row, (state, runs.clone(), next));
        (runs, next)
    }

    /// The same with its colours and brackets.
    fn lex(&self, row: usize, line: &str, state: State) -> (Line, State) {
        if line.len() > LONG {
            return (Line::default(), state);
        }
        let (runs, next) = self.runs(row, line, state);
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
        let quiet = quiet(line, &runs);
        let styled = |kind| tag.filter(|_| kind == Kind::Comment).unwrap_or(highlight::style(kind));
        (Line { runs: runs.into_iter().map(|(r, kind)| (r, styled(kind))).collect(), brackets, quiet }, next)
    }

    pub fn line(&self, row: usize) -> (String, Line) {
        self.reach(row);
        let line = self.text.slice_line(row).to_string();
        let start = self.read.borrow().starts[row];
        let out = self.lex(row, &line, start).0;
        (line, out)
    }

    /// A line's runs with its brackets in their colours.
    pub fn colored(&self, row: usize) -> (String, Vec<(Range<usize>, HighlightStyle)>) {
        let (text, mut line) = self.line(row);
        line.brackets = self.brackets(row).on;
        (text, line.colored(self.lang.is_none()))
    }

    /// Whether what stands before a place of the text is a comment (true) or a string; none: it is code.
    pub fn quiet_at(&self, at: usize) -> Option<bool> {
        let row = self.text.offset_to_point(at.min(self.text.len())).row;
        let col = at - self.text.line_start_offset(row);
        self.line(row).1.quiet.iter().find(|(r, _)| r.start < col && col <= r.end).map(|q| q.1)
    }

    pub fn brackets(&self, row: usize) -> Brackets {
        self.join(row);
        let read = self.read.borrow();
        Brackets { depth: read.depths.get(row).copied().unwrap_or(0), on: read.brackets.get(row).cloned().unwrap_or_default() }
    }

    /// Whether a closing bracket behind this place has no partner (as far down as is read).
    pub fn alone_after(&self, at: usize, closes: u8) -> bool {
        let row = self.text.offset_to_point(at).row;
        let col = at - self.text.line_start_offset(row);
        self.join(row);
        let read = self.read.borrow();
        read.brackets.iter().enumerate().skip(row).any(|(r, line)| line.iter().any(|b| b.byte() == closes && b.alone() && (r > row || b.at >= col)))
    }

    /// The line of the bracket that one closing at the start of a line's text would belong to, not further up than so many lines.
    pub fn opener(&self, row: usize, closes: u8, far: usize) -> Option<usize> {
        self.reach(row);
        let read = self.read.borrow();
        let opens = if closes == b')' { b'(' } else { closes - 2 };
        let mut inside = 0;
        for above in (row.saturating_sub(far)..row).rev() {
            for b in read.brackets.get(above)?.iter().rev() {
                match b.byte() {
                    byte if byte == closes => inside += 1,
                    byte if byte == opens && inside == 0 => return Some(above),
                    byte if byte == opens => inside -= 1,
                    _ => {}
                }
            }
        }
        None
    }

    /// The lines whose blocks a line is in, from the outside in.
    pub fn above(&self, row: usize) -> Vec<usize> {
        ancestors(&self.text, row, self.indent.tab_size).into_iter().map(|a| a.0).collect()
    }

    /// Whether a line is no longer in the block that another one before it starts.
    pub fn ends(&self, block: usize, line: usize) -> bool {
        let depth = |row| indent_of(self.text.slice_line(row).chars(), self.indent.tab_size);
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
        folds(text, 0, vec![], usize::MAX, self.0.borrow().indent.tab_size)
    }

    /// The blocks around the changed lines, and those that start on them: the editor dropped them all.
    fn fold_ranges_for_edit(&self, range: Range<usize>, text: &Rope) -> Vec<FoldRange> {
        let first = text.offset_to_point(range.start).row;
        let last = text.offset_to_point(range.end.min(text.len())).row;
        let tab = self.0.borrow().indent.tab_size;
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
