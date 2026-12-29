//! What the editor asks of a buffer's language: its colours and folds, kept up line by line as it is typed in, its indentation,
//! the problems of a JSON file, and VS Code's keys that work on whole lines.

use crate::highlight::{self, Lang, State, better, lex_line};
use gpui::*;
use gpui_base::input::{EditorState, FoldRange, HighlightStyleResolver, InputEdit, InputHighlighter, Rope, RopeExt, TabSize};
use orbiterm_ui::c;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// A line longer than this has no colours (VS Code's `editor.maxTokenizationLineLength`).
const LONG: usize = 20_000;

/// A line's colours, and its brackets that are code: where each is and how deep.
#[derive(Default)]
pub struct Line {
    pub runs: Vec<(Range<usize>, HighlightStyle)>,
    brackets: Vec<(usize, u32)>,
    /// Where the line is a comment or a string: what is typed there brings no list of words (`quickSuggestions`).
    quiet: Vec<Range<usize>>,
}

/// The colours of one buffer. What each line starts in (a comment, a string; how deep in brackets) is worked out only as far
/// down as something is drawn, and again from a line that was changed until it comes out as it was.
pub struct Syntax {
    lang: Option<&'static Lang>,
    text: Rope,
    starts: RefCell<Vec<(State, u32)>>,
}

impl Syntax {
    pub fn new(lang: Option<&'static Lang>) -> Syntax {
        Syntax { lang, text: Rope::new(), starts: RefCell::new(vec![(State::Code, 0)]) }
    }

    pub fn set_text(&mut self, text: &Rope, edit: Option<InputEdit>) {
        self.text = text.clone();
        let starts = self.starts.get_mut();
        let Some(e) = edit else { return starts.truncate(1) };
        let (old, new) = (e.old_end_position.row + 1, e.new_end_position.row + 1);
        let tail = if starts.len() > old { starts.split_off(old) } else { vec![] };
        starts.truncate(e.start_position.row + 1);
        if let Some(first) = tail.first() {
            self.reach(new);
            let starts = self.starts.get_mut();
            if starts.last() == Some(first) {
                starts.pop();
                starts.extend(tail);
            }
        }
    }

    /// Works out the starts down to this line's.
    fn reach(&self, row: usize) {
        let mut starts = self.starts.borrow_mut();
        while starts.len() <= row {
            let i = starts.len() - 1;
            let next = self.lex(&self.text.slice_line(i).to_string(), starts[i]).1;
            starts.push(next);
        }
    }

    /// A line's runs, and what the next one starts in.
    fn lex(&self, line: &str, (state, mut depth): (State, u32)) -> (Line, (State, u32)) {
        if line.len() > LONG {
            return (Line::default(), (state, depth));
        }
        let (runs, next) = self.lang.map_or((vec![], State::Code), |l| lex_line(line, l, state));
        let tag = better(line, &runs);
        let mut out = Line::default();
        let brackets = self.lang.is_none_or(Lang::brackets);
        let mut gap = |text: Range<usize>, out: &mut Line| {
            for (i, b) in line.as_bytes()[text.clone()].iter().enumerate().filter(|_| brackets) {
                let level = match b {
                    b'(' | b'[' | b'{' => {
                        depth += 1;
                        depth - 1
                    }
                    b')' | b']' | b'}' => {
                        depth = depth.saturating_sub(1);
                        depth
                    }
                    _ => continue,
                };
                let color = c(["a12", "a2", "a3", "a9", "a13", "a14"][level as usize % 6]);
                out.runs.push((text.start + i..text.start + i + 1, HighlightStyle { color: Some(color), ..Default::default() }));
                out.brackets.push((text.start + i, level));
            }
        };
        let mut at = 0;
        for (r, kind) in runs {
            gap(at..r.start, &mut out);
            at = r.end;
            if matches!(kind, highlight::Kind::Comment | highlight::Kind::String) {
                out.quiet.push(r.clone());
            }
            let style = if kind == highlight::Kind::Comment { tag.unwrap_or(highlight::style(kind)) } else { highlight::style(kind) };
            out.runs.push((r, style));
        }
        gap(at..line.len(), &mut out);
        (out, (next, depth))
    }

    pub fn line(&self, row: usize) -> (String, Line) {
        self.reach(row);
        let line = self.text.slice_line(row).to_string();
        let start = self.starts.borrow()[row];
        let out = self.lex(&line, start).0;
        (line, out)
    }

    /// Whether a place of the text is in a comment or a string.
    pub fn quiet(&self, at: usize) -> bool {
        let row = self.text.offset_to_point(at.min(self.text.len())).row;
        let col = at - self.text.line_start_offset(row);
        self.line(row).1.quiet.iter().any(|r| r.start < col && col <= r.end)
    }

    /// The bracket at (or right before) a place in the text and the one it belongs to, when that is not far away.
    pub fn pair(&self, at: usize) -> Option<(usize, usize)> {
        let row = self.text.offset_to_point(at).row;
        let from = self.text.line_start_offset(row);
        let (text, line) = self.line(row);
        let col = at - from;
        let (here, (byte, level)) = [Some(col), col.checked_sub(1)].into_iter().flatten().find_map(|c| line.brackets.iter().enumerate().find(|(_, b)| b.0 == c)).map(|(i, b)| (i, *b))?;
        let ch = text.as_bytes()[byte];
        if matches!(ch, b'(' | b'[' | b'{') {
            if let Some((b, _)) = line.brackets[here + 1..].iter().find(|b| b.1 == level) {
                return Some((from + byte, from + b));
            }
            (row + 1..self.text.lines_len().min(row + FAR)).find_map(|r| {
                let b = self.line(r).1.brackets.iter().find(|b| b.1 == level)?.0;
                Some((from + byte, self.text.line_start_offset(r) + b))
            })
        } else {
            if let Some((b, _)) = line.brackets[..here].iter().rev().find(|b| b.1 == level) {
                return Some((from + byte, from + b));
            }
            (row.saturating_sub(FAR)..row).rev().find_map(|r| {
                let b = self.line(r).1.brackets.iter().rev().find(|b| b.1 == level)?.0;
                Some((from + byte, self.text.line_start_offset(r) + b))
            })
        }
    }

