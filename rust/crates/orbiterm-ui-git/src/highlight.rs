//! Syntax colours without a web view. The original runs VS Code's TextMate grammars (git-editor.js); this is a small lexer that
//! reads each language by its table (languages.rs) and gives words the colours those grammars give them, in the
//! terminals' colours (`ROLE`): keywords and operators a1, constants a12, strings a14, functions a13, types and parameters a3, tags a2, comments a8.

use gpui::*;
use orbiterm_ui::c;
use std::ops::Range;

use crate::languages::{Family, Params, lang};
pub use crate::languages::{Lang, by_name, label_of, language_of};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Keyword,
    Constant,
    String,
    Func,
    Type,
    Tag,
    Comment,
    /// An escape inside a regular expression (`\.`): bold, in the tags' colour.
    Escape,
    /// A line a patch takes away.
    Gone,
}

pub fn style(kind: Kind) -> HighlightStyle {
    let token = match kind {
        Kind::Keyword => "a1",
        Kind::Constant => "a12",
        Kind::String => "a14",
        Kind::Func => "a13",
        Kind::Type => "a3",
        Kind::Tag => "a2",
        Kind::Comment => "a8",
        Kind::Escape => "a2",
        Kind::Gone => "a9",
    };
    HighlightStyle { color: Some(c(token)), font_weight: (kind == Kind::Escape).then_some(FontWeight::BOLD), ..Default::default() }
}

/// A comment that starts with a tag of the user's Better Comments has its colour (git-editor.js `BETTER`).
pub fn better(line: &str, runs: &[Run]) -> Option<HighlightStyle> {
    let comment: String = runs.iter().filter(|(_, k)| *k == Kind::Comment).filter_map(|(r, _)| line.get(r.clone())).collect();
    let mut rest = comment.trim_start();
    rest = ["//", "#", "<!--", "--"].iter().find_map(|p| rest.strip_prefix(p)).unwrap_or_else(|| match rest.strip_prefix('/') {
        Some(r) if r.starts_with('*') => r.trim_start_matches('*'),
        _ => rest.strip_prefix('*').unwrap_or(rest),
    });
    let rest = rest.strip_prefix([' ', '\t']).unwrap_or(rest).to_lowercase();
    let (color, strike) = if rest.starts_with('!') {
        (0xff2d00, false)
    } else if rest.starts_with('?') {
        (0x3498db, false)
    } else if rest.starts_with("//") {
        (0x474747, true)
    } else if rest.starts_with("todo") {
        (0xff8c00, false)
    } else if rest.starts_with('*') {
        (0x98c379, false)
    } else {
        return None;
    };
    let strikethrough = strike.then(|| StrikethroughStyle { thickness: px(1.0), color: None });
    Some(HighlightStyle { color: Some(rgb(color).into()), strikethrough, ..Default::default() })
}

