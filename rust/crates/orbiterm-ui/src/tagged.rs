//! Texts of the catalogs that hold a few tags: `<b>` and `<em>` for a word that stands out, `<q>` for what somebody said.

use crate::c;
use gpui::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Plain,
    Bold,
    Quote,
}

/// A text's tags read into pieces, and only then its `{values}` put in: a name or a message that holds a tag stays text.
pub fn pieces(src: &str, values: &[(&str, &str)]) -> Vec<(String, Tone)> {
    let mut out: Vec<(String, Tone)> = Vec::new();
    let mut tone = Tone::Plain;
    let mut rest = src;
    let mut push = |text: &str, tone: Tone| {
        if text.is_empty() {
            return;
        }
        let mut text = text.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
        // One pass from the left: a value that holds "{ago}" isn't filled in again.
        let mut from = 0;
        while let Some((at, (key, value))) = values.iter().filter_map(|v| text[from..].find(&format!("{{{}}}", v.0)).map(|i| (i + from, v))).min_by_key(|(i, _)| *i) {
            text.replace_range(at..at + key.len() + 2, value);
            from = at + value.len();
        }
        out.push((text, tone));
    };
    while let Some(open) = rest.find('<') {
        let Some(close) = rest[open..].find('>') else { break };
        let next = match &rest[open + 1..open + close] {
            "b" | "em" => Tone::Bold,
            "q" => Tone::Quote,
            _ => Tone::Plain,
        };
        push(&rest[..open], tone);
        if next == Tone::Quote {
            push("\u{201C}", tone);
        } else if tone == Tone::Quote {
            push("\u{201D}", next);
        }
        tone = next;
        rest = &rest[open + close + 1..];
    }
    push(rest, tone);
    out
}

/// The same without its tags.
pub fn plain(src: &str, values: &[(&str, &str)]) -> String {
    pieces(src, values).into_iter().map(|s| s.0).collect()
}

/// As one text to draw: the bold in `hi`, the quoted in the quiet colour.
pub fn styled(src: &str, values: &[(&str, &str)]) -> StyledText {
    styled_as(src, values, c("hi"), FontWeight::BOLD)
}

/// `styled` with the bold words in another colour and weight.
pub fn styled_as(src: &str, values: &[(&str, &str)], bold: Hsla, weight: FontWeight) -> StyledText {
    let mut text = String::new();
    let mut marks = Vec::new();
    for (s, tone) in pieces(src, values) {
        let from = text.len();
        text.push_str(&s);
        let style = match tone {
            Tone::Plain => continue,
            Tone::Bold => HighlightStyle { color: Some(bold), font_weight: Some(weight), ..Default::default() },
            Tone::Quote => HighlightStyle { color: Some(c("txt2")), ..Default::default() },
        };
        marks.push((from..text.len(), style));
    }
    StyledText::new(text).with_highlights(marks)
}
