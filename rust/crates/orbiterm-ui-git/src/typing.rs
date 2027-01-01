//! What typing does by itself, as Monaco does it with VS Code's configuration of the language: a bracket or a quote is closed, a
//! closing one is typed over or goes back to its block's depth, a selection is put between two, and a new line begins where it should.

mod shift;

use crate::highlight::Lang;
use crate::languages::{Family, typed_as};
use crate::syntax::Syntax;
use gpui_base::input::{Rope, RopeExt, TabSize, Typed, TypedEdit, TypingOf};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// Where a pair isn't closed by itself.
const NO: u8 = 0;
const STRING: u8 = 1;
const COMMENT: u8 = 2;
const BOTH: u8 = STRING | COMMENT;

/// Its opening and its closing half, and where it isn't closed.
type Pair = (&'static str, &'static str, u8);

/// Before one of these or the line's end a quote is closed, a bracket before one of the others, too.
const CLOSE_BEFORE: &str = ";:.,=}])> \t";
const CLOSE_BRACKET_BEFORE: &str = "'\"`";
/// How far up a closing bracket looks for its block.
const FAR: usize = 500;

/// What a language's configuration says.
struct Rules {
    id: &'static str,
    closes: Vec<Pair>,
    around: Vec<(&'static str, &'static str)>,
    brackets: &'static [(&'static str, &'static str)],
}

fn half(open: char) -> (&'static str, &'static str) {
    match open {
        '{' => ("{", "}"),
        '[' => ("[", "]"),
        '(' => ("(", ")"),
        '<' => ("<", ">"),
        '\'' => ("'", "'"),
        '`' => ("`", "`"),
        _ => ("\"", "\""),
    }
}

impl Rules {
    fn of(lang: Option<&Lang>) -> Rules {
        let id = lang.map_or("", |l| l.id);
        // The pairs with where they aren't closed, and what goes around a selection if that isn't the same.
        let (closes, around): (&[(&str, u8)], Option<&str>) = match id {
            "" => (&[("{[(", NO)], Some("{[(<\"'`")),
            "json" => (&[("{[(\"", STRING)], None),
            "javascript" | "typescript" | "prisma" => (&[("{[(", NO), ("\"", STRING), ("'`", BOTH)], None),
            "dart" => (&[("{[(", NO), ("\"", STRING), ("'`", BOTH)], Some("{[(<'\"`")),
            "php" => (&[("{[(\"", STRING), ("'", BOTH)], None),
            "css" | "scss" => (&[("{[(\"'", BOTH)], None),
            "vb" => (&[("{[(\"<", BOTH)], None),
            "csharp" => (&[("{[(", NO), ("'\"", BOTH)], Some("{[(<'\"")),
            "go" => (&[("{[(", NO), ("`\"", STRING), ("'", BOTH)], None),
            "python" | "powershell" => (&[("{[(", NO), ("\"", STRING), ("'", BOTH)], None),
            "rust" => (&[("{[(", NO), ("\"", STRING)], Some("{[(\"'")),
            "markdown" => (&[("{[(", NO), ("<", STRING)], Some("([`")),
            "xml" => (&[("<'\"", NO)], None),
            "html" => (&[("{[(\"'", NO)], Some("\"'{[(<")),
            "java" | "groovy" => (&[("{[(\"'", NO)], Some("{[(\"'<")),
            "batch" => (&[("{[(\"", NO)], Some("[(\"")),
            "clojure" | "r" => (&[("{[(\"", NO)], None),
            "perl" | "shell" | "makefile" | "env" | "ignore" | "swift" => (&[("{[(\"'`", NO)], None),
            "c" | "cpp" | "hlsl" => (&[("{[(", NO), ("'", BOTH), ("\"", STRING)], None),
            "fsharp" => (&[("{[(\"", NO)], Some("{[(\"'")),
            _ => (&[("{[(\"'", NO)], None),
        };
        let mut pairs: Vec<Pair> = closes.iter().flat_map(|(all, not)| all.chars().map(|open| (half(open).0, half(open).1, *not))).collect();
        let around = around.map_or_else(|| pairs.iter().map(|p| (p.0, p.1)).collect(), |all| all.chars().map(half).collect());
        if matches!(id, "javascript" | "typescript" | "prisma" | "dart") {
            pairs.push(("/**", " */", STRING));
        }
        let brackets: &[_] = match id {
            "xml" => &[("<", ">")],
            _ if lang.is_some_and(|l| l.family == Family::Markup) => &[("<!--", "-->"), ("<", ">"), ("{", "}"), ("(", ")")],
            "json" => &[("{", "}"), ("[", "]")],
            _ => &[("{", "}"), ("[", "]"), ("(", ")")],
        };
        Rules { id, closes: pairs, around, brackets }
    }
}

