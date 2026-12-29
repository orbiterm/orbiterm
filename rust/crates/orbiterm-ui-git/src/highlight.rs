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

use crate::languages::{Family, Params, lang};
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
    /// An escape inside a regular expression (`\.`): bold, in the tags' colour.
    Escape,
    /// A line a patch takes away.
    Gone,
}

pub fn style(kind: Kind) -> HighlightStyle {
    let token = match kind {
        Kind::Keyword => "a1",
        Kind::Constant => "a12",
        Kind::String => "a14",
        Kind::Func => "a13",
        Kind::Type => "a3",
        Kind::Tag => "a2",
        Kind::Comment => "a8",
        Kind::Escape => "a2",
        Kind::Gone => "a9",
    };
    HighlightStyle { color: Some(c(token)), font_weight: (kind == Kind::Escape).then_some(FontWeight::BOLD), ..Default::default() }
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

/// The colours a line of a style sheet names, and where: "#rgb", "#rrggbb", with or without an alpha, "rgb(…)", "rgba(…)".
pub fn swatches(line: &str) -> Vec<(usize, Hsla)> {
    let mut out = vec![];
    for (i, _) in line.match_indices('#') {
        let hex: String = line[i + 1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        if matches!(hex.len(), 3 | 4 | 6 | 8)
            && let Ok(color) = Rgba::try_from(format!("#{hex}").as_str())
        {
            out.push((i, color.into()));
        }
    }
    for (i, _) in line.match_indices("rgb") {
        let rest = line[i + 3..].trim_start_matches('a');
        let Some(inner) = rest.strip_prefix('(').and_then(|r| r.split_once(')')).map(|r| r.0) else { continue };
        let n: Vec<f32> = inner.split([',', ' ', '/']).filter_map(|p| p.trim().parse().ok()).collect();
        if let [r, g, b, more @ ..] = n.as_slice() {
            out.push((i, Rgba { r: r / 255.0, g: g / 255.0, b: b / 255.0, a: more.first().copied().unwrap_or(1.0) }.into()));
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
    match lang.family {
        Family::Markdown => markdown(line),
        Family::Diff => (diff(line), State::Code),
        _ => {
            let mut l = Lexer { line, lang, at: 0, runs: vec![], params: 0, command: true };
            l.go(&mut state);
            (l.runs, state)
        }
    }
}
