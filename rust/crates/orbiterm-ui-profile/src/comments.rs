//! Signatures on a profile (comments.js): the newest six in pages, "View all" for fifty a page, a box to write in (x/1000,
//! emoji), Delete on yours and on any on your own profile, "Hide and report" on the others, BBCode drawn strictly, and the
//! settings (who may write, who sees them, the people you blocked).

use crate::common;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, TextareaState, Textarea};
use orbiterm_base::{i18n, now_ms, t, tp};
use orbiterm_cloud::comments::{self as api, Comment, Page, HEAD, MAX, PAGE};
use orbiterm_ui::controls::{self, Look};
use orbiterm_ui::{c, ca, em, hair, icon, layer, menu, one_line, online};
use serde_json::{Map, Value, json};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::time::{Duration, Instant};

const TRASH: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M2.8 4.2h10.4M6.2 4.2V2.8h3.6v1.4M4 4.2l.6 8.4c0 .5.4.9.9.9h5c.5 0 .9-.4.9-.9l.6-8.4M6.6 6.8v4M9.4 6.8v4"/></svg>"##;
const FLAG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M3.6 14V2.4M3.6 3h8.1l-1.7 2.9 1.7 2.9H3.6"/></svg>"##;
const SMILE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="8" r="6.2"/><path d="M5.3 9.6c.7 1 1.6 1.5 2.7 1.5s2-.5 2.7-1.5"/><path d="M5.9 6.1h.01M10.1 6.1h.01"/></svg>"##;

/// A CSS px as the em of the app's 12.5 pt text.
fn p(px: f32) -> Rems {
    em(px / 12.5)
}

/// A few emoji for the picker (today's loads a 144 kB list of the messages; this is the common ones).
const EMOJI: &[&str] = &[
    "😀", "😁", "😂", "🤣", "😊", "😍", "😘", "😎", "🤔", "😅", "😉", "🙂", "🙃", "😇", "🥳", "😴", "😭", "😡", "😱", "🤯", "👍", "👎", "👏", "🙌", "🙏", "💪", "👀", "🤝", "✌️", "👋", "❤️", "🧡", "💛", "💚", "💙", "💜", "🖤", "💔", "🔥", "✨", "⭐", "🎉", "🎂", "🚀", "💯", "✅", "❌", "⚡", "☕", "🍕", "🍺", "🎮", "💻", "🐛", "🦄", "🌈", "🌙", "☀️", "🌍", "🐱", "🐶", "🦊", "🐼", "🐧", "🦉",
];

// ---------- the settings, kept for every comments view ----------

/// The four settings (`GET/PUT v1/settings`) and the people you blocked.
pub struct Prefs {
    pub who: String,
    pub visible: bool,
    pub notify: bool,
    pub filter: bool,
    pub loaded: bool,
    revs: HashMap<String, i64>,
    pub blocks: Option<Vec<Value>>,
    asked: Option<Instant>,
}

struct PrefsHandle(Entity<Prefs>);
impl Global for PrefsHandle {}

/// The one `Prefs` of the program.
pub fn prefs(cx: &mut App) -> Entity<Prefs> {
    if let Some(h) = cx.try_global::<PrefsHandle>() {
        return h.0.clone();
    }
    let e = cx.new(|_| Prefs { who: "everyone".into(), visible: true, notify: true, filter: true, loaded: false, revs: HashMap::new(), blocks: None, asked: None });
    cx.set_global(PrefsHandle(e.clone()));
    e
}

const KEYS: [(&str, &str); 4] = [("who", "profile.comments"), ("visible", "profile.commentsVisible"), ("notify", "notify.profileComments"), ("filter", "content.filterProfanity")];

impl Prefs {
    fn apply(&mut self, set: &Map<String, Value>) {
        if let Some(w) = set.get("profile.comments").and_then(Value::as_str).filter(|w| api::WHO_VALUES.contains(w)) {
            self.who = w.to_owned();
        }
        if let Some(v) = set.get("profile.commentsVisible") {
            self.visible = v.as_str() != Some("nobody");
        }
        if let Some(v) = set.get("notify.profileComments") {
            self.notify = v.as_bool() != Some(false);
        }
        if let Some(v) = set.get("content.filterProfanity") {
            self.filter = v.as_bool() != Some(false);
        }
    }

