//! Syntax colours without a web view. The original runs VS Code's TextMate grammars (git-editor.js); this is a small lexer that
//! reads each language by its table (languages.rs) and gives words the colours those grammars give them, in the
//! terminals' colours (`ROLE`): keywords and operators a1, constants a12, strings a14, functions a13, types and parameters a3, tags a2, comments a8.

mod lexer;
mod plain;

use lexer::*;
use plain::*;
use gpui::*;
use orbiterm_ui::c;
use std::ops::Range;

use crate::languages::{Family, Params, SQL_CALLS, lang};
pub use crate::languages::{Lang, by_name, label_of, language_of};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Keyword,
    Constant,
    String,
    Func,
    Type,
    Tag,
    Comment,
    /// Markdown's: a title, **bold**, *italic*, ~~gone~~ and an address.
    Heading,
    Bold,
    Italic,
    Strike,
    Link,
    /// An escape inside a regular expression (`\.`): bold, in the tags' colour.
    Escape,
    /// Its set of letters (`[a-z]`) and how often (`{2}`): what is in brackets there is text. So it is between Markdown's backticks.
    Raw,
    Times,
    /// A line a patch takes away.
    Gone,
    /// What a JSON file can't have: a word without quotes.
    Wrong,
}

impl Kind {
    /// What stands there is text, not code: its brackets are none.
    pub fn is_text(self) -> bool {
        matches!(self, Kind::Comment | Kind::String | Kind::Escape | Kind::Raw | Kind::Times)
    }
}

pub fn style(kind: Kind) -> HighlightStyle {
    let token = match kind {
        Kind::Bold => return FontWeight::BOLD.into(),
        Kind::Italic => return FontStyle::Italic.into(),
        Kind::Strike => return HighlightStyle { strikethrough: Some(StrikethroughStyle { thickness: px(1.0), color: None }), ..Default::default() },
        Kind::Link => return HighlightStyle { underline: Some(UnderlineStyle { thickness: px(1.0), ..Default::default() }), ..Default::default() },
        Kind::Keyword | Kind::Times => "a1",
        Kind::Constant | Kind::Heading | Kind::Raw => "a12",
        Kind::String => "a14",
        Kind::Func => "a13",
        Kind::Type => "a3",
        Kind::Tag => "a2",
        Kind::Comment => "a8",
        Kind::Escape => "a2",
        Kind::Gone => "a9",
        Kind::Wrong => return HighlightStyle { color: Some(c("a9")), font_style: Some(FontStyle::Italic), ..Default::default() },
    };
    HighlightStyle { color: Some(c(token)), font_weight: matches!(kind, Kind::Escape | Kind::Heading).then_some(FontWeight::BOLD), ..Default::default() }
}

/// A comment that starts with a tag of the user's Better Comments has its colour (git-editor.js `BETTER`).
pub fn better(line: &str, runs: &[Run]) -> Option<HighlightStyle> {
    let comment: String = runs.iter().filter(|(_, k)| *k == Kind::Comment).filter_map(|(r, _)| line.get(r.clone())).collect();
    let mut rest = comment.trim_start();
    rest = ["//", "#", "<!--", "--"].iter().find_map(|p| rest.strip_prefix(p)).unwrap_or_else(|| match rest.strip_prefix('/') {
        Some(r) if r.starts_with('*') => r.trim_start_matches('*'),
        _ => rest.strip_prefix('*').unwrap_or(rest),
    });
    let rest = rest.strip_prefix([' ', '\t']).unwrap_or(rest).to_lowercase();
    let (color, strike) = if rest.starts_with('!') {
        (0xff2d00, false)
    } else if rest.starts_with('?') {
        (0x3498db, false)
    } else if rest.starts_with("//") {
        (0x474747, true)
    } else if rest.starts_with("todo") {
        (0xff8c00, false)
    } else if rest.starts_with('*') {
        (0x98c379, false)
    } else {
        return None;
    };
    let strikethrough = strike.then(|| StrikethroughStyle { thickness: px(1.0), color: None });
    Some(HighlightStyle { color: Some(rgb(color).into()), strikethrough, ..Default::default() })
}

