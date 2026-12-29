//! highlight.js's reader: goes through some code by the rules of a language, colours it, and counts how much it looks like it.
use super::rules::*;
use std::collections::HashMap;
use std::ops::Range;

/// The kinds of word the code's colours tell apart (the highlight.js classes messages.css colours).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tok {
    Keyword,
    Str,
    Number,
    Comment,
    Title,
    Type,
    Attr,
    Meta,
    Del,
}

fn tok_of(scope: &str) -> Option<Tok> {
    let (class, more) = scope.split_once('.').unwrap_or((scope, ""));
    Some(match class {
        "keyword" | "selector-tag" | "built_in" | "name" => Tok::Keyword,
        "string" | "regexp" | "addition" => Tok::Str,
        "number" | "literal" | "symbol" => Tok::Number,
        "comment" | "quote" => Tok::Comment,
        "title" if more.split('.').next() == Some("class") => Tok::Type,
        "title" | "section" | "selector-id" | "selector-class" => Tok::Title,
        "type" => Tok::Type,
        "attr" | "attribute" | "variable" | "template-variable" | "params" => Tok::Attr,
        "meta" | "doctag" => Tok::Meta,
        "deletion" => Tok::Del,
        _ => return None,
    })
}

/// The text as the rules' patterns expect it (packaging/highlight-rules.mjs): a byte for each letter, and where each one stands.
struct Plain {
    bytes: Vec<u8>,
    at: Vec<usize>,
}

impl Plain {
    fn new(code: &str) -> Plain {
        let mut p = Plain { bytes: Vec::with_capacity(code.len()), at: Vec::with_capacity(code.len() + 1) };
        for (i, c) in code.char_indices() {
            p.at.push(i);
            p.bytes.push(match c {
                '\0' => 1,
                '\r' => b'\n',
                c if c.is_ascii() => c as u8,
                c if c.is_whitespace() || c == '\u{feff}' => 0x0b,
                c if c.is_alphanumeric() => 2,
                _ => 1,
            });
        }
        p.at.push(code.len());
        p
    }
}

/// The coloured runs of some code. A language nobody knows leaves it plain.
pub fn highlight(code: &str, lang: &str) -> Vec<(Range<usize>, Tok)> {
    let Some((_, l)) = RULES.language(lang) else { return Vec::new() };
    let plain = Plain::new(code);
    let run = Reader::new(&plain.bytes, l, false, vec![l.top], None).read();
    run.map(|r| r.runs.into_iter().map(|(r, t)| (plain.at[r.start]..plain.at[r.end], t)).collect()).unwrap_or_default()
}

/// Which of the languages it looks like most, and how much: a tie goes to the first. One it can't be, for a thing that can't stand
/// in it, is out.
pub(super) fn best(code: &str, langs: &[&'static str]) -> Option<(&'static str, f32)> {
    let plain = Plain::new(code);
    let mut best = None;
    for name in langs {
        let Some((_, l)) = RULES.language(name).filter(|(_, l)| l.guessed) else { continue };
        let n = Reader::new(&plain.bytes, l, true, vec![l.top], None).read().map_or(0.0, |r| r.relevance);
        if best.is_none_or(|(_, m)| n > m) {
            best = Some((*name, n));
        }
    }
    best
}

/// What reading came to.
struct Done {
    runs: Vec<(Range<usize>, Tok)>,
    relevance: f32,
    /// The modes still open at the end: where a text of the same language goes on.
    open: Vec<usize>,
}

/// Where a pattern is found next, looking from a place on. It holds as long as the reader hasn't passed it.
struct Found {
    from: usize,
    next: Option<Range<usize>>,
}

struct Reader<'a> {
    text: &'a [u8],
    lang: &'static Language,
    /// What can't stand in a mode ends the reading (for a guess); else it is passed over.
    strict: bool,
    modes: Vec<usize>,
    /// The colour inside each open scope.
    colours: Vec<Option<Tok>>,
    /// Read, but not coloured yet.
    held: Range<usize>,
    found: HashMap<usize, Found>,
    /// The first group of what began a mode, for the modes that end with the same.
    begun: HashMap<usize, Option<&'a [u8]>>,
    seen: HashMap<&'static str, u32>,
    /// Where other languages inside this one had got to.
    inside: HashMap<&'static str, Vec<usize>>,
    runs: Vec<(Range<usize>, Tok)>,
    relevance: f32,
}

