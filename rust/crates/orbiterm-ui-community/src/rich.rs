//! Release notes with their links: a web address opens in the browser, "@name" is that GitHub user's profile (cloud.js
//! richText).

use crate::common::open_url;
use gpui::*;
use orbiterm_ui::{c, ca, hand};
use std::ops::Range;

#[derive(Clone)]
pub enum Part {
    Link(String),
    User(String),
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The links and GitHub names in a text: their byte ranges and what each opens.
pub fn find(text: &str) -> Vec<(Range<usize>, Part)> {
    let mut out: Vec<(Range<usize>, Part)> = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (at, ch) = chars[i];
        let rest = &text[at..];
        if (rest.starts_with("http://") || rest.starts_with("https://")) && out.last().is_none_or(|(r, _)| r.end <= at) {
            let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\'' | '`')).unwrap_or(rest.len());
            let mut url = &rest[..end];
            // The sentence's punctuation isn't part of the link, nor a ")" opened before it.
            loop {
                let last = url.chars().last();
                if last.is_some_and(|c| matches!(c, '.' | ',' | ';' | ':' | '!' | '?' | '\'' | '"' | ']')) || (url.ends_with(')') && url.matches('(').count() < url.matches(')').count()) {
                    url = &url[..url.len() - 1];
                } else {
                    break;
                }
            }
            if url.len() > "https://".len() {
                out.push((at..at + url.len(), Part::Link(url.to_owned())));
                while i < chars.len() && chars[i].0 < at + url.len() {
                    i += 1;
                }
                continue;
            }
        } else if ch == '@' {
            let before = if i == 0 { None } else { Some(chars[i - 1].1) };
            if before.is_none_or(|b| !(is_word(b) || matches!(b, '@' | '.' | '/' | '-'))) {
                let name: String = {
                    let mut n = String::new();
                    let mut prev_dash = true;
                    for (_, c) in &chars[i + 1..] {
                        if c.is_ascii_alphanumeric() {
                            prev_dash = false;
                        } else if *c == '-' && !prev_dash {
                            prev_dash = true;
                        } else {
                            break;
                        }
                        n.push(*c);
                        if n.len() >= 39 {
                            break;
                        }
                    }
                    n.trim_end_matches('-').to_owned()
                };
                let after = chars.get(i + 1 + name.chars().count()).map(|(_, c)| *c);
                if !name.is_empty() && after.is_none_or(|a| !(is_word(a) || a == '-')) {
                    out.push((at..at + 1 + name.len(), Part::User(name.clone())));
                    i += 1 + name.chars().count();
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// The text as an element whose links are clickable. `id` is unique among its siblings.
pub fn text(id: impl Into<ElementId>, text: &str) -> InteractiveText {
    led(id, "", text)
}

/// The same with a topic before it ("Codex:"), in the accent's colour.
pub fn led(id: impl Into<ElementId>, topic: &str, rest: &str) -> InteractiveText {
    build(id, topic, rest, ("", HighlightStyle::default())).0
}

/// The same with a mark after it, small and on the accent (`.wn-voted`).
pub fn tagged(id: impl Into<ElementId>, text: &str, tag: Option<String>) -> Div {
    let unseen = HighlightStyle { fade_out: Some(1.0), ..Default::default() };
    let Some(tag) = tag else { return div().child(build(id, "", text, ("", unseen)).0) };
    if hand::own() {
        return div().child(build(id, "", text, (&format!("* {tag}"), HighlightStyle { color: Some(c("amber")), font_weight: Some(FontWeight::BOLD), ..Default::default() })).0);
    }
    let (words, laid) = build(id, "", text, (&tag, unseen));
    // In em of the text: a letter with the room behind it.
    let step = 0.75 * 0.602 + 0.075;
    let wide = tag.chars().count() as f32 * step;
    let from = text.len() + 1;
    let mark = canvas(|_, _, _| {}, move |_, _, window, cx| {
        let Some(at) = laid.position_for_index(from) else { return };
        let style = window.text_style();
        let em = style.font_size.to_pixels(window.rem_size());
        let ground = Bounds::new(at + point(em / 3.0, em / 3.0), size(em * (wide + 1.0), em * 0.875));
        window.paint_quad(fill(ground, c("accent")));
        for (i, ch) in tag.chars().enumerate() {
            let one = ch.to_string();
            let run = TextRun { len: one.len(), font: style.font().bold(), color: c("ink"), background_color: None, underline: None, strikethrough: None };
            let line = window.text_system().shape_line(one.into(), em * 0.75, &[run], None);
            let _ = line.paint(ground.origin + point(em * (0.5 + step * i as f32), px(0.0)), ground.size.height, TextAlign::Left, None, window, cx);
        }
    });
    div().relative().child(words).child(mark.absolute().inset_0().size_full())
}

/// `after`: words after it on one line and how they look; unseen ones keep the room for what is painted there (about as wide as
/// `.wn-voted` is).
fn build(id: impl Into<ElementId>, topic: &str, rest: &str, after: (&str, HighlightStyle)) -> (InteractiveText, TextLayout) {
    let mut text = if topic.is_empty() { rest.to_owned() } else { format!("{topic}: {rest}") };
    let topic = (!topic.is_empty()).then(|| (0..topic.len() + 1, HighlightStyle { color: Some(c(hand::either("accent-soft", "sky"))), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() }));
    let mut found = find(&text);
    found.retain(|(r, _)| topic.as_ref().is_none_or(|(t, _)| r.start >= t.end));
    let links = found
        .iter()
        .map(|(r, p)| {
            let style = match p {
                Part::Link(_) => {
                    let (ink, line) = if hand::own() { (c("sky"), c("sky")) } else { (c("cyan"), ca("cyan", 0.45)) };
                    HighlightStyle { color: Some(ink), underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(line), wavy: false }), ..Default::default() }
                }
                Part::User(_) => HighlightStyle { color: Some(c("violet")), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() },
            };
            (r.clone(), style)
        });
    let mut marks: Vec<_> = topic.into_iter().chain(links).collect();
    if !after.0.is_empty() {
        text.push(' ');
        let from = text.len();
        text.push_str(&after.0.replace(' ', "\u{a0}"));
        marks.push((from..text.len(), after.1));
    }
    let ranges: Vec<Range<usize>> = found.iter().map(|(r, _)| r.clone()).collect();
    let parts: Vec<Part> = found.into_iter().map(|(_, p)| p).collect();
    let words = StyledText::new(text).with_highlights(marks);
    let laid = words.layout().clone();
    let words = InteractiveText::new(id, words).on_click(ranges, move |i, _, cx| match &parts[i] {
        Part::Link(url) => open_url(url, cx),
        Part::User(name) => open_url(&format!("https://github.com/{name}"), cx),
    });
    (words, laid)
}