/// What comes of it at one cursor.
struct Edit {
    range: Range<usize>,
    text: String,
    /// What is selected afterwards, in the new text.
    select: Range<usize>,
    /// The new text holds the closing half of a pair, too, right behind the cursor: how long the opening half before it is, and this one.
    closed: Option<(usize, usize)>,
}

impl Edit {
    /// With the cursor behind the new text.
    fn new(range: Range<usize>, text: &str) -> Edit {
        Edit { range, text: text.to_owned(), select: text.len()..text.len(), closed: None }
    }
}

fn together(edits: Vec<Edit>) -> TypedEdit {
    let (mut all, mut moved) = (TypedEdit::default(), 0);
    for e in edits {
        let at = e.range.start.saturating_add_signed(moved);
        let cursor = at + e.select.end;
        moved += e.text.len() as isize - e.range.len() as isize;
        all.select.push(at + e.select.start..cursor);
        all.closed.extend(e.closed.map(|(open, close)| (cursor - open..cursor, cursor..cursor + close)));
        all.edits.push((e.range, e.text));
    }
    all
}

/// A text with its language, at the moment something is typed.
struct Page<'a> {
    text: &'a Rope,
    syntax: &'a Syntax,
    rules: &'a Rules,
}

pub fn typing(syntax: Rc<RefCell<Syntax>>, name: &str) -> TypingOf {
    let rules = Rules::of(typed_as(name));
    // The blank lines the last Enter made, and how long the text was then: another one leaves no blanks in them.
    let made = RefCell::new((0, vec![]));
    Rc::new(move |text, places, closed, what| {
        let syntax = syntax.try_borrow().ok()?;
        let page = Page { text, syntax: &syntax, rules: &rules };
        match what {
            Typed::Backspace => page.backspace(places, closed).map(together),
            Typed::NewLine => Some(together(page.new_lines(places, &mut made.borrow_mut()))),
            Typed::Text(typed) => page.over(places, closed, typed).or_else(|| page.close(places, typed)).or_else(|| page.surround(places, typed)).or_else(|| page.back_to_block(places, typed)).map(together),
            Typed::Tab => Some(page.tab_key(places)),
            Typed::Indent => Some(page.shift(places, true)),
            Typed::Outdent => Some(page.shift(places, false)),
        }
    })
}

