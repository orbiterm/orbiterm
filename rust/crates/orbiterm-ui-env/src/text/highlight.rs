//! The colours of a .env text: names, values, brackets, interpolation, numbers.
use super::*;

pub(super) struct NoStyles;

impl HighlightStyleResolver for NoStyles {
    fn style(&self, _: &str) -> Option<HighlightStyle> {
        None
    }
}

pub(super) fn editor_style(finding: bool, focused: bool) -> InputEditorStyle {
    InputEditorStyle {
        foreground: c("code-fg"),
        muted_foreground: c("a8"),
        background: c("code-bg"),
        border: hair(),
        selection: if finding { ca("amber", 0.33) } else { ca("selection", if focused { 0.33 } else { 0.18 }) },
        caret: c("code-cursor"),
        diagnostics: DiagnosticColors { error: c("red"), warning: c("amber"), info: c("sky"), hint: c("dim") },
        highlight_styles: Arc::new(NoStyles),
        editor_invisible: Some(c("code-fg").opacity(0.15)),
        editor_active_line: Some(c("code-fg").opacity(0.04)),
        ..InputEditorStyle::default()
    }
}

/// The text as the grammar and the minimap read it, and how deep in brackets each line starts.
#[derive(Default)]
pub(super) struct Doc {
    pub(super) text: Rope,
    pub(super) starts: Vec<u32>,
}

/// VS Code's dotenv grammar, over the lines that are drawn.
pub(super) struct Dotenv {
    pub(super) doc: Rc<RefCell<Doc>>,
}

/// The colours of the brackets one inside the other (`editorBracketHighlight.foreground1…6`).
pub(super) const BRACKETS: [Token; 6] = ["a12", "a2", "a3", "a9", "a13", "a14"];

/// A longer text has no coloured brackets.
pub(super) const BRACKETS_UP_TO: usize = 300_000;

pub(super) type Token = &'static str;

/// The colour of each byte of a line ("": plain text), and where the line is a comment or a string: brackets there aren't
/// brackets of code.
pub(super) fn line_colors(line: &str) -> (Vec<Token>, Vec<Range<usize>>) {
    let mut quoted: Vec<Range<usize>> = vec![];
    let mut out = vec![""; line.len()];
    let space = |s: &str| s.chars().next().filter(|c| c.is_whitespace()).map_or(0, char::len_utf8);
    let lead = space(line);
    let key = |out: &mut Vec<Token>, from: usize, to: usize| {
        let part = &line[from..to];
        let export = part.find("export").filter(|i| part[i + 6..].starts_with(char::is_whitespace)).filter(|i| *i == 0).map_or(0, |_| 6 + space(&part[6..]));
        out[from..from + export].fill("a1");
        out[from + export..to].fill("a3");
    };
    if line[lead..].starts_with('#') || line.starts_with('#') {
        let from = if line.starts_with('#') { 0 } else { lead };
        out[from..].fill("a8");
        quoted.push(from..line.len());
        return (out, quoted);
    }
    let Some(eq) = line.find('=') else { return (out, quoted) };
    out[eq] = "a1";
    if let Some((num, comment)) = number(line, eq) {
        key(&mut out, 0, eq);
        out[num].fill("a12");
        if let Some(at) = comment {
            out[at..].fill("a8");
            quoted.push(at..line.len());
        }
        return (out, quoted);
    }
    let end = eq - line[..eq].chars().next_back().filter(|c| c.is_whitespace()).map_or(0, char::len_utf8);
    key(&mut out, lead.min(end), end);
    // The value: what starts first wins, up to its last end, as TextMate looks for them.
    let mut at = eq + 1;
    while at < line.len() {
        let rest = &line[at..];
        let whole = |open: &str, close: &str| {
            let i = rest.find(open)?;
            let end = rest.rfind(close).filter(|e| *e >= i + open.len())?;
            Some((i, end + close.len()))
        };
        let found = [rest.find('#').map(|i| (i, rest.len(), 0)), whole("\"", "\"").map(|(a, b)| (a, b, 1)), whole("'", "'").map(|(a, b)| (a, b, 2)), whole("${", "}").map(|(a, b)| (a, b, 3))];
        let Some((a, b, kind)) = found.into_iter().flatten().min_by_key(|f| f.0) else { break };
        let (a, b) = (at + a, at + b);
        match kind {
            0 => out[a..b].fill("a8"),
            1 => {
                out[a..b].fill("a14");
                in_string(line, a + 1, b - 1, &mut out);
            }
            2 => out[a..b].fill("a14"),
            _ => interpolation(a, b, "a3", &mut out),
        }
        if kind < 3 {
            quoted.push(a..b);
        }
        at = b;
    }
    (out, quoted)
}

/// The brackets of code on a line: where each is, and how deep (from `depth` on). The depth after the line.
pub(super) fn brackets(line: &str, quoted: &[Range<usize>], mut depth: u32) -> (Vec<(usize, u32)>, u32) {
    let mut out = vec![];
    for (i, b) in line.bytes().enumerate() {
        if !matches!(b, b'(' | b'[' | b'{' | b')' | b']' | b'}') || quoted.iter().any(|q| q.contains(&i)) {
            continue;
        }
        if matches!(b, b'(' | b'[' | b'{') {
            out.push((i, depth));
            depth += 1;
        } else {
            depth = depth.saturating_sub(1);
            out.push((i, depth));
        }
    }
    (out, depth)
}

