//! Signatures on a profile (comments.js): the newest six in pages, "View all" for fifty a page, a box to write in (x/1000,
//! emoji), Delete on yours and on any on your own profile, "Hide and report" on the others, BBCode drawn strictly. The rules
//! (who may write, who sees them) are `mine`'s, their switches in Settings `privacy`'s.

use crate::common;
use crate::mine::{Mine, mine};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, TextareaState, Textarea};
use orbiterm_base::{i18n, now_ms, t, tp};
use orbiterm_cloud::client::{ApiError, ApiResult, Client};
use orbiterm_cloud::comments::{self as api, Comment, HEAD, MAX, PAGE, Page};
use orbiterm_ui::controls::{self, Look};
use orbiterm_ui::{c, ca, em, icon, layer, menu, mono, online};
use orbiterm_ui_messages::emoji::{Closed, Picked, Picker};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::Duration;

const TRASH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2.8 4.2h10.4M6.2 4.2V2.8h3.6v1.4M4 4.2l.6 8.4c0 .5.4.9.9.9h5c.5 0 .9-.4.9-.9l.6-8.4M6.6 6.8v4M9.4 6.8v4"/></svg>"##;
const FLAG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M3.6 14V2.4M3.6 3h8.1l-1.7 2.9 1.7 2.9H3.6"/></svg>"##;
const SMILE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6.2"/><path d="M5.3 9.6c.7 1 1.6 1.5 2.7 1.5s2-.5 2.7-1.5"/><path d="M5.9 6.1h.01M10.1 6.1h.01"/></svg>"##;

/// A CSS px as the em of the app's 12.5 pt text.
fn p(px: f32) -> Rems {
    em(px / 12.5)
}

/// What you were writing on each profile, while the app runs.
#[derive(Default)]
struct Drafts(HashMap<String, String>);
impl Global for Drafts {}

// ---------- the text: BBCode, strictly ----------

/// Text in one size, with how each run of it looks and where it leads.
#[derive(Default)]
struct Block {
    text: String,
    runs: Vec<(Range<usize>, Style, Option<String>)>,
    level: u8,
}

#[derive(Clone, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    spoiler: Option<usize>,
}

enum Part {
    Text(Block),
    Rule,
}

struct Frame {
    tag: String,
    href: Option<String>,
    spoiler: Option<usize>,
}

const TAGS: [&str; 11] = ["b", "u", "i", "strike", "spoiler", "noparse", "hr", "url", "h1", "h2", "h3"];

/// `[/?tag(=attr)?]` at `i`: where it ends, closing, the tag in lower case, the attribute.
fn tag_at(raw: &str, i: usize) -> Option<(usize, bool, String, Option<String>)> {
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
fn safe_url(s: &str) -> Option<String> {
    let s = s.trim();
    let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(s).trim();
    if s.len() > 2000 || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let u = url::Url::parse(s).ok()?;
    let ok = matches!(u.scheme(), "http" | "https") && s[u.scheme().len()..].starts_with("://") && u.username().is_empty() && u.password().is_none() && u.host_str().is_some_and(|h| !h.is_empty());
    ok.then(|| u.to_string())
}

struct Builder<'a> {
    parts: Vec<Part>,
    cur: Option<Block>,
    frames: Vec<Frame>,
    filter: bool,
    next_spoiler: &'a mut usize,
    /// A heading just ended: the line break typed after it is its own.
    headed: bool,
}

