//! Markup and style sheets: pages, tags, sheets and paired names.
use super::*;

impl<'a> Lexer<'a> {
    pub(super) fn page(&mut self, state: &mut State) {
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

    pub(super) fn tag(&mut self, state: &mut State) {
        let ch = self.next();
        match ch {
            '>' => {
                let name = self.line[..self.at].rfind('<').map_or("", |i| &self.line[i + 1..]);
                let single = self.line[..self.at].ends_with('/');
                let other = name.contains("type=") && !["javascript", "module", "babel"].iter().any(|t| name.contains(t));
                *state = if single {
                    State::Code
                } else if name.starts_with("script") && !self.rest().contains("</script") {
                    State::Inner(lang("typescript").filter(|_| !other))
                } else if name.starts_with("style") && !self.rest().contains("</style") {
                    State::Inner(lang("css"))
                } else {
                    State::Code
                };
                self.to(self.at + 1, None);
                // All of it on this line.
                for (tag, end, id) in [("script", "</script", "typescript"), ("style", "</style", "css")] {
                    if let Some(end) = self.rest().find(end).filter(|_| name.starts_with(tag) && *state == State::Code && !other)
                        && let Some(lang) = lang(id)
                    {
                        let from = self.at;
                        self.runs.extend(lex_line(&self.line[from..from + end], lang, State::Code).0.into_iter().map(|(r, k)| (r.start + from..r.end + from, k)));
                        self.at = from + end;
                    }
                }
                if matches!(state, State::Inner(_)) {
                    self.at = self.line.len();
                }
            }
            '"' | '\'' => {
                let end = self.rest()[1..].find(ch).map_or(self.line.len(), |e| self.at + e + 2);
                let name = self.line[..self.at].trim_end_matches('=').rsplit(char::is_whitespace).next().unwrap_or("");
                match lang("typescript").filter(|_| name.starts_with("on") && self.line[self.at + 1..end].contains(ch)) {
                    Some(script) => self.handler(script, end),
                    None => self.to(end, Some(Kind::String)),
                }
            }
            c if c.is_whitespace() || matches!(c, '=' | '/' | '?') => self.to(self.at + c.len_utf8(), None),
            _ => {
                let end = self.rest().find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/' | '"' | '\'')).map_or(self.line.len(), |e| self.at + e);
                let value = self.line[..self.at].ends_with('=');
                self.to(end.max(self.at + ch.len_utf8()), Some(if value { Kind::String } else { Kind::Constant }));
            }
        }
    }

    /// What an attribute like `onclick="…"` runs: what has no colour of its own there has the string's.
    fn handler(&mut self, script: &'static Lang, end: usize) {
        let from = self.at + 1;
        self.to(from, Some(Kind::String));
        for (r, kind) in lex_line(&self.line[from..end - 1], script, State::Code).0 {
            self.to(from + r.start, Some(Kind::String));
            self.to(from + r.end, Some(kind));
        }
        self.to(end, Some(Kind::String));
    }

    pub(super) fn sheet(&mut self) {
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
        // [name="value"]
        let picked = !declared && Self::open_at(before, '[', ']').is_some();
        if picked && (word(ch) || ch == '=') {
            let end = if ch == '=' { self.at + 1 } else { end_of(self.at) };
            return self.to(end, Some(if ch == '=' { Kind::Keyword } else if before.trim_end().ends_with('=') { Kind::String } else { Kind::Constant }));
        }
        if before.ends_with("url(") && !matches!(ch, '"' | '\'' | ')') {
            let end = rest.find(')').map_or(self.line.len(), |e| self.at + e);
            return self.to(end, Some(Kind::Type));
        }
        if word(ch) {
            let end = end_of(self.at);
            let keys = before.trim();
            if rule && matches!(&self.line[self.at..end], "and" | "or" | "not" | "only") || keys == "@keyframes" {
                return self.to(end, Some(if keys == "@keyframes" { Kind::Type } else { Kind::Keyword }));
            }
            let own = matches!(before.split(':').next().unwrap_or("").trim(), "transition" | "transition-property" | "animation" | "animation-name" | "font-family" | "grid-area" | "will-change") && !self.line[end..].starts_with('(') && !["ease", "linear", "step", "infinite", "forwards", "backwards", "both", "none", "alternate", "all", "normal", "inherit"].iter().any(|k| self.line[self.at..].starts_with(k));
            let kind = if declared || rule {
                (!own || !before.contains(':')).then_some(Kind::Constant)
            } else {
                Some(Kind::Tag)
            };
            return self.to(end, kind);
        }
        let spaced = before.ends_with(' ') && rest[ch.len_utf8()..].starts_with(' ');
        let kind = match ch {
            '&' => Some(Kind::Tag),
            '+' | '-' | '*' | '/' if declared && spaced && Self::open_at(before, '(', ')').is_some() => Some(Kind::Keyword),
            '>' | '+' | '~' | '*' if !declared && !rule => Some(Kind::Keyword),
            _ => None,
        };
        self.to(self.at + ch.len_utf8(), kind);
    }

    /// YAML's, TOML's and .env files' names and bare values; false: nothing of the kind here.
    pub(super) fn pair(&mut self) -> bool {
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
            // "=====": a line without a name.
            if name == 0 {
                return false;
            }
            self.to(self.at + name, kind);
            return true;
        }
        let ch = self.next();
        // An anchor and what points to it.
        if matches!(ch, '&' | '*') {
            self.to(self.at + 1, Some(Kind::Keyword));
            self.to(self.at + self.rest().find(|c: char| c.is_whitespace() || matches!(c, ',' | '}' | ']')).unwrap_or(self.rest().len()), None);
            return true;
        }
        if ch == '-' && rest[1..].starts_with([' ', '\t']) || matches!(ch, '{' | '}' | '[' | ']' | ',' | ':') {
            self.to(self.at + 1, None);
            return true;
        }
        if matches!(ch, '|' | '>') {
            self.to(self.at + 1, Some(Kind::Keyword));
            return true;
        }
        // A name: up to a colon with a blank after it.
        let colon = rest.match_indices(':').map(|(i, _)| i).find(|i| rest[i + 1..].is_empty() || rest[i + 1..].starts_with([' ', '\t']));
        let flow = before.contains(['{', '[']);
        if let Some(e) = colon.filter(|e| !rest[..*e].contains(" #") && !(flow && rest[..*e].contains([',', '}', ']'])) && !lang.quotes.contains(ch)).filter(|_| before.is_empty() || before.ends_with(['-', '{', ',', '['])) {
            self.to(self.at + e, Some(Kind::Tag));
            return true;
        }
        if lang.quotes.contains(ch) {
            return false;
        }
        let mut end = rest.find(" #").unwrap_or(rest.len());
        if flow {
            end = rest[..end].find([',', '}', ']']).unwrap_or(end);
        }
        let value = rest[..end].trim_end();
        let kind = if lang.blue.contains(&value) || value.parse::<f64>().is_ok() { Kind::Constant } else { Kind::String };
        self.to(self.at + value.len().max(ch.len_utf8()), Some(kind));
        true
    }
}
