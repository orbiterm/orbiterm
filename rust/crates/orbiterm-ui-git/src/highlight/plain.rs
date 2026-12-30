//! The lines that are no language of their own: a diff's and Markdown's.
use super::*;

pub(super) fn diff(line: &str) -> Vec<Run> {
    let kind = if let Some(rest) = line.strip_prefix("@@") {
        let end = rest.find("@@").map_or(line.len(), |i| i + 4);
        return vec![(0..end, Kind::Func)];
    } else if line.starts_with('+') {
        Kind::Tag
    } else if line.starts_with('-') {
        Kind::Gone
    } else if line.starts_with("diff ") {
        Kind::Constant
    } else {
        return vec![];
    };
    vec![(0..line.len(), kind)]
}

pub(super) fn markdown(line: &str) -> (Vec<Run>, State) {
    let t = line.trim_start();
    let at = line.len() - t.len();
    let whole = |kind| (vec![(at..line.len(), kind)], State::Code);
    if let Some(name) = t.strip_prefix("```").or_else(|| t.strip_prefix("~~~")).filter(|n| !n.contains('`')) {
        let name = name.trim().split([' ', '{', ',']).next().unwrap_or("");
        return (vec![], State::Inner(if name.is_empty() { None } else { by_name(name) }));
    }
    let level = t.bytes().take_while(|b| *b == b'#').count();
    if (1..=6).contains(&level) && t[level..].starts_with(' ') {
        return whole(Kind::Heading);
    }
    if t.len() > 2 && ['-', '*', '_'].iter().any(|c| t.trim_end().chars().all(|x| x == *c)) {
        return whole(Kind::Heading);
    }
    if t.starts_with('>') {
        return (words(line, at..line.len(), Some(Kind::Tag)), State::Code);
    }
    let mut runs: Vec<Run> = vec![];
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
        runs.push((at..at + 1, Kind::Type));
    } else if digits > 0 && t[digits..].starts_with(". ") {
        runs.push((at..at + digits + 1, Kind::Type));
    }
    let from = runs.last().map_or(at, |r| r.0.end);
    // [name]: address
    if let Some((name, to)) = t.strip_prefix('[').and_then(|r| r.split_once("]: ")).filter(|(name, _)| !name.is_empty() && !name.contains(']')) {
        let to = line.len() - to.len();
        return (vec![(at + 1..at + 1 + name.len(), Kind::String), (to..line.trim_end().len().max(to), Kind::Link)], State::Code);
    }
    runs.extend(words(line, from..line.len(), None));
    (runs, State::Code)
}

/// The runs of a text: `code`, [links](…), **bold**, *italic*, ~~gone~~, tags; the rest is `rest`.
fn words(line: &str, all: Range<usize>, rest: Option<Kind>) -> Vec<Run> {
    let mut runs: Vec<Run> = vec![];
    let (mut at, mut plain) = (all.start, all.start);
    while let Some(p) = line[at..all.end].find(['`', '[', '*', '_', '~', '<', '&']) {
        let from = at + p;
        let Some((parts, end)) = word(line, from, all.end) else {
            let sign = line.as_bytes()[from];
            at = from + line[from..all.end].bytes().take_while(|b| *b == sign).count();
            continue;
        };
        if let Some(kind) = rest.filter(|_| from > plain) {
            runs.push((plain..from, kind));
        }
        runs.extend(parts);
        (at, plain) = (end, end);
    }
    if let Some(kind) = rest.filter(|_| all.end > plain) {
        runs.push((plain..all.end, kind));
    }
    runs
}

/// What begins at `from`, and where it ends. None: the sign stands for itself.
fn word(line: &str, from: usize, end: usize) -> Option<(Vec<Run>, usize)> {
    let text = &line[from..end];
    let first = text.chars().next()?;
    let signs = text.chars().take_while(|c| *c == first).count();
    match first {
        '`' => {
            let close = from + signs + text[signs..].find(&text[..signs])? + signs;
            Some((vec![(from..close, Kind::Raw)], close))
        }
        // [text](address "title")
        '[' => {
            let close = text.find("](").filter(|e| !text[1..*e].contains('['))?;
            let mut runs = words(line, from + 1..from + close, Some(Kind::String));
            let to = from + close + 2;
            let shut = to + line[to..end].find(')')?;
            let address = line[to..shut].find(' ').map_or(shut, |e| to + e);
            runs.extend((to < address).then_some((to..address, Kind::Link)));
            if address < shut {
                runs.push((address + 1..shut, Kind::String));
            }
            Some((runs, shut + 1))
        }
        '*' | '_' | '~' => {
            let kind = match (first, signs) {
                ('~', 2) => Kind::Strike,
                ('*' | '_', 1) => Kind::Italic,
                ('*' | '_', 2) => Kind::Bold,
                _ => return None,
            };
            let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
            let inner = &text[signs..];
            // a_name_like_this has no italics.
            if inner.starts_with(char::is_whitespace) || first == '_' && letter(line[..from].chars().next_back()) {
                return None;
            }
            let close = inner.match_indices(&text[..signs]).map(|(i, _)| i).find(|i| {
                let after = inner[i + signs..].chars().next();
                *i > 0 && !inner[..*i].ends_with(char::is_whitespace) && after != Some(first) && !(first == '_' && letter(after))
            })?;
            let shut = from + signs + close + signs;
            let mut runs = vec![(from..from + signs, kind)];
            runs.extend(words(line, from + signs..shut - signs, Some(kind)));
            runs.push((shut - signs..shut, kind));
            Some((runs, shut))
        }
        '<' => {
            let shut = text.find('>')?;
            let inner = &text[1..shut];
            if inner.contains("://") {
                return Some((vec![(from + 1..from + shut, Kind::Link)], from + shut + 1));
            }
            let skip = 1 + usize::from(inner.starts_with('/'));
            let name = text[skip..].find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(0);
            let mut lexer = Lexer::new(&line[..from + shut + 1], lang("html")?);
            (lexer.at, lexer.command) = (from, false);
            lexer.go(&mut State::Code);
            (name > 0).then_some((lexer.runs, from + shut + 1))
        }
        '&' => {
            let shut = text.find(';').filter(|e| *e > 1 && text[1..*e].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'#'))?;
            Some((vec![(from..from + shut + 1, Kind::Keyword)], from + shut + 1))
        }
        _ => None,
    }
}