/// A rule that was found: its pattern, its place, what it means.
struct Hit {
    pattern: usize,
    range: Range<usize>,
    next: &'static Next,
    order: usize,
}

impl<'a> Reader<'a> {
    fn new(text: &'a [u8], lang: &'static Language, strict: bool, modes: Vec<usize>, colour: Option<Tok>) -> Self {
        let mut r = Reader {
            text,
            lang,
            strict,
            modes: Vec::new(),
            colours: vec![colour],
            held: 0..0,
            found: HashMap::new(),
            begun: HashMap::new(),
            seen: HashMap::new(),
            inside: HashMap::new(),
            runs: Vec::new(),
            relevance: 0.0,
        };
        for m in modes {
            r.open(&RULES.modes[m]);
            r.modes.push(m);
        }
        r
    }

    fn mode(&self) -> &'static Mode {
        &RULES.modes[self.modes.last().copied().unwrap_or(self.lang.top)]
    }

    /// Reads it all. None: it can't be this language (or the rules went round in circles).
    fn read(mut self) -> Option<Done> {
        let (mut at, mut turns) = (0, 0);
        // How many of the mode's rules have been tried at this very place and turned down.
        let mut tried = 0;
        let mut again = false;
        let mut last_begin = None;
        loop {
            turns += 1;
            if turns > 100_000 && turns > 3 * at {
                return None;
            }
            if !std::mem::take(&mut again) {
                tried = 0;
            }
            let Some(hit) = self.next(at, &mut tried) else { break };
            self.hold(at..hit.range.start);
            at = hit.range.start;
            let empty = hit.range.is_empty();
            if empty && last_begin == Some(at) && matches!(hit.next, Next::Other(Other::End)) {
                at = self.pass(at);
                continue;
            }
            last_begin = matches!(hit.next, Next::Begin(_)).then_some(at);
            match *hit.next {
                Next::Begin(id) if self.refused(id, &hit) => {
                    if tried == 0 {
                        at = self.pass(at);
                    } else {
                        again = true;
                    }
                }
                Next::Begin(id) => at += self.begin(id, &hit),
                Next::Other(Other::Illegal) if self.strict => return None,
                Next::Other(Other::Illegal) if empty => at = self.pass(at),
                Next::Other(what) => match self.ends(&hit).filter(|_| what == Other::End) {
                    Some(depth) => at += self.end(depth, &hit)?,
                    None => {
                        self.hold(hit.range.clone());
                        at = hit.range.end;
                    }
                },
            }
        }
        self.hold(at..self.text.len());
        self.flush();
        Some(Done { runs: self.runs, relevance: self.relevance, open: self.modes })
    }

    fn hold(&mut self, r: Range<usize>) {
        let r = r.start.min(self.text.len())..r.end.min(self.text.len());
        if self.held.is_empty() {
            self.held = r;
        } else if !r.is_empty() {
            self.held.end = r.end;
        }
    }

    /// Goes on by one letter.
    fn pass(&mut self, at: usize) -> usize {
        self.hold(at..at + 1);
        at + 1
    }

    /// The first rule of the mode that is found from here on; of two at one place, the one that comes first.
    fn next(&mut self, at: usize, tried: &mut usize) -> Option<Hit> {
        let mode = self.mode();
        let mut hit = self.first_of(mode, *tried, at);
        if *tried != 0 && hit.as_ref().is_none_or(|h| h.range.start != at) {
            hit = self.first_of(mode, 0, at + 1);
        }
        if let Some(h) = &hit {
            *tried += h.order + 1;
            if *tried == mode.rules.iter().filter(|(_, n)| matches!(n, Next::Begin(_))).count() {
                *tried = 0;
            }
        }
        hit
    }

    fn first_of(&mut self, mode: &'static Mode, skip: usize, at: usize) -> Option<Hit> {
        if at > self.text.len() {
            return None;
        }
        let mut hit: Option<Hit> = None;
        for (order, (pattern, next)) in mode.rules.iter().skip(skip).enumerate() {
            let Some(range) = self.find(*pattern, at) else { continue };
            if hit.as_ref().is_none_or(|h| range.start < h.range.start) {
                let here = range.start == at;
                hit = Some(Hit { pattern: *pattern, range, next, order });
                if here {
                    break;
                }
            }
        }
        hit
    }

    fn find(&mut self, pattern: usize, at: usize) -> Option<Range<usize>> {
        if let Some(f) = self.found.get(&pattern).filter(|f| f.from <= at && f.next.as_ref().is_none_or(|r| r.start >= at)) {
            return f.next.clone();
        }
        let next = RULES.pattern(pattern).find(self.text, at);
        self.found.insert(pattern, Found { from: at, next: next.clone() });
        next
    }

    /// A group of what was found.
    fn group(&self, hit: &Hit, n: usize) -> Option<Range<usize>> {
        RULES.pattern(hit.pattern).group(self.text, hit.range.start, n)
    }

    fn first_group(&self, hit: &Hit) -> Option<&'a [u8]> {
        self.group(hit, 1).map(|r| &self.text[r])
    }

    /// Whether what looks like a mode's beginning isn't one after all.
    fn refused(&self, id: usize, hit: &Hit) -> bool {
        let mode = &RULES.modes[id];
        if mode.not_after_dot && hit.range.start > 0 && self.text[hit.range.start - 1] == b'.' {
            return true;
        }
        match mode.on_begin {
            Some(OnBegin::First) => hit.range.start != 0,
            Some(OnBegin::Tag) => !self.is_tag(&hit.range),
            None => false,
        }
    }

    /// `<Name` or `<Name>` is a tag unless it goes on as a type's parameters do, or nothing closes it.
    fn is_tag(&self, name: &Range<usize>) -> bool {
        let rest = &self.text[name.end..];
        let has = |tag: &[u8]| rest.windows(tag.len()).any(|w| w == tag);
        match rest.first() {
            Some(b'<' | b',') => return false,
            Some(b'>') if !has(&[b"</", &self.text[name.start + 1..name.end]].concat()) => return false,
            _ => {}
        }
        let word = rest.trim_ascii_start();
        !(word.starts_with(b"=") || word.len() < rest.len() && word.strip_prefix(b"extends").is_some_and(|w| w.first().is_some_and(u8::is_ascii_whitespace)))
    }

    fn colour(&self) -> Option<Tok> {
        self.colours.last().copied().flatten()
    }

    fn colour_of(&self, scope: &str) -> Option<Tok> {
        tok_of(self.lang.scope(scope)).or(self.colour())
    }

    fn paint(&mut self, r: Range<usize>, colour: Option<Tok>) {
        let Some(t) = colour.filter(|_| !r.is_empty()) else { return };
        match self.runs.last_mut() {
            Some((last, had)) if *had == t && last.end == r.start => last.end = r.end,
            _ => self.runs.push((r, t)),
        }
    }

    fn open(&mut self, mode: &'static Mode) {
        if let Some(s) = &mode.scope {
            self.colours.push(self.colour_of(s));
        }
    }

    /// Colours what was held: its words, or the language that is inside.
    fn flush(&mut self) {
        let held = std::mem::replace(&mut self.held, 0..0);
        if held.is_empty() {
            return;
        }
        let mode = self.mode();
        match &mode.sub {
            Some(name) => self.read_inside(name, held, mode),
            None => self.words(held, mode),
        }
    }

    fn read_inside(&mut self, name: &'static str, held: Range<usize>, mode: &Mode) {
        let colour = self.colour();
        let Some((_, l)) = RULES.language(name) else { return self.paint(held, colour) };
        let open = self.inside.get(name).cloned().unwrap_or_else(|| vec![l.top]);
        let Some(done) = Reader::new(&self.text[held.clone()], l, false, open, colour).read() else { return self.paint(held, colour) };
        self.inside.insert(name, done.open);
        if mode.relevance > 0.0 {
            self.relevance += done.relevance;
        }
        for (r, t) in done.runs {
            self.paint(held.start + r.start..held.start + r.end, Some(t));
        }
    }

    fn words(&mut self, held: Range<usize>, mode: &'static Mode) {
        let colour = self.colour();
        let Some(word) = mode.word.map(|w| RULES.pattern(w)) else { return self.paint(held, colour) };
        let known = mode.by_word();
        let (text, mut done, mut at) = (&self.text[held.clone()], 0, 0);
        while let Some(m) = word.find(text, at) {
            at = m.end.max(m.start + 1);
            let w = &text[m.clone()];
            let lower;
            let w = if self.lang.any_case {
                lower = w.to_ascii_lowercase();
                &lower[..]
            } else {
                w
            };
            let Some((w, (scope, relevance))) = std::str::from_utf8(w).ok().and_then(|w| known.get_key_value(w)) else { continue };
            let n = self.seen.entry(w).or_default();
            *n += 1;
            // A word that comes again and again says no more after a while.
            if *n <= 7 {
                self.relevance += *relevance as f32;
            }
            if !scope.starts_with('_') {
                self.paint(held.start + done..held.start + m.start, colour);
                self.paint(held.start + m.start..held.start + m.end, self.colour_of(scope));
                done = m.end;
            }
        }
        self.paint(held.start + done..held.end, colour);
    }

    fn groups(&mut self, scopes: &'static [(usize, Option<String>)], hit: &Hit) {
        for (n, scope) in scopes {
            let Some(r) = self.group(hit, *n) else { continue };
            match scope {
                Some(s) => self.paint(r, self.colour_of(s)),
                None => self.words(r, self.mode()),
            }
        }
    }

    /// Goes into a mode. How far the reader goes on.
    fn begin(&mut self, id: usize, hit: &Hit) -> usize {
        let mode = &RULES.modes[id];
        // Every mode that needs it at its end begins with it.
        if mode.on_end == Some(OnEnd::Same) {
            let first = self.first_group(hit);
            self.begun.insert(id, first);
        }
        if mode.skip {
            self.hold(hit.range.clone());
        } else {
            if mode.exclude_begin {
                self.hold(hit.range.clone());
            }
            self.flush();
            if !mode.return_begin && !mode.exclude_begin {
                self.held = hit.range.clone();
            }
        }
        self.enter(id, hit);
        if mode.return_begin { 0 } else { hit.range.len() }
    }

    fn enter(&mut self, id: usize, hit: &Hit) {
        let mode = &RULES.modes[id];
        self.open(mode);
        match &mode.begin_scope {
            Some(Scopes::All(s)) => {
                let held = std::mem::replace(&mut self.held, 0..0);
                self.paint(held, self.colour_of(s));
            }
            Some(Scopes::Groups(g)) => {
                self.groups(g, hit);
                self.held = 0..0;
            }
            None => {}
        }
        self.modes.push(id);
    }

    /// Which open mode ends here, by how deep it is.
    fn ends(&self, hit: &Hit) -> Option<usize> {
        let rest = &self.text[hit.range.start..];
        for depth in (0..self.modes.len()).rev() {
            let id = self.modes[depth];
            let mode = &RULES.modes[id];
            let here = mode.end.is_some_and(|e| RULES.pattern(e).begins(rest));
            if here && (mode.on_end.is_none() || self.begun.get(&id).copied().flatten() == self.first_group(hit)) {
                return (0..=depth).rev().find(|d| *d == 0 || !RULES.modes[self.modes[*d]].ends_parent);
            }
            if !mode.ends_with_parent {
                break;
            }
        }
        None
    }

    /// Leaves the modes down to that one. None: the language itself would end, which no rule means.
    fn end(&mut self, depth: usize, hit: &Hit) -> Option<usize> {
        let last = self.mode();
        match &last.end_scope {
            Some(Scopes::All(s)) => {
                self.flush();
                self.paint(hit.range.clone(), self.colour_of(s));
            }
            Some(Scopes::Groups(g)) => {
                self.flush();
                self.groups(g, hit);
            }
            None if last.skip => self.hold(hit.range.clone()),
            None => {
                if !last.return_end && !last.exclude_end {
                    self.hold(hit.range.clone());
                }
                self.flush();
                if last.exclude_end {
                    self.held = hit.range.clone();
                }
            }
        }
        let mut starts = None;
        while self.modes.len() > depth {
            let mode = self.mode();
            if mode.scope.is_some() {
                self.colours.pop();
            }
            if !mode.skip && mode.sub.is_none() {
                self.relevance += mode.relevance;
            }
            starts = mode.starts;
            self.modes.pop();
        }
        if self.modes.is_empty() {
            return None;
        }
        if let Some(id) = starts {
            self.enter(id, hit);
        }
        Some(if last.return_end { 0 } else { hit.range.len() })
    }
}