    /// Reads the settings and the blocked people (at most every ten seconds).
    pub fn load(&mut self, cx: &mut Context<Self>) {
        if self.asked.is_some_and(|a| a.elapsed() < Duration::from_secs(10)) {
            return;
        }
        self.asked = Some(Instant::now());
        let (s, b) = (online::ask(cx, orbiterm_cloud::account::settings_get), online::ask(cx, orbiterm_cloud::social::blocks));
        cx.spawn(async move |this, cx| {
            let settings = s.await;
            let blocks = b.await;
            let _ = this.update(cx, |me, cx| {
                if let Ok(r) = settings {
                    me.apply(&r.settings);
                    me.revs = r.revs;
                    me.loaded = true;
                }
                if let Ok(v) = blocks {
                    me.blocks = Some(common::list(&v, "blocks").to_vec());
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A setting as it is now, for a change of one of `who`, `visible`, `notify`, `filter`.
    pub fn set(&mut self, name: &'static str, value: Value, cx: &mut Context<Self>) {
        let was = (self.who.clone(), self.visible, self.notify, self.filter);
        let mut one = Map::new();
        one.insert(name.to_owned(), value.clone());
        // Shown at once, taken back when the server says no.
        match name {
            "who" => self.who = value.as_str().unwrap_or("everyone").to_owned(),
            "visible" => self.visible = value.as_bool().unwrap_or(true),
            "notify" => self.notify = value.as_bool().unwrap_or(true),
            _ => self.filter = value.as_bool().unwrap_or(true),
        }
        cx.notify();
        let key = KEYS.iter().find(|(n, _)| *n == name).map_or("", |(_, k)| *k).to_owned();
        let sent = if name == "visible" { json!(if value.as_bool() == Some(false) { "nobody" } else { "everyone" }) } else { value };
        let base: HashMap<String, i64> = self.revs.get(&key).map(|r| (key.clone(), *r)).into_iter().collect();
        let task = online::ask(cx, move |cl| orbiterm_cloud::account::settings_put(cl, &Map::from_iter([(key, sent)]), &base));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| match r {
                Ok(reply) => {
                    me.revs.extend(reply.revs);
                    cx.notify();
                }
                Err(_) => {
                    (me.who, me.visible, me.notify, me.filter) = was;
                    layer::toast_error(t("settings.toast.cmtFailed"), cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn unblock(&mut self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        let task = {
            let id = id.clone();
            online::ask(cx, move |cl| orbiterm_cloud::social::unblock(cl, &id))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| match r {
                Ok(_) => {
                    let name = me.blocks.as_ref().and_then(|b| b.iter().find(|x| common::s(x, "id") == id)).map(|x| common::s(x, "name")).unwrap_or_default();
                    if let Some(b) = me.blocks.as_mut() {
                        b.retain(|x| common::s(x, "id") != id);
                    }
                    layer::toast(tp("comments.toast.unblocked", &[("name", &name)]), cx);
                    cx.notify();
                }
                Err(_) => layer::toast_error(t("comments.toast.blockFailed"), cx),
            });
        })
        .detach();
    }

    /// Blocks a person (the profile's "more" menu).
    pub fn block(&mut self, id: &str, name: &str, tag: i64, cx: &mut Context<Self>) {
        let (idc, name) = (id.to_owned(), name.to_owned());
        let task = {
            let id = idc.clone();
            online::ask(cx, move |cl| orbiterm_cloud::social::block(cl, &id))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| match r {
                Ok(_) => {
                    let mut list: Vec<Value> = me.blocks.take().unwrap_or_default();
                    list.retain(|x| common::s(x, "id") != idc);
                    list.insert(0, json!({ "id": idc, "name": name, "tag": tag }));
                    me.blocks = Some(list);
                    layer::toast(tp("comments.toast.blocked", &[("name", &name)]), cx);
                    cx.notify();
                }
                Err(_) => layer::toast_error(t("comments.toast.blockFailed"), cx),
            });
        })
        .detach();
    }

    /// For a picture or a try without a server.
    pub fn seed(&mut self, who: &str, visible: bool, blocks: Vec<Value>) {
        self.who = who.to_owned();
        self.visible = visible;
        self.loaded = true;
        self.blocks = Some(blocks);
        self.asked = Some(Instant::now());
    }
}

/// The settings of Settings > Privacy that belong here: who may write, who sees them, the notice and the filter, and the list
/// of the people you blocked. A view for the settings pane.
pub struct PrivacyPane {
    prefs: Entity<Prefs>,
    _sub: Subscription,
}

impl PrivacyPane {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let prefs = prefs(cx);
        let sub = cx.observe(&prefs, |_, _, cx| cx.notify());
        prefs.update(cx, |p, cx| p.load(cx));
        PrivacyPane { prefs, _sub: sub }
    }
}

impl Render for PrivacyPane {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pr = self.prefs.read(cx);
        let (who, visible, notify, filter) = (pr.who.clone(), pr.visible, pr.notify, pr.filter);
        let blocks = pr.blocks.clone();
        let handle = self.prefs.clone();
        let set = |name: &'static str, on: bool, label: String| {
            let h = handle.clone();
            controls::switch(name, on, label, move |v, _, cx| h.update(cx, |p, cx| p.set(name, json!(v), cx)))
        };
        let h = handle.clone();
        let who_options: Vec<(String, SharedString)> = api::WHO_VALUES.iter().map(|v| ((*v).to_owned(), t(&format!("settings.cmt.{v}")).into())).collect();
        let segments = controls::segments("cm-who", &who, &who_options, move |v, _, cx| h.update(cx, |p, cx| p.set("who", json!(v), cx)));
        let blocks_list = match &blocks {
            None => div().px(em(1.0)).py(em(0.5)).text_color(c("txt3")).child(t(if pr.asked.is_some() { "comments.blocks.loading" } else { "comments.blocks.failed" })),
            Some(b) if b.is_empty() => div().px(em(1.0)).py(em(0.5)).text_color(c("txt3")).child(t("comments.blocks.empty")),
            Some(b) => div().flex().flex_col().children(b.iter().enumerate().map(|(i, x)| {
                let (id, name) = (common::s(x, "id"), common::s(x, "name"));
                let h = handle.clone();
                div()
                    .flex()
                    .items_center()
                    .gap(em(0.8))
                    .px(em(1.0))
                    .py(em(0.5))
                    .child(controls::avatar(common::opt(x, "avatar").as_deref(), &name, 1.8, cx))
                    .child(div().flex_1().min_w_0().flex().items_baseline().gap(em(0.3)).text_color(c("hi")).child(one_line(name).font_weight(FontWeight::BOLD)).child(div().text_color(c("txt3")).text_size(em(0.88)).child(common::tag(common::int(x, "tag")))))
                    .child(controls::button(("unblock", i), t("comments.blocks.unblock"), Look::Plain).on_click(move |_, _, cx| h.update(cx, |p, cx| p.unblock(&id, cx))))
            })),
        };
        div()
            .flex()
            .flex_col()
            .child(controls::row(t("settings.cmv"), t("settings.cmv.hint"), set("visible", visible, t("settings.cmv.tip"))))
            .when(visible, |d| d.child(controls::row(t("settings.cmt"), t("settings.cmt.hint"), segments)))
            .child(controls::row(t("settings.cmtn"), t("settings.cmtn.hint"), set("notify", notify, t("settings.cmtn.tip"))))
            .child(controls::row(t("settings.cmf"), t("settings.cmf.hint"), set("filter", filter, t("settings.cmf.tip"))))
            .child(controls::heading(t("settings.cmb")))
            .child(blocks_list)
    }
}

// ---------- the text: BBCode, strictly ----------

#[derive(Clone)]
enum Act {
    Link(String),
    Spoiler(usize),
}

#[derive(Default)]
struct Block {
    text: String,
    runs: Vec<(Range<usize>, Style)>,
    acts: Vec<(Range<usize>, Act)>,
    level: u8,
}

#[derive(Clone, Default, PartialEq)]
struct Style {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    link: bool,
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
    let consumed_head = raw.len() - after.len();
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
    let _ = consumed_head;
    Some((raw.len() - attr_part[end + 1..].len(), closing, name, Some(attr_part[..end].to_owned())))
}

/// The address made safe (a full http/https one), or None.
fn safe_url(s: &str) -> Option<String> {
    let s = s.trim().trim_matches('"').trim();
    let lower = s.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) || s.len() > 2000 || s.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return None;
    }
    let after = &s[s.find("://")? + 3..];
    let authority = after.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') || authority.starts_with(':') {
        return None;
    }
    Some(s.to_owned())
}

