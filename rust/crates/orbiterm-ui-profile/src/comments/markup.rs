//! The comment markup: tags read into blocks and parts.
use super::*;

/// Text in one size, with how each run of it looks and where it leads.
#[derive(Default)]
pub(super) struct Block {
    pub(super) text: String,
    pub(super) runs: Vec<(Range<usize>, Style, Option<String>)>,
    pub(super) level: u8,
}

#[derive(Clone, Default, PartialEq)]
pub(super) struct Style {
    pub(super) bold: bool,
    pub(super) italic: bool,
    pub(super) underline: bool,
    pub(super) strike: bool,
    pub(super) spoiler: Option<usize>,
}

pub(super) enum Part {
    Text(Block),
    Rule,
}

pub(super) struct Frame {
    pub(super) tag: String,
    pub(super) href: Option<String>,
    pub(super) spoiler: Option<usize>,
}

pub(super) const TAGS: [&str; 11] = ["b", "u", "i", "strike", "spoiler", "noparse", "hr", "url", "h1", "h2", "h3"];

/// `[/?tag(=attr)?]` at `i`: where it ends, closing, the tag in lower case, the attribute.
pub(super) fn tag_at(raw: &str, i: usize) -> Option<(usize, bool, String, Option<String>)> {
    let rest = &raw[i + 1..];
    let (closing, rest2) = match rest.strip_prefix('/') {
        Some(r) => (true, r),
        None => (false, rest),
    };
    let name_end = rest2.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(rest2.len());
    let name = rest2[..name_end].to_ascii_lowercase();
    if !TAGS.contains(&name.as_str()) {
        return None;
    }
    let after = &rest2[name_end..];
    if let Some(a) = after.strip_prefix(']') {
        return Some((raw.len() - a.len(), closing, name, None));
    }
    let attr_part = after.strip_prefix('=')?;
    if closing {
        return None;
    }
    if let Some(q) = attr_part.strip_prefix('"') {
        let end = q.find(['"', ']', '\r', '\n'])?;
        if q.as_bytes()[end] != b'"' {
            return None;
        }
        let rest3 = &q[end + 1..];
        let a = rest3.strip_prefix(']')?;
        return Some((raw.len() - a.len(), closing, name, Some(format!("\"{}\"", &q[..end]))));
    }
    let end = attr_part.find([']', '\r', '\n'])?;
    if attr_part.as_bytes()[end] != b']' {
        return None;
    }
    Some((raw.len() - attr_part[end + 1..].len(), closing, name, Some(attr_part[..end].to_owned())))
}

/// The address made safe (a full http or https one, without a name and password in it), or None. No white space inside: the
/// parser drops line breaks, and a link could lead where the server's own check never looked.
pub(super) fn safe_url(s: &str) -> Option<String> {
    let s = s.trim();
    let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s).trim();
    if s.len() > 2000 || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let u = url::Url::parse(s).ok()?;
    let ok = matches!(u.scheme(), "http" | "https") && s[u.scheme().len()..].starts_with("://") && u.username().is_empty() && u.password().is_none() && u.host_str().is_some_and(|h| !h.is_empty());
    ok.then(|| u.to_string())
}

pub(super) struct Builder<'a> {
    pub(super) parts: Vec<Part>,
    pub(super) cur: Option<Block>,
    pub(super) frames: Vec<Frame>,
    pub(super) filter: bool,
    pub(super) next_spoiler: &'a mut usize,
    /// A heading just ended: the line break typed after it is its own.
    pub(super) headed: bool,
}

