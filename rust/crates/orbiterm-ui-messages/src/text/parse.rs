//! A message cut into its pieces: text, inline code, fenced code, quoted lines.
use super::*;

/// A piece of a line: plain, or `inline code`.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: String,
    pub code: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Text(Vec<Piece>),
    /// Lines that start with "> ".
    Quote(Vec<Piece>),
    Code { lang: String, code: String },
}

#[derive(Clone, Debug, Default)]
pub struct Body {
    pub blocks: Vec<Block>,
}

pub(super) fn inline(text: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut plain = String::new();
    while let Some(open) = rest.find('`') {
        // `code` with something in it, on one line.
        let after = &rest[open + 1..];
        match after.find('`') {
            Some(close) if close > 0 && !after[..close].contains('\n') => {
                plain.push_str(&rest[..open]);
                if !plain.is_empty() {
                    out.push(Piece { text: std::mem::take(&mut plain), code: false });
                }
                out.push(Piece { text: after[..close].to_owned(), code: true });
                rest = &after[close + 1..];
            }
            _ => {
                plain.push_str(&rest[..=open]);
                rest = after;
            }
        }
    }
    plain.push_str(rest);
    if !plain.is_empty() {
        out.push(Piece { text: plain, code: false });
    }
    out
}

pub(super) fn push_text(blocks: &mut Vec<Block>, text: &str) {
    let mut plain: Vec<&str> = Vec::new();
    let mut quote: Vec<&str> = Vec::new();
    let flush = |blocks: &mut Vec<Block>, plain: &mut Vec<&str>, quote: &mut Vec<&str>| {
        if !plain.is_empty() {
            blocks.push(Block::Text(inline(&plain.join("\n"))));
            plain.clear();
        }
        if !quote.is_empty() {
            blocks.push(Block::Quote(inline(&quote.join("\n"))));
            quote.clear();
        }
    };
    for line in text.split('\n') {
        if let Some(q) = line.strip_prefix("> ") {
            if !plain.is_empty() {
                flush(blocks, &mut plain, &mut quote);
            }
            quote.push(q);
        } else {
            if !quote.is_empty() {
                flush(blocks, &mut plain, &mut quote);
            }
            plain.push(line);
        }
    }
    flush(blocks, &mut plain, &mut quote);
}

/// A message's blocks: its fenced code, and the text between.
pub fn parse(text: &str) -> Body {
    static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"```([A-Za-z0-9_+#.-]*)[ \t]*\n?([\s\S]*?)```").expect("a fixed pattern"));
    let mut blocks = Vec::new();
    let mut at = 0;
    for m in FENCE.captures_iter(text) {
        let whole = m.get(0).expect("group 0");
        let before = text[at..whole.start()].strip_suffix('\n').unwrap_or(&text[at..whole.start()]);
        if !before.is_empty() {
            push_text(&mut blocks, before);
        }
        let code = m[2].strip_suffix('\n').unwrap_or(&m[2]);
        blocks.push(Block::Code { lang: m[1].to_lowercase(), code: code.to_owned() });
        at = whole.end();
        if text[at..].starts_with('\n') {
            at += 1;
        }
    }
    if at < text.len() {
        push_text(&mut blocks, &text[at..]);
    }
    Body { blocks }
}

/// A message in one line for the reply strip and the quote above a reply.
pub fn quote_line(body: &str) -> String {
    static FENCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"```([A-Za-z0-9_+#.-]*)").expect("a fixed pattern"));
    let text = orbiterm_cloud::social::without_code(body);
    match FENCE.captures(body) {
        Some(c) if text.is_empty() => {
            let name = lang_name(&c[1].to_lowercase());
            format!("</> {}", if name.is_empty() { t("messages.code") } else { name })
        }
        _ => text.chars().take(100).collect(),
    }
}

/// One to three emoji and nothing else: shown big.
pub fn only_emoji(text: &str) -> bool {
    use unicode_segmentation::UnicodeSegmentation;
    static EMOJI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Extended_Pictographic}|\p{Regional_Indicator}").expect("a fixed pattern"));
    let s: String = text.split_whitespace().collect();
    if s.is_empty() || s.encode_utf16().count() > 40 {
        return false;
    }
    let mut each = s.graphemes(true);
    let few = each.by_ref().take(3).all(|g| EMOJI.is_match(g));
    few && each.next().is_none()
}