struct Builder<'a> {
    parts: Vec<Part>,
    cur: Option<Block>,
    frames: Vec<Frame>,
    filter: bool,
    next_spoiler: &'a mut usize,
}

impl Builder<'_> {
    fn level(&self) -> u8 {
        self.frames.iter().filter_map(|f| f.tag.strip_prefix('h').and_then(|n| n.parse::<u8>().ok())).min().unwrap_or(0)
    }

    fn flush(&mut self) {
        if let Some(b) = self.cur.take()
            && !b.text.is_empty()
        {
            self.parts.push(Part::Text(b));
        }
    }

    fn style(&self) -> (Style, Option<String>) {
        let has = |t: &str| self.frames.iter().any(|f| f.tag == t);
        let link = self.frames.iter().rev().find_map(|f| f.href.clone());
        let spoiler = self.frames.iter().rev().find_map(|f| f.spoiler);
        (Style { bold: has("b") || self.level() > 0, italic: has("i"), underline: has("u"), strike: has("strike"), link: link.is_some(), spoiler }, link)
    }

    fn push(&mut self, s: &str, link: Option<String>, extra_link: bool) {
        if s.is_empty() {
            return;
        }
        let level = self.level();
        if self.cur.as_ref().is_some_and(|b| b.level != level) {
            self.flush();
        }
        let (mut style, frame_link) = self.style();
        let link = link.or(frame_link);
        style.link = link.is_some() || extra_link;
        let b = self.cur.get_or_insert_with(|| Block { level, ..Default::default() });
        let start = b.text.len();
        b.text.push_str(s);
        let range = start..b.text.len();
        if let Some(sp) = style.spoiler {
            b.acts.push((range.clone(), Act::Spoiler(sp)));
        } else if let Some(l) = link {
            b.acts.push((range.clone(), Act::Link(l)));
        }
        b.runs.push((range, style));
    }

    /// Plain text: bad words masked, and (`links`) addresses typed in it made clickable.
    fn put(&mut self, raw: &str, links: bool) {
        if raw.is_empty() {
            return;
        }
        let masked = api::shown(raw, self.filter);
        if !links {
            return self.push(&masked, None, false);
        }
        let mut rest = masked.as_str();
        while let Some(at) = ["http://", "https://"].iter().filter_map(|p| rest.to_ascii_lowercase().find(p)).min() {
            let tail = &rest[at..];
            let end = tail.find(|c: char| c.is_whitespace() || "<>[]\"".contains(c)).unwrap_or(tail.len());
            let mut url = &tail[..end];
            // The sentence's own punctuation after an address isn't part of it.
            while url.ends_with(['.', ',', ';', ':', '!', '?', ')', '\'']) {
                if url.ends_with(')') && url.matches('(').count() >= url.matches(')').count() {
                    break;
                }
                url = &url[..url.len() - 1];
            }
            match safe_url(url) {
                Some(href) => {
                    self.push(&rest[..at], None, false);
                    self.push(url, Some(href), false);
                    rest = &rest[at + url.len()..];
                }
                None => {
                    self.push(&rest[..at + 1], None, false);
                    rest = &rest[at + 1..];
                }
            }
        }
        self.push(rest, None, false);
    }

    fn close(&mut self) {
        if let Some(f) = self.frames.pop()
            && f.tag.starts_with('h')
            && f.tag.len() == 2
        {
            self.flush();
        }
    }
}

fn parse(raw: &str, filter: bool, next_spoiler: &mut usize) -> Vec<Part> {
    let mut b = Builder { parts: Vec::new(), cur: None, frames: Vec::new(), filter, next_spoiler };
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
                            b.push(raw[end..s].trim(), Some(href), true);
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
    Some(row.child(cell(">".into(), page + 1, page >= n, t("comments.page.next"), format!("{scope}-next"), &go)))
}

// ---------- one comment ----------

/// What a comment's buttons do, by the view that owns them.
#[derive(Clone)]
struct Doing {
    owner: WeakEntity<Comments>,
}

