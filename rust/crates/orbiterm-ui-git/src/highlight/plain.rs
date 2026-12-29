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
        return whole(Kind::Constant);
    }
    if t.starts_with('>') {
        return whole(Kind::Tag);
    }
    if t.len() > 2 && ['-', '*', '_'].iter().any(|c| t.trim_end().chars().all(|x| x == *c)) {
        return whole(Kind::Constant);
    }
    let mut runs: Vec<Run> = vec![];
    let digits = t.bytes().take_while(u8::is_ascii_digit).count();
    if t.starts_with("- ") || t.starts_with("* ") || t.starts_with("+ ") {
        runs.push((at..at + 1, Kind::Type));
    } else if digits > 0 && t[digits..].starts_with(". ") {
        runs.push((at..at + digits + 1, Kind::Type));
    }
    // `code` and [a link](…).
    let mut i = runs.last().map_or(at, |r| r.0.end);
    while let Some(p) = line[i..].find(['`', '[']) {
        let from = i + p;
        let (end, kind) = if line.as_bytes()[from] == b'`' {
            let ticks = line[from..].bytes().take_while(|b| *b == b'`').count();
            match line[from + ticks..].find(&"`".repeat(ticks)) {
                Some(e) => (from + ticks + e + ticks, Some(from..from + ticks + e + ticks)),
                None => (from + ticks, None),
            }
        } else {
            match line[from..].find("](") {
                Some(e) if !line[from + 1..from + e].contains(['[', '`']) => (from + e + 1, Some(from + 1..from + e)),
                _ => (from + 1, None),
            }
        };
        if let Some(r) = kind {
            let kind = if line.as_bytes()[from] == b'`' { Kind::Constant } else { Kind::String };
            runs.push((r, kind));
        }
        i = end;
    }
    (runs, State::Code)
}