impl Builder<'_> {
    fn level(&self) -> u8 {
        self.frames.iter().filter_map(|f| f.tag.strip_prefix('h').and_then(|n| n.parse::<u8>().ok())).min().unwrap_or(0)
    }

    fn flush(&mut self) {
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

    fn style(&self) -> Style {
        let has = |t: &str| self.frames.iter().any(|f| f.tag == t);
        Style { bold: has("b") || self.level() > 0, italic: has("i"), underline: has("u"), strike: has("strike"), spoiler: self.frames.iter().rev().find_map(|f| f.spoiler) }
    }

    fn push(&mut self, s: &str, link: Option<String>) {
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

    fn plain(&mut self, s: &str) {
        self.push(&api::shown(s, self.filter), None);
    }

    /// Plain text: bad words masked, and (`links`) addresses typed in it made clickable.
    fn put(&mut self, raw: &str, links: bool) {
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

    fn close(&mut self) {
        if let Some(f) = self.frames.pop()
            && f.tag.starts_with('h')
            && f.tag.len() == 2
        {
            self.flush();
            self.headed = true;
        }
    }
}

fn parse(raw: &str, filter: bool, next_spoiler: &mut usize) -> Vec<Part> {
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

// ---------- times ----------

fn local(iso: &str) -> Option<chrono::DateTime<chrono::Local>> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|d| d.with_timezone(&chrono::Local))
}

fn clock(d: chrono::DateTime<chrono::Local>, secs: bool) -> String {
    use chrono::Timelike;
    let tail = format!(":{:02}{}", d.minute(), if secs { format!(":{:02}", d.second()) } else { String::new() });
    if i18n::lang() != "en" {
        return format!("{:02}{tail}", d.hour());
    }
    format!("{}{tail}{}{}", if d.hour().is_multiple_of(12) { 12 } else { d.hour() % 12 }, if secs { " " } else { "" }, if d.hour() < 12 { "am" } else { "pm" })
}

/// Steam's time: under a day relative and floored, then "5 Dec @ 7:07am", with the year when it is an earlier one's.
fn ago(iso: &str) -> String {
    use chrono::Datelike;
    let Some(d) = local(iso) else { return String::new() };
    let ms = (chrono::Local::now() - d).num_milliseconds();
    if ms < 60_000 {
        return t("comments.ago.now");
    }
    if ms < 3_600_000 {
        return tp("comments.ago.min", &[("count", &(ms / 60_000).to_string())]);
    }
    if ms < 86_400_000 {
        return tp("comments.ago.hour", &[("count", &(ms / 3_600_000).to_string())]);
    }
    let same = d.year() == chrono::Local::now().year();
    let comma = if i18n::lang() == "en" { "," } else { "" };
    format!("{} {}{} @ {}", d.day(), orbiterm_ui::fmt::month(d.date_naive()), if same { String::new() } else { format!("{comma} {}", d.year()) }, clock(d, false))
}

fn full_date(iso: &str) -> String {
    use chrono::Datelike;
    let Some(d) = local(iso) else { return String::new() };
    let comma = if i18n::lang() == "en" { "," } else { "" };
    format!("{} {}{comma} {} @ {}", d.day(), orbiterm_ui::fmt::month(d.date_naive()), d.year(), clock(d, true))
}

fn pages_of(total: i64, size: usize) -> i64 {
    ((total.max(0) as f64 / size as f64).ceil() as i64).max(1)
}

// ---------- the pager ----------

fn pager(page: i64, total: i64, size: usize, scope: &'static str, go: impl Fn(i64, &mut Window, &mut App) + Clone + 'static) -> Option<Div> {
    let n = pages_of(total, size);
    if n < 2 {
        return None;
    }
    let mut set: Vec<i64> = vec![1, n, page - 1, page, page + 1];
    if page <= 3 {
        set.extend([2, 3]);
    }
    if page >= n - 2 {
        set.extend([n - 1, n - 2]);
    }
    set.retain(|x| *x >= 1 && *x <= n);
    set.sort_unstable();
    set.dedup();
    fn cell(label: String, target: i64, disabled: bool, aria: String, id: String, go: &(impl Fn(i64, &mut Window, &mut App) + Clone + 'static)) -> Stateful<Div> {
        let go = go.clone();
        let base = div().id(SharedString::from(id)).flex().items_center().justify_center().min_w(p(28.0)).h(p(28.0)).px(p(6.0)).rounded(p(4.0)).border_1().border_color(transparent_black()).text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).text_size(p(12.0)).aria_label(aria).child(label);
        if disabled { base.opacity(0.35) } else { base.cursor_pointer().hover(|s| s.border_color(ca("accent", 0.45)).text_color(c("hi"))).on_click(move |_, window, cx| go(target, window, cx)) }
    }
    let mut row = div().flex().flex_wrap().items_center().gap(p(4.0));
    row = row.child(cell("<".into(), page - 1, page <= 1, t("comments.page.prev"), format!("{scope}-prev"), &go));
    let mut last = 0;
    for x in set {
        if last != 0 && x - last > 1 {
            row = row.child(div().px(p(2.0)).text_color(c("txt3")).child("…"));
        }
        row = if x == page {
            row.child(div().flex().items_center().justify_center().min_w(p(28.0)).h(p(28.0)).px(p(6.0)).rounded(p(4.0)).border_1().border_color(ca("accent", 0.55)).bg(ca("accent", 0.16)).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(p(12.0)).child(i18n::grouped(x)))
        } else {
            row.child(cell(i18n::grouped(x), x, false, tp("comments.page.to", &[("n", &i18n::grouped(x))]), format!("{scope}-{x}"), &go))
        };
        last = x;
    }
    let row = row.child(cell(">".into(), page + 1, page >= n, t("comments.page.next"), format!("{scope}-next"), &go));
    Some(div().child(row.id(SharedString::from(format!("{scope}-pager"))).aria_label(t("comments.page.nav"))))
}

// ---------- one comment ----------

/// What a comment's buttons do, by the view that owns them.
#[derive(Clone)]
struct Doing {
    owner: WeakEntity<Comments>,
}

fn body(raw: &str, filter: bool, cid: i64, revealed: &HashSet<(i64, usize)>, doing: &Doing) -> AnyElement {
    let parts = parse(raw, filter, &mut 0);
    let mut col = div().flex().flex_col().min_w_0().text_color(c("txt")).text_size(p(13.0)).line_height(p(19.0));
    for (n, part) in parts.into_iter().enumerate() {
        let b = match part {
            Part::Rule => {
                col = col.child(div().my(p(8.0)).h(px(1.0)).bg(ca("accent", 0.3)));
                continue;
            }
            Part::Text(b) => b,
        };
        let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        // What a click does: uncovers a spoiler, or goes to an address.
        let mut acts: Vec<(Range<usize>, Result<usize, String>)> = Vec::new();
        for (r, s, link) in b.runs {
            let covered = s.spoiler.filter(|sp| !revealed.contains(&(cid, *sp)));
            let line = |color: Hsla| UnderlineStyle { thickness: px(1.0), color: Some(color), wavy: false };
            let mut h = HighlightStyle { font_weight: s.bold.then_some(FontWeight::BOLD), font_style: s.italic.then_some(FontStyle::Italic), ..Default::default() };
            if let Some(sp) = covered {
                h.color = Some(c("txt3"));
                h.background_color = Some(c("txt3"));
                acts.push((r.clone(), Ok(sp)));
            } else {
                h.color = if link.is_some() { Some(c("accent-soft")) } else { s.bold.then(|| c("hi")) };
                h.underline = if link.is_some() { Some(line(ca("accent", 0.5))) } else { s.underline.then(|| line(c("txt"))) };
                h.background_color = s.spoiler.map(|_| ca("accent", 0.14));
                if s.strike {
                    h.strikethrough = Some(StrikethroughStyle { thickness: px(1.0), color: None });
                    h.fade_out = Some(0.2);
                }
                acts.extend(link.map(|l| (r.clone(), Err(l))));
            }
            highlights.push((r, h));
        }
        let ranges = acts.iter().map(|(r, _)| r.clone()).collect();
        let covered: Vec<Range<usize>> = acts.iter().filter(|(_, a)| a.is_ok()).map(|(r, _)| r.clone()).collect();
        let doing = doing.clone();
        let text = InteractiveText::new(SharedString::from(format!("cmb-{cid}-{n}")), StyledText::new(b.text).with_highlights(highlights))
            .tooltip(move |at, window, cx| covered.iter().any(|r| r.contains(&at)).then(|| orbiterm_ui::tip(t("comments.spoiler"))(window, cx)))
            .on_click(ranges, move |ix, window, cx| {
                let _ = doing.owner.update(cx, |me, cx| match &acts[ix].1 {
                    Ok(spoiler) => {
                        me.revealed.insert((cid, *spoiler));
                        cx.notify();
                    }
                    Err(url) => leave(url.clone(), window, cx),
                });
            });
        let size = match b.level {
            1 => Some((20.0, 26.0)),
            2 => Some((17.0, 23.0)),
            3 => Some((14.0, 20.0)),
            _ => None,
        };
        col = col.child(div().when_some(size, |d, (s, l)| d.my(p(4.0)).text_size(p(s)).line_height(p(l)).text_color(c("hi")).font_weight(FontWeight::BOLD)).child(text));
    }
    col.into_any_element()
}

/// A link was clicked: ask before it leaves the app.
fn leave(url: String, window: &mut Window, cx: &mut App) {
    use orbiterm_ui::ask::{Kind, ask};
    let buttons = vec![(t("comments.leave.cancel"), Kind::Plain), (t("comments.leave.go"), Kind::Main)];
    ask(t("comments.leave.title"), format!("{}\n\n{url}", t("comments.leave.body")), buttons, window, cx, move |answer, _, cx| {
        if answer == Some(1) {
            cx.open_url(&url);
        }
    });
}

/// One of a comment's two small buttons at the right.
fn act(id: String, svg: &'static str, label: &str, tip: &str, danger: bool) -> Stateful<Div> {
    div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .gap(p(4.0))
        .h(p(24.0))
        .px(p(8.0))
        .rounded(p(4.0))
        .cursor_pointer()
        .text_color(c("dim"))
        .text_size(p(12.0))
        .hover(move |s| s.bg(ca("accent", 0.16)).text_color(c(if danger { "red" } else { "hi" })))
        .aria_label(t(tip))
        .tooltip(orbiterm_ui::tip(t(tip)))
        .child(icon(svg, 1.12, c("dim")))
        .child(t(label))
}

#[allow(clippy::too_many_arguments)]
fn item(cm: &Comment, scope: &'static str, first: bool, filter: bool, revealed: &HashSet<(i64, usize)>, doing: &Doing, color: Hsla, cx: &mut App) -> AnyElement {
    let by = &cm.by;
    let group = SharedString::from(format!("cmg-{scope}-{}", cm.id));
    let key = |what: &str| format!("{what}-{scope}-{}", cm.id);
    let open = || {
        let (doing, who) = (doing.clone(), by.id.clone());
        move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
            let _ = doing.owner.update(cx, |me, cx| me.open_profile(who.clone(), window, cx));
        }
    };
    let (d1, d2, c1, c2) = (doing.clone(), doing.clone(), cm.clone(), cm.clone());
    let acts = div()
        .flex()
        .gap(p(4.0))
        .ml_auto()
        .opacity(0.0)
        .group_hover(group.clone(), |s| s.opacity(1.0))
        .when(cm.can_delete, |d| {
            d.child(act(key("del"), TRASH, "comments.delete", "comments.deleteTip", true).on_click(move |_, window, cx| {
                let _ = d1.owner.update(cx, |me, cx| me.delete(c1.clone(), window, cx));
            }))
        })
        .when(cm.can_report, |d| {
            d.child(act(key("flag"), FLAG, "comments.flag", "comments.flagTip", false).on_click(move |ev, window, cx| {
                let _ = d2.owner.update(cx, |me, cx| me.flag_menu(c2.clone(), scope, ev.position(), window, cx));
            }))
        });
    let head = div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(p(8.0))
        .min_h(p(18.0))
        .child(
            div()
                .id(SharedString::from(key("who")))
                .flex()
                .items_baseline()
                .gap(p(4.0))
                .max_w_full()
                .cursor_pointer()
                .text_color(c("hi"))
                .aria_label(tp("comments.open", &[("name", &by.name)]))
                .hover(|s| s.underline())
                .child(div().min_w_0().truncate().font_weight(FontWeight::BOLD).child(by.name.clone()))
                .child(div().flex_none().text_color(c("txt3")).font_family(mono()).text_size(p(11.0)).child(common::tag(by.tag.unwrap_or(0))))
                .on_click(open()),
        )
        .when(by.admin, |d| d.child(orbiterm_ui_messages::parts::admin_mark().top(crate::common::u(-2.5))))
        .child(div().id(SharedString::from(key("time"))).text_color(c("txt3")).text_size(p(12.0)).tooltip(orbiterm_ui::tip(full_date(&cm.at))).child(ago(&cm.at)))
        .when(cm.pending, |d| {
            d.child(
                div()
                    .id(SharedString::from(key("pend")))
                    .px(p(6.0))
                    .border_1()
                    .border_color(ca("accent", 0.4))
                    .rounded(p(3.0))
                    .text_color(c("accent-soft"))
                    .font_family(mono())
                    .text_size(p(10.0))
                    .font_weight(FontWeight::BOLD)
                    .tooltip(orbiterm_ui::tip(t("comments.pendingTip")))
                    .child(common::upper(&t("comments.pending"))),
            )
        })
        .child(acts);
    div()
        .id(SharedString::from(key("cmi")))
        .group(group)
        .flex()
        .gap(p(12.0))
        .py(p(12.0))
        .map(|d| if first { d.pt_0() } else { d.border_t_1().border_color(ca("accent", 0.12)) })
        .when(cm.pending, |d| d.opacity(0.85))
        .aria_label(tp("comments.by", &[("name", &by.name)]))
        .child(div().id(SharedString::from(key("av"))).flex_none().cursor_pointer().child(common::face(by.avatar.as_deref(), &by.name, 36.0, 2.0, color, cx)).on_click(open()))
        .child(div().flex_1().min_w_0().flex().flex_col().child(head).child(div().mt(p(2.0)).child(body(&cm.body, filter, cm.id, revealed, doing))))
        .into_any_element()
}