pub fn is_css(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| ["css", "scss", "less"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The colours a line of a style sheet names, and where: "#rgb", "#rrggbb", with or without an alpha, "rgb(…)", "rgba(…)".
pub fn swatches(line: &str) -> Vec<(usize, Hsla)> {
    let mut out = vec![];
    for (i, _) in line.match_indices('#') {
        let hex: String = line[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        if matches!(hex.len(), 3 | 4 | 6 | 8)
            && let Ok(color) = Rgba::try_from(format!("#{hex}").as_str())
        {
            out.push((i, color.into()));
        }
    }
    for (i, _) in line.match_indices("rgb") {
        let rest = line[i + 3..].trim_start_matches('a');
        let Some(inner) = rest.strip_prefix('(').and_then(|r| r.split_once(')')).map(|r| r.0) else { continue };
        let n: Vec<f32> = inner.split([',', ' ', '/']).filter_map(|p| p.trim().parse().ok()).collect();
        if let [r, g, b, more @ ..] = n.as_slice() {
            out.push((i, Rgba { r: r / 255.0, g: g / 255.0, b: b / 255.0, a: more.first().copied().unwrap_or(1.0) }.into()));
        }
    }
    out.sort_by_key(|(i, _)| *i);
    out
}

/// What a line starts in.
#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Code,
    /// Inside a block comment.
    Block,
    /// Inside a string that goes over the lines: the quote (a backtick, or the first of a triple quote).
    Multi(char, bool),
    /// Inside a tag of a page.
    Tag,
    /// Code of another language in a page or a Markdown file.
    Inner(Option<&'static Lang>),
}

/// One run of coloured text on a line: bytes of the line.
pub type Run = (Range<usize>, Kind);

/// The runs of every line, a line's state going on into the next.
pub fn lex(text: &str, lang: &'static Lang) -> Vec<Vec<Run>> {
    let mut out = Vec::new();
    let mut state = State::Code;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let (runs, next) = lex_line(line, lang, state);
        out.push(runs);
        state = next;
    }
    out
}

pub fn lex_line(line: &str, lang: &'static Lang, mut state: State) -> (Vec<Run>, State) {
    if let State::Inner(inner) = state {
        let fence = lang.family == Family::Markdown;
        let ends = if fence { line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") } else { line.contains("</script") || line.contains("</style") };
        if !ends {
            return (inner.map_or(vec![], |l| lex_line(line, l, State::Code).0), state);
        }
        if fence {
            return (vec![], State::Code);
        }
        state = State::Code;
    }
    match lang.family {
        Family::Markdown => markdown(line),
        Family::Diff => (diff(line), State::Code),
        _ => {
            let mut l = Lexer { line, lang, at: 0, runs: vec![], params: 0, command: true };
            l.go(&mut state);
            (l.runs, state)
        }
    }
}

fn diff(line: &str) -> Vec<Run> {
    let kind = if let Some(rest) = line.strip_prefix("@@") {
        let end = rest.find("@@").map_or(line.len(), |i| i + 4);
        return vec![(0..end, Kind::Func)];
    } else if line.starts_with('+') {
        Kind::Tag
    } else if line.starts_with('-') {
        Kind::Gone
    } else if line.starts_with("diff ") {
        Kind::Constant
    } else {
        return vec![];
    };
    vec![(0..line.len(), kind)]
}

fn markdown(line: &str) -> (Vec<Run>, State) {
    let t = line.trim_start();
    let at = line.len() - t.len();
    let whole = |kind| (vec![(at..line.len(), kind)], State::Code);
    if let Some(name) = t.strip_prefix("```").or_else(|| t.strip_prefix("~~~")).filter(|n| !n.contains('`')) {
        let name = name.trim().split([' ', '{', ',']).next().unwrap_or("");
        return (vec![], State::Inner(if name.is_empty() { None } else { by_name(name) }));
    }
    let level = t.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&level) && t[level..].starts_with(' ') {
        return whole(Kind::Constant);
    }
    if t.starts_with('>') {
        return whole(Kind::Tag);
    }
    if t.len() > 2 && ['-', '*', '_'].iter().any(|c| t.trim_end().chars().all(|x| x == *c)) {
        return whole(Kind::Constant);
    }
    let mut runs: Vec<Run> = vec![];
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
        runs.push((at..at + 1, Kind::Type));
    } else if digits > 0 && t[digits..].starts_with(". ") {
        runs.push((at..at + digits + 1, Kind::Type));
    }
    // `code` and [a link](…).
    let mut i = runs.last().map_or(at, |r| r.0.end);
    while let Some(p) = line[i..].find(['`', '[']) {
        let from = i + p;
        let (end, kind) = if line.as_bytes()[from] == b'`' {
            let ticks = line[from..].bytes().take_while(|b| *b == b'`').count();
            match line[from + ticks..].find(&"`".repeat(ticks)) {
                Some(e) => (from + ticks + e + ticks, Some(from..from + ticks + e + ticks)),
                None => (from + ticks, None),
            }
        } else {
            match line[from..].find("](") {
                Some(e) if !line[from + 1..from + e].contains(['[', '`']) => (from + e + 1, Some(from + 1..from + e)),
                _ => (from + 1, None),
            }
        };
        if let Some(r) = kind {
            let kind = if line.as_bytes()[from] == b'`' { Kind::Constant } else { Kind::String };
            runs.push((r, kind));
        }
        i = end;
    }
    (runs, State::Code)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Whether there is nothing on the line yet but words like "private readonly".
fn only_modifiers(before: &str) -> bool {
    before.split_whitespace().all(|w| ["private", "public", "protected", "readonly", "static", "declare", "abstract", "override"].contains(&w))
}

fn in_type(before: &str) -> bool {
    let first = before.trim_start().trim_start_matches("export ");
    first.starts_with("type ") || first.starts_with("interface ")
}

/// After these a function's name comes, and after those a type's.
const NAMES_FUNC: &[&str] = &["function", "func", "fn", "def", "fun", "sub"];
const NAMES_TYPE: &[&str] = &["class", "struct", "enum", "interface", "trait", "type", "protocol", "extension", "actor", "record", "union", "namespace", "module", "typealias", "model"];

struct Lexer<'a> {
    line: &'a str,
    lang: &'static Lang,
    at: usize,
    runs: Vec<Run>,
    /// Where the function's parameters end, while the lexer is in them.
    params: usize,
    /// Shell: the next word is a command.
    command: bool,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a str {
        &self.line[self.at..]
    }

    fn next(&self) -> char {
        self.rest().chars().next().unwrap_or(' ')
    }

    fn to(&mut self, end: usize, kind: Option<Kind>) {
        if let Some(k) = kind.filter(|_| end > self.at) {
            match self.runs.last_mut() {
                Some((r, last)) if *last == k && r.end == self.at => r.end = end,
                _ => self.runs.push((self.at..end, k)),
            }
        }
        self.at = end;
    }

    /// Where the bracket that opens at `from` closes on this line.
    fn closing(&self, from: usize) -> Option<usize> {
        let mut depth = 0;
        let mut quote = None;
        for (i, b) in self.line.bytes().enumerate().skip(from) {
            match (quote, b) {
                (Some(q), _) if q == b => quote = None,
                (Some(_), _) => {}
                (None, b'"' | b'\'' | b'`') => quote = Some(b),
                (None, b'(' | b'{' | b'[') => depth += 1,
                (None, b')' | b'}' | b']') => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(i);
                    }
                }
                _ => {}
            }
        }
        None
    }

    /// The code between two places, as a line of its own.
    fn inner(&mut self, end: usize) {
        let from = self.at;
        let (runs, _) = lex_line(&self.line[from..end], self.lang, State::Code);
        self.runs.extend(runs.into_iter().map(|(r, k)| (r.start + from..r.end + from, k)));
        self.at = end;
    }

    /// A string from inside it; whether it closed on this line. `code`: what in it is code again.
    fn string(&mut self, quote: char, triple: bool, code: Option<(&str, Kind)>) -> bool {
        let raw = matches!(self.lang.id, "sql" | "batch" | "powershell" | "vb" | "html" | "xml" | "yaml" | "ini") || (quote == '\'' && matches!(self.lang.family, Family::Shell)) || (quote == '`' && self.lang.id == "go");
        while self.at < self.line.len() {
            let ch = self.next();
            if let Some((open, kind)) = code.filter(|(open, _)| self.rest().starts_with(open))
                && let Some(end) = self.closing(self.at + open.len() - 1)
            {
                self.to(self.at + open.len(), Some(kind));
                self.inner(end);
                self.to(end + 1, Some(kind));
            } else if ch == '\\' && !raw {
                let more = self.rest()[1..].chars().next().map_or(0, char::len_utf8);
                self.to(self.at + 1 + more, Some(Kind::Keyword));
            } else if self.lang.family == Family::Shell && ch == '$' && quote == '"' {
                self.variable();
            } else if ch == quote && (!triple || self.rest().starts_with(&quote.to_string().repeat(3))) {
                self.to(self.at + if triple { 3 } else { 1 }, Some(Kind::String));
                return true;
            } else {
                self.to(self.at + ch.len_utf8(), Some(Kind::String));
            }
        }
        false
    }

    /// What in a string that opens here is code: `${…}`, `#{…}`, `\(…)`, `{…}`.
    fn code_in(&self, quote: char) -> Option<(&'static str, Kind)> {
        let before = &self.line[..self.at];
        match self.lang.id {
            "javascript" | "typescript" if quote == '`' => Some(("${", Kind::String)),
            "ruby" | "coffeescript" if quote == '"' => Some(("#{", Kind::Keyword)),
            "swift" => Some(("\\(", Kind::Keyword)),
            "kotlin" | "dart" | "groovy" => Some(("${", Kind::Constant)),
            "python" if before.ends_with(['f', 'F']) || before.ends_with("rf") || before.ends_with("fr") => Some(("{", Kind::Keyword)),
            "csharp" if before.ends_with('$') || before.ends_with("$@") => Some(("{", Kind::String)),
            _ => None,
        }
    }

    fn go(&mut self, state: &mut State) {
        let lang = self.lang;
        if lang.family == Family::Css {
            self.command = false;
        }
        while self.at < self.line.len() {
            match *state {
                State::Block => {
                    let end = lang.block.map_or("", |b| b.1);
                    match self.rest().find(end) {
                        Some(p) => {
                            self.to(self.at + p + end.len(), Some(Kind::Comment));
                            *state = State::Code;
                        }
                        None => self.to(self.line.len(), Some(Kind::Comment)),
                    }
                    continue;
                }
                State::Multi(q, triple) => {
                    // The quote's own kind of string: only a backtick has code in it here.
                    let code = (q == '`' && lang.id != "go").then_some(("${", Kind::String));
                    if self.string(q, triple, code) {
                        *state = State::Code;
                    }
                    continue;
                }
                State::Tag => {
                    self.tag(state);
                    continue;
                }
                _ => {}
            }
            let ch = self.next();
            if ch.is_whitespace() {
                self.to(self.at + ch.len_utf8(), None);
                continue;
            }
            if let Some(b) = lang.block.filter(|b| self.rest().starts_with(b.0)) {
                *state = State::Block;
                self.to(self.at + b.0.len(), Some(Kind::Comment));
                continue;
            }
            if lang.line.iter().any(|p| self.rest().starts_with(p)) && self.comment_here() {
                self.to(self.line.len(), Some(Kind::Comment));
                break;
            }
            match lang.family {
                Family::Markup => {
                    self.page(state);
                    continue;
                }
                Family::Css if !lang.quotes.contains(ch) => {
                    self.sheet();
                    continue;
                }
                Family::Shell if !lang.quotes.contains(ch) => {
                    self.shell();
                    continue;
                }
                Family::Yaml | Family::Pairs if self.pair() => continue,
                _ => {}
            }
            if lang.quotes.contains(ch) {
                self.quoted(ch, state);
            } else if ch.is_ascii_digit() || (ch == '.' && !self.line[..self.at].ends_with('.') && self.rest()[1..].starts_with(|c: char| c.is_ascii_digit())) {
                self.number();
            } else if is_word(ch) || (ch == '@' && matches!(lang.id, "batch" | "python" | "swift" | "java" | "kotlin" | "prisma")) {
                self.word();
            } else {
                self.sign(ch);
            }
        }
    }

    /// A "#" in the middle of a word isn't a comment.
    fn comment_here(&self) -> bool {
        let before = &self.line[..self.at];
        match self.lang.id {
            "batch" => before.trim().is_empty(),
            "ini" | "ignore" | "dockerfile" => before.trim().is_empty(),
            "latex" => !before.ends_with('\\'),
            "php" => !self.rest().starts_with("#["),
            _ => !self.rest().starts_with('#') || before.is_empty() || before.ends_with([' ', '\t', ';', '(', ')', '{', '}', ',']),
        }
    }

    fn quoted(&mut self, ch: char, state: &mut State) {
        let lang = self.lang;
        let from = self.at;
        let triple = (lang.id == "python" || (ch == '"' && matches!(lang.id, "swift" | "kotlin" | "java" | "toml" | "dart"))) && self.rest().starts_with(&ch.to_string().repeat(3));
        let code = self.code_in(ch);
        // A name before the colon of a JSON object is a tag, whatever it holds.
        if lang.family == Family::Json {
            let end = self.rest()[1..].find('"').map(|e| from + e + 2).filter(|e| self.line[*e..].trim_start().starts_with(':') && !self.line[from..*e].contains('\\'));
            if let Some(end) = end {
                return self.to(end, Some(Kind::Tag));
            }
        }
        // A character of Lisp or an apostrophe in prose isn't a string.
        self.to(from + if triple { 3 } else { 1 }, Some(Kind::String));
        if !self.string(ch, triple, code) && (triple || (ch == '`' && lang.id != "sql")) {
            *state = State::Multi(ch, triple);
        }
    }

    fn number(&mut self) {
        let bytes = self.line.as_bytes();
        let mut i = self.at + 1;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || (bytes[i] == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))) {
            i += 1;
        }
        self.to(i, Some(Kind::Constant));
    }

    fn word(&mut self) {
        let lang = self.lang;
        let start = self.at;
        let more = |c: char| is_word(c) || (c == '?' && lang.id == "ruby") || (c == '.' && lang.id == "r") || (c == '-' && matches!(lang.id, "powershell" | "clojure" | "makefile"));
        let first = self.next().len_utf8();
        let end = self.rest()[first..].find(|c: char| !more(c)).map_or(self.line.len(), |e| start + first + e);
        let word = &self.line[start..end];
        let (before, after) = (&self.line[..start], &self.line[end..]);
        let trimmed = before.trim_end();
        let prev = trimmed.rsplit(|c: char| !is_word(c)).next().unwrap_or("");
        let prev_sign = trimmed.chars().next_back().unwrap_or(' ');
        let kind = self.kind(word, before, after, prev, prev_sign);
        // A function starts here: its parameters.
        let js = matches!(lang.id, "javascript" | "typescript");
        if lang.params != Params::None && after.trim_start().starts_with('(') {
            let open = end + after.len() - after.trim_start().len();
            if let Some(close) = self.closing(open) {
                let then = self.line[close + 1..].trim_start();
                let named = NAMES_FUNC.contains(&prev) || NAMES_FUNC.contains(&word);
                let method = js && kind != Some(Kind::Keyword) && then.starts_with(['{', ':']) && ["", "async", "static", "get", "set", "public", "private", "protected", "override"].contains(&prev) && !trimmed.ends_with(['.', '=', '(', ',', '?', ':', '{']);
                let typed = lang.params == Params::Last && (!prev.is_empty() || trimmed.ends_with(['>', ']', '*'])) && !["return", "new", "else", "throw", "await", "case"].contains(&prev) && !matches!(word, "if" | "for" | "while" | "switch" | "catch" | "using" | "lock");
                if named || method || word == "constructor" || typed {
                    self.params = close;
                }
            }
        }
        // The letters of f"…" and r"…".
        if after.starts_with(['"', '\'']) && word.len() < 3 && matches!(lang.id, "python" | "rust") {
            return self.to(end, Some(Kind::Keyword));
        }
        if lang.id == "rust" && matches!(word, "r" | "br") && after.starts_with('#') {
            let marks = after.bytes().take_while(|b| *b == b'#').count();
            let close = format!("\"{}", "#".repeat(marks));
            let to = after[marks..].get(1..).and_then(|a| a.find(&close)).map_or(self.line.len(), |e| end + marks + 1 + e + close.len());
            return self.to(to, Some(Kind::String));
        }
        self.to(end, kind);
        // Rust's macros.
        if lang.id == "rust" && kind.is_none() && after.starts_with('!') && !after.starts_with("!=") {
            self.at = start;
            self.to(end + 1, Some(Kind::Func));
        }
    }

    fn kind(&self, word: &str, before: &str, after: &str, prev: &str, prev_sign: char) -> Option<Kind> {
        let lang = self.lang;
        let id = lang.id;
        let js = matches!(id, "javascript" | "typescript");
        let next = after.trim_start();
        let lower;
        let w = if lang.any_case {
            lower = word.to_lowercase();
            &lower
        } else {
            word
        };
        if let Some(name) = word.strip_prefix('@') {
            return match id {
                "batch" => Some(Kind::Keyword),
                "swift" | "java" | "kotlin" => Some(Kind::Keyword),
                _ if name.is_empty() => None,
                _ => Some(Kind::Func),
            };
        }
        let dotted = (before.ends_with('.') && !before.ends_with("..")) || (before.ends_with("->") && !lang.arrow);
        let known = |w: &str| lang.red.contains(&w) || lang.soft.contains(&w);
        if !dotted && prev_sign == prev.chars().next_back().unwrap_or('\0') && known(prev) {
            if NAMES_FUNC.contains(&prev) {
                return Some(Kind::Func);
            }
            if NAMES_TYPE.contains(&prev) && !(js && prev == "type" && next.starts_with([',', '}', ':'])) && (id != "python" || prev == "class") {
                return Some(if id == "dart" { Kind::Constant } else { Kind::Type });
            }
            if js && matches!(prev, "extends" | "implements") || id == "php" && matches!(prev, "extends" | "new" | "use") || matches!(id, "java" | "dart") && prev == "extends" {
                return Some(Kind::Constant);
            }
            if js && prev == "new" && !lang.blue.contains(&word) {
                return Some(Kind::Func);
            }
        }
        if self.at < self.params && !lang.red.contains(&w) && !dotted {
            let name = match lang.params {
                Params::First => id == "go" || matches!(prev_sign, '(' | ',' | '{' | '[') || before.ends_with("..."),
                _ => next.starts_with([',', ')', '=']) && (!prev.is_empty() || matches!(prev_sign, '>' | '*' | ']' | '&')) && !matches!(prev_sign, '=' | '('),
            };
            if name {
                return Some(Kind::Type);
            }
        }
        if js {
            if next.starts_with("=>") {
                return Some(Kind::Type);
            }
            // name = (…) => …, name: function
            if next.starts_with(['=', ':']) && !next.starts_with("==") && !dotted && self.is_function(next[1..].trim_start()) {
                return Some(Kind::Func);
            }
            // An attribute of a tag.
            if after.starts_with('=') && matches!(after.as_bytes().get(1), Some(b'"' | b'\'' | b'{')) && before.ends_with([' ', '\t']) {
                return Some(Kind::Constant);
            }
            // A field of a type or a class: name?: string;
            if id == "typescript" && next.trim_start_matches('?').starts_with(':') && (after.trim_end().ends_with(';') || before.trim_end().ends_with(';')) && (only_modifiers(before) || matches!(prev_sign, ';' | '{') && in_type(before)) {
                return Some(Kind::Type);
            }
            if id == "typescript" && word == "void" && prev_sign == ':' {
                return Some(Kind::Constant);
            }
            if id == "typescript" && word.starts_with(char::is_uppercase) && (matches!(prev_sign, ':' | '<' | '|' | '&') || matches!(prev, "as" | "keyof" | "typeof" | "is")) && !next.starts_with('(') {
                return Some(Kind::Type);
            }
        }
        let key = js && after.starts_with(':') && w != "default";
        if (!dotted || (id == "rust" && w == "await")) && !key {
            if lang.red.contains(&w) {
                return Some(Kind::Keyword);
            }
            let word_after = after.starts_with([' ', '\t']) && next.starts_with(|c: char| is_word(c) || matches!(c, '{' | '[' | '(' | '*' | '"' | '\'' | '#' | '`')) && !(js && next.starts_with("in "));
            if lang.soft.contains(&w) && (word_after || (id == "csharp" && after.starts_with(';'))) {
                return Some(Kind::Keyword);
            }
        }
        if lang.blue.contains(&w) && !dotted && !key {
            return Some(Kind::Constant);
        }
        if lang.amber.contains(&w) && !dotted {
            return Some(Kind::Type);
        }
        if js && dotted && matches!(word, "length" | "exports") || id == "swift" && dotted && matches!(word, "isEmpty" | "count" | "first" | "last" | "rawValue" | "description" | "startIndex" | "endIndex") {
            return Some(Kind::Constant);
        }
        if (js || id == "go") && prev == "const" || js && before.trim_start().trim_start_matches("export ").starts_with("const ") && !before.contains('=') && matches!(prev_sign, '{' | '[' | ',') {
            return Some(Kind::Constant);
        }
        if id == "python" && after.starts_with('=') && !after.starts_with("==") && matches!(prev_sign, '(' | ',') && !before.trim_start().starts_with("def ") {
            return Some(Kind::Type);
        }
        // Swift's names of arguments, a Ruby symbol's.
        if after.starts_with(':') && !after.starts_with("::") && (id == "swift" && matches!(prev_sign, '(' | ',') && !NAMES_FUNC.iter().any(|f| before.contains(&format!("{f} "))) || id == "ruby") {
            return Some(Kind::Constant);
        }
        let capital = word.starts_with(char::is_uppercase);
        let shouts = (word.len() > 1 || js) && capital && word.chars().all(|c| c.is_uppercase() || c.is_ascii_digit() || c == '_');
        if js && after.starts_with('(') && before.ends_with("Math.") {
            return Some(Kind::Constant);
        }
        let generic = matches!(id, "typescript" | "csharp" | "java" | "swift") && after.starts_with('<') && after.find(">(").is_some_and(|e| !after[..e].contains(['(', ';', '=']));
        if after.starts_with('(') && !(id == "rust" && capital) || id == "rust" && after.starts_with("::<") || generic {
            // The words of an attribute aren't functions.
            return lang.call.filter(|_| !(id == "rust" && before.trim_start().starts_with("#[")));
        }
        if id == "swift" && (word.starts_with('$') || dotted && after.starts_with(" {") && word.starts_with(char::is_lowercase)) {
            return Some(Kind::Constant);
        }
        if id == "ruby" && dotted {
            return lang.call;
        }
        if id == "sql" && (dotted || after.starts_with('.')) || id == "python" && prev_sign == '(' && before.trim_start().starts_with("class ") {
            return Some(Kind::Constant);
        }
        if id == "makefile" {
            return (before.is_empty() && after.starts_with(':') && !after.starts_with(":=")).then_some(Kind::Func);
        }
        if id == "powershell" && word.contains('-') {
            return Some(Kind::Constant);
        }
        if shouts && lang.family == Family::Code && !dotted && !matches!(id, "sql" | "dockerfile" | "batch" | "swift" | "log") && !lang.ops.is_empty() {
            return Some(Kind::Constant);
        }
        if capital && let Some(kind) = lang.capital {
            // A name before a dot is a value or a package: only Rust's is a type there.
            return (id == "rust" || !(after.starts_with('.') || dotted)).then_some(kind);
        }
        // Rust's paths and lifetimes.
        if id == "rust" && (after.starts_with("::") || before.ends_with('\'')) {
            return Some(Kind::Type);
        }
        None
    }

    /// Whether what a name is given is a function: function …, x => …, (…) => …
    fn is_function(&self, value: &str) -> bool {
        let value = value.strip_prefix("async ").map_or(value, str::trim_start);
        if value.strip_prefix("function").is_some_and(|r| !r.starts_with(is_word)) {
            return true;
        }
        let from = self.line.len() - value.len();
        if value.starts_with('(') {
            return self.closing(from).is_some_and(|e| {
                let then = self.line[e + 1..].trim_start();
                then.starts_with("=>") || (then.starts_with(':') && then.contains("=>"))
            });
        }
        let name = value.find(|c: char| !is_word(c)).unwrap_or(value.len());
        name > 0 && value[name..].trim_start().starts_with("=>")
    }

    /// A regular expression literal from its first `/` to `end` (after its last), coloured as VS Code's grammar names its parts
    /// in the theme: anchors, `|`, quantifiers and back references like keywords, classes and `.` like constants, escapes bold in
    /// the tags' colour, the rest as the string.
    fn regex(&mut self, end: usize) {
        let b = self.line.as_bytes();
        let close = end - 1;
        self.to(self.at + 1, Some(Kind::String));
        let mut set = false;
        while self.at < close {
            let at = self.at;
            let ch = b[at];
            let one = self.next().len_utf8();
            let (len, kind) = match ch {
                b'\\' => {
                    let more = self.line[at + 1..close].chars().next().map_or(0, char::len_utf8);
                    let kind = match b.get(at + 1) {
                        Some(b'd' | b'D' | b's' | b'S' | b'w' | b'W') => Kind::Constant,
                        Some(b'b' | b'B' | b'1'..=b'9') if !set => Kind::Keyword,
                        _ => Kind::Escape,
                    };
                    (1 + more, kind)
                }
                b'[' if !set => {
                    set = true;
                    (1, Kind::Constant)
                }
                b']' if set => {
                    set = false;
                    (1, Kind::Constant)
                }
                b'^' if set && b[at - 1] == b'[' => (1, Kind::Keyword),
                _ if set => (one, Kind::Constant),
                b'.' => (1, Kind::Constant),
                b'^' | b'$' | b'|' | b'*' | b'+' | b'?' => (1, Kind::Keyword),
                b'{' => match self.line[at + 1..close].find('}') {
                    Some(e) if e > 0 && self.line[at + 1..at + 1 + e].bytes().all(|c| c.is_ascii_digit() || c == b',') => (e + 2, Kind::Keyword),
                    _ => (1, Kind::String),
                },
                // (?: (?= (?! (?<= (?<! (?<name>: the group's opening, in the string's colour.
                b'(' if b.get(at + 1) == Some(&b'?') => {
                    let rest = &self.line[at + 2..close];
                    let n = if rest.starts_with(['<']) && !rest.starts_with("<=") && !rest.starts_with("<!") { rest.find('>').map_or(1, |e| e + 1) } else if rest.starts_with("<=") || rest.starts_with("<!") { 2 } else { rest.chars().next().map_or(0, char::len_utf8) };
                    (2 + n, Kind::String)
                }
                _ => (one, Kind::String),
            };
            self.to((at + len).min(close), Some(kind));
        }
        self.to(end, Some(Kind::String));
    }

    fn sign(&mut self, ch: char) {
        let (lang, id) = (self.lang, self.lang.id);
        let js = matches!(id, "javascript" | "typescript");
        let line = self.line;
        let (before, after) = (&line[..self.at], &self.rest()[ch.len_utf8()..]);
        let trimmed = before.trim_end();
        let next = after.chars().next().unwrap_or(' ');
        if js {
            // (a, b) => …
            if ch == '(' && self.at >= self.params && self.is_function(self.rest()) {
                self.params = self.closing(self.at).unwrap_or(0);
            }
            let start = trimmed.is_empty() || trimmed.ends_with(['(', ',', '=', ':', '[', '!', '&', '|', '?', '{', '}', ';', '>']) || trimmed.ends_with("return");
            // <Tag and </Tag
            if ch == '<' && start && !trimmed.ends_with("=") {
                let skip = usize::from(next == '/');
                let name = after[skip..].find(|c: char| !(is_word(c) || c == '.' || c == '-')).unwrap_or(after.len() - skip);
                if name > 0 {
                    self.to(self.at + 1 + skip, None);
                    return self.to(self.at + name, Some(Kind::Tag));
                }
            }
            // A regular expression.
            if ch == '/' && start && !matches!(next, ' ' | '>') {
                let (mut i, mut set) = (self.at + 1, false);
                let b = self.line.as_bytes();
                while i < b.len() && (b[i] != b'/' || set) {
                    match b[i] {
                        b'\\' => i += 1,
                        b'[' => set = true,
                        b']' => set = false,
                        _ => {}
                    }
                    i += 1;
                }
                if i < b.len() {
                    self.regex(i + 1);
                    let flags = self.rest().bytes().take_while(u8::is_ascii_lowercase).count();
                    return self.to(self.at + flags, Some(Kind::Keyword));
                }
            }
        }
        // C's #include and #define.
        if ch == '#' && trimmed.is_empty() && lang.params == Params::Last {
            let end = self.at + 1 + after.find(|c: char| !c.is_alphabetic()).unwrap_or(after.len());
            let includes = self.line[self.at..end].ends_with("include") || self.line[self.at..end].ends_with("import");
            self.to(end, Some(Kind::Keyword));
            if includes && self.rest().trim_start().starts_with('<') {
                self.to(self.line.len(), Some(Kind::String));
            }
            return;
        }
        // Ruby's :symbol; Rust's 'x' and 'a.
        if ch == ':' && id == "ruby" && is_word(next) && !before.ends_with(':') {
            let end = after.find(|c: char| !is_word(c)).map_or(self.line.len(), |e| self.at + 1 + e);
            return self.to(end, Some(Kind::Constant));
        }
        if ch == '\'' && id == "rust" {
            let len = if next == '\\' { after[1..].find('\'').map(|e| e + 2) } else { Some(next.len_utf8()).filter(|n| after[*n..].starts_with('\'')) };
            return match len {
                Some(n) => self.to(self.at + n + 2, Some(Kind::String)),
                None => self.to(self.at + 1, None),
            };
        }
        // [section]
        if ch == '[' && lang.family == Family::Pairs && trimmed.is_empty() {
            return self.to(self.line.len(), Some(Kind::Type));
        }
        let last = before.chars().next_back().unwrap_or(' ');
        let spaced = last == ' ' || next == ' ';
        let red = lang.ops.contains(ch)
            && match ch {
                '-' if next == '>' => lang.arrow,
                '>' if last == '-' => lang.arrow,
                '>' if last == '=' => true,
                // Not a generic's.
                '<' | '>' => last == ' ' || last == ch || id == "go" && next == '-',
                // Of a ternary, too.
                ':' => id == "rust" || (js || id == "swift") && last == ' ' || matches!(next, ':' | '=') || last == ':' || id == "typescript" && self.annotates(trimmed, after),
                '.' => id == "rust" || next == '.' || last == '.' || id == "php" && spaced,
                '?' => !js || spaced || matches!(next, '?' | '.' | ':') || last == '?',
                '*' if id == "c" || id == "cpp" => true,
                _ => true,
            }
            || js && ch == '.' && (next == '.' || last == '.');
        self.to(self.at + ch.len_utf8(), red.then_some(Kind::Keyword));
    }

    /// Whether a colon says a type: after a parameter, after a function, after a name that is declared.
    fn annotates(&self, before: &str, after: &str) -> bool {
        if before.ends_with([')', '?']) {
            return !before.ends_with(')') || after.trim_end().ends_with(['{', ';', '>']);
        }
        if self.at < self.params {
            return !before.contains('{') || after.trim_start().starts_with(char::is_uppercase);
        }
        let word = before.rsplit(|c: char| !is_word(c)).next().unwrap_or("");
        let first = before.trim_start();
        let declared = ["const ", "let ", "var ", "private ", "public ", "protected ", "readonly ", "static ", "declare "].iter().any(|d| first.starts_with(d)) && !before.contains('=') && !before.contains('{');
        declared || (after.trim_end().ends_with(';') && (first == word || before.contains(';') || before.ends_with(&format!("{{ {word}"))))
    }

    // ---------- pages ----------

    fn page(&mut self, state: &mut State) {
        let rest = self.rest();
        if let Some(after) = rest.strip_prefix('<') {
            let skip = 1 + usize::from(after.starts_with(['/', '!', '?']));
            let name = rest[skip..].find(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | ':' | '_' | '.'))).unwrap_or(rest.len() - skip);
            if name > 0 {
                self.to(self.at + skip, None);
                self.to(self.at + name, Some(Kind::Tag));
                *state = State::Tag;
                return;
            }
        } else if rest.starts_with('&')
            && let Some(e) = rest.find(';').filter(|e| *e > 1 && rest[1..*e].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'#'))
        {
            return self.to(self.at + e + 1, Some(Kind::Keyword));
        }
        let ch = self.next();
        self.to(self.at + ch.len_utf8(), None);
    }

    fn tag(&mut self, state: &mut State) {
        let ch = self.next();
        match ch {
            '>' => {
                let name = self.line[..self.at].rfind('<').map_or("", |i| &self.line[i + 1..]);
                let single = self.line[..self.at].ends_with('/');
                *state = if single {
                    State::Code
                } else if name.starts_with("script") && !self.rest().contains("</script") {
                    State::Inner(lang("typescript"))
                } else if name.starts_with("style") && !self.rest().contains("</style") {
                    State::Inner(lang("css"))
                } else {
                    State::Code
                };
                self.to(self.at + 1, None);
                if matches!(state, State::Inner(_)) {
                    self.at = self.line.len();
                }
            }
            '"' | '\'' => {
                let end = self.rest()[1..].find(ch).map_or(self.line.len(), |e| self.at + e + 2);
                self.to(end, Some(Kind::String));
            }
            c if c.is_whitespace() || matches!(c, '=' | '/' | '?') => self.to(self.at + c.len_utf8(), None),
            _ => {
                let end = self.rest().find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/' | '"' | '\'')).map_or(self.line.len(), |e| self.at + e);
                let value = self.line[..self.at].ends_with('=');
                self.to(end.max(self.at + ch.len_utf8()), Some(if value { Kind::String } else { Kind::Constant }));
            }
        }
    }

    // ---------- style sheets ----------

    fn sheet(&mut self) {
        let ch = self.next();
        let from = self.line[..self.at].rfind(['{', ';', '}']).map_or(0, |i| i + 1);
        let end = self.rest().find(['{', ';', '}']).map(|e| self.at + e);
        let part = &self.line[from..end.unwrap_or(self.line.len())];
        let before = &self.line[from..self.at];
        let rule = part.trim_start().starts_with('@');
        // A value, or the name before it: not a selector.
        let declared = match end.map(|e| self.line.as_bytes()[e]) {
            Some(b'{') => false,
            Some(_) => true,
            None => part.trim_end().ends_with(':') || part.contains(": ") || part.trim_start().starts_with(|c: char| c.is_ascii_digit()) || part.contains('('),
        };
        let word = |c: char| is_word(c) || c == '-';
        let end_of = |from: usize| self.line[from..].find(|c: char| !word(c)).map_or(self.line.len(), |e| from + e);
        let digit = |s: &str| s.starts_with(|c: char| c.is_ascii_digit());
        let rest = self.rest();
        if ch == '@' || ch == '!' {
            let kind = if ch == '@' && declared && !rule { Kind::Type } else { Kind::Keyword };
            return self.to(end_of(self.at + 1), Some(kind));
        }
        if digit(rest) || (matches!(ch, '.' | '-' | '+') && (digit(&rest[1..]) || rest[1..].starts_with('.') && digit(&rest[2..]))) {
            let number = self.at + 1 + rest[1..].find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len() - 1);
            let unit = number + self.line[number..].find(|c: char| !(c.is_ascii_alphabetic() || c == '%')).unwrap_or(self.line.len() - number);
            self.to(number, Some(Kind::Constant));
            return self.to(unit, Some(Kind::Keyword));
        }
        if rest.starts_with("--") || ch == '$' {
            return self.to(end_of(self.at + 1), Some(Kind::Type));
        }
        if matches!(ch, '#' | '.' | ':') && !(declared && ch == ':') && (declared || !rule) {
            let skip = 1 + usize::from(rest.starts_with("::"));
            let end = end_of(self.at + skip);
            let kind = (end > self.at + skip).then_some(Kind::Constant);
            return self.to(end.max(self.at + 1), kind);
        }
        if word(ch) {
            let end = end_of(self.at);
            let own = matches!(before.split(':').next().unwrap_or("").trim(), "transition" | "transition-property" | "animation" | "animation-name" | "font-family" | "grid-area" | "will-change") && !self.line[end..].starts_with('(') && !["ease", "linear", "step", "infinite", "forwards", "backwards", "both", "none", "alternate", "all", "normal", "inherit"].iter().any(|k| self.line[self.at..].starts_with(k));
            let kind = if declared || rule {
                (!own || !before.contains(':')).then_some(Kind::Constant)
            } else {
                Some(Kind::Tag)
            };
            return self.to(end, kind);
        }
        let kind = match ch {
            '&' => Some(Kind::Tag),
            '>' | '+' | '~' | '*' if !declared && !rule => Some(Kind::Keyword),
            _ => None,
        };
        self.to(self.at + ch.len_utf8(), kind);
    }

    // ---------- names and values ----------

    /// YAML's, TOML's and .env files' names and bare values; false: nothing of the kind here.
    fn pair(&mut self) -> bool {
        let lang = self.lang;
        let rest = self.rest();
        let before = self.line[..self.at].trim_end();
        if lang.family == Family::Pairs {
            if !before.is_empty() {
                return false;
            }
            if let Some(r) = rest.strip_prefix("export ") {
                let skip = rest.len() - r.len();
                self.to(self.at + skip, Some(Kind::Keyword));
                return true;
            }
            let Some(e) = rest.find('=').filter(|_| !rest.starts_with('[')) else { return false };
            let kind = match lang.id {
                "ini" => Some(Kind::Keyword),
                "toml" => Some(Kind::Constant),
                _ => None,
            };
            let name = rest[..e].trim_end().len();
            self.to(self.at + name, kind);
            return true;
        }
        let ch = self.next();
        if ch == '-' && rest[1..].starts_with([' ', '\t']) || matches!(ch, '{' | '}' | '[' | ']' | ',' | ':' | '&' | '*') {
            self.to(self.at + 1, None);
            return true;
        }
        if matches!(ch, '|' | '>') {
            self.to(self.at + 1, Some(Kind::Keyword));
            return true;
        }
        // A name: up to a colon with a blank after it.
        let colon = rest.match_indices(':').map(|(i, _)| i).find(|i| rest[i + 1..].is_empty() || rest[i + 1..].starts_with([' ', '\t']));
        if let Some(e) = colon.filter(|e| !rest[..*e].contains([',', '}', ']', '#'])).filter(|_| before.is_empty() || before.ends_with(['-', '{', ',', '['])) {
            self.to(self.at + e, Some(Kind::Tag));
            return true;
        }
        if lang.quotes.contains(ch) {
            return false;
        }
        let flow = before.contains(['{', '[']);
        let mut end = rest.find(" #").unwrap_or(rest.len());
        if flow {
            end = rest[..end].find([',', '}', ']']).unwrap_or(end);
        }
        let value = rest[..end].trim_end();
        let kind = if lang.blue.contains(&value) || value.parse::<f64>().is_ok() { Kind::Constant } else { Kind::String };
        self.to(self.at + value.len().max(ch.len_utf8()), Some(kind));
        true
    }

    // ---------- shells ----------

    /// $1, $NAME, ${NAME}, $(…)
    fn variable(&mut self) {
        let after = &self.rest()[1..];
        if after.starts_with('{') {
            let end = after.find('}').map_or(self.line.len(), |e| self.at + 1 + e);
            self.to(self.at + 2, Some(Kind::Constant));
            self.to(end, None);
            if end < self.line.len() {
                self.to(end + 1, Some(Kind::Constant));
            }
        } else if after.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '?' | '@' | '*' | '#' | '!' | '$' | '-')) {
            self.to(self.at + 2, Some(Kind::Constant));
        } else {
            let name = after.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(after.len());
            self.to(self.at + 1 + name, None);
            self.command |= name == 0;
        }
    }

    fn shell(&mut self) {
        const RED: &[&str] = &["if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "in", "function", "select", "return", "export", "local", "readonly", "declare", "typeset", "time", "[", "[[", "!"];
        const BLUE: &[&str] = &["echo", "cd", "set", "unset", "source", ".", "alias", "exit", "exec", "eval", "printf", "read", "shift", "trap", "wait", "kill", "test", "true", "false", "pwd", "type", "ulimit", "umask", "break", "continue", "command", "builtin", "hash", "getopts", "autoload", "setopt", "unsetopt", "bindkey", "compdef"];
        let ch = self.next();
        match ch {
            '$' => {
                self.command = false;
                return self.variable();
            }
            '|' | '&' | ';' | '(' | '{' | ')' => {
                self.command = true;
                let red = ch == '|' || ch == '&';
                return self.to(self.at + 1, red.then_some(Kind::Keyword));
            }
            '<' | '>' | '=' => return self.to(self.at + 1, Some(Kind::Keyword)),
            '}' => return self.to(self.at + 1, None),
            _ => {}
        }
        let rest = self.rest();
        let len = rest.find(|c: char| c.is_whitespace() || "|&;()<>\"'`$}".contains(c)).unwrap_or(rest.len()).max(ch.len_utf8());
        let word = &rest[..len];
        let end = self.at + len;
        // NAME=value
        if let Some(e) = word.find('=').filter(|e| *e > 0 && self.command && word[..*e].chars().all(|c| c.is_alphanumeric() || c == '_' || c == '+')) {
            self.to(self.at + e, None);
            self.to(self.at + 1, Some(Kind::Keyword));
            let number = self.line[self.at..end].parse::<f64>().is_ok();
            return self.to(end, number.then_some(Kind::Constant));
        }
        if self.command {
            let kind = if RED.contains(&word) {
                self.command = !matches!(word, "for" | "case" | "in" | "select" | "function" | "[" | "[[" | "return");
                Kind::Keyword
            } else {
                self.command = false;
                if self.line[end..].starts_with("()") {
                    Kind::Func
                } else if BLUE.contains(&word) {
                    Kind::Constant
                } else {
                    Kind::Type
                }
            };
            return self.to(end, Some(kind));
        }
        let test = self.line[..self.at].contains("[ ") || self.line[..self.at].contains("[[ ");
        let kind = if matches!(word, "]" | "]]" | "in") || test && word.starts_with('-') {
            Kind::Keyword
        } else if word.starts_with('-') || word.parse::<f64>().is_ok() {
            Kind::Constant
        } else {
            Kind::String
        };
        self.to(end, Some(kind));
    }
}
