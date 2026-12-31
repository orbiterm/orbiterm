//! highlight.js's rules, as `packaging/highlight-rules.mjs` writes them down (data/highlight.json).
use fancy_regex::{BytesMode, Regex, RegexBuilder, RegexInput};
use serde::Deserialize;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::{LazyLock, OnceLock};

#[derive(Deserialize)]
pub(super) struct Rules {
    languages: HashMap<String, Language>,
    aliases: HashMap<String, String>,
    patterns: Vec<String>,
    pub(super) modes: Vec<Mode>,
    #[serde(skip)]
    made: Vec<OnceLock<Pattern>>,
}

#[derive(Deserialize)]
pub(super) struct Language {
    #[serde(default)]
    pub(super) any_case: bool,
    /// Whether a guess may name it.
    #[serde(default = "yes")]
    pub(super) guessed: bool,
    /// Scopes it calls by another name.
    #[serde(default)]
    names: HashMap<String, String>,
    pub(super) top: usize,
}

fn yes() -> bool {
    true
}

/// A state the reader can be in: inside a string, a comment, a function's parameters.
#[derive(Deserialize)]
pub(super) struct Mode {
    pub(super) scope: Option<String>,
    pub(super) begin_scope: Option<Scopes>,
    pub(super) end_scope: Option<Scopes>,
    pub(super) end: Option<usize>,
    /// Scope, relevance, the words.
    #[serde(default)]
    words: Vec<(String, u32, String)>,
    pub(super) word: Option<usize>,
    pub(super) relevance: f32,
    /// The language its text is in.
    pub(super) sub: Option<String>,
    pub(super) starts: Option<usize>,
    #[serde(default)]
    pub(super) not_after_dot: bool,
    pub(super) on_begin: Option<OnBegin>,
    pub(super) on_end: Option<OnEnd>,
    #[serde(default)]
    pub(super) skip: bool,
    #[serde(default)]
    pub(super) exclude_begin: bool,
    #[serde(default)]
    pub(super) return_begin: bool,
    #[serde(default)]
    pub(super) exclude_end: bool,
    #[serde(default)]
    pub(super) return_end: bool,
    #[serde(default)]
    pub(super) ends_parent: bool,
    #[serde(default)]
    pub(super) ends_with_parent: bool,
    /// What ends it, begins another or can't stand in it, in the order they are tried.
    pub(super) rules: Vec<(usize, Next)>,
    #[serde(skip)]
    by_word: OnceLock<HashMap<&'static str, (&'static str, u32)>>,
}

/// The scope of what begins or ends a mode, or of each group in it.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Scopes {
    All(String),
    Groups(Vec<(usize, Option<String>)>),
}

#[derive(Clone, Copy, Deserialize)]
#[serde(untagged)]
pub(super) enum Next {
    Begin(usize),
    Other(Other),
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Other {
    End,
    Illegal,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum OnBegin {
    /// Only at the very start of the text.
    First,
    /// `<Name>` in JavaScript, when it is a tag and not a type.
    Tag,
}

#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum OnEnd {
    /// Its first group is what the beginning's was.
    Same,
}

pub(super) enum Pattern {
    Regex(Regex),
    /// `\b(one|another|…)\b`: CSS has hundreds of them, which takes a regular expression a hundred times as long.
    Words { any_case: bool, place: HashMap<String, usize>, longest: usize },
    Never,
}

impl Pattern {
    fn new(source: &str) -> Pattern {
        let (any_case, plain) = source.strip_prefix("(?i)").map_or((false, source), |s| (true, s));
        let words = plain.strip_prefix(r"\b(").and_then(|s| s.strip_suffix(r")\b")).map(|s| s.replace(r"\-", "-"));
        if let Some(words) = words.filter(|w| w.contains('|') && w.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'|')) {
            let mut place = HashMap::new();
            for (n, w) in words.split('|').enumerate() {
                place.entry(if any_case { w.to_ascii_lowercase() } else { w.to_owned() }).or_insert(n);
            }
            return Pattern::Words { any_case, longest: place.keys().map(String::len).max().unwrap_or(0), place };
        }
        match RegexBuilder::new(source).multi_line(true).bytes_mode(BytesMode::Ascii).build() {
            Ok(r) => Pattern::Regex(r),
            Err(e) => {
                tracing::error!("a pattern of the code's colours: {e}");
                Pattern::Never
            }
        }
    }

    /// The first match from `at` on.
    pub(super) fn find(&self, text: &[u8], at: usize) -> Option<Range<usize>> {
        match self {
            Pattern::Regex(r) => r.find_from_pos(text, at).ok().flatten().map(|m| m.range()),
            Pattern::Words { any_case, place, longest } => {
                let word = |i: usize| text.get(i).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
                let edge = |i: usize| (i > 0 && word(i - 1)) != word(i);
                (at..text.len()).filter(|i| edge(*i)).find_map(|i| {
                    let ends = (i + 1..=text.len().min(i + longest)).take_while(|j| word(*j - 1) || text[*j - 1] == b'-').filter(|j| edge(*j));
                    let known = ends.filter_map(|j| {
                        let w = std::str::from_utf8(&text[i..j]).ok()?;
                        let n = if *any_case { place.get(&w.to_ascii_lowercase()) } else { place.get(w) }?;
                        Some((*n, j))
                    });
                    known.min().map(|(_, j)| i..j)
                })
            }
            Pattern::Never => None,
        }
    }

    /// Whether the text begins with it.
    pub(super) fn begins(&self, text: &[u8]) -> bool {
        match self {
            Pattern::Regex(r) => matches!(r.find_input(RegexInput::new(text).anchored(true)), Ok(Some(_))),
            _ => self.find(text, 0).is_some_and(|r| r.start == 0),
        }
    }

    /// A group of the match that begins at `at`.
    pub(super) fn group(&self, text: &[u8], at: usize, n: usize) -> Option<Range<usize>> {
        let Pattern::Regex(r) = self else { return None };
        r.captures_input(RegexInput::new(text).from_pos(at).anchored(true)).ok()??.get(n).map(|m| m.range())
    }
}

impl Mode {
    pub(super) fn by_word(&'static self) -> &'static HashMap<&'static str, (&'static str, u32)> {
        self.by_word.get_or_init(|| self.words.iter().flat_map(|(scope, n, l)| l.split(' ').map(|w| (w, (scope.as_str(), *n)))).collect())
    }
}

impl Language {
    pub(super) fn scope<'a>(&'a self, name: &'a str) -> &'a str {
        self.names.get(name).map_or(name, String::as_str)
    }
}

impl Rules {
    pub(super) fn language(&'static self, name: &str) -> Option<(&'static str, &'static Language)> {
        let name = name.to_lowercase();
        self.languages.get_key_value(&name).or_else(|| self.languages.get_key_value(self.aliases.get(&name)?)).map(|(n, l)| (n.as_str(), l))
    }

    pub(super) fn pattern(&self, id: usize) -> &Pattern {
        self.made[id].get_or_init(|| Pattern::new(&self.patterns[id]))
    }
}

pub(super) static RULES: LazyLock<Rules> = LazyLock::new(|| {
    let mut r: Rules = serde_json::from_str(include_str!("../../data/highlight.json")).expect("the rules are made with the program");
    r.made = r.patterns.iter().map(|_| OnceLock::new()).collect();
    r
});
