//! The line lexer: what one line of a language is made of.
mod markup;
mod script;
mod shell;
mod special;

use super::*;
use markup::Part;
use script::{MODIFIERS, Tags};
use shell::mark;

pub(super) fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Whether there is nothing on the line yet but words like "private readonly".
pub(super) fn only_modifiers(before: &str) -> bool {
    before.split_whitespace().all(|w| ["private", "public", "protected", "readonly", "static", "declare", "abstract", "override"].contains(&w))
}

pub(super) fn in_type(before: &str) -> bool {
    let first = before.trim_start().trim_start_matches("export ");
    first.starts_with("type ") || first.starts_with("interface ")
}

/// After these a function's name comes, and after those a type's.
pub(super) const NAMES_FUNC: &[&str] = &["function", "func", "fn", "def", "fun", "sub"];

pub(super) const NAMES_TYPE: &[&str] = &["class", "struct", "enum", "interface", "trait", "type", "protocol", "extension", "actor", "record", "union", "namespace", "module", "mod", "typealias", "model"];

/// So much of a line the rules look at before and behind a word: a packed file is one line.
const NEAR: usize = 2000;
/// So many pieces of code inside one another (`$($($(…`) are read; what is deeper has no colours.
const DEEPEST: usize = 16;

/// What stands before `from` and behind `to`.
pub(super) fn around(line: &str, from: usize, to: usize) -> (&str, &str) {
    (&line[line.floor_char_boundary(from.saturating_sub(NEAR))..from], &line[to..line.ceil_char_boundary(to + NEAR)])
}

pub(super) struct Lexer<'a> {
    pub(super) line: &'a str,
    pub(super) lang: &'static Lang,
    pub(super) at: usize,
    pub(super) runs: Vec<Run>,
    /// Where the function's parameters end, while the lexer is in them.
    pub(super) params: usize,
    /// Shell: the next word is a command; the words are a list's; the text that follows ends with this.
    pub(super) command: bool,
    pub(super) list: bool,
    pub(super) text: Option<u32>,
    /// It is in a string's `$(…)`: signs without a colour have the string's.
    pub(super) quoted: bool,
    /// How many pieces of code this one stands inside of.
    deep: usize,
    tags: Tags,
    /// Style sheets: the piece of the line the lexer is in.
    part: Option<Part>,
}

/// C#'s names of types: after `using` and `new`, in an attribute. The outer None: another rule says it.
fn csharp_name(word: &str, before: &str, next: &str, prev: &str, prev_sign: char) -> Option<Option<Kind>> {
    let first = before.trim_start();
    let path = |start: &str| before.rsplit_once(start).is_some_and(|(_, names)| names.chars().all(|c| is_word(c) || c == '.'));
    if !word.starts_with(char::is_uppercase) {
        return None;
    }
    if first.starts_with("using ") && path("using ") || prev == "new" || path("new ") || prev_sign == '[' && first.starts_with('[') {
        return Some(Some(Kind::Type));
    }
    (next.starts_with('=') && !next.starts_with("==") && matches!(prev_sign, '{' | ',')).then_some(None)
}

/// What stands for a value in a string that is filled in later (`%s`, `{0}`): how long it is.
fn placeholder(id: &str, rest: &str) -> Option<usize> {
    let after = |skip: &[char], from: usize| rest[from..].find(|c: char| !skip.contains(&c)).map(|e| from + e);
    if rest.starts_with('%') && matches!(id, "c" | "cpp" | "objc" | "python") {
        let flags = after(&['-', '+', ' ', '#', '.', '*', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'h', 'l', 'z', 'j', 't', 'L'], 1)?;
        return rest[flags..].starts_with(|c| "diouxXeEfFgGaAcspn@%r".contains(c)).then_some(flags + 1);
    }
    if rest.starts_with('{') && id == "python" {
        let end = rest.find('}')?;
        let name = rest[1..end].split([':', '!']).next().unwrap_or("");
        return name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '[' | ']')).then_some(end + 1);
    }
    None
}