// ---------- the box under a profile ----------

pub enum CommentsEvent {
    /// A name or a picture was clicked: open this person's profile.
    OpenProfile(String),
    /// This comment isn't there any more.
    Gone(i64),
    /// There may be new ones.
    New,
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    None,
    Ok,
    Error,
    Gone,
}

/// The menu of the reasons to report a comment, and the list it was opened in.
struct Flag {
    scope: &'static str,
    menu: Entity<menu::Menu>,
    _sub: Subscription,
}

pub struct Comments {
    /// The profile's id, your own page's too.
    id: String,
    is_self: bool,
    name: String,
    color: Hsla,
    status: Status,
    data: Page,
    page: i64,
    fetching: bool,
    asked_at: f64,
    draft: Entity<TextareaState>,
    uuid: Option<String>,
    busy: bool,
    err: String,
    emoji: Option<(Entity<Picker>, [Subscription; 2])>,
    mine: Entity<Mine>,
    rules: u64,
    revealed: HashSet<(i64, usize)>,
    flag: Option<Flag>,
    /// A read the live line asked for: one for several that come together.
    soon: Option<Task<()>>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<CommentsEvent> for Comments {}

impl Comments {
    /// `id` is an account's id, never "me".
    pub fn new(id: &str, is_self: bool, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx).placeholder(t("comments.placeholder"));
            s.set_auto_grow(2, 7, cx);
            s
        });
        if let Some(text) = cx.default_global::<Drafts>().0.get(id).cloned() {
            draft.update(cx, |d, cx| d.set_value(&text, window, cx));
        }
        let mine = mine(cx);
        mine.update(cx, |m, cx| m.load(false, cx));
        let mut subs = vec![
            cx.observe(&mine, |me: &mut Self, mine, cx| {
                // Who may write or see them changed: your own page's answer follows.
                if std::mem::replace(&mut me.rules, mine.read(cx).rules) != mine.read(cx).rules && me.is_self {
                    me.fetch(None, cx);
                }
                cx.notify();
            }),
            cx.subscribe_in(&draft, window, |me, draft, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    let text = draft.read(cx).value().to_string();
                    let id = me.id.clone();
                    cx.default_global::<Drafts>().0.insert(id, text);
                    me.err.clear();
                    cx.notify();
                }
                InputEvent::PressEnter { secondary: true, .. } => me.submit(window, cx),
                _ => {}
            }),
        ];
        subs.extend(common::on_live(cx, |me, kind, ev, cx| {
            let theirs = common::opt(ev, "profileId").map_or(me.is_self, |id| id == me.id);
            if !theirs || !matches!(kind, "profile_comment" | "profile_comment_gone") {
                return;
            }
            if kind == "profile_comment_gone" {
                me.drop_one(common::int(ev, "id"), cx);
            }
            me.soon = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                let _ = this.update(cx, |me, cx| {
                    cx.emit(CommentsEvent::New);
                    me.fetch(None, cx);
                });
            }));
        }));
        let mut me = Comments {
            id: id.to_owned(),
            is_self,
            name: name.to_owned(),
            color: c("accent"),
            status: Status::None,
            data: Page::default(),
            page: 1,
            fetching: false,
            asked_at: 0.0,
            draft,
            uuid: None,
            busy: false,
            err: String::new(),
            emoji: None,
            rules: mine.read(cx).rules,
            mine,
            revealed: HashSet::new(),
            flag: None,
            soon: None,
            _subs: subs,
        };
        me.fetch(None, cx);
        me
    }

    /// The rank's colour of the profile's owner, for the box's border.
    pub fn set_color(&mut self, color: Hsla, cx: &mut Context<Self>) {
        if self.color != color {
            self.color = color;
            cx.notify();
        }
    }

    /// The page is looked at again: asked anew when what is here is half a minute old.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        if now_ms() - self.asked_at > 30_000.0 {
            self.fetch(None, cx);
        }
    }

    /// Whether there is anything of it to show.
    pub fn shown(&self) -> bool {
        // Closed to new comments isn't hidden: the old ones stay, with a line saying nobody can write.
        let hidden = self.data.hidden.unwrap_or_else(|| self.data.setting == "off" || self.data.why.as_deref() == Some("off"));
        self.status == Status::Error || self.status == Status::Ok && (self.is_self || !hidden)
    }

    fn fetch(&mut self, page: Option<i64>, cx: &mut Context<Self>) {
        if self.fetching {
            return;
        }
        self.page = page.unwrap_or(self.page);
        self.fetching = true;
        let (id, want) = (self.id.clone(), self.page);
        let task = online::ask(cx, move |cl| read_page(cl, &id, HEAD as u32, want));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                me.fetching = false;
                me.asked_at = now_ms();
                match r {
                    Ok((page, data)) => {
                        me.page = page;
                        me.data = data;
                        me.status = Status::Ok;
                    }
                    Err(e) if matches!(e.code.as_str(), "not_found" | "gone") => {
                        me.status = Status::Gone;
                        me.data.comments.clear();
                    }
                    Err(_) if me.status != Status::Ok => me.status = Status::Error,
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_profile(&mut self, who: String, window: &mut Window, cx: &mut Context<Self>) {
        if !who.is_empty() {
            if layer::has_sheet(window, cx) {
                layer::close_sheet(window, cx);
            }
            cx.emit(CommentsEvent::OpenProfile(who));
        }
    }

    fn delete(&mut self, cm: Comment, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        orbiterm_ui::ask::confirm(t("comments.delete.ask"), "", t("comments.delete.yes"), window, cx, move |_, cx| {
            let _ = this.update(cx, |me, cx| {
                let (id, cid) = (me.id.clone(), cm.id);
                let task = online::ask(cx, move |cl| api::delete(cl, &id, cid));
                me.removed(cid, "comments.toast.deleted", task, cx);
            });
        });
    }

    /// Waits for a delete or a report; then the comment is gone here.
    fn removed(&mut self, cid: i64, done: &'static str, task: Task<ApiResult<()>>, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| match r {
                Err(e) if e.code != "not_found" => layer::toast_error(error_msg(&e), cx),
                _ => {
                    me.drop_one(cid, cx);
                    // The page is cut short: the next one's first comes up, and the pages are counted again.
                    cx.emit(CommentsEvent::New);
                    me.fetch(None, cx);
                    layer::toast(t(done), cx);
                }
            });
        })
        .detach();
    }

    fn drop_one(&mut self, cid: i64, cx: &mut Context<Self>) {
        if self.data.comments.iter().any(|c| c.id == cid) {
            self.data.comments.retain(|c| c.id != cid);
            self.data.total = (self.data.total - 1).max(0);
        }
        cx.emit(CommentsEvent::Gone(cid));
        cx.notify();
    }

    fn flag_menu(&mut self, cm: Comment, scope: &'static str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let mut items = vec![menu::Item::Off(t("comments.report.title").into())];
        items.extend(api::REASONS.map(|reason| {
            let (this, cid) = (this.clone(), cm.id);
            menu::Item::new(t(&format!("comments.report.{reason}")), move |_, cx| {
                let _ = this.update(cx, |me, cx| {
                    let id = me.id.clone();
                    let task = online::ask(cx, move |cl| api::report(cl, &id, cid, reason, None));
                    me.removed(cid, "comments.toast.reported", task, cx);
                });
            })
        }));
        let menu = menu::Menu::open(items, at, window, cx);
        let sub = cx.subscribe(&menu, |me, _, _: &DismissEvent, cx| {
            me.flag = None;
            cx.notify();
        });
        self.flag = Some(Flag { scope, menu, _sub: sub });
        cx.notify();
    }

    fn flag_in(&self, scope: &str) -> Option<Entity<menu::Menu>> {
        self.flag.as_ref().filter(|f| f.scope == scope).map(|f| f.menu.clone())
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = self.draft.read(cx).value().to_string();
        if let Some(code) = if text.trim().is_empty() { Some("empty") } else { (text.trim().chars().count() > MAX).then_some("too_long") } {
            self.err = error_msg(&ApiError::new(code));
            return cx.notify();
        }
        self.busy = true;
        self.err.clear();
        let uuid = self.uuid.get_or_insert_with(|| uuid::Uuid::new_v4().to_string()).clone();
        let id = self.id.clone();
        let task = online::ask(cx, move |cl| api::post(cl, &id, &text, &uuid));
        cx.spawn_in(window, async move |this, cx| {
            let r = task.await;
            let _ = this.update_in(cx, |me, window, cx| {
                me.busy = false;
                match r {
                    Ok(v) => {
                        me.uuid = None;
                        if let Some(cm) = v.get("comment").and_then(|c| serde_json::from_value::<Comment>(c.clone()).ok())
                            && me.page == 1
                            && !me.data.comments.iter().any(|x| x.id == cm.id)
                        {
                            me.data.comments.insert(0, cm);
                            me.data.comments.truncate(HEAD);
                        }
                        me.data.total += 1;
                        me.fetch(Some(1), cx);
                        me.draft.update(cx, |d, cx| {
                            d.set_value("", window, cx);
                            d.focus(window, cx);
                        });
                        cx.default_global::<Drafts>().0.remove(&me.id);
                        me.emoji = None;
                    }
                    Err(e) => {
                        // Refused for what it says: the next try is a new one. Not reached at all: the same uuid, so a
                        // resend gives back the first.
                        if e.code != "offline" {
                            me.uuid = None;
                        }
                        if matches!(e.code.as_str(), "comments_off" | "friends_only" | "blocked" | "comments_banned" | "min_hours" | "not_found") {
                            me.fetch(None, cx);
                        }
                        me.err = error_msg(&e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn toggle_emoji(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.emoji = if self.emoji.is_some() {
            None
        } else {
            let picker = cx.new(|cx| Picker::for_comments(window, cx));
            let subs = [
                cx.subscribe_in(&picker, window, |me, _, e: &Picked, window, cx| me.draft.update(cx, |d, cx| d.insert(&e.0, window, cx))),
                cx.subscribe_in(&picker, window, |me, _, _: &Closed, window, cx| me.close_emoji(window, cx)),
            ];
            window.focus(&picker.focus_handle(cx), cx);
            Some((picker, subs))
        };
        cx.notify();
    }

    fn close_emoji(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.emoji = None;
        self.draft.update(cx, |d, cx| d.focus(window, cx));
        cx.notify();
    }

    fn open_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.entity();
        let sheet = cx.new(|cx| AllSheet::new(owner, self.id.clone(), self.color, self.data.total, cx));
        layer::sheet(sheet, window, cx);
    }

    fn why_text(&self) -> String {
        let name = [("name", self.name.as_str())];
        match self.data.why.as_deref() {
            Some("self_off") => t("comments.why.selfOff"),
            Some("off") => tp("comments.why.off", &name),
            Some("friends_only") => tp("comments.why.friends", &name),
            Some("comments_banned") => t("comments.why.banned"),
            Some("min_hours") => min_hours(self.data.need_hours, self.data.active_seconds),
            _ => t("comments.why.blocked"),
        }
    }

    /// The box to write in.
    fn compose(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let text = self.draft.read(cx).value();
        let n = text.chars().count();
        let over = n > MAX;
        let post = controls::button("cm-post", t(if self.busy { "comments.posting" } else { "comments.post" }), Look::Main).h(p(28.0)).text_size(p(12.0));
        let post = if self.busy || over || text.trim().is_empty() { controls::off(post) } else { post.on_click(cx.listener(|me, _, window, cx| me.submit(window, cx))) };
        // Beside its button, on its left, whole in the window.
        let emoji = self.emoji.as_ref().map(|(picker, _)| {
            let small = window.viewport_size();
            let (w, h) = (p(360.0).to_pixels(window.rem_size()).min(small.width - px(16.0)), p(300.0).to_pixels(window.rem_size()).min(small.height - px(16.0)));
            let popup = anchored().anchor(Anchor::TopRight).snap_to_window_with_margin(px(8.0)).child(div().occlude().w(w).h(h).child(picker.clone()));
            div().absolute().top_0().left(p(-6.0)).child(deferred(popup).with_priority(2))
        });
        div()
            .relative()
            .on_action(cx.listener(|me, _: &gpui_base::input::Escape, window, cx| if me.emoji.is_some() { me.close_emoji(window, cx) } else { window.blur(cx) }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(p(4.0))
                    .border_1()
                    .border_color(ca("accent", 0.3))
                    .bg(black().opacity(0.3))
                    .child(div().px(p(12.0)).pt(p(10.0)).pb(p(4.0)).min_h(p(52.0)).text_color(c("hi")).text_size(p(13.0)).child(Textarea::new(&self.draft)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(p(8.0))
                            .px(p(8.0))
                            .pb(p(8.0))
                            .pt(p(4.0))
                            .child(div().flex_1().min_w_0().text_color(c("red")).text_size(p(12.0)).child(self.err.clone()))
                            .child(div().flex_none().text_color(c(if over { "red" } else { "txt3" })).font_family(mono()).text_size(p(11.0)).child(tp("comments.counter", &[("n", &i18n::grouped(n as i64)), ("max", &i18n::grouped(MAX as i64))])))
                            .child(div().relative().children(emoji).child(orbiterm_ui::icon_button("cm-emoji", SMILE, t("comments.emoji")).on_click(cx.listener(|me, _, window, cx| me.toggle_emoji(window, cx)))))
                            .child(post),
                    ),
            )
    }
}

/// A page of the comments and its number: one that is gone (its last comment was deleted) steps back.
fn read_page(c: &Client, id: &str, size: u32, page: i64) -> ApiResult<(i64, Page)> {
    let got = api::list(c, id, size, page as u32, None)?;
    if page <= 1 || !got.comments.is_empty() {
        return Ok((page, got));
    }
    let page = (page - 1).min(pages_of(got.total, size as usize));
    Ok((page, api::list(c, id, size, page as u32, None)?))
}

/// Not enough active hours yet to write on other people's profiles: how many it takes, and how much you have.
fn min_hours(need: Option<f64>, have: Option<f64>) -> String {
    let need = need.unwrap_or(0.0).round() as i64;
    tp("comments.why.minHours", &[("count", &need.to_string()), ("n", &i18n::grouped(need)), ("have", &orbiterm_cloud::xp::dur(have.unwrap_or(0.0).max(0.0) as i64))])
}

fn error_msg(e: &ApiError) -> String {
    let n = |k: &str| e.body.get(k).and_then(Value::as_f64);
    match e.code.as_str() {
        "empty" => t("comments.err.empty"),
        "too_long" => tp("comments.err.tooLong", &[("max", &i18n::grouped(MAX as i64))]),
        "too_frequent" => match e.retry_after.filter(|s| *s > 0.0) {
            Some(s) => tp("comments.err.tooFrequent", &[("time", &common::wait(s))]),
            None => t("comments.err.tooFrequentSoon"),
        },
        "duplicate" => t("comments.err.duplicate"),
        "links_need_account" => t("comments.err.links"),
        "comments_banned" => {
            let until = e.until.as_deref().and_then(|u| chrono::DateTime::parse_from_rfc3339(u).ok());
            match until {
                Some(u) if (u.timestamp_millis() as f64 - now_ms()) < 5.0 * 365.0 * 864e5 => tp("comments.err.banned", &[("date", &common::date_of(&u.to_rfc3339()))]),
                _ => t("comments.err.bannedForever"),
            }
        }
        "min_hours" => min_hours(n("needHours"), n("activeSeconds")),
        "comments_off" => t("comments.err.off"),
        "friends_only" => t("comments.err.friends"),
        "blocked" => t("comments.err.blocked"),
        "not_found" => t("comments.err.gone"),
        "offline" => t("comments.err.offline"),
        _ => t("comments.err.generic"),
    }
}

/// A line in place of the box, with the way to the setting when it is yours to change.
fn note(text: String, link: Option<&str>) -> Div {
    let base = div().px(p(12.0)).py(p(10.0)).rounded(p(4.0)).border_1().border_dashed().border_color(ca("accent", 0.28)).text_color(c("dim")).text_size(p(13.0)).child(text);
    base.children(link.map(|l| {
        div()
            .id("cm-setting")
            .mt(p(2.0))
            .cursor_pointer()
            .text_color(c("accent"))
            .hover(|s| s.text_color(c("hi")))
            .child(t(l))
            .on_click(|_, window, cx| orbiterm_ui_settings::open_settings(Some("privacy"), window, cx))
    }))
}

impl Render for Comments {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.shown() {
            return div().into_any_element();
        }
        let ok = self.status == Status::Ok;
        let m = self.mine.read(cx);
        let filter = m.filter();
        let self_off = self.is_self && (self.data.why.as_deref() == Some("self_off") || m.loaded && m.who() == "off");
        // Yours, shown to nobody: nobody would read what you write here.
        let self_hidden = self.is_self && m.loaded && !m.comments_visible();
        let total = self.data.total;
        let title = div()
            .flex()
            .items_baseline()
            .child(div().text_color(c("accent")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(p(11.0)).child(t("comments.title")))
            .when(ok && total > 0, |d| d.child(div().ml(p(8.0)).text_color(c("txt3")).text_size(p(13.0)).child(i18n::grouped(total))));
        let view_all = (ok && total > 0).then(|| {
            div()
                .id("cm-viewall")
                .absolute()
                .top(p(12.0))
                .right(p(20.0))
                .cursor_pointer()
                .text_color(c("accent-soft"))
                .text_size(p(12.0))
                .hover(|s| s.text_color(c("hi")).underline())
                .child(tp("comments.viewAll", &[("count", &total.to_string())]))
                .on_click(cx.listener(|this, _, window, cx| this.open_all(window, cx)))
        });
        let top = ok.then(|| {
            if self_hidden {
                note(t("comments.why.selfHiddenNote"), Some("comments.why.selfHiddenLink"))
            } else if self_off {
                note(t("comments.why.selfOffNote"), Some("comments.why.selfOffLink"))
            } else if self.data.can_post {
                self.compose(window, cx)
            } else {
                note(self.why_text(), None)
            }
        });
        let doing = Doing { owner: cx.weak_entity() };
        let rows: Vec<AnyElement> = self.data.comments.iter().filter(|_| ok).enumerate().map(|(i, cm)| item(cm, "head", i == 0, filter, &self.revealed, &doing, self.color, cx)).collect();
        let empty = (ok && rows.is_empty()).then(|| {
            let more = if self.data.can_post { format!(" {}", t("comments.emptyCanPost")) } else { String::new() };
            div().text_color(c("dim")).text_size(p(13.0)).child(t("comments.empty") + &more)
        });
        let this = cx.weak_entity();
        let pager = pager(self.page, total, HEAD, "cmp", move |target, _, cx| {
            let _ = this.update(cx, |me, cx| me.fetch(Some(target), cx));
        });
        let failed = (!ok).then(|| {
            div()
                .flex()
                .items_center()
                .gap(p(12.0))
                .child(div().text_color(c("dim")).text_size(p(13.0)).child(t("comments.loadFailed")))
                .child(controls::button("cm-retry", t("common.retry"), Look::Plain).on_click(cx.listener(|this, _, _, cx| this.fetch(None, cx))))
        });
        div()
            .id("cm-box")
            .relative()
            .flex()
            .flex_col()
            .gap(p(14.0))
            .min_w_0()
            .px(p(20.0))
            .pt(p(14.0))
            .pb(p(16.0))
            .rounded(p(4.0))
            .border_1()
            .border_color(self.color.opacity(0.2))
            .bg(black().opacity(0.28))
            .font_family(common::sans())
            .aria_label(t("comments.title"))
            .child(title)
            .children(view_all)
            .children(top)
            .child(div().flex().flex_col().children(rows))
            .child(div().flex().flex_wrap().items_center().gap_x(p(16.0)).gap_y(p(8.0)).children(empty).children(failed).children(pager.filter(|_| ok)))
            .children(self.flag_in("head"))
            .into_any_element()
    }
}

// ---------- "View all": the sheet with fifty a page ----------

struct AllSheet {
    owner: Entity<Comments>,
    id: String,
    color: Hsla,
    page: i64,
    total: i64,
    list: Vec<Comment>,
    fetching: bool,
    err: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    _subs: [Subscription; 2],
}

impl AllSheet {
    fn new(owner: Entity<Comments>, id: String, color: Hsla, total: i64, cx: &mut Context<Self>) -> Self {
        let subs = [
            // An uncovered spoiler and the report's menu are the box's.
            cx.observe(&owner, |_, _, cx| cx.notify()),
            cx.subscribe(&owner, |me: &mut Self, _, ev: &CommentsEvent, cx| match ev {
                CommentsEvent::Gone(cid) => {
                    me.list.retain(|c| c.id != *cid);
                    cx.notify();
                }
                CommentsEvent::New => me.fetch(me.page, cx),
                CommentsEvent::OpenProfile(_) => {}
            }),
        ];
        let mut me = AllSheet { owner, id, color, page: 1, total, list: Vec::new(), fetching: false, err: false, focus: cx.focus_handle(), scroll: ScrollHandle::new(), _subs: subs };
        me.fetch(1, cx);
        me
    }

    fn fetch(&mut self, page: i64, cx: &mut Context<Self>) {
        self.page = page;
        self.fetching = true;
        self.err = false;
        let id = self.id.clone();
        let task = online::ask(cx, move |cl| read_page(cl, &id, PAGE, page));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                me.fetching = false;
                match r {
                    Ok((page, got)) => (me.page, me.total, me.list) = (page, got.total, got.comments),
                    Err(_) => {
                        me.err = true;
                        layer::toast_error(t("comments.err.offline"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Focusable for AllSheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for AllSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = self.owner.read(cx);
        let (revealed, flag, filter) = (owner.revealed.clone(), owner.flag_in("all"), owner.mine.read(cx).filter());
        let doing = Doing { owner: self.owner.downgrade() };
        let rows: Vec<AnyElement> = self.list.iter().enumerate().map(|(i, cm)| item(cm, "all", i == 0, filter, &revealed, &doing, self.color, cx)).collect();
        let note = (rows.is_empty() && !self.fetching).then(|| t(if self.err { "comments.loadFailed" } else { "comments.empty" }));
        let this = cx.weak_entity();
        let pager = pager(self.page, self.total, PAGE as usize, "cma", move |target, _, cx| {
            let _ = this.update(cx, |me, cx| {
                me.scroll.set_offset(Point::default());
                me.fetch(target, cx);
            });
        });
        div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .w(p(720.0))
            .max_w_full()
            .max_h_full()
            .rounded(p(8.0))
            .border_1()
            .border_color(ca("accent", 0.5))
            .bg(c("panel"))
            .shadow_lg()
            .font_family(common::sans())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(p(16.0))
                    .px(p(20.0))
                    .py(p(12.0))
                    .border_b_1()
                    .border_color(ca("accent", 0.2))
                    .child(div().text_color(c("accent")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(p(11.0)).child(tp("comments.allTitle", &[("count", &self.total.to_string())])))
                    .child(controls::button("cm-close", t("comments.close"), Look::Quiet).on_click(|_, window, cx| layer::close_sheet(window, cx))),
            )
            .child(
                div()
                    .id("cm-all-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .gap(p(14.0))
                    .px(p(20.0))
                    .py(p(14.0))
                    .when(self.fetching, |d| d.opacity(0.55))
                    .child(div().flex().flex_col().flex_none().children(rows))
                    .children(note.map(|n| div().text_color(c("dim")).text_size(p(13.0)).child(n)))
                    .children(pager.map(|d| d.flex_none())),
            )
            .children(flag)
    }
}
