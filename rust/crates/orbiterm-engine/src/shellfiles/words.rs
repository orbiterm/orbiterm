//! The command line as words.
use super::*;

struct Heredoc {
    end: String,
    tabs: bool,
}

/// A command line as words, one list per simple command (split at ; && || | & and line ends), quotes, escapes, comments and
/// PowerShell's here-strings honoured. A heredoc's body is skipped: it's text, not commands.
pub(super) fn segments(s: &str) -> Vec<Vec<String>> {
    let mut r = Reader { s: s.chars().collect(), ..Default::default() };
    while r.i < r.s.len() {
        let ch = r.s[r.i];
        r.i += 1;
        match r.quote {
            Some(q) => r.quoted(ch, q),
            None => r.plain(ch),
        }
    }
    r.end_segment();
    r.out
}

/// What has been read so far, up to `i`.
#[derive(Default)]
struct Reader {
    s: Vec<char>,
    i: usize,
    out: Vec<Vec<String>>,
    words: Vec<String>,
    word: String,
    quote: Option<char>,
    in_word: bool,
    heredocs: Vec<Heredoc>,
}

impl Reader {
    fn at(&self, i: usize) -> Option<char> {
        self.s.get(i).copied()
    }

    fn index_of(&self, c: char, from: usize) -> Option<usize> {
        (from..self.s.len()).find(|&k| self.s[k] == c)
    }

    fn end_word(&mut self) {
        if self.in_word {
            self.words.push(std::mem::take(&mut self.word));
            self.in_word = false;
        }
    }

    fn end_segment(&mut self) {
        self.end_word();
        if !self.words.is_empty() {
            self.out.push(std::mem::take(&mut self.words));
        }
    }

    /// A character of a word.
    fn letter(&mut self, ch: char) {
        self.word.push(ch);
        self.in_word = true;
    }

    /// A character between quotes `q`.
    fn quoted(&mut self, ch: char, q: char) {
        if ch == q {
            self.quote = None;
        } else if ch == '\\' && q == '"' && !WIN && self.i < self.s.len() {
            self.word.push(self.s[self.i]);
            self.i += 1;
        } else if ch == '\\' && q == '"' && WIN && matches!(self.at(self.i), Some('"' | '\\' | '$')) && (self.at(self.i) != Some('"') || self.index_of('"', self.i + 1).is_some()) {
            // `\"` is a quote in the string, unless it's the end of a Windows path ("C:\dir\") with no quote after it.
            self.word.push(self.s[self.i]);
            self.i += 1;
        } else {
            self.word.push(ch);
        }
    }

    /// A character outside of quotes.
    fn plain(&mut self, ch: char) {
        match ch {
            '\\' => self.backslash(ch),
            '`' if WIN => self.backtick(ch),
            '\'' | '"' => {
                self.quote = Some(ch);
                self.in_word = true;
            }
            ' ' | '\t' | '\r' => self.end_word(),
            '#' if self.in_word => self.word.push(ch),
            '#' => {
                while self.i < self.s.len() && self.s[self.i] != '\n' {
                    self.i += 1;
                }
            }
            '@' if WIN => self.here_string(ch),
            '(' => self.open_paren(ch),
            ')' => {
                self.end_segment();
                self.out.push(vec![close()]);
            }
            ';' | '|' => self.end_segment(),
            '\n' => self.line_end(),
            '&' => {
                // `&>file` sends both streams to the file; `&&` and a lone `&` end the command.
                if self.at(self.i) == Some('>') {
                    self.end_word();
                    self.word = "&".into();
                    self.in_word = true;
                } else {
                    self.end_segment();
                }
            }
            '>' => self.redirect(),
            '<' => self.input(),
            _ => self.letter(ch),
        }
    }

    fn backslash(&mut self, ch: char) {
        if self.at(self.i) == Some('\n') {
            self.i += 1;
        } else if !WIN {
            // Before anything else, that character as it is.
            if self.i < self.s.len() {
                self.word.push(self.s[self.i]);
                self.in_word = true;
                self.i += 1;
            }
        } else if self.at(self.i) == Some('\r') && self.at(self.i + 1) == Some('\n') {
            self.i += 2;
        } else if matches!(self.at(self.i), Some(' ' | '\t')) && rx!(r"(?i)^[a-z]:").is_match(&self.word) {
            self.letter(ch);
        } else if self.i < self.s.len() && " \"'$;&|<>()#".contains(self.s[self.i]) {
            self.word.push(self.s[self.i]);
            self.i += 1;
            self.in_word = true;
        } else {
            self.letter(ch);
        }
    }

