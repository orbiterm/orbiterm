//! What is wrong in a JSON file, as VS Code tells it for "JSON with Comments". The rules, their order and the places they name are
//! those of its JSON service, which goes on after a mistake.

use std::collections::HashMap;
use std::ops::Range;

/// Where, whether it is an error (else a warning), and the key of the text that says it.
pub type Problem = (Range<usize>, bool, &'static str);

/// A file nested deeper than this isn't checked.
const DEEP: usize = 400;

pub fn problems(text: &str) -> Vec<Problem> {
    let mut json = Json { text, token: Token::End, at: 0..0, out: vec![], last: None, open: 0, too_deep: false };
    json.next();
    if json.token != Token::End {
        if !json.value() {
            json.wrong("editor.json.any");
        } else if json.token != Token::End {
            json.wrong("editor.json.endOfFile");
        }
    }
    if json.too_deep { vec![] } else { json.out }
}

/// VS Code's number for a problem, which it shows beside its text.
pub fn code(key: &str) -> u32 {
    match key.trim_start_matches("editor.json.") {
        "comment" => 257,
        "string" => 258,
        "number" => 259,
        "unicode" => 260,
        "escape" => 261,
        "control" => 262,
        "property" => 513,
        "comma" => 514,
        "colon" => 515,
        "value" => 516,
        "bracket" => 517,
        "brace" => 518,
        "trailingComma" => 519,
        "duplicate" => 520,
        "name" => 528,
        _ => 0,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Token {
    /// Blanks and comments.
    Blank,
    /// One of `{}[]:,`.
    Sign(u8),
    Text,
    Number,
    /// `true`, `false` or `null`.
    Word,
    Unknown,
    End,
}

/// The token that begins at `from`, where it ends, and what is wrong inside it.
fn scan(text: &str, from: usize) -> (Token, usize, Option<&'static str>) {
    let b = text.as_bytes();
    let count = |at: usize, fits: fn(&u8) -> bool| b.get(at..).map_or(0, |rest| rest.iter().take_while(|c| fits(c)).count());
    let Some(first) = b.get(from) else { return (Token::End, from, None) };
    match first {
        b' ' | b'\t' | b'\n' | b'\r' => (Token::Blank, from + count(from, |c| b" \t\n\r".contains(c)), None),
        b'{' | b'}' | b'[' | b']' | b':' | b',' => (Token::Sign(*first), from + 1, None),
        b'"' => string(text, from + 1),
        b'/' if b.get(from + 1) == Some(&b'/') => (Token::Blank, from + count(from, |c| !b"\n\r".contains(c)), None),
        b'/' if b.get(from + 1) == Some(&b'*') => match text[from + 2..].find("*/") {
            Some(n) => (Token::Blank, from + n + 4, None),
            None => (Token::Blank, b.len(), Some("editor.json.comment")),
        },
        b'/' => (Token::Unknown, from + 1, None),
        b'-' if !b.get(from + 1).is_some_and(u8::is_ascii_digit) => (Token::Unknown, from + 1, None),
        b'-' | b'0'..=b'9' => {
            let mut at = from + usize::from(*first == b'-');
            at += if b[at] == b'0' { 1 } else { count(at, u8::is_ascii_digit) };
            if b.get(at) == Some(&b'.') {
                let digits = count(at + 1, u8::is_ascii_digit);
                at += 1 + digits;
                if digits == 0 {
                    return (Token::Number, at, Some("editor.json.number"));
                }
            }
            if matches!(b.get(at), Some(b'e' | b'E')) {
                at += 1 + usize::from(matches!(b.get(at + 1), Some(b'+' | b'-')));
                let digits = count(at, u8::is_ascii_digit);
                return (Token::Number, at + digits, (digits == 0).then_some("editor.json.number"));
            }
            (Token::Number, at, None)
        }
        _ => {
            let to = from + count(from, |c| !b" \t\n\r{}[]:,\"/".contains(c));
            (if matches!(&text[from..to], "true" | "false" | "null") { Token::Word } else { Token::Unknown }, to, None)
        }
    }
}

/// A string from behind its first quote: a line's end closes it too. Of more mistakes the last is told.
fn string(text: &str, from: usize) -> (Token, usize, Option<&'static str>) {
    let b = text.as_bytes();
    let (mut at, mut wrong) = (from, None);
    loop {
        match b.get(at) {
            None | Some(b'\n' | b'\r') => return (Token::Text, at, Some("editor.json.string")),
            Some(b'"') => return (Token::Text, at + 1, wrong),
            Some(b'\\') => match text[at + 1..].chars().next() {
                None => return (Token::Text, at + 1, Some("editor.json.string")),
                Some('u') => {
                    let digits = b[at + 2..].iter().take(4).take_while(|c| c.is_ascii_hexdigit()).count();
                    if digits < 4 {
                        wrong = Some("editor.json.unicode");
                    }
                    at += 2 + digits;
                }
                Some(c) => {
                    if !"\"\\/bfnrt".contains(c) {
                        wrong = Some("editor.json.escape");
                    }
                    at += 1 + c.len_utf8();
                }
            },
            Some(c) => {
                if *c < 0x20 {
                    wrong = Some("editor.json.control");
                }
                at += 1;
            }
        }
    }
}

struct Json<'a> {
    text: &'a str,
    token: Token,
    /// Where the token lies.
    at: Range<usize>,
    out: Vec<Problem>,
    /// Where the last problem began: a second one there isn't told.
    last: Option<usize>,
    /// How deep the token is nested.
    open: usize,
    too_deep: bool,
}

impl<'a> Json<'a> {
    fn next(&mut self) {
        loop {
            let from = self.at.end;
            let (token, to, wrong) = scan(self.text, from);
            (self.token, self.at) = (token, from..to);
            if let Some(key) = wrong {
                self.wrong(key);
            }
            if token != Token::Blank {
                return;
            }
        }
    }

    fn tell(&mut self, at: Range<usize>, error: bool, key: &'static str) {
        if self.last != Some(at.start) {
            self.last = Some(at.start);
            self.out.push((at, error, key));
        }
    }

    /// An error at the token; at the end of the file it lies on the last letter.
    fn wrong(&mut self, key: &'static str) {
        let mut at = self.at.clone();
        if at.is_empty() {
            let before = &self.text[..at.start];
            let last = before.char_indices().rfind(|(_, c)| !c.is_whitespace()).or(before.char_indices().next());
            at = last.map_or(at, |(i, c)| i..i + c.len_utf8());
        }
        self.tell(at, true, key);
    }

    /// An error, and on to a comma or the bracket that closes.
    fn skip(&mut self, key: &'static str, close: u8) {
        self.wrong(key);
        while ![Token::End, Token::Sign(b','), Token::Sign(close)].contains(&self.token) {
            self.next();
        }
    }

    /// False: there is no value here, and nothing was read.
    fn value(&mut self) -> bool {
        match self.token {
            Token::Sign(b'[') => self.all(b']', "editor.json.value", "editor.json.bracket"),
            Token::Sign(b'{') => self.all(b'}', "editor.json.property", "editor.json.brace"),
            Token::Text | Token::Number | Token::Word => self.next(),
            _ => return false,
        }
        true
    }

    /// What stands between two brackets: `missing` is said where a value or a property should be, `unclosed` without the last bracket.
    fn all(&mut self, close: u8, missing: &'static str, unclosed: &'static str) {
        if self.open == DEEP {
            (self.token, self.at, self.too_deep) = (Token::End, self.text.len()..self.text.len(), true);
            return;
        }
        self.open += 1;
        self.next();
        let mut seen = HashMap::new();
        let mut comma = false;
        while ![Token::End, Token::Sign(close)].contains(&self.token) {
            if self.token == Token::Sign(b',') {
                if !comma {
                    self.wrong(missing);
                }
                let at = self.at.clone();
                self.next();
                if self.token == Token::Sign(close) {
                    if comma {
                        self.tell(at, false, "editor.json.trailingComma");
                    }
                    continue;
                }
            } else if comma {
                self.wrong("editor.json.comma");
            }
            if !(if close == b'}' { self.property(&mut seen) } else { self.value() }) {
                self.skip(missing, close);
            }
            comma = true;
        }
        if self.token == Token::End {
            self.wrong(unclosed);
        } else {
            self.next();
        }
        self.open -= 1;
    }

    /// `seen`: where each name of the object stands, none once it was told that it is there twice.
    fn property(&mut self, seen: &mut HashMap<&'a str, Option<Range<usize>>>) -> bool {
        match self.token {
            Token::Text => {}
            Token::Unknown => self.wrong("editor.json.name"),
            _ => return false,
        }
        let (text, at) = (self.text, self.at.clone());
        self.next();
        let name = text[at.clone()].trim_matches('"');
        if name != "//" {
            match seen.insert(name, Some(at.clone())) {
                None => {}
                Some(first) => {
                    self.tell(at.clone(), false, "editor.json.duplicate");
                    if let Some(first) = first {
                        self.tell(first, false, "editor.json.duplicate");
                    }
                    seen.insert(name, None);
                }
            }
        }
        if self.token == Token::Sign(b':') {
            self.next();
        } else {
            self.wrong("editor.json.colon");
            // The next line's name isn't this one's value.
            if self.token == Token::Text && text[at.end..self.at.start].contains('\n') {
                return true;
            }
        }
        if !self.value() {
            self.skip("editor.json.value", b'}');
        }
        true
    }
}
