//! The odd ones: variables, shell words, regular expressions, signs and annotations.
use super::*;

impl<'a> Lexer<'a> {
    /// A regular expression literal from its first `/` to `end` (after its last), coloured as VS Code's grammar names its parts
    /// in the theme: anchors, `|`, quantifiers and back references like keywords, classes and `.` like constants, escapes bold in
    /// the tags' colour, the rest as the string.
    pub(super) fn regex(&mut self, end: usize) {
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
                    (1, Kind::Raw)
                }
                b']' if set => {
                    set = false;
                    (1, Kind::Raw)
                }
                b'^' if set && b[at - 1] == b'[' => (1, Kind::Keyword),
                _ if set => (one, Kind::Raw),
                b'.' => (1, Kind::Constant),
                b'^' | b'$' | b'|' | b'*' | b'+' | b'?' => (1, Kind::Keyword),
                b'{' => match self.line[at + 1..close].find('}') {
                    Some(e) if e > 0 && self.line[at + 1..at + 1 + e].bytes().all(|c| c.is_ascii_digit() || c == b',') => (e + 2, Kind::Times),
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

    pub(super) fn sign(&mut self, ch: char) {
        let (lang, id) = (self.lang, self.lang.id);
        let js = matches!(id, "javascript" | "typescript");
        let line = self.line;
        let (before, after) = (&line[..self.at], &self.rest()[ch.len_utf8()..]);
        let trimmed = before.trim_end();
        let next = after.chars().next().unwrap_or(' ');
        if js && self.script_sign(ch) {
            return;
        }
        // C's #include and #define.
        if ch == '#' && trimmed.is_empty() && lang.params == Params::Last {
            let end = self.at + 1 + after.find(|c: char| !c.is_alphabetic()).unwrap_or(after.len());
            let names = matches!(self.line[self.at + 1..end].trim(), "define" | "undef" | "ifdef" | "ifndef");
            let includes = self.line[self.at..end].ends_with("include") || self.line[self.at..end].ends_with("import");
            self.to(end, Some(Kind::Keyword));
            if includes && self.rest().trim_start().starts_with('<') {
                self.to(self.line.len(), Some(Kind::String));
            }
            let name = self.rest().len() - self.rest().trim_start().len();
            if names && name > 0 {
                self.to(self.at + name, None);
                let end = self.rest().find(|c: char| !is_word(c)).unwrap_or(self.rest().len());
                self.to(self.at + end, Some(Kind::Func));
            }
            return;
        }
        // Swift's #if.
        if ch == '#' && id == "swift" && trimmed.is_empty() {
            let end = self.at + 1 + after.find(|c: char| !c.is_alphabetic()).unwrap_or(after.len());
            self.to(self.at + 1, None);
            return self.to(end, Some(Kind::Keyword));
        }
        // Ruby's :symbol; Rust's 'x' and 'a.
        if ch == ':' && id == "ruby" && is_word(next) && !before.ends_with(':') {
            let end = after.find(|c: char| !is_word(c)).map_or(self.line.len(), |e| self.at + 1 + e);
            return self.to(end, Some(Kind::Constant));
        }
        if ch == '\'' && id == "rust" {
            // A letter, or a backslash and what it escapes, and the quote that closes it. A quote may be the line's last sign.
            let mut chars = after.chars();
            let first = chars.next().map_or(0, char::len_utf8);
            let end = if next == '\\' {
                let from = first + chars.next().map_or(0, char::len_utf8);
                after[from..].find('\'').map(|e| from + e)
            } else {
                Some(first).filter(|n| *n > 0 && after[*n..].starts_with('\''))
            };
            return match end {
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
                '<' | '>' => last == ' ' || before.trim_end_matches(ch).ends_with(' ') || id == "go" && next == '-' || id == "swift" && last == '.',
                // Of a ternary, too.
                ':' => id == "rust" || (js || matches!(id, "swift" | "c" | "cpp" | "objc")) && last == ' ' || matches!(next, ':' | '=') || last == ':' || id == "typescript" && self.annotates(trimmed, after),
                '.' => id == "rust" || next == '.' || last == '.' || id == "php" && spaced,
                '?' => !js || spaced || matches!(next, '?' | ':') || last == '?',
                '!' if id == "rust" && trimmed.ends_with('#') => false,
                '*' if id == "c" || id == "cpp" => true,
                _ => true,
            }
            || js && ch == '.' && (next == '.' || last == '.');
        self.to(self.at + ch.len_utf8(), red.then_some(Kind::Keyword));
    }

    /// A name in Swift's declarations: the outer name of a parameter, what a type is made from, a case.
    pub(super) fn swift_name(&self, before: &str, after: &str, prev_sign: char) -> Option<Kind> {
        let first = before.trim_start();
        let declares = |words: &[&str]| words.iter().any(|w| first.contains(&format!("{w} ")) || first.ends_with(w));
        let label = matches!(prev_sign, '(' | ',') && (after.starts_with(':') || after.starts_with(' ') && after.trim_start().starts_with(is_word));
        if label && !first.contains('{') && (declares(&["func"]) || first.contains("init(")) {
            return Some(Kind::Func);
        }
        if first.contains(':') && !first.contains(['{', '(']) && matches!(prev_sign, ':' | ',') && declares(&["class", "struct", "enum", "extension", "protocol", "actor"]) {
            return Some(Kind::Constant);
        }
        let case = first.strip_prefix("case ").is_some_and(|names| !names.contains(['=', '.', ':', '(']) || names.trim_end().ends_with(','));
        if case && !after.starts_with([':', '.', '(']) || first.ends_with("super.") && after.starts_with('(') {
            return Some(if case { Kind::Constant } else { Kind::Keyword });
        }
        // A name of an argument may be a keyword.
        (label && after.starts_with(':')).then_some(Kind::Constant).or_else(|| (first.ends_with("private(") && after.starts_with(')')).then_some(Kind::Keyword))
    }

    /// The last bracket of this kind that is open there.
    pub(super) fn open_at(before: &str, open: char, close: char) -> Option<usize> {
        let mut depth = 0;
        before.char_indices().rev().find_map(|(i, c)| {
            depth += i32::from(c == close) - i32::from(c == open);
            (depth < 0).then_some(i)
        })
    }

    /// Whether the braces open there hold the fields of a type, not of an object.
    pub(super) fn in_fields(&self, before: &str) -> bool {
        let Some(at) = Self::open_at(before, '{', '}') else { return false };
        let head = before[..at].trim_end();
        if let Some(name) = head.strip_suffix(':') {
            return self.annotates(name.trim_end(), &before[at..]);
        }
        head.ends_with(['<', '|', '&']) && !head.ends_with("||") && !head.ends_with("&&") || head.ends_with(" as") || in_type(before) && !before.contains('(')
    }

    /// Whether a colon says a type: after a parameter, after a function, after a name that is declared.
    pub(super) fn annotates(&self, before: &str, after: &str) -> bool {
        if before.ends_with([')', '?']) {
            return !before.ends_with(')') || after.trim_end().ends_with(['{', ';', '>']);
        }
        if Self::open_at(before, '{', '}').is_some() {
            return self.in_fields(before);
        }
        if self.at < self.params {
            return true;
        }
        let word = before.rsplit(|c: char| !is_word(c)).next().unwrap_or("");
        let first = before.trim_start();
        let declared = ["const ", "let ", "var ", "private ", "public ", "protected ", "readonly ", "static ", "declare ", "export const ", "export let "].iter().any(|d| first.starts_with(d)) && !before.contains('=');
        declared || (after.trim_end().ends_with(';') && first == word)
    }
}