impl Page<'_> {
    /// What stands before a place in its line, and behind it.
    fn sides(&self, at: &Range<usize>) -> (String, String) {
        let (first, last) = (self.text.offset_to_point(at.start).row, self.text.offset_to_point(at.end).row);
        (self.text.slice(self.text.line_start_offset(first)..at.start).to_string(), self.text.slice(at.end..self.text.line_end_offset(last)).to_string())
    }

    /// A closing half that nobody typed is typed over.
    fn over(&self, places: &[Range<usize>], closed: &[(Range<usize>, Range<usize>)], typed: &str) -> Option<Vec<Edit>> {
        if !self.rules.closes.iter().any(|p| p.1 == typed) {
            return None;
        }
        let on = |at: &Range<usize>| {
            let next = self.text.chars_at(at.end).next();
            at.is_empty() && next.is_some_and(|c| typed.starts_with(c)) && closed.iter().any(|(_, close)| close.contains(&at.start)) && !(quote(typed) && self.sides(at).0.ends_with('\\'))
        };
        places.iter().all(on).then(|| places.iter().map(|at| Edit::new(at.start..at.end + typed.len(), typed)).collect())
    }

    /// The closing half comes with the opening one.
    fn close(&self, places: &[Range<usize>], typed: &str) -> Option<Vec<Edit>> {
        let sides: Vec<_> = places.iter().map(|at| at.is_empty().then(|| self.sides(at))).collect::<Option<_>>()?;
        let opens = |open: &str| open.strip_suffix(typed).is_some_and(|rest| sides.iter().all(|(before, _)| before.ends_with(rest)));
        let (open, close, not) = *self.rules.closes.iter().filter(|p| opens(p.0)).max_by_key(|p| p.0.len())?;
        let bracket = !quote(typed);
        let fits = |(at, (before, after)): (&Range<usize>, &(String, String))| {
            let last = before.chars().next_back();
            let closing = self.rules.closes.iter().any(|p| after.starts_with(p.1)) && !self.rules.closes.iter().any(|p| after.starts_with(p.0));
            let word = matches!(typed, "\"" | "'") && last.is_some_and(|c| !c.is_whitespace() && !"`~!@#$%^&*()-=+[{]}\\|;:'\",.<>/?".contains(c));
            let room = after.chars().next().is_none_or(|c| CLOSE_BEFORE.contains(c) || bracket && CLOSE_BRACKET_BEFORE.contains(c));
            // One that stands alone further down is meant for this one.
            let wanted = || typed.len() == close.len() && self.syntax.alone_after(at.start, close.as_bytes()[0]);
            (room || closing) && !word && !(bracket && wanted()) && self.allows(at.start, not)
        };
        places.iter().zip(&sides).all(fits).then(|| {
            let edit = |at: &Range<usize>| Edit { select: typed.len()..typed.len(), closed: Some((open.len(), close.len())), ..Edit::new(at.clone(), &format!("{typed}{close}")) };
            places.iter().map(edit).collect()
        })
    }

    /// Whether what stands before a place isn't a string or a comment where a pair stays open.
    fn allows(&self, at: usize, not: u8) -> bool {
        not == NO || self.syntax.quiet_at(at).is_none_or(|comment| not & if comment { COMMENT } else { STRING } == 0)
    }

    /// The selections are put between the two halves, and stay selected.
    fn surround(&self, places: &[Range<usize>], typed: &str) -> Option<Vec<Edit>> {
        let (open, close) = *self.rules.around.iter().find(|p| p.0 == typed)?;
        let fits = |at: &Range<usize>| {
            let inside = self.text.slice(at.clone());
            inside.chars().any(|c| !matches!(c, ' ' | '\t' | '\n' | '\r')) && !(quote(typed) && at.len() == 1 && quote(&inside.to_string()))
        };
        places.iter().all(fits).then(|| {
            let edit = |at: &Range<usize>| Edit { select: open.len()..open.len() + at.len(), ..Edit::new(at.clone(), &format!("{open}{}{close}", self.text.slice(at.clone()))) };
            places.iter().map(edit).collect()
        })
    }

    /// The first bracket of a line that closes a block stands as deep as the line the block begins in.
    fn back_to_block(&self, places: &[Range<usize>], typed: &str) -> Option<Vec<Edit>> {
        let [at] = places else { return None };
        if !at.is_empty() || !self.rules.brackets.iter().any(|b| b.1 == typed) || self.syntax.quiet_at(at.start).is_some() {
            return None;
        }
        let before = self.sides(at).0;
        if !before.chars().all(char::is_whitespace) {
            return None;
        }
        let row = self.text.offset_to_point(at.start).row;
        let opens = self.syntax.opener(row, typed.as_bytes()[0], FAR)?;
        let depth = self.columns(&indent(&self.text.slice_line(opens).to_string()));
        Some(vec![Edit::new(at.start - before.len()..at.end, &format!("{}{typed}", self.blanks(depth)))])
    }

    fn new_lines(&self, places: &[Range<usize>], made: &mut (usize, Vec<usize>)) -> Vec<Edit> {
        let own = if made.0 == self.text.len() { std::mem::take(&mut made.1) } else { vec![] };
        let (mut moved, mut starts) = (0, vec![]);
        let edits = places.iter().map(|at| {
            let mut edit = self.new_line(at);
            let start = self.text.line_start_offset(self.text.offset_to_point(at.start).row);
            if own.contains(&start) && self.sides(at).0.trim().is_empty() && self.sides(at).1.is_empty() {
                edit.range.start = start;
            }
            if edit.text.trim().is_empty() && self.sides(at).1.is_empty() {
                starts.push((edit.range.start + 1).saturating_add_signed(moved));
            }
            moved += edit.text.len() as isize - edit.range.len() as isize;
            edit
        });
        let edits = edits.collect();
        *made = (self.text.len().saturating_add_signed(moved), starts);
        edits
    }

    fn new_line(&self, at: &Range<usize>) -> Edit {
        let (before, after) = self.sides(at);
        let mut depth = self.columns(&indent(&before));
        let (text, rest) = match self.rule(&before, &after) {
            None => (String::new(), None),
            Some(Begin::With(text)) => (text.to_owned(), None),
            Some(Begin::Back(columns)) => {
                depth = depth.saturating_sub(columns);
                (String::new(), None)
            }
            Some(Begin::Deeper) => {
                depth = self.deeper(depth);
                (String::new(), None)
            }
            Some(Begin::Between(text)) => {
                let rest = format!("\n{}", self.blanks(depth));
                if text.is_empty() {
                    depth = self.deeper(depth);
                }
                (text.to_owned(), Some(rest))
            }
        };
        // What the text begins with belongs to the depth.
        let own = text.len() - text.trim_start().len();
        let first = format!("\n{}{}", self.blanks(depth + own), text.trim_start());
        let end = first.len();
        Edit { select: end..end, ..Edit::new(at.clone(), &(first + rest.as_deref().unwrap_or_default())) }
    }

    /// What the language says about a new line between these two.
    fn rule(&self, before: &str, after: &str) -> Option<Begin> {
        begin(self.rules.id, before, after).or_else(|| {
            let opens = |b: &&(&str, &str)| before.trim_end().ends_with(b.0);
            let split = self.rules.brackets.iter().any(|b| opens(&b) && after.trim_start().starts_with(b.1));
            (split || self.rules.brackets.iter().any(|b| opens(&b))).then_some(if split { Begin::Between("") } else { Begin::Deeper })
        })
    }

    /// Both halves of a pair that nobody closed go together, and blanks before a line's text by whole steps.
    fn backspace(&self, places: &[Range<usize>], closed: &[(Range<usize>, Range<usize>)]) -> Option<Vec<Edit>> {
        let gone = |ranges: Vec<Range<usize>>| Some(ranges.into_iter().map(|r| Edit::new(r, "")).collect());
        let pair = |at: &Range<usize>| closed.iter().find(|(open, close)| at.is_empty() && open.len() == 1 && open.end == at.start && close.start == at.end).map(|(open, close)| open.start..close.end);
        if let Some(pairs) = places.iter().map(pair).collect::<Option<Vec<_>>>() {
            return gone(pairs);
        }
        let step = |at: &Range<usize>| {
            let before = self.sides(at).0;
            (at.is_empty() && before.len() > 1 && before.chars().all(|c| c == ' ' || c == '\t')).then(|| {
                let to = (self.columns(&before) - 1) / self.step() * self.step();
                let keep = before.char_indices().map(|(i, _)| i).find(|i| self.columns(&before[..*i]) >= to).unwrap_or(before.len() - 1);
                at.start - before.len() + keep..at.end
            })
        };
        let steps: Vec<_> = places.iter().map(step).collect();
        if steps.iter().all(Option::is_none) {
            return None;
        }
        let one = |at: &Range<usize>| if at.is_empty() { at.start - self.text.chars_at(at.start).reversed().next().map_or(0, char::len_utf8)..at.end } else { at.clone() };
        gone(steps.into_iter().zip(places).map(|(step, at)| step.unwrap_or_else(|| one(at))).collect())
    }

    fn tabs(&self) -> TabSize {
        self.syntax.indent
    }

    fn step(&self) -> usize {
        self.tabs().tab_size.max(1)
    }

    fn deeper(&self, depth: usize) -> usize {
        depth - depth % self.step() + self.step()
    }

    /// How far a line's beginning reaches.
    fn columns(&self, blanks: &str) -> usize {
        let wide = |c| matches!(c, '\u{2E80}'..='\u{D7AF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF01}'..='\u{FF5E}' | '\u{1F000}'..='\u{1FAFF}');
        blanks.chars().fold(0, |at, c| if c == '\t' { self.deeper(at) } else { at + 1 + usize::from(wide(c)) })
    }

    fn blanks(&self, columns: usize) -> String {
        let size = self.step();
        if self.tabs().hard_tabs { "\t".repeat(columns / size) + &" ".repeat(columns % size) } else { " ".repeat(columns) }
    }
}

