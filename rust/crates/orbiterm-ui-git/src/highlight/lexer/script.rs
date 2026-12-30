//! JavaScript's and TypeScript's own: tags in the code, regular expressions, documentation comments.
use super::*;

/// What may stand before the name of a class's field.
pub(super) const MODIFIERS: &[&str] = &["private", "public", "protected", "readonly", "static", "declare"];
/// The tags of a documentation comment whose type is followed by a name.
const NAMED: &[&str] = &["param", "arg", "argument", "property", "prop"];

/// Where the lexer is in the tags of a line.
#[derive(Default)]
pub(super) struct Tags {
    /// Inside `<name …>`; `</name>`.
    within: bool,
    closes: bool,
    /// How many are open, and whether what comes is their text.
    depth: i32,
    text: bool,
    /// Where the braces that hold code close.
    braces: Vec<usize>,
}

impl<'a> Lexer<'a> {
    /// The text between two tags has no colour. False: this is code.
    pub(super) fn tag_text(&mut self) -> bool {
        if !self.tags.text || self.next() == '<' || self.next() == '{' {
            return false;
        }
        let end = self.rest().find(['<', '{']).map_or(self.line.len(), |e| self.at + e);
        self.to(end, None);
        true
    }

    /// The signs that mean something else than in other languages. False: they don't here.
    pub(super) fn script_sign(&mut self, ch: char) -> bool {
        let line = self.line;
        let (before, after) = around(line, self.at, self.at + ch.len_utf8());
        let trimmed = before.trim_end();
        let next = after.chars().next().unwrap_or(' ');
        // (a, b) => …
        if ch == '(' && self.at >= self.params && self.is_function(&line[self.at..]) {
            self.params = self.closing(self.at).unwrap_or(0);
        }
        let start = trimmed.is_empty() || trimmed.ends_with(['(', ',', '=', ':', '[', '!', '&', '|', '?', '{', '}', ';', '>']) || trimmed.ends_with("return");
        if ch == '<' && self.tag_opens(before, after, start) {
            return true;
        }
        if self.tags.within && ch == '>' && !before.ends_with('=') {
            let tags = &mut self.tags;
            tags.depth += if tags.closes { -1 } else { i32::from(!before.ends_with('/')) };
            (tags.within, tags.text) = (false, tags.depth > 0);
            self.to(self.at + 1, None);
            return true;
        }
        // <Tag/>, <Tag name={…}> and {…} in a tag's text.
        if ch == '/' && next == '>' {
            self.to(self.at + 1, None);
            return true;
        }
        // A line that is nothing but `{…}` is a part of a tag's text, too.
        let alone = || trimmed.is_empty() && next != ' ' && self.closing(self.at).is_some_and(|e| e > self.at + 1 && line[e + 1..].trim().is_empty());
        if ch == '{' && (self.tags.text || self.tags.within && before.ends_with('=') || alone()) {
            if let Some(end) = self.closing(self.at) {
                self.tags.braces.push(end);
            }
            self.tags.text = false;
            self.to(self.at + 1, Some(Kind::Keyword));
            return true;
        }
        if ch == '}' && self.tags.braces.last() == Some(&self.at) {
            self.tags.braces.pop();
            self.tags.text = !self.tags.within && self.tags.depth > 0;
            self.to(self.at + 1, Some(Kind::Keyword));
            return true;
        }
        if matches!(ch, '(' | ')') && line.trim_start().starts_with("export default ") && !before.contains('{') {
            self.to(self.at + 1, Some(Kind::Type));
            return true;
        }
        if ch == '/' && start && !matches!(next, ' ' | '>') { self.expression() } else { false }
    }

    /// `<Tag` and `</Tag`, `<>` and `</>`. False: a comparison or what a generic takes.
    fn tag_opens(&mut self, before: &str, after: &str, start: bool) -> bool {
        let skip = usize::from(after.starts_with('/'));
        let name = after[skip..].find(|c: char| !(is_word(c) || matches!(c, '.' | '-' | ':'))).unwrap_or(after.len() - skip);
        let then = &after[skip + name..];
        let ends = then.is_empty() || then.starts_with([' ', '>', '/']);
        let named = name > 0 && (start || skip > 0 || self.tags.depth > 0 || !before.ends_with(is_word) && !before.ends_with([')', ']']));
        // `x = <T>(y)` takes a type, `x = <b>…</b>` is a tag.
        let given = before.trim_end().ends_with('=') && !(then.contains("</") || then.contains("/>") || !then.contains('>'));
        if !ends || given || !(named || name == 0 && then.starts_with('>') && (start || skip > 0 || self.tags.depth > 0)) {
            return false;
        }
        (self.tags.within, self.tags.closes, self.tags.text) = (true, skip > 0, false);
        self.to(self.at + 1 + skip, None);
        self.to(self.at + name, Some(Kind::Tag));
        true
    }