fn body(raw: &str, filter: bool, cid: i64, revealed: &HashSet<(i64, usize)>, doing: &Doing, spoilers: &mut usize) -> AnyElement {
    let parts = parse(raw, filter, spoilers);
    let mut col = div().flex().flex_col().min_w_0().text_color(c("txt")).text_size(p(13.0)).line_height(relative(1.45));
    for (n, part) in parts.into_iter().enumerate() {
        match part {
            Part::Rule => col = col.child(div().my(p(8.0)).h(px(1.0)).bg(ca("accent", 0.3))),
            Part::Text(b) => {
                let highlights: Vec<(Range<usize>, HighlightStyle)> = b
                    .runs
                    .iter()
                    .map(|(r, s)| {
                        let hidden = s.spoiler.is_some_and(|sp| !revealed.contains(&(cid, sp)));
                        let shown_spoiler = s.spoiler.is_some() && !hidden;
                        let mut h = HighlightStyle::default();
                        if s.bold {
                            h.font_weight = Some(FontWeight::BOLD);
                        }
                        if s.italic {
                            h.font_style = Some(FontStyle::Italic);
                        }
                        let line = |color: Hsla| UnderlineStyle { thickness: px(1.0), color: Some(color), wavy: false };
                        if s.underline {
                            h.underline = Some(line(c("txt")));
                        }
                        if s.link && !hidden {
                            h.color = Some(c("accent-soft"));
                            h.underline = Some(line(ca("accent", 0.5)));
                        }
                        if s.strike {
                            h.strikethrough = Some(StrikethroughStyle { thickness: px(1.0), color: None });
                            h.fade_out = Some(0.2);
                        }
                        if hidden {
                            h.color = Some(c("txt3"));
                            h.background_color = Some(c("txt3"));
                            h.underline = None;
                        } else if shown_spoiler {
                            h.background_color = Some(ca("accent", 0.14));
                        } else if s.bold && h.color.is_none() {
                            h.color = Some(c("hi"));
                        }
                        (r.clone(), h)
                    })
                    .collect();
                let ranges: Vec<Range<usize>> = b.acts.iter().map(|(r, _)| r.clone()).collect();
                let acts: Vec<Act> = b.acts.iter().map(|(_, a)| a.clone()).collect();
                let doing = doing.clone();
                let text = InteractiveText::new(SharedString::from(format!("cmb-{cid}-{n}")), StyledText::new(b.text.clone()).with_highlights(highlights)).on_click(ranges, move |ix, window, cx| match &acts[ix] {
                    Act::Spoiler(s) => {
                        let s = *s;
                        let _ = doing.owner.update(cx, |t, cx| {
                            t.revealed.insert((cid, s));
                            cx.notify();
                        });
                    }
                    Act::Link(url) => {
                        let url = url.clone();
                        let _ = doing.owner.update(cx, |t, cx| t.leave(url, window, cx));
                    }
                });
                let size = match b.level {
                    1 => Some(20.0),
                    2 => Some(17.0),
                    3 => Some(14.0),
                    _ => None,
                };
                col = col.child(div().when_some(size, |d, s| d.my(p(4.0)).text_size(p(s)).text_color(c("hi")).font_weight(FontWeight::BOLD)).child(text));
            }
        }
    }
    col.into_any_element()
}

fn item(cm: &Comment, scope: &'static str, filter: bool, revealed: &HashSet<(i64, usize)>, doing: &Doing, color: Hsla, cx: &mut App) -> AnyElement {
    let by = &cm.by;
    let group = SharedString::from(format!("cmg-{scope}-{}", cm.id));
    let name = by.name.clone();
    let who = by.id.clone();
    let (d1, d2, d3) = (doing.clone(), doing.clone(), doing.clone());
    let (c1, c2) = (cm.clone(), cm.clone());
    let mut spoilers = 0usize;
    let acts = div()
        .flex()
        .gap(p(4.0))
        .ml_auto()
        .opacity(0.0)
        .group_hover(group.clone(), |s| s.opacity(1.0))
        .when(cm.can_delete, |d| {
            d.child(
                div()
                    .id(SharedString::from(format!("del-{scope}-{}", cm.id)))
                    .flex()
                    .items_center()
                    .gap(p(4.0))
                    .h(p(24.0))
                    .px(p(8.0))
                    .rounded(p(4.0))
                    .cursor_pointer()
                    .text_color(c("dim"))
                    .text_size(p(12.0))
                    .hover(|s| s.bg(ca("accent", 0.16)).text_color(c("red")))
                    .aria_label(t("comments.deleteTip"))
                    .tooltip(orbiterm_ui::tip(t("comments.deleteTip")))
                    .child(icon(TRASH, 0.9, c("dim")))
                    .child(t("comments.delete"))
                    .on_click(move |_, window, cx| {
                        let c = c1.clone();
                        let _ = d1.owner.update(cx, |t, cx| t.delete(c, window, cx));
                    }),
            )
        })
        .when(cm.can_report, |d| {
            d.child(
                div()
                    .id(SharedString::from(format!("flag-{scope}-{}", cm.id)))
                    .flex()
                    .items_center()
                    .gap(p(4.0))
                    .h(p(24.0))
                    .px(p(8.0))
                    .rounded(p(4.0))
                    .cursor_pointer()
                    .text_color(c("dim"))
                    .text_size(p(12.0))
                    .hover(|s| s.bg(ca("accent", 0.16)).text_color(c("hi")))
                    .aria_label(t("comments.flagTip"))
                    .tooltip(orbiterm_ui::tip(t("comments.flagTip")))
                    .child(icon(FLAG, 0.9, c("dim")))
                    .child(t("comments.flag"))
                    .on_click(move |ev, window, cx| {
                        let at = match ev {
                            ClickEvent::Mouse(m) => m.up.position,
                            _ => window.mouse_position(),
                        };
                        let c = c2.clone();
                        let _ = d2.owner.update(cx, |t, cx| t.flag_menu(c, at, window, cx));
                    }),
            )
        });
    let head = div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(p(8.0))
        .min_h(p(18.0))
        .child(
            div()
                .id(SharedString::from(format!("who-{scope}-{}", cm.id)))
                .flex()
                .items_baseline()
                .gap(p(4.0))
                .cursor_pointer()
                .text_color(c("hi"))
                .aria_label(tp("comments.open", &[("name", &name)]))
                .hover(|s| s.underline())
                .child(div().font_weight(FontWeight::BOLD).child(name.clone()))
                .child(div().text_color(c("txt3")).text_size(p(11.0)).child(common::tag(by.tag.unwrap_or(0))))
                .on_click(move |_, window, cx| {
                    let who = who.clone();
                    let _ = d3.owner.update(cx, |t, cx| t.open_profile(who, window, cx));
                }),
        )
        .when(by.admin, |d| d.child(controls::pill("root#", c("accent"))))
        .child(div().id(SharedString::from(format!("time-{scope}-{}", cm.id))).text_color(c("txt3")).text_size(p(12.0)).tooltip(orbiterm_ui::tip(full_date(&cm.at))).child(ago(&cm.at)))
        .when(cm.pending, |d| d.child(div().id(SharedString::from(format!("pend-{scope}-{}", cm.id))).px(p(6.0)).border_1().border_color(ca("accent", 0.4)).rounded(p(3.0)).text_color(c("accent-soft")).text_size(p(10.0)).font_weight(FontWeight::BOLD).tooltip(orbiterm_ui::tip(t("comments.pendingTip"))).child(t("comments.pending").to_uppercase())))
        .child(acts);
    let _ = color;
    div()
        .id(SharedString::from(format!("cmi-{scope}-{}", cm.id)))
        .group(group)
        .flex()
        .gap(p(12.0))
        .py(p(12.0))
        .border_t_1()
        .border_color(hair())
        .when(cm.pending, |d| d.opacity(0.85))
        .aria_label(tp("comments.by", &[("name", &by.name)]))
        .child(div().flex_none().w(p(36.0)).h(p(36.0)).rounded(p(2.0)).overflow_hidden().child(controls::avatar(by.avatar.as_deref(), &by.name, 36.0 / 12.5, cx).rounded(p(2.0))))
        .child(div().flex_1().min_w_0().flex().flex_col().child(head).child(div().mt(p(2.0)).child(body(&cm.body, filter, cm.id, revealed, doing, &mut spoilers))))
        .into_any_element()
}

