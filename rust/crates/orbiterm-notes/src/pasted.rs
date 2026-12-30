//! A page copied from a browser: its text with the links kept as Markdown (today's `htmlText` in notes.js).

use crate::markdown::{address_of, safe_href};

enum Node {
    Text(String),
    El { name: String, href: Option<String>, kids: Vec<Node> },
}

const VOID: [&str; 14] = ["br", "hr", "img", "meta", "link", "input", "wbr", "area", "base", "col", "embed", "source", "track", "param"];
const SKIP: [&str; 4] = ["script", "style", "head", "title"];
/// Pages come from anywhere: deeper elements are read as if they weren't there, and a bigger page is pasted as plain text.
const DEEPEST: usize = 200;
const BIGGEST: usize = 2 << 20;
const BLOCK: [&str; 16] = ["div", "p", "li", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "tr", "pre", "section", "article"];

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let v = match n.strip_prefix(['x', 'X']) {
            Some(h) => u32::from_str_radix(h, 16).ok()?,
            None => n.parse().ok()?,
        };
        return char::from_u32(v).filter(|c| *c != '\0');
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "hellip" => '\u{2026}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201c}',
        "rdquo" => '\u{201d}',
        "copy" => '\u{a9}',
        "middot" => '\u{b7}',
        "bull" => '\u{2022}',
        "raquo" => '\u{bb}',
        "laquo" => '\u{ab}',
        _ => return None,
    })
}

fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let named = rest.bytes().skip(1).take(11).position(|b| b == b';').and_then(|e| entity(&rest[1..1 + e]).map(|c| (c, e + 2)));
        match named {
            Some((c, n)) => {
                out.push(c);
                rest = &rest[n..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The value of attribute `want` in the inside of a start tag.
fn attr(tag: &str, want: &str) -> Option<String> {
    let b = tag.as_bytes();
    let mut i = tag.find(|c: char| c.is_whitespace()).unwrap_or(tag.len());
    while i < b.len() {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let s = i;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'=' && b[i] != b'/' {
            i += 1;
        }
        let name = tag[s..i].to_ascii_lowercase();
        while i < b.len() && b[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut value = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                let from = i + 1;
                i = from;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                value = decode(&tag[from..i]);
                i = (i + 1).min(b.len());
            } else {
                let from = i;
                while i < b.len() && !b[i].is_ascii_whitespace() {
                    i += 1;
                }
                value = decode(&tag[from..i]);
            }
        }
        if name == want {
            return Some(value);
        }
    }
    None
}

fn parse(html: &str) -> Vec<Node> {
    // Open elements, the root first.
    let mut stack: Vec<(String, Option<String>, Vec<Node>)> = vec![(String::new(), None, Vec::new())];
    let add = |stack: &mut Vec<(String, Option<String>, Vec<Node>)>, n: Node| {
        if let Some(top) = stack.last_mut() {
            top.2.push(n);
        }
    };
    let close = |stack: &mut Vec<(String, Option<String>, Vec<Node>)>| {
        if stack.len() > 1
            && let Some((name, href, kids)) = stack.pop()
            && let Some(top) = stack.last_mut()
        {
            top.2.push(Node::El { name, href, kids });
        }
    };
    let small = html.to_ascii_lowercase();
    let mut i = 0;
    while i < html.len() {
        let rest = &html[i..];
        let Some(lt) = rest.find('<') else {
            add(&mut stack, Node::Text(decode(rest)));
            break;
        };
        if lt > 0 {
            add(&mut stack, Node::Text(decode(&rest[..lt])));
        }
        let tag = &rest[lt..];
        if tag.starts_with("<!--") {
            i += lt + tag.find("-->").map_or(tag.len(), |e| e + 3);
            continue;
        }
        // A "<" that starts no tag is a letter.
        if !tag[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '!' || c == '?') {
            add(&mut stack, Node::Text("<".into()));
            i += lt + 1;
            continue;
        }
        // The tag ends at the first ">" outside quotes.
        let (mut end, mut quote) = (tag.len(), None);
        for (k, ch) in tag.char_indices().skip(1) {
            match (quote, ch) {
                (Some(q), c) if c == q => quote = None,
                (None, '"' | '\'') => quote = Some(ch),
                (None, '>') => {
                    end = k;
                    break;
                }
                _ => {}
            }
        }
        let inside = &tag[1..end];
        i += lt + (end + 1).min(tag.len());
        if inside.starts_with(['!', '?']) {
            continue;
        }
        if let Some(name) = inside.strip_prefix('/') {
            let name = name.trim().to_ascii_lowercase();
            if let Some(at) = stack.iter().rposition(|(n, ..)| *n == name).filter(|a| *a > 0) {
                while stack.len() > at {
                    close(&mut stack);
                }
            }
            continue;
        }
        let name = inside.split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("").to_ascii_lowercase();
        if VOID.contains(&name.as_str()) {
            if name == "br" {
                add(&mut stack, Node::El { name, href: None, kids: Vec::new() });
            }
            continue;
        }
        if SKIP.contains(&name.as_str()) && !inside.ends_with('/') {
            // Its content is not text of the page: leave it unread up to its end tag.
            i += small[i..].find(&format!("</{name}")).unwrap_or(html.len() - i);
            continue;
        }
        if stack.len() > DEEPEST {
            continue;
        }
        let href = (name == "a").then(|| attr(inside, "href")).flatten();
        stack.push((name, href, Vec::new()));
    }
    while stack.len() > 1 {
        close(&mut stack);
    }
    stack.pop().map(|r| r.2).unwrap_or_default()
}

fn text_of(nodes: &[Node], out: &mut String) {
    for n in nodes {
        match n {
            Node::Text(t) => out.push_str(t),
            Node::El { kids, .. } => text_of(kids, out),
        }
    }
}

fn has_link(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::El { name, href, kids } => (name == "a" && href.as_deref().and_then(safe_href).is_some()) || has_link(kids),
        Node::Text(_) => false,
    })
}

