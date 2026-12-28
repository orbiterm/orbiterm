//! Release notes with their links: a web address opens in the browser, "@name" is that GitHub user's profile (cloud.js
//! richText).

use crate::common::open_url;
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::{c, ca};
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
        if (rest.starts_with("http://") || rest.starts_with("https://")) && !out.last().is_some_and(|(r, _)| r.end > at) {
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
pub fn text(id: impl Into<ElementId>, text: &str) -> impl IntoElement {
    let found = find(text);
    let marks: Vec<(Range<usize>, HighlightStyle)> = found
        .iter()
        .map(|(r, p)| {
            let style = match p {
                Part::Link(_) => HighlightStyle { color: Some(c("cyan")), underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(ca("cyan", 0.45)), wavy: false }), ..Default::default() },
                Part::User(_) => HighlightStyle { color: Some(c("violet")), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() },
            };
            (r.clone(), style)
        })
        .collect();
    let ranges: Vec<Range<usize>> = found.iter().map(|(r, _)| r.clone()).collect();
    let parts: Vec<Part> = found.into_iter().map(|(_, p)| p).collect();
    InteractiveText::new(id, StyledText::new(text.to_owned()).with_highlights(marks)).on_click(ranges, move |i, _, cx| match &parts[i] {
        Part::Link(url) => open_url(url, cx),
        Part::User(name) => open_url(&format!("https://github.com/{name}"), cx),
    })
}