// ---------- the box under a profile ----------

pub enum CommentsEvent {
    /// A name or a picture was clicked: open this person's profile.
    OpenProfile(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Status {
    None,
    Ok,
    Error,
    Gone,
}

pub struct Comments {
    id: String,
    is_self: bool,
    is_friend: bool,
    name: String,
    color: Hsla,
    status: Status,
    data: Page,
    list: Vec<Comment>,
    page: i64,
    fetching: bool,
    asked_at: Option<Instant>,
    seeded: bool,
    draft: Entity<TextareaState>,
    uuid: Option<String>,
    busy: bool,
    err: String,
    emoji: bool,
    prefs: Entity<Prefs>,
    revealed: HashSet<(i64, usize)>,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    /// Active seconds ever, for "you can comment after N hours".
    have_seconds: Option<i64>,
    _subs: Vec<Subscription>,
}

impl EventEmitter<CommentsEvent> for Comments {}

impl Comments {
    pub fn new(profile_id: &str, is_self: bool, is_friend: bool, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::blank(profile_id, is_self, is_friend, name, window, cx);
        this.prefs.update(cx, |p, cx| if !p.loaded { p.load(cx) });
        this.fetch(None, cx);
        this
    }

    /// With the server's answer already in hand (a picture, a try): nothing is asked.
    pub fn with_data(profile_id: &str, is_self: bool, is_friend: bool, name: &str, page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::blank(profile_id, is_self, is_friend, name, window, cx);
        this.seeded = true;
        this.take(page);
        this
    }

    fn blank(id: &str, is_self: bool, is_friend: bool, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let draft = cx.new(|cx| {
            let mut s = TextareaState::new(window, cx).placeholder(t("comments.placeholder"));
            s.set_auto_grow(2, 7, cx);
            s
        });
        let prefs = prefs(cx);
        let subs = vec![
            cx.observe(&prefs, |_, _, cx| cx.notify()),
            cx.subscribe_in(&draft, window, |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    this.err.clear();
                    cx.notify();
                }
                InputEvent::PressEnter { secondary: true, .. } => this.submit(window, cx),
                _ => {}
            }),
        ];
        let have = online::Online::global(cx).and_then(|o| o.read(cx).state.xp.as_ref().map(|x| x.total));
        Comments {
            id: id.to_owned(),
            is_self,
            is_friend,
            name: name.to_owned(),
            color: ca("accent", 1.0),
            status: Status::None,
            data: Page::default(),
            list: Vec::new(),
            page: 1,
            fetching: false,
            asked_at: None,
            seeded: false,
            draft,
            uuid: None,
            busy: false,
            err: String::new(),
            emoji: false,
            prefs,
            revealed: HashSet::new(),
            menu: None,
            have_seconds: have,
            _subs: subs,
        }
    }

    /// The rank's colour of the profile's owner, for the box's border.
    pub fn set_color(&mut self, color: Hsla, cx: &mut Context<Self>) {
        self.color = color;
        cx.notify();
    }

