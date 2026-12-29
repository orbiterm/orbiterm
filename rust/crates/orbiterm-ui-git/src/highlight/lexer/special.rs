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

    pub(super) fn sign(&mut self, ch: char) {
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
    pub(super) fn annotates(&self, before: &str, after: &str) -> bool {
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

    /// $1, $NAME, ${NAME}, $(…)
    pub(super) fn variable(&mut self) {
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

    pub(super) fn shell(&mut self) {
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