    /// A regular expression and its flags. False: it doesn't close.
    fn expression(&mut self) -> bool {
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
        if i >= b.len() {
            return false;
        }
        self.regex(i + 1);
        let flags = self.rest().bytes().take_while(u8::is_ascii_lowercase).count();
        self.to(self.at + flags, Some(Kind::Keyword));
        true
    }

    /// The name of a tag's attribute with a hyphen in it: up to where.
    pub(super) fn attribute(&self) -> Option<usize> {
        let rest = self.rest();
        let end = rest.find(|c: char| !(is_word(c) || c == '-'))?;
        (self.tags.within && rest[..end].contains('-') && rest[end..].starts_with(['=', ' ', '>'])).then_some(self.at + end)
    }

    /// What is code in a template: the signs without a colour of their own have the string's.
    pub(super) fn template(&mut self, end: usize) {
        let (from, first) = (self.at, self.runs.len());
        self.inner(end);
        let runs = self.runs.split_off(first);
        let mut at = from;
        for (r, k) in runs.into_iter().map(Some).chain([None]).map(|r| r.unwrap_or((end..end, Kind::String))) {
            self.at = at;
            while self.at < r.start {
                let c = self.next();
                self.to(self.at + c.len_utf8(), (!is_word(c) && !c.is_whitespace()).then_some(Kind::String));
            }
            at = r.end;
            self.to(r.end, Some(k));
        }
        self.at = end;
    }

    /// A documentation comment up to `end`: its tags, the types and names they speak of.
    pub(super) fn doc(&mut self, end: usize) {
        while let Some(p) = self.line[self.at..end].find('@') {
            let tag = self.at + p;
            let name = self.line[tag + 1..end].find(|c: char| !c.is_ascii_alphabetic()).map_or(end, |e| tag + 1 + e);
            let before = self.line[..tag].chars().next_back().unwrap_or(' ');
            if name == tag + 1 || !(before.is_whitespace() || matches!(before, '*' | '{')) {
                self.to(name.max(tag + 1), Some(Kind::Comment));
                continue;
            }
            self.to(tag, Some(Kind::Comment));
            self.to(name, Some(Kind::Keyword));
            if before == '{' {
                continue;
            }
            let word = &self.line[tag + 1..name];
            self.blanks(end);
            if self.line[self.at..end].starts_with('{')
                && let Some(close) = self.closing(self.at).filter(|c| *c < end)
            {
                self.to(close + 1, Some(Kind::Type));
                self.blanks(end);
            }
            let rest = &self.line[self.at..end];
            if NAMED.contains(&word) && !rest.is_empty() {
                let close = rest.starts_with('[').then(|| rest.find(']').map(|e| e + 1)).flatten();
                let name = close.unwrap_or_else(|| rest.find(char::is_whitespace).unwrap_or(rest.len()));
                self.to(self.at + name, None);
            } else if matches!(word, "api" | "access") {
                self.to(self.at + rest.find(char::is_whitespace).unwrap_or(rest.len()), Some(Kind::Constant));
            }
        }
        self.to(end, Some(Kind::Comment));
    }

    fn blanks(&mut self, end: usize) {
        let blank = self.line[self.at..end].len() - self.line[self.at..end].trim_start().len();
        self.to(self.at + blank, None);
    }