pub fn is_css(path: &str) -> bool {
    path.rsplit_once('.').is_some_and(|(_, e)| ["css", "scss", "less"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// The colours a line of a style sheet names, and where: "#rgb", "#rrggbb", with or without an alpha, "rgb(…)", "hsl(…)".
pub fn swatches(line: &str) -> Vec<(usize, Hsla)> {
    let mut out = vec![];
    for (i, _) in line.match_indices('#') {
        let hex: String = line[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
        if matches!(hex.len(), 3 | 4 | 6 | 8)
            && let Ok(color) = Rgba::try_from(format!("#{hex}").as_str())
        {
            out.push((i, color.into()));
        }
    }
    for (name, i) in ["rgb", "hsl"].iter().flat_map(|name| line.match_indices(name).map(move |(i, _)| (*name, i))) {
        let rest = line[i + 3..].strip_prefix('a').unwrap_or(&line[i + 3..]);
        let Some(inner) = rest.strip_prefix('(').and_then(|r| r.split_once(')')).map(|r| r.0) else { continue };
        // A number, or a part of a hundred of what is the whole for it.
        let part = |text: &str, whole: f32| match text.strip_suffix('%') {
            Some(n) => n.parse::<f32>().ok().map(|n| n / 100.0),
            None => text.trim_end_matches("deg").parse::<f32>().ok().map(|n| n / whole),
        };
        let texts: Vec<&str> = inner.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
        let [x, y, z, more @ ..] = texts.as_slice() else { continue };
        let whole = if name == "rgb" { [255.0, 255.0, 255.0] } else { [360.0, 100.0, 100.0] };
        if let (Some(x), Some(y), Some(z), Some(a)) = (part(x, whole[0]), part(y, whole[1]), part(z, whole[2]), more.first().map_or(Some(1.0), |a| part(a, 1.0))) {
            out.push((i, if name == "rgb" { Rgba { r: x, g: y, b: z, a }.into() } else { hsla(x, y, z, a) }));
        }
    }
    out.sort_by_key(|(i, _)| *i);
    out
}

/// What a line starts in.
#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Code,
    /// Inside a block comment.
    Block,
    /// Inside a documentation comment, whose tags have colours.
    Doc,
    /// In the text a shell script gives a command, up to a line of this word (`shell::mark`).
    Here(u32),
    /// In a text of YAML's, which goes on while the lines are further in than this.
    Scalar(usize),
    /// Inside a string that goes over the lines: the quote (a backtick, or the first of a triple quote).
    Multi(char, bool),
    /// Inside a tag of a page.
    Tag,
    /// Code of another language in a page or a Markdown file.
    Inner(Option<&'static Lang>),
}

/// One run of coloured text on a line: bytes of the line.
pub type Run = (Range<usize>, Kind);

/// The runs of every line, a line's state going on into the next.
pub fn lex(text: &str, lang: &'static Lang) -> Vec<Vec<Run>> {
    let mut out = Vec::new();
    let mut state = State::Code;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let (runs, next) = lex_line(line, lang, state);
        out.push(runs);
        state = next;
    }
    out
}

/// How far in a line begins.
fn leading(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// A line longer than this has no colours (VS Code's `editor.maxTokenizationLineLength`).
pub const LONG: usize = 20_000;

pub fn lex_line(line: &str, lang: &'static Lang, mut state: State) -> (Vec<Run>, State) {
    if line.len() > LONG {
        return (vec![], state);
    }
    if let State::Inner(inner) = state {
        let fence = lang.family == Family::Markdown;
        let ends = if fence { line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") } else { line.contains("</script") || line.contains("</style") };
        if !ends {
            return (inner.map_or(vec![], |l| lex_line(line, l, State::Code).0), state);
        }
        if fence {
            return (vec![], State::Code);
        }
        state = State::Code;
    }
    if let State::Scalar(edge) = state {
        if line.trim().is_empty() || leading(line) > edge {
            return (vec![(0..line.len(), Kind::String)], state);
        }
        state = State::Code;
    }
    match lang.family {
        Family::Markdown => markdown(line),
        Family::Diff => (diff(line), State::Code),
        _ => {
            let mut l = Lexer::new(line, lang);
            l.go(&mut state);
            (l.runs, state)
        }
    }
}