    /// Reads again (a live event said there is a new one).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if !self.seeded {
            self.fetch(None, cx);
        }
    }

    fn take(&mut self, page: Page) {
        self.list = page.comments.clone();
        self.data = page;
        self.status = Status::Ok;
    }

    fn fetch(&mut self, page: Option<i64>, cx: &mut Context<Self>) {
        if self.fetching || self.seeded {
            return;
        }
        if let Some(p) = page {
            self.page = p;
        }
        self.fetching = true;
        let (id, want) = (self.id.clone(), self.page);
        let task = online::ask(cx, move |cl| api::list(cl, &id, HEAD as u32, want as u32, None));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                me.fetching = false;
                me.asked_at = Some(Instant::now());
                match r {
                    Ok(pg) => {
                        // A page that is gone (its last comment was deleted) steps back.
                        if me.page > 1 && pg.comments.is_empty() {
                            me.page = me.page.min(pages_of(pg.total, HEAD)) - 1;
                            me.page = me.page.max(1);
                            me.fetch(None, cx);
                        } else {
                            me.take(pg);
                        }
                    }
                    Err(e) => {
                        if matches!(e.message().as_str(), "not_found" | "gone") {
                            me.status = Status::Gone;
                            me.list.clear();
                        } else if me.status != Status::Ok {
                            me.status = Status::Error;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_profile(&mut self, who: String, window: &mut Window, cx: &mut Context<Self>) {
        if who.is_empty() {
            return;
        }
        layer::close_sheet(window, cx);
        cx.emit(CommentsEvent::OpenProfile(who));
    }

    /// A link was clicked: ask before it leaves the app.
    pub fn leave(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let buttons = vec![(t("comments.leave.cancel"), orbiterm_ui::ask::Kind::Plain), (t("comments.leave.go"), orbiterm_ui::ask::Kind::Main)];
        let text = format!("{}\n\n{}", t("comments.leave.body"), url);
        orbiterm_ui::ask::ask(t("comments.leave.title"), text, buttons, window, cx, move |answer, _, cx| {
            if answer == Some(1) {
                cx.open_url(&url);
            }
        });
    }

    pub fn delete(&mut self, cm: Comment, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        orbiterm_ui::ask::confirm(t("comments.delete.ask"), "", t("comments.delete.yes"), window, cx, move |_, cx| {
            let _ = this.update(cx, |me, cx| me.do_delete(cm, cx));
        });
    }

    fn do_delete(&mut self, cm: Comment, cx: &mut Context<Self>) {
        let (id, cid) = (self.id.clone(), cm.id);
        let task = online::ask(cx, move |cl| api::delete(cl, &id, cid));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| match r {
                Err(e) if e.message() != "not_found" => layer::toast_error(error_msg(&e.message(), None, 0), cx),
                _ => {
                    me.drop_one(cid, cx);
                    layer::toast(t("comments.toast.deleted"), cx);
                }
            });
        })
        .detach();
    }

    fn drop_one(&mut self, cid: i64, cx: &mut Context<Self>) {
        self.list.retain(|c| c.id != cid);
        self.data.total = (self.data.total - 1).max(0);
        // The page is cut short: the next one's first comes up, and the pages are counted again.
        self.fetch(None, cx);
        cx.notify();
    }

    pub fn flag_menu(&mut self, cm: Comment, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let mut items = vec![menu::Item::Off(t("comments.report.title").into())];
        for reason in api::REASONS {
            let (this, cm) = (this.clone(), cm.clone());
            items.push(menu::Item::new(t(&format!("comments.report.{reason}")), move |_, cx| {
                let (cm, this2) = (cm.clone(), this.clone());
                let _ = this2.update(cx, |me, cx| me.report(cm, reason, cx));
            }));
        }
        let m = menu::Menu::open(items, at, window, cx);
        let sub = cx.subscribe(&m, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((m, sub));
        cx.notify();
    }

    fn report(&mut self, cm: Comment, reason: &'static str, cx: &mut Context<Self>) {
        let (id, cid) = (self.id.clone(), cm.id);
        let task = online::ask(cx, move |cl| api::report(cl, &id, cid, reason, None));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| match r {
                Err(e) if e.message() != "not_found" => layer::toast_error(error_msg(&e.message(), None, 0), cx),
                _ => {
                    me.drop_one(cid, cx);
                    layer::toast(t("comments.toast.reported"), cx);
                }
            });
        })
        .detach();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = self.draft.read(cx).value().to_string();
        let body = text.trim().to_owned();
        if body.is_empty() {
            self.err = t("comments.err.empty");
            return cx.notify();
        }
        if body.chars().count() > MAX {
            self.err = tp("comments.err.tooLong", &[("max", &i18n::grouped(MAX as i64))]);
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
                            && !me.list.iter().any(|x| x.id == cm.id)
                        {
                            me.list.insert(0, cm);
                            me.list.truncate(HEAD);
                        }
                        me.data.total += 1;
                        me.fetch(Some(1), cx);
                        me.draft.update(cx, |d, cx| d.set_value("", window, cx));
                        me.emoji = false;
                    }
                    Err(e) => {
                        let code = e.message();
                        // Refused for what it says: the next try is a new one. Not reached at all: the same uuid, so a resend gives back the first.
                        if code != "offline" {
                            me.uuid = None;
                        }
                        if matches!(code.as_str(), "comments_off" | "friends_only" | "blocked" | "comments_banned" | "min_hours" | "not_found") {
                            me.fetch(None, cx);
                        }
                        let extra = e.to_value();
                        me.err = error_msg(&code, Some(&extra), me.have_seconds.unwrap_or(0));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn open_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let (id, filter, color, seeded) = (self.id.clone(), self.prefs.read(cx).filter, self.color, self.seeded);
        let total = self.data.total;
        let seed = seeded.then(|| self.list.clone());
        let sheet = cx.new(|cx| AllSheet::new(owner, id, filter, color, total, seed, cx));
        layer::sheet(sheet, window, cx);
    }

    fn why_text(&self, cx: &App) -> String {
        let name = &self.name;
        match self.data.why.as_deref() {
            Some("self_off") => t("comments.why.selfOff"),
            Some("off") => tp("comments.why.off", &[("name", name)]),
            Some("friends_only") => tp("comments.why.friends", &[("name", name)]),
            Some("comments_banned") => t("comments.why.banned"),
            Some("min_hours") => min_hours(self.data.need_hours.unwrap_or(0.0), self.have_seconds.unwrap_or(0)),
            _ => {
                let _ = cx;
                t("comments.why.blocked")
            }
        }
    }
}