pub(super) fn parse(raw: &str, filter: bool, next_spoiler: &mut usize) -> Vec<Part> {
    let raw = &raw.replace("\r\n", "\n");
    let mut b = Builder { parts: Vec::new(), cur: None, frames: Vec::new(), filter, next_spoiler, headed: false };
    let low = raw.to_ascii_lowercase();
    let (mut pos, mut i) = (0usize, 0usize);
    while i < raw.len() {
        let Some(off) = raw[i..].find('[') else { break };
        let at = i + off;
        let Some((end, closing, tag, attr)) = tag_at(raw, at) else {
            i = at + 1;
            continue;
        };
        let in_url = b.frames.iter().any(|f| f.tag == "url");
        b.put(&raw[pos..at], !in_url);
        pos = end;
        i = end;
        let whole = &raw[at..end];
        if closing {
            match b.frames.iter().rposition(|f| f.tag == tag) {
                None => b.put(whole, !in_url),
                Some(k) => {
                    while b.frames.len() > k + 1 {
                        b.close();
                    }
                    b.close();
                }
            }
            continue;
        }
        match tag.as_str() {
            "hr" if attr.is_none() => {
                b.flush();
                b.headed = false;
                b.parts.push(Part::Rule);
            }
            "hr" => b.put(whole, !in_url),
            "noparse" => {
                let stop = low[end..].find("[/noparse]").map_or(raw.len(), |k| end + k);
                b.put(&raw[end..stop], !in_url);
                pos = if stop == raw.len() { stop } else { stop + 10 };
                i = pos;
            }
            "url" => {
                if in_url {
                    b.put(whole, false);
                } else if let Some(a) = attr {
                    match safe_url(&a) {
                        Some(href) => b.frames.push(Frame { tag: "url".into(), href: Some(href), spoiler: None }),
                        None => b.put(whole, true),
                    }
                } else {
                    let stop = low[end..].find("[/url]").map(|k| end + k);
                    match stop.and_then(|s| safe_url(&raw[end..s]).map(|h| (s, h))) {
                        Some((s, href)) => {
                            b.push(raw[end..s].trim(), Some(href));
                            pos = s + 6;
                            i = pos;
                        }
                        None => b.put(whole, true),
                    }
                }
            }
            _ if attr.is_some() => b.put(whole, !in_url),
            "spoiler" => {
                *b.next_spoiler += 1;
                let n = *b.next_spoiler;
                b.frames.push(Frame { tag: "spoiler".into(), href: None, spoiler: Some(n) });
            }
            t => {
                if t.starts_with('h') {
                    b.flush();
                }
                b.frames.push(Frame { tag: t.to_owned(), href: None, spoiler: None });
            }
        }
    }
    let in_url = b.frames.iter().any(|f| f.tag == "url");
    b.put(&raw[pos.min(raw.len())..], !in_url);
    while !b.frames.is_empty() {
        b.close();
    }
    b.flush();
    b.parts
}

impl Builder<'_> {
    pub(super) fn level(&self) -> u8 {
        self.frames.iter().filter_map(|f| f.tag.strip_prefix('h').and_then(|n| n.parse::<u8>().ok())).min().unwrap_or(0)
    }

    pub(super) fn flush(&mut self) {
        let Some(mut b) = self.cur.take() else { return };
        // The break before a heading, a line or the end makes no empty line.
        if b.text.ends_with('\n') {
            b.text.pop();
            let len = b.text.len();
            b.runs.retain_mut(|(r, ..)| {
                r.end = r.end.min(len);
                r.start < r.end
            });
        }
        if !b.text.is_empty() {
            self.parts.push(Part::Text(b));
        }
    }

    pub(super) fn style(&self) -> Style {
        let has = |t: &str| self.frames.iter().any(|f| f.tag == t);
        Style { bold: has("b") || self.level() > 0, italic: has("i"), underline: has("u"), strike: has("strike"), spoiler: self.frames.iter().rev().find_map(|f| f.spoiler) }
    }

    pub(super) fn push(&mut self, s: &str, link: Option<String>) {
        let s = if std::mem::take(&mut self.headed) && !s.is_empty() { s.strip_prefix('\n').unwrap_or(s) } else { s };
        if s.is_empty() {
            return;
        }
        let level = self.level();
        if self.cur.as_ref().is_some_and(|b| b.level != level) {
            self.flush();
        }
        let style = self.style();
        let link = link.or_else(|| self.frames.iter().rev().find_map(|f| f.href.clone()));
        let b = self.cur.get_or_insert_with(|| Block { level, ..Default::default() });
        let start = b.text.len();
        b.text.push_str(s);
        b.runs.push((start..b.text.len(), style, link));
    }

    pub(super) fn plain(&mut self, s: &str) {
        self.push(&api::shown(s, self.filter), None);
    }

    /// Plain text: bad words masked, and (`links`) addresses typed in it made clickable.
    pub(super) fn put(&mut self, raw: &str, links: bool) {
        if !links {
            return self.plain(raw);
        }
        let (mut last, mut from) = (0, 0);
        let low = raw.to_ascii_lowercase();
        while let Some(at) = ["http://", "https://"].iter().filter_map(|p| low[from..].find(p)).min().map(|k| from + k) {
            let tail = &raw[at..];
            let mut url = &tail[..tail.find(|c: char| c.is_whitespace() || "<>[]\"".contains(c)).unwrap_or(tail.len())];
            // The sentence's own punctuation after an address isn't part of it.
            while url.ends_with(['.', ',', ';', ':', '!', '?', ')', '\'']) {
                if url.ends_with(')') && url.matches('(').count() >= url.matches(')').count() {
                    break;
                }
                url = &url[..url.len() - 1];
            }
            from = at + 4;
            if let Some(href) = safe_url(url) {
                self.plain(&raw[last..at]);
                self.push(url, Some(href));
                last = at + url.len();
                from = last;
            }
        }
        self.plain(&raw[last..]);
    }

    pub(super) fn close(&mut self) {
        if let Some(f) = self.frames.pop()
            && f.tag.starts_with('h')
            && f.tag.len() == 2
        {
            self.flush();
            self.headed = true;
        }
    }
}