fn quote(s: &str) -> bool {
    matches!(s, "\"" | "'" | "`")
}

fn indent(line: &str) -> String {
    line.chars().take_while(|c| matches!(c, ' ' | '\t')).collect()
}

/// How a new line begins.
enum Begin {
    /// As deep as the one before it, with this.
    With(&'static str),
    /// Less deep by some columns.
    Back(usize),
    Deeper,
    /// With this, or a step deeper; what stood behind the cursor goes to a line of its own.
    Between(&'static str),
}

const PYTHON: &[&str] = &["def", "class", "for", "if", "elif", "else", "while", "try", "with", "finally", "except", "async", "match", "case"];
/// Tags without an end.
const ALONE: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "keygen", "link", "menuitem", "meta", "param", "source", "track", "wbr"];

/// The language's own rules for a new line (`onEnterRules`).
fn begin(id: &str, before: &str, after: &str) -> Option<Begin> {
    let said = before.trim_start();
    match id {
        "javascript" | "typescript" | "prisma" => {
            if said.strip_prefix("/**").is_some_and(|rest| !rest.starts_with('/') && !rest.contains("*/")) {
                return Some(if after.trim() == "*/" { Begin::Between(" * ") } else { Begin::With(" * ") });
            }
            // A line of such a comment stands one blank further in than the code.
            let lead = before[..before.len() - said.len()].strip_suffix(' ')?;
            if !lead.replace("  ", "").chars().all(|c| c == '\t') {
                None
            } else if said.trim_end() == "*/" {
                Some(Begin::Back(1))
            } else {
                (said == "*" || said.starts_with("* ") && !said.contains("*/")).then_some(Begin::With("* "))
            }
        }
        "yaml" => before.trim_end().ends_with(':').then_some(Begin::Deeper),
        "python" => (PYTHON.iter().any(|w| said.starts_with(w)) && said.trim_end().ends_with(':')).then_some(Begin::Deeper),
        "html" | "xml" => {
            let tag = &before[before.rfind('<')? + 1..];
            let named = |s: &str| s.starts_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | ':'));
            let closes = tag.find(['/', '>']).is_some_and(|i| tag[i..].starts_with('>'));
            if !named(tag) || !closes || id == "html" && ALONE.iter().any(|a| tag.to_lowercase().starts_with(a)) {
                return None;
            }
            let end = after.strip_prefix("</").and_then(|a| a.strip_suffix('>')).is_some_and(|name| named(name) && !name.trim_end().contains([' ', '<', '>', '/']));
            Some(if end { Begin::Between("") } else { Begin::Deeper })
        }
        _ => None,
    }
}