    /// PowerShell's line continuation.
    fn backtick(&mut self, ch: char) {
        if self.at(self.i) == Some('\n') {
            self.i += 1;
        } else if self.at(self.i) == Some('\r') && self.at(self.i + 1) == Some('\n') {
            self.i += 2;
        } else {
            self.letter(ch);
        }
    }

    fn here_string(&mut self, ch: char) {
        // A PowerShell here-string (@' ... '@ or @" ... "@): its body is text, up to the line that starts with its end.
        let rest: String = self.s[(self.i + 1).min(self.s.len())..(self.i + 40).min(self.s.len())].iter().collect();
        if !self.in_word && matches!(self.at(self.i), Some('\'' | '"')) && rx!(r"^[ \t]*\r?\n").is_match(&rest) {
            let end = format!("{}@", self.s[self.i]);
            match self.index_of('\n', self.i) {
                None => self.i = self.s.len(),
                Some(mut p) => {
                    while p < self.s.len() {
                        let nl = self.index_of('\n', p + 1);
                        let line: String = self.s[(p + 1).min(self.s.len())..nl.unwrap_or(self.s.len())].iter().collect();
                        p = nl.unwrap_or(self.s.len());
                        if line.trim_start().starts_with(&end) {
                            break;
                        }
                    }
                    self.i = p;
                }
            }
            self.word.push_str("@here");
            self.in_word = true;
        } else {
            self.letter(ch);
        }
    }

    fn open_paren(&mut self, ch: char) {
        if self.word.ends_with('$') {
            // `$(...)` is part of its word (one that can't be told, so no file).
            let mut depth = 1;
            self.word.push(ch);
            while self.i < self.s.len() && depth > 0 {
                if self.s[self.i] == '(' {
                    depth += 1;
                } else if self.s[self.i] == ')' {
                    depth -= 1;
                }
                self.word.push(self.s[self.i]);
                self.i += 1;
            }
        } else {
            self.end_segment();
            self.out.push(vec![open()]);
        }
    }

    fn line_end(&mut self) {
        self.end_segment();
        // The heredocs named on the line just ended: their bodies, up to each one's end word.
        for h in std::mem::take(&mut self.heredocs) {
            while self.i < self.s.len() {
                let j = self.index_of('\n', self.i).unwrap_or(self.s.len());
                let mut line: String = self.s[self.i..j].iter().collect();
                self.i = (j + 1).min(self.s.len());
                if line.ends_with('\r') {
                    line.pop();
                }
                let cmp = if h.tabs { line.trim_start_matches('\t').to_string() } else { line };
                if cmp == h.end {
                    break;
                }
            }
        }
    }

    fn redirect(&mut self) {
        // An operator of its own, with its stream (`2>`, `&>`, `*>`) and what follows it (`>>`, `>|`, `>&`).
        let mut op = String::new();
        if self.in_word && (self.word == "&" || (self.word.chars().count() == 1 && self.word.chars().all(|c| c.is_ascii_digit() || c == '*'))) {
            op = std::mem::take(&mut self.word);
            self.in_word = false;
        } else {
            self.end_word();
        }
        op.push('>');
        while self.i < self.s.len() && ">|&".contains(self.s[self.i]) && op.chars().count() < 4 {
            op.push(self.s[self.i]);
            self.i += 1;
        }
        self.words.push(format!("{MARK}{op}"));
    }

    fn input(&mut self) {
        self.end_word();
        if self.at(self.i) == Some('<') && self.at(self.i + 1) == Some('<') {
            self.i += 2;
            self.words.push(read_mark());
        } else if self.at(self.i) == Some('<') {
            // A heredoc: its end word (quotes and `-` aside); the rest of the line goes on as commands.
            self.i += 1;
            let tabs = self.at(self.i) == Some('-');
            if tabs {
                self.i += 1;
            }
            while matches!(self.at(self.i), Some(' ' | '\t')) {
                self.i += 1;
            }
            let mut end = String::new();
            while self.i < self.s.len() && !" \t\r\n;|&<>()".contains(self.s[self.i]) {
                if !matches!(self.s[self.i], '\'' | '"' | '\\') {
                    end.push(self.s[self.i]);
                }
                self.i += 1;
            }
            if !end.is_empty() {
                self.heredocs.push(Heredoc { end, tabs });
            }
        } else {
            self.words.push(read_mark());
        }
    }
}