fn min_hours(need: f64, have_seconds: i64) -> String {
    let need_n = need.round() as i64;
    tp("comments.why.minHours", &[("count", &need_n.to_string()), ("n", &i18n::grouped(need_n)), ("have", &orbiterm_cloud::xp::dur(have_seconds))])
}

fn error_msg(code: &str, extra: Option<&Value>, have: i64) -> String {
    let n = |k: &str| extra.and_then(|e| e.get(k)).and_then(Value::as_f64);
    match code {
        "empty" => t("comments.err.empty"),
        "too_long" => tp("comments.err.tooLong", &[("max", &i18n::grouped(MAX as i64))]),
        "too_frequent" => match n("retryAfter").or_else(|| n("retry_after")) {
            Some(s) if s > 0.0 => {
                let time = if s >= 90.0 { format!("{} {}", (s / 60.0).ceil() as i64, t("app.unit.m")) } else { format!("{} {}", s.ceil() as i64, t("app.unit.s")) };
                tp("comments.err.tooFrequent", &[("time", &time)])
            }
            _ => t("comments.err.tooFrequentSoon"),
        },
        "duplicate" => t("comments.err.duplicate"),
        "links_need_account" => t("comments.err.links"),
        "comments_banned" => {
            let until = extra.and_then(|e| e.get("until")).and_then(Value::as_str).and_then(|u| chrono::DateTime::parse_from_rfc3339(u).ok());
            match until {
                Some(u) if (u.timestamp_millis() as f64 - now_ms()) < 5.0 * 365.0 * 864e5 => tp("comments.err.banned", &[("date", &common::date_of(&u.to_rfc3339()))]),
                _ => t("comments.err.bannedForever"),
            }
        }
        "min_hours" => min_hours(n("needHours").unwrap_or(0.0), have),
        "comments_off" => t("comments.err.off"),
        "friends_only" => t("comments.err.friends"),
        "blocked" => t("comments.err.blocked"),
        "not_found" => t("comments.err.gone"),
        "offline" => t("comments.err.offline"),
        _ => t("comments.err.generic"),
    }
}

impl Render for Comments {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let pr = self.prefs.read(cx);
        let (filter, who_pref, visible, loaded) = (pr.filter, pr.who.clone(), pr.visible, pr.loaded);
        let off = !self.is_self && (self.data.hidden || self.data.setting == "off" && self.data.why.as_deref() == Some("off"));
        let show = (self.status == Status::Ok && !off) || self.status == Status::Error;
        if !show {
            return div().into_any_element();
        }
        let doing = Doing { owner: cx.weak_entity() };
        let total = self.data.total;
        let this = cx.weak_entity();