fn squeeze(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut gap = false;
    for c in s.chars() {
        if c.is_whitespace() {
            gap = true;
        } else {
            if gap {
                out.push(' ');
                gap = false;
            }
            out.push(c);
        }
    }
    if gap {
        out.push(' ');
    }
    out
}

fn walk(nodes: &[Node], pre: bool, s: &mut String) {
    let nl = |s: &mut String| {
        if !s.is_empty() && !s.ends_with('\n') {
            s.push('\n');
        }
    };
    for n in nodes {
        match n {
            Node::Text(t) => s.push_str(&if pre { t.clone() } else { squeeze(t) }),
            Node::El { name, .. } if name == "br" => s.push('\n'),
            Node::El { name, href, kids } if name == "a" => {
                let mut all = String::new();
                text_of(kids, &mut all);
                let label: String = squeeze(&all).replace(['[', ']'], "");
                let label = label.trim();
                let raw = href.as_deref().unwrap_or("");
                let (safe, addr) = (safe_href(raw), address_of(raw));
                match (safe, addr) {
                    (Some(h), Some(a)) if !label.is_empty() && label != a && label != h => s.push_str(&format!("[{label}]({a})")),
                    _ => s.push_str(&squeeze(&all)),
                }
            }
            Node::El { name, kids, .. } => {
                let blk = BLOCK.contains(&name.as_str());
                if blk {
                    nl(s);
                }
                walk(kids, pre || name == "pre", s);
                if blk {
                    nl(s);
                }
            }
        }
    }
}

/// A pasted page's text with its links as Markdown, or None when it has none a note opens (then the plain text is as good).
/// Only http, https and mailto links are kept: a `javascript:` one stays words.
pub fn html_text(html: &str) -> Option<String> {
    if html.len() > BIGGEST || !html.contains("<a") && !html.contains("<A") {
        return None;
    }
    let dom = parse(html);
    if !has_link(&dom) {
        return None;
    }
    let mut s = String::new();
    walk(&dom, false, &mut s);
    // Blank ends of lines go, and three line breaks make two.
    let mut lines: Vec<&str> = s.split('\n').map(|l| l.trim_end_matches([' ', '\t'])).collect();
    let mut out = String::new();
    let mut blanks = 0;
    for l in lines.drain(..) {
        if l.is_empty() {
            blanks += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blanks > 0 { "\n\n" } else { "\n" });
        }
        blanks = 0;
        out.push_str(l);
    }
    let out = out.trim().to_owned();
    (!out.is_empty()).then_some(out)
}