    /// The lines whose blocks a line is in, from the outside in.
    pub fn above(&self, row: usize) -> Vec<usize> {
        ancestors(&self.text, row).into_iter().map(|a| a.0).collect()
    }
}

/// How many lines are looked through for a bracket's partner.
const FAR: usize = 1500;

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
            for (r, style) in me.line(row).1.runs {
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
        folds(text, 0, vec![], usize::MAX)
    }

    /// The blocks around the changed lines, and those that start on them: the editor dropped them all.
    fn fold_ranges_for_edit(&self, range: Range<usize>, text: &Rope) -> Vec<FoldRange> {
        let first = text.offset_to_point(range.start).row;
        let last = text.offset_to_point(range.end.min(text.len())).row;
        folds(text, first, ancestors(text, first), last)
    }
}

/// The blocks (by indentation) that start on the lines `from..=to`, and those that are open there already. A fold's last line
/// stays in view.
fn folds(text: &Rope, from: usize, open: Vec<(usize, usize)>, to: usize) -> Vec<FoldRange> {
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
                (b'\t', Some(n)) => depth = Some(n + 4 - n % 4),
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
fn ancestors(text: &Rope, row: usize) -> Vec<(usize, usize)> {
    let mut out = vec![];
    let mut depth = (row..text.lines_len()).take(200).find_map(|r| indent_of(text.slice_line(r).chars())).unwrap_or(0);
    for r in (0..row).rev() {
        if depth == 0 {
            break;
        }
        if let Some(d) = indent_of(text.slice_line(r).chars()).filter(|d| *d < depth) {
            out.push((r, d));
            depth = d;
        }
    }
    out.reverse();
    out
}

/// How far in a line's text starts, in columns; None for a blank line.
fn indent_of(chars: impl Iterator<Item = char>) -> Option<usize> {
    let mut n = 0;
    for ch in chars {
        match ch {
            ' ' => n += 1,
            '\t' => n += 4 - n % 4,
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
        if indent_of(line.chars()).is_none() {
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineOp {
    Comment,
    Up,
    Down,
    Delete,
    /// An empty line below, with the cursor in it.
    Below,
}

/// One of VS Code's keys that change whole lines: what to replace with what, and the selection after it.
pub fn line_op(text: &Rope, sel: Range<usize>, op: LineOp, lang: Option<&'static Lang>) -> Option<(Range<usize>, String, Range<usize>)> {
    let first = text.offset_to_point(sel.start).row;
    let mut last = text.offset_to_point(sel.end).row;
    if last > first && text.line_start_offset(last) == sel.end {
        last -= 1;
    }
    let (from, to) = (text.line_start_offset(first), text.line_end_offset(last));
    let rows = text.lines_len();
    let part = |a: usize, b: usize| text.slice(a..b).to_string();
    match op {
        LineOp::Comment => {
            let mark = lang?.line.first()?;
            let old = part(from, to);
            let lines: Vec<&str> = old.split('\n').collect();
            let filled = || lines.iter().filter(|l| !l.trim().is_empty());
            let on = filled().all(|l| l.trim_start().starts_with(mark)) && filled().next().is_some();
            let lead = filled().map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
            let (mut before, mut after) = (0isize, 0isize);
            let new: Vec<String> = lines
                .iter()
                .enumerate()
                .map(|(i, l)| {
                    if l.trim().is_empty() {
                        return l.to_string();
                    }
                    let new = if on {
                        let at = l.len() - l.trim_start().len();
                        let rest = &l[at + mark.len()..];
                        format!("{}{}", &l[..at], rest.strip_prefix(' ').unwrap_or(rest))
                    } else {
                        format!("{}{mark} {}", &l[..lead], &l[lead..])
                    };
                    let by = new.len() as isize - l.len() as isize;
                    if i == 0 {
                        before = by;
                    }
                    after += by;
                    new
                })
                .collect();
            let start = (sel.start as isize + before).max(from as isize) as usize;
            let end = (sel.end as isize + after).max(start as isize) as usize;
            Some((from..to, new.join("\n"), start..end))
        }
        LineOp::Up if first > 0 => {
            let above = text.line_start_offset(first - 1);
            let by = from - above;
            Some((above..to, format!("{}\n{}", part(from, to), part(above, from - 1)), sel.start - by..sel.end - by))
        }
        LineOp::Down if last + 1 < rows => {
            let end = text.line_end_offset(last + 1);
            let below = part(text.line_start_offset(last + 1), end);
            let by = below.len() + 1;
            Some((from..end, format!("{below}\n{}", part(from, to)), sel.start + by..sel.end + by))
        }
        LineOp::Delete => {
            let whole = if last + 1 < rows { from..text.line_start_offset(last + 1) } else { from.saturating_sub(1)..to };
            let at = whole.start;
            Some((whole, String::new(), at..at))
        }
        LineOp::Below => {
            let lead: String = text.slice_line(last).chars().take_while(|c| matches!(c, ' ' | '\t')).collect();
            let at = to + 1 + lead.len();
            Some((to..to, format!("\n{lead}"), at..at))
        }
        _ => None,
    }
}