        let title = div()
            .flex()
            .items_baseline()
            .child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(p(11.0)).child(t("comments.title")))
            .when(self.status == Status::Ok && total > 0, |d| d.child(div().ml(p(8.0)).text_color(c("txt3")).text_size(p(13.0)).child(i18n::grouped(total))));
        let view_all = (self.status == Status::Ok && total > 0).then(|| {
            div()
                .id("cm-viewall")
                .absolute()
                .top(p(12.0))
                .right(p(20.0))
                .cursor_pointer()
                .text_color(c("accent-soft"))
                .text_size(p(12.0))
                .hover(|s| s.text_color(c("hi")).underline())
                .child(tp("comments.viewAll", &[("count", &i18n::grouped(total))]))
                .on_click(cx.listener(|this, _, window, cx| this.open_all(window, cx)))
        });

        // The box, or why there is none.
        let self_off = self.is_self && self.status == Status::Ok && (self.data.why.as_deref() == Some("self_off") || (loaded && who_pref == "off"));
        let self_hidden = self.is_self && self.status == Status::Ok && loaded && !visible;
        let note = |text: String, link: Option<String>| {
            let mut d = div().px(p(12.0)).py(p(10.0)).rounded(p(4.0)).border_1().border_color(ca("accent", 0.28)).text_color(c("dim")).text_size(p(13.0)).child(text);
            if let Some(l) = link {
                d = d.child(div().id("cm-setting").mt(p(2.0)).cursor_pointer().text_color(c("accent")).hover(|s| s.text_color(c("hi"))).child(l));
            }
            d
        };
        let compose: Option<AnyElement> = if self.status != Status::Ok {
            None
        } else if self_hidden {
            Some(note(t("comments.why.selfHiddenNote"), Some(t("comments.why.selfHiddenLink"))).into_any_element())
        } else if self_off {
            Some(note(t("comments.why.selfOffNote"), Some(t("comments.why.selfOffLink"))).into_any_element())
        } else if self.data.can_post {
            let n = self.draft.read(cx).value().chars().count();
            let empty = self.draft.read(cx).value().trim().is_empty();
            let over = n > MAX;
            let post = controls::button("cm-post", t(if self.busy { "comments.posting" } else { "comments.post" }), Look::Main).h(p(28.0)).on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)));
            let post = if self.busy || empty || over { controls::off(post) } else { post };
            let draft = self.draft.clone();
            let this2 = this.clone();
            let emoji = (self.emoji).then(|| {
                div()
                    .mt(p(6.0))
                    .p(p(6.0))
                    .rounded(p(6.0))
                    .border_1()
                    .border_color(orbiterm_ui::line())
                    .bg(c("panel"))
                    .flex()
                    .flex_wrap()
                    .max_w(p(360.0))
                    .children(EMOJI.iter().enumerate().map(|(i, e)| {
                        let (d, e) = (draft.clone(), *e);
                        div().id(("emoji", i)).size(p(32.0)).flex().items_center().justify_center().rounded(p(4.0)).cursor_pointer().hover(|s| s.bg(ca("accent", 0.2))).text_size(p(18.0)).aria_label(e).child(e).on_click(move |_, window, cx| d.update(cx, |s, cx| s.insert(e, window, cx)))
                    }))
            });
            Some(
                div()
                    .flex()
                    .flex_col()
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
                                    .child(div().flex_none().text_color(if over { c("red") } else { c("txt3") }).text_size(p(11.0)).child(tp("comments.counter", &[("n", &i18n::grouped(n as i64)), ("max", &i18n::grouped(MAX as i64))])))
                                    .child(
                                        orbiterm_ui::icon_button("cm-emoji", SMILE, t("comments.emoji")).on_click(move |_, _, cx| {
                                            let _ = this2.update(cx, |t, cx| {
                                                t.emoji = !t.emoji;
                                                cx.notify();
                                            });
                                        }),
                                    )
                                    .child(post),
                            ),
                    )
                    .children(emoji)
                    .into_any_element(),
            )
        } else {
            Some(note(self.why_text(cx), None).into_any_element())
        };

        let revealed = self.revealed.clone();
        let rows: Vec<AnyElement> = self.list.iter().map(|cm| item(cm, "head", filter, &revealed, &doing, self.color, cx)).collect();
        let foot_empty = (self.status == Status::Ok && self.list.is_empty()).then(|| {
            let mut s = t("comments.empty");
            if self.data.can_post {
                s = format!("{s} {}", t("comments.emptyCanPost"));
            }
            div().text_color(c("dim")).text_size(p(13.0)).child(s)
        });
        let page_now = self.page;
        let t2 = this.clone();
        let pager = pager(page_now, total, HEAD, "cmp", move |target, _, cx| {
            let _ = t2.update(cx, |me, cx| me.fetch(Some(target), cx));
        });
        let failed = (self.status == Status::Error).then(|| {
            div()
                .flex()
                .items_center()
                .gap(p(12.0))
                .child(div().text_color(c("dim")).text_size(p(13.0)).child(t("comments.loadFailed")))
                .child(controls::button("cm-retry", t("common.retry"), Look::Plain).on_click(cx.listener(|this, _, _, cx| {
                    this.status = Status::None;
                    this.fetch(None, cx);
                })))
        });
        let _ = window;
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
            .aria_label(t("comments.title"))
            .child(title)
            .children(view_all)
            .children(compose)
            .child(div().flex().flex_col().children(rows))
            .child(div().flex().flex_wrap().items_center().gap_x(p(16.0)).gap_y(p(8.0)).children(foot_empty).children(failed).children(pager))
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
            .into_any_element()
    }
}

// ---------- "View all": the sheet with fifty a page ----------

struct AllSheet {
    owner: WeakEntity<Comments>,
    id: String,
    filter: bool,
    color: Hsla,
    page: i64,
    total: i64,
    list: Vec<Comment>,
    fetching: bool,
    err: bool,
    seeded: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl AllSheet {
    fn new(owner: WeakEntity<Comments>, id: String, filter: bool, color: Hsla, total: i64, seed: Option<Vec<Comment>>, cx: &mut Context<Self>) -> Self {
        let seeded = seed.is_some();
        let mut this = AllSheet { owner, id, filter, color, page: 1, total, list: seed.unwrap_or_default(), fetching: false, err: false, seeded, focus: cx.focus_handle(), scroll: ScrollHandle::new() };
        this.fetch(1, cx);
        this
    }

    fn fetch(&mut self, page: i64, cx: &mut Context<Self>) {
        if self.seeded {
            return;
        }
        self.page = page;
        self.fetching = true;
        self.err = false;
        let id = self.id.clone();
        let task = online::ask(cx, move |cl| api::list(cl, &id, PAGE, page as u32, None));
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |me, cx| {
                me.fetching = false;
                match r {
                    Ok(pg) => {
                        me.total = pg.total;
                        me.list = pg.comments;
                    }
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
        // What was removed or revealed in the box shows here too.
        let (revealed, doing) = match self.owner.upgrade() {
            Some(o) => (o.read(cx).revealed.clone(), Doing { owner: self.owner.clone() }),
            None => (HashSet::new(), Doing { owner: self.owner.clone() }),
        };
        let rows: Vec<AnyElement> = self.list.iter().map(|cm| item(cm, "all", self.filter, &revealed, &doing, self.color, cx)).collect();
        let note = if self.err && self.list.is_empty() { Some(t("comments.loadFailed")) } else if self.list.is_empty() && !self.fetching { Some(t("comments.empty")) } else { None };
        let this = cx.weak_entity();
        let pg = pager(self.page, self.total, PAGE as usize, "cma", move |target, _, cx| {
            let _ = this.update(cx, |me, cx| me.fetch(target, cx));
        });
        div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .w(p(720.0))
            .max_w_full()
            .max_h(relative(0.86))
            .rounded(p(8.0))
            .border_1()
            .border_color(ca("accent", 0.5))
            .bg(c("panel"))
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(p(16.0))
                    .px(p(20.0))
                    .py(p(12.0))
                    .border_b_1()
                    .border_color(ca("accent", 0.2))
                    .child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(p(11.0)).child(tp("comments.allTitle", &[("count", &i18n::grouped(self.total))])))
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
                    .child(div().flex().flex_col().children(rows))
                    .children(note.map(|n| div().text_color(c("dim")).child(n)))
                    .children(pg),
            )
    }
}