impl<'a> Lexer<'a> {
    pub(super) fn new(line: &'a str, lang: &'static Lang) -> Self {
        Lexer { line, lang, at: 0, runs: vec![], params: 0, command: true, list: false, text: None, quoted: false, deep: 0, tags: Tags::default(), part: None }
    }

    fn rest(&self) -> &'a str {
        &self.line[self.at..]
    }

    fn next(&self) -> char {
        self.rest().chars().next().unwrap_or(' ')
    }

    fn to(&mut self, end: usize, kind: Option<Kind>) {
        // A quote inside a bracket may have run past the bracket's end.
        let end = end.max(self.at);
        if let Some(k) = kind.filter(|_| end > self.at) {
            match self.runs.last_mut() {
                Some((r, last)) if *last == k && r.end == self.at => r.end = end,
                _ => self.runs.push((self.at..end, k)),
            }
        }
        self.at = end;
    }

    /// Where the bracket that opens at `from` closes on this line, if it isn't far.
    fn closing(&self, from: usize) -> Option<usize> {
        let mut depth = 0;
        let mut quote = None;
        for (i, b) in self.line.bytes().enumerate().skip(from).take(NEAR) {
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
        if self.deep == DEEPEST {
            return self.to(end, None);
        }
        let from = self.at;
        let mut inner = Lexer::new(&self.line[from..end], self.lang);
        inner.quoted = self.quoted;
        inner.deep = self.deep + 1;
        inner.go(&mut State::Code);
        self.runs.extend(inner.runs.into_iter().map(|(r, k)| (r.start + from..r.end + from, k)));
        self.at = end;
    }

    /// A string from inside it; whether it closed on this line. `code`: what in it is code again.
    fn string(&mut self, quote: char, triple: bool, code: Option<(&str, Kind)>) -> bool {
        let raw = matches!(self.lang.id, "sql" | "batch" | "powershell" | "vb" | "html" | "xml" | "yaml" | "ini") || (quote == '\'' && matches!(self.lang.family, Family::Shell)) || (quote == '`' && self.lang.id == "go");
        while self.at < self.line.len() {
            let ch = self.next();
            // A brace written twice is a brace.
            if self.rest().starts_with("{{") && code.is_some_and(|(open, _)| open == "{") {
                self.to(self.at + 2, Some(Kind::String));
            } else if let Some((open, kind)) = code.filter(|(open, _)| self.rest().starts_with(open))
                && let Some(end) = self.closing(self.at + open.len() - 1)
            {
                self.to(self.at + open.len(), Some(kind));
                if kind == Kind::String && self.lang.id != "csharp" {
                    self.template(end);
                } else {
                    self.inner(end);
                }
                self.to(end + 1, Some(kind));
            } else if let Some(n) = placeholder(self.lang.id, self.rest()).filter(|_| !triple && code.is_none()) {
                self.to(self.at + n, Some(Kind::Keyword));
            } else if ch == '\\' && !raw {
                let more = self.rest()[1..].chars().next().map_or(0, char::len_utf8);
                self.to(self.at + 1 + more, Some(Kind::Keyword));
            } else if self.lang.family == Family::Shell && ch == '$' && quote == '"' {
                self.variable(true);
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

    /// What the line before left open goes on; false: nothing is.
    fn goes_on(&mut self, state: &mut State) -> bool {
        let lang = self.lang;
        match *state {
            State::Block | State::Doc => {
                let close = lang.block.map_or("", |b| b.1);
                let end = self.rest().find(close).map_or(self.line.len(), |p| self.at + p + close.len());
                let ends = self.rest().contains(close);
                if *state == State::Doc { self.doc(end) } else { self.to(end, Some(Kind::Comment)) }
                if ends {
                    *state = State::Code;
                }
            }
            State::Here(word) => {
                if mark(self.line.trim()) == word {
                    self.to(self.line.len(), None);
                    *state = State::Code;
                } else {
                    self.to(self.line.len(), Some(Kind::String));
                }
            }
            State::Multi(q, triple) => {
                // The quote's own kind of string: only a backtick has code in it here.
                let code = (q == '`' && lang.id != "go").then_some(("${", Kind::String));
                if self.string(q, triple, code) {
                    *state = State::Code;
                }
            }
            State::Tag => self.tag(state),
            _ => return false,
        }
        true
    }

    pub(super) fn go(&mut self, state: &mut State) {
        let lang = self.lang;
        if lang.family == Family::Css {
            self.command = false;
        }
        let (mut was, mut still) = (usize::MAX, 0);
        while self.at < self.line.len() {
            // A rule that takes nothing must not hold the window for good: the letter goes by without a colour.
            still = if self.at == was { still + 1 } else { 0 };
            was = self.at;
            if still > 3 {
                self.to(self.at + self.next().len_utf8(), None);
                continue;
            }
            if self.goes_on(state) || self.tag_text() {
                continue;
            }
            let ch = self.next();
            if ch.is_whitespace() {
                self.to(self.at + ch.len_utf8(), None);
                continue;
            }
            if let Some(b) = lang.block.filter(|b| self.rest().starts_with(b.0)) {
                *state = if matches!(lang.id, "javascript" | "typescript") && self.rest().starts_with("/**") && !self.rest().starts_with("/**/") { State::Doc } else { State::Block };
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
            // The apostrophe of a word isn't a quote.
            let apostrophe = ch == '\'' && matches!(lang.id, "javascript" | "typescript") && self.line[..self.at].ends_with(char::is_alphanumeric) && self.rest()[1..].starts_with(char::is_alphabetic);
            if lang.quotes.contains(ch) && !apostrophe {
                self.quoted(ch, state);
            } else if ch.is_ascii_digit() || (ch == '.' && !self.line[..self.at].ends_with('.') && self.rest()[1..].starts_with(|c: char| c.is_ascii_digit())) {
                self.number();
            } else if is_word(ch) || (ch == '@' && matches!(lang.id, "batch" | "python" | "swift" | "java" | "kotlin" | "prisma")) {
                self.word();
            } else {
                self.sign(ch);
            }
        }
        if let Some(word) = self.text.take() {
            *state = State::Here(word);
        }
        if lang.family == Family::Yaml && *state == State::Code && self.block_follows() {
            *state = State::Scalar(leading(self.line));
        }
    }

    /// YAML: `name: |` and `name: >-`, whose text comes on the lines below.
    fn block_follows(&self) -> bool {
        let line = self.line.split(" #").next().unwrap_or("").trim_end();
        let sign = line.trim_end_matches(|c: char| matches!(c, '+' | '-') || c.is_ascii_digit());
        sign.ends_with([' ', ':', '-', '|', '>']) && sign.ends_with(['|', '>']) && sign[..sign.len() - 1].trim_end().ends_with([':', '-']) && sign[..sign.len() - 1].ends_with(' ')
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
        let (before, after) = around(self.line, start, end);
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
            return self.to(end, Some(if lang.id == "rust" { Kind::String } else { Kind::Keyword }));
        }
        if let Some(end) = self.attribute() {
            return self.to(end, Some(Kind::Constant));
        }
        if lang.id == "rust" && matches!(word, "r" | "br") && after.starts_with('#') {
            let marks = after.bytes().take_while(|b| *b == b'#').count();
            let close = format!("\"{}", "#".repeat(marks));
            let to = after[marks..].get(1..).and_then(|a| a.find(&close)).map_or(self.line.len(), |e| end + marks + 1 + e + close.len());
            return self.to(to, Some(Kind::String));
        }
        self.to(end, if lang.family == Family::Json { kind.or(Some(Kind::Wrong)) } else { kind });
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
            if matches!(id, "c" | "objc") && NAMES_TYPE.contains(&prev) {
                return None;
            }
            if id == "swift" && prev == "import" {
                return Some(Kind::Type);
            }
            if NAMES_TYPE.contains(&prev) && !(js && prev == "type" && next.starts_with([',', '}', ':'])) && (id != "python" || prev == "class") {
                return Some(if id == "dart" { Kind::Constant } else { Kind::Type });
            }
            if js && matches!(prev, "extends" | "implements") || id == "php" && matches!(prev, "extends" | "new" | "use") || matches!(id, "java" | "dart") && prev == "extends" {
                return Some(Kind::Constant);
            }
            if js && prev == "new" && !lang.blue.contains(&word) && !after.starts_with('.') {
                return Some(Kind::Func);
            }
        }
        if id == "swift" && let Some(kind) = self.swift_name(before, after, prev_sign) {
            return Some(kind);
        }
        if id == "rust" && !dotted && (before.ends_with('\'') || word.starts_with(char::is_uppercase) && before.ends_with("::") && after.starts_with('(')) {
            return Some(if before.ends_with('\'') { Kind::Type } else { Kind::Func });
        }
        // An attribute's own names.
        if id == "rust" && before.trim_start().starts_with("#![") {
            return None;
        }
        if id == "python" && before.trim_start().starts_with("class ") && before.contains('(') && !before.contains(')') {
            return Some(Kind::Constant);
        }
        if id == "python" && after.starts_with('[') && lang.blue.contains(&word) {
            return None;
        }
        if id == "python" && matches!(word, "self" | "cls") && before.trim_start().trim_start_matches("async ").starts_with("def ") {
            return None;
        }
        if id == "sql" && prev_sign.is_alphanumeric() && ["table", "index", "view", "function", "trigger", "type", "schema", "sequence"].iter().any(|k| prev.eq_ignore_ascii_case(k)) && before.trim_start().get(..6).is_some_and(|w| w.eq_ignore_ascii_case("create")) {
            return Some(Kind::Func);
        }
        if id == "csharp" && let Some(kind) = csharp_name(word, before, next, prev, prev_sign) {
            return kind;
        }
        if self.at < self.params && !lang.red.contains(&w) && !dotted {
            let name = match lang.params {
                // constructor(private readonly name: string)
                Params::First if js && MODIFIERS.contains(&w) && next.starts_with(|c: char| is_word(c)) => return Some(Kind::Keyword),
                Params::First => id == "go" || matches!(prev_sign, '(' | ',' | '{' | '[') || before.ends_with("...") || js && MODIFIERS.contains(&prev) && next.starts_with([':', '?', '=', ',', ')']),
                _ => next.starts_with([',', ')', '=']) && (!prev.is_empty() || matches!(prev_sign, '>' | '*' | ']' | '&')) && !matches!(prev_sign, '=' | '('),
            };
            if name {
                return Some(Kind::Type);
            }
        }
        if js && let Some(kind) = self.script_name(word, before, after, prev, prev_sign, dotted) {
            return kind;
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
        if id == "swift" && dotted && matches!(word, "isEmpty" | "count" | "first" | "last" | "rawValue" | "description" | "startIndex" | "endIndex" | "size" | "utf8" | "arguments") {
            return Some(Kind::Constant);
        }
        if (js || id == "go") && prev == "const" {
            return Some(Kind::Constant);
        }
        let given = matches!(prev_sign, '(' | ',') || before.trim().is_empty() && after.trim_end().ends_with(',');
        if id == "python" && next.starts_with('=') && !next.starts_with("==") && given && !before.trim_start().starts_with("def ") {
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
        let generic = matches!(id, "csharp" | "java" | "swift") && after.starts_with('<') && after.find(">(").is_some_and(|e| !after[..e].contains(['(', ';', '=']));
        if after.starts_with('(') && !(id == "rust" && capital) || id == "rust" && after.starts_with("::<") || generic {
            // The words of an attribute aren't functions.
            return lang.call.filter(|_| !(id == "rust" && before.trim_start().starts_with("#["))).filter(|_| id != "sql" || SQL_CALLS.contains(&w));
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
        if shouts && lang.family == Family::Code && (js || !dotted) && !matches!(id, "sql" | "dockerfile" | "batch" | "swift" | "csharp" | "log") && !lang.ops.is_empty() {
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

}