pub(super) fn interpolation(a: usize, b: usize, name: Token, out: &mut [Token]) {
    out[a..a + 2].fill("a1");
    out[a + 2..b - 1].fill(name);
    out[b - 1] = "a1";
}

/// Inside double quotes: `${NAME}` and the escapes.
pub(super) fn in_string(line: &str, mut at: usize, end: usize, out: &mut [Token]) {
    while at < end {
        let rest = &line[at..end];
        let var = rest.find("${").and_then(|i| rest.rfind('}').filter(|e| *e >= i + 2).map(|e| (i, e + 1)));
        let escape = rest.match_indices('\\').find_map(|(i, _)| {
            let next = rest.as_bytes().get(i + 1)?;
            let hex = rest.as_bytes().get(i + 2..i + 6).is_some_and(|h| h.iter().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(b)));
            if b"nrtfb\"'\\".contains(next) { Some((i, i + 2)) } else { (*next == b'u' && hex).then_some((i, i + 6)) }
        });
        match (var, escape) {
            (Some((a, b)), e) if e.is_none_or(|e| a < e.0) => {
                interpolation(at + a, at + b, "a12", out);
                at += b;
            }
            (_, Some((a, b))) => {
                out[at + a..at + b].fill("a1");
                at += b;
            }
            _ => break,
        }
    }
}

/// `NAME = 12.5 # words`: where the number is, and the comment.
pub(super) fn number(line: &str, eq: usize) -> Option<(Range<usize>, Option<usize>)> {
    let blank = [' ', '\t'];
    let name = line[..eq].trim_matches(blank);
    let name = name.strip_prefix("export").filter(|n| n.starts_with(blank)).map_or(name, |n| n.trim_start_matches(blank));
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) {
        return None;
    }
    let value = &line[eq + 1..];
    let from = eq + 1 + (value.len() - value.trim_start_matches(blank).len());
    let len = line[from..].find(|c: char| !matches!(c, '0'..='9' | '_' | '.' | '+' | '-')).unwrap_or(line.len() - from);
    let digits = line[from..from + len].trim_start_matches(['+', '-']);
    let fine = |p: &str| p.starts_with(|c: char| c.is_ascii_digit()) && p.ends_with(|c: char| c.is_ascii_digit()) && !p.contains(['+', '-', '.']);
    let sign = len - digits.len();
    if sign > 1 || !(match digits.split_once('.') {
        Some((a, b)) => fine(a) && fine(b),
        None => fine(digits),
    }) {
        return None;
    }
    let rest = line[from + len..].trim_start_matches(blank);
    (rest.is_empty() || rest.starts_with('#')).then(|| (from..from + len, (!rest.is_empty()).then(|| line.len() - rest.len())))
}

impl InputHighlighter for Dotenv {
    fn language(&self) -> SharedString {
        "dotenv".into()
    }

    fn update(&mut self, _: Option<InputEdit>, text: &Rope, _: bool, _: &mut Window, _: &mut Context<TextState>) {
        let mut doc = self.doc.borrow_mut();
        doc.text = text.clone();
        doc.starts.clear();
        if text.len() > BRACKETS_UP_TO {
            return;
        }
        let mut depth = 0;
        for line in text.to_string().split('\n') {
            doc.starts.push(depth);
            let line = line.strip_suffix('\r').unwrap_or(line);
            depth = brackets(line, &line_colors(line).1, depth).1;
        }
    }

    fn styles(&self, range: &Range<usize>, _: &dyn HighlightStyleResolver) -> Vec<(Range<usize>, HighlightStyle)> {
        let doc = self.doc.borrow();
        let text = &doc.text;
        let mut out: Vec<(Range<usize>, HighlightStyle)> = vec![];
        let end = range.end.min(text.len());
        let mut at = range.start;
        while at < end {
            let row = text.offset_to_point(at).row;
            let start = text.line_start_offset(row);
            let line = text.slice_line(row).to_string();
            let line = line.trim_end_matches(['\n', '\r']);
            let (mut colors, quoted) = line_colors(line);
            if let Some(depth) = doc.starts.get(row) {
                for (i, level) in brackets(line, &quoted, *depth).0 {
                    colors[i] = BRACKETS[level as usize % 6];
                }
            }
            let stop = (start + line.len()).min(end);
            while at < stop {
                let token = colors[at - start];
                let to = colors[at - start..stop - start].iter().position(|t| *t != token).map_or(stop, |n| at + n);
                out.push((at..to, HighlightStyle { color: (!token.is_empty()).then(|| c(token)), ..Default::default() }));
                at = to;
            }
            // The line's end, up to the next line.
            let next = (if row + 1 < text.lines_len() { text.line_start_offset(row + 1) } else { text.len() }).min(end);
            if next <= at {
                break;
            }
            out.push((at..next, HighlightStyle::default()));
            at = next;
        }
        if at < range.end {
            out.push((at..range.end, HighlightStyle::default()));
        }
        out
    }

    fn fold_ranges(&self, _: &Rope) -> Vec<FoldRange> {
        Vec::new()
    }
}
