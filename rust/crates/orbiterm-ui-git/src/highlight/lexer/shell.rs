//! Shell scripts: commands and their words, variables, texts that go over lines.
use super::*;

impl<'a> Lexer<'a> {
    /// $1, $NAME, ${NAME}, $(…); `text`: inside a string.
    pub(super) fn variable(&mut self, text: bool) {
        let after = &self.rest()[1..];
        if after.starts_with('{') {
            let end = self.closing(self.at + 1).unwrap_or(self.line.len());
            let edge = text.then_some(Kind::String);
            self.to(self.at + 2, edge);
            let name = self.line[self.at..end].find(|c: char| !(c.is_alphanumeric() || matches!(c, '_' | '#' | '!'))).map_or(end, |e| self.at + e);
            self.to(name, None);
            let sign = self.line[self.at..end].find(|c: char| !matches!(c, ':' | '-' | '+' | '?' | '=' | '#' | '%' | '/')).map_or(end, |e| self.at + e);
            self.to(sign, Some(Kind::Keyword));
            while self.at < end {
                match self.next() {
                    '$' if self.deep < DEEPEST => {
                        self.deep += 1;
                        self.variable(text);
                        self.deep -= 1;
                    }
                    c @ ('"' | '\'') => {
                        self.to(self.at + 1, Some(Kind::String));
                        self.string(c, false, None);
                    }
                    c => self.to(self.at + c.len_utf8(), edge),
                }
            }
            self.to((end + 1).min(self.line.len()), edge);
        } else if after.starts_with('(') && !after.starts_with("((") {
            let end = self.closing(self.at + 1).unwrap_or(self.line.len());
            let edge = text.then_some(Kind::String);
            self.to(self.at + 2, edge);
            let was = std::mem::replace(&mut self.quoted, text);
            self.inner(end);
            self.quoted = was;
            self.to((end + 1).min(self.line.len()), edge);
        } else if after.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '?' | '@' | '*' | '#' | '!' | '$' | '-')) {
            self.to(self.at + 2, Some(Kind::Constant));
        } else {
            let name = after.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(after.len());
            self.to(self.at + 1 + name, None);
            self.command |= name == 0;
        }
    }

    /// The word a text that follows ends with (`<<'END'`), from its `<<`. False: there is none.
    fn here(&mut self) -> bool {
        let rest = self.rest();
        let word = rest.trim_start_matches(['<', '-']).trim_start();
        let word = word.trim_start_matches(['"', '\'']);
        let word = &word[..word.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(word.len())];
        if !rest.starts_with("<<") || rest.starts_with("<<<") || word.is_empty() {
            return false;
        }
        self.text = Some(mark(word));
        let signs = rest.len() - rest.trim_start_matches(['<', '-']).len();
        self.to(self.at + signs, Some(Kind::Keyword));
        let end = self.rest().find(word).map_or(self.line.len(), |e| self.at + e + word.len());
        self.to(end + usize::from(self.line[end..].starts_with(['"', '\''])), None);
        true
    }

    /// Between `[ ` and ` ]`.
    fn test(&self, before: &str) -> bool {
        Self::open_at(before, '[', ']').is_some_and(|i| before[i + 1..].starts_with(' '))
    }

    pub(super) fn shell(&mut self) {
        const RED: &[&str] = &["if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "in", "function", "select", "return", "export", "local", "readonly", "declare", "typeset", "time", "!"];
        const BLUE: &[&str] = &["echo", "cd", "set", "unset", "source", ".", "alias", "exit", "exec", "eval", "printf", "read", "shift", "trap", "wait", "kill", "test", "true", "false", "pwd", "type", "ulimit", "umask", "break", "continue", "command", "builtin", "hash", "getopts", "autoload", "setopt", "unsetopt", "bindkey", "compdef"];
        let ch = self.next();
        let before = around(self.line, self.at, self.at).0;
        match ch {
            '$' => {
                self.command = false;
                return self.variable(self.quoted);
            }
            '<' if self.here() => return,
            // The pattern of a case ends.
            ')' if Self::open_at(before, '(', ')').is_none() => {
                self.command = true;
                return self.to(self.at + 1, Some(Kind::Keyword));
            }
            '|' | '&' | ';' | '(' | '{' | ')' => {
                if self.test(before) {
                    return self.to(self.at + 1, Some(Kind::Keyword));
                }
                let list = ch == '(' && before.ends_with('=');
                self.list = list || self.list && ch != ')';
                self.command = !list && !(ch == '&' && before.ends_with(['>', '<']));
                return self.to(self.at + 1, matches!(ch, '|').then_some(Kind::Keyword));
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
        let last = before.split_whitespace().next_back().unwrap_or("");
        let given = matches!(last, "export" | "local" | "declare" | "readonly");
        if let Some(e) = word.find('=').filter(|e| *e > 0 && (self.command || given) && word[..*e].chars().all(|c| c.is_alphanumeric() || c == '_' || c == '+')) {
            let name = e - usize::from(word[..e].ends_with('+'));
            self.to(self.at + name, None);
            self.to(self.at + e - name + 1, Some(Kind::Keyword));
            let number = self.line[self.at..end].parse::<f64>().is_ok();
            return self.to(end, if number { Some(Kind::Constant) } else { (!given).then_some(Kind::String) });
        }
        // 2>&1
        if word.bytes().all(|b| b.is_ascii_digit()) && (self.line[end..].starts_with(['>', '<']) || before.ends_with(">&")) {
            return self.to(end, Some(Kind::Keyword));
        }
        if self.command {
            let kind = if self.line[end..].starts_with(')') && Self::open_at(before, '(', ')').is_none() {
                Some(if word == "*" { Kind::Keyword } else { Kind::String })
            } else if RED.contains(&word) {
                self.command = !matches!(word, "for" | "case" | "in" | "select" | "function" | "return");
                Some(Kind::Keyword)
            } else {
                self.command = false;
                if matches!(word, "[" | "[[") {
                    None
                } else if self.line[end..].starts_with("()") {
                    Some(Kind::Func)
                } else if BLUE.contains(&word) {
                    Some(Kind::Constant)
                } else {
                    Some(Kind::Type)
                }
            };
            return self.to(end, kind);
        }
        if matches!(last, "function" | "for" | "select") {
            return self.to(end, (last == "function").then_some(Kind::Func));
        }
        let test = self.test(before);
        let kind = if word == "in" || test && (word.starts_with('-') || matches!(word, "!" | "!=" | "==" | "=~")) {
            Some(Kind::Keyword)
        } else if test || matches!(word, "]" | "]]") {
            None
        } else if !self.list && word.len() > 1 && word.starts_with('-') || word.parse::<f64>().is_ok() {
            Some(Kind::Constant)
        } else {
            Some(Kind::String)
        };
        self.to(end, kind);
    }
}

/// A short stand-in for the word a text ends with: a line's state holds no text.
pub(super) fn mark(word: &str) -> u32 {
    word.bytes().fold(5381, |h, b| h.wrapping_mul(33) ^ u32::from(b))
}