    /// A name's kind where JavaScript and TypeScript have a rule of their own. None: they have none here.
    pub(super) fn script_name(&self, word: &str, before: &str, after: &str, prev: &str, prev_sign: char, dotted: bool) -> Option<Option<Kind>> {
        /// What the grammar knows as built in when it is called.
        const CALLED: &[&str] = &["clearInterval", "clearTimeout", "decodeURI", "decodeURIComponent", "encodeURI", "encodeURIComponent", "escape", "eval", "isFinite", "isNaN", "parseFloat", "parseInt", "require", "setInterval", "setTimeout", "super", "unescape"];
        let typescript = self.lang.id == "typescript";
        let next = after.trim_start();
        let is = |kind: Kind| Some(Some(kind));
        if before.trim_start().starts_with("import ") && matches!(prev_sign, '{' | ',') && !["type", "typeof", "default"].contains(&word) {
            return Some(None);
        }
        if !dotted && next.starts_with('(') && CALLED.contains(&word) || before.ends_with("JSON.") && matches!(word, "parse" | "stringify") {
            return is(Kind::Constant);
        }
        if before.ends_with("import.") && word == "meta" || after.starts_with(".prototype") || dotted && matches!(word, "length" | "prototype" | "exports") && !next.starts_with('(') {
            return is(Kind::Constant);
        }
        // sql`…`, api<{ id: string }>(…)
        if after.starts_with('`') && !self.lang.red.contains(&word) || typescript && after.starts_with('<') && takes_types(after) && !(prev == "new" && self.lang.blue.contains(&word)) {
            return is(Kind::Func);
        }
        if next.starts_with("=>") {
            return is(Kind::Type);
        }
        // name = (…) => …, name: function
        if next.starts_with(['=', ':']) && !next.starts_with("==") && !dotted && self.is_function(next[1..].trim_start()) {
            return is(Kind::Func);
        }
        // An attribute of a tag.
        if after.starts_with('=') && matches!(after.as_bytes().get(1), Some(b'"' | b'\'' | b'{')) && before.ends_with([' ', '\t']) {
            return is(Kind::Constant);
        }
        if let Some(kind) = self.taken_apart(word, before, after, prev_sign) {
            return is(kind);
        }
        // const a = 1, b = 2
        if prev_sign == ',' && next.starts_with(['=', ':']) && !dotted && self.declared(before) {
            return is(Kind::Constant);
        }
        if !typescript {
            return None;
        }
        // A field of a class: private name = …
        let first = before.trim_start();
        if first.ends_with(' ') && first.split_whitespace().all(|w| MODIFIERS.contains(&w)) && !MODIFIERS.contains(&word) && next.starts_with(['=', ';', '?', ':', '!']) {
            return is(Kind::Type);
        }
        // A field of a type or a class: name?: string;
        if next.trim_start_matches('?').starts_with(':') {
            let field = matches!(prev_sign, ';' | '{' | ',') && self.in_fields(before);
            let line = (after.trim_end().ends_with(';') || before.trim_end().ends_with(';')) && only_modifiers(before);
            if field || line {
                return is(Kind::Type);
            }
        }
        if word == "void" && matches!(prev_sign, ':' | '<' | '|') {
            return is(Kind::Constant);
        }
        let colon = prev_sign == ':' && self.annotates(before.trim_end().trim_end_matches(':').trim_end(), after);
        let typed = colon || matches!(prev_sign, '<' | '|' | '&') && !before.trim_end().ends_with("||") && !before.trim_end().ends_with("&&") || matches!(prev, "as" | "keyof" | "typeof" | "is") || prev_sign == ',' && Self::open_at(before, '<', '>').is_some();
        (word.starts_with(char::is_uppercase) && typed && !next.starts_with('(')).then_some(Some(Kind::Type))
    }

    /// Whether it is the next name of a `const`.
    fn declared(&self, before: &str) -> bool {
        let Some((head, names)) = before.rsplit_once("const ") else { return false };
        let none = |open: char, close: char| Self::open_at(names, open, close).is_none();
        !head.ends_with(is_word) && !names.contains(';') && none('{', '}') && none('[', ']') && none('(', ')') && none('<', '>')
    }

    /// The names `const { a, b: c } = …` and `for (const [a, b] of …)` make.
    fn taken_apart(&self, word: &str, before: &str, after: &str, prev_sign: char) -> Option<Kind> {
        let (head, names) = before.rsplit_once("const ")?;
        if head.ends_with(is_word) || names.contains(['=', ';', '(', ')']) || !names.trim_start().starts_with(['{', '[']) || self.lang.red.contains(&word) {
            return None;
        }
        let open = Self::open_at(names, '{', '}').is_some() || Self::open_at(names, '[', ']').is_some();
        match prev_sign {
            _ if !open => None,
            '{' | ',' if after.starts_with(':') => Some(Kind::Type),
            '{' | '[' | ',' | ':' | '.' => Some(Kind::Constant),
            _ => None,
        }
    }
}

/// Whether `<…>` here is what a call or a template takes: its end has `(` or a backtick behind it.
fn takes_types(after: &str) -> bool {
    let (mut depth, mut last) = (0, ' ');
    for (i, c) in after.char_indices() {
        match c {
            '<' => depth += 1,
            '>' if last != '=' => {
                depth -= 1;
                if depth == 0 {
                    return after[i + 1..].starts_with(['(', '`']);
                }
            }
            '(' | ')' if depth == 1 && last != ' ' && last != '=' => return false,
            _ => {}
        }
        last = c;
    }
    false
}
