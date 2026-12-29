//! "Edit profile" (profile-edit.js, profile.js): the panel on the page's right with the picture, the hacker name, the links
//! and the badge shown beside the name, and the "Adjust picture" sheet. One Save sends it all.
//!
//! The sites (what a link may be) and the way an address is read live here too: `normalize`, `detect`, `safe`, `short_text`.

use crate::badges::{Store, store};
use crate::common::{self, act, sans, u};
use crate::profile::error_text;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use image::{DynamicImage, ImageDecoder};
use orbiterm_base::{t, tp};
use orbiterm_cloud::account::{self, AccountInfo};
use orbiterm_cloud::cloud::Outcome;
use orbiterm_cloud::{badges, profile as api};
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::controls::{Look, off};
use orbiterm_ui::online::Online;
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, hair, icon, icon_button, layer, line, mono, tip};
use regex::Regex;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

// ---------- the sites ----------

macro_rules! fill {
    ($view:literal, $d:literal) => {
        concat!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox=""##, $view, r##""><path fill="#000" d=""##, $d, r##""/></svg>"##)
    };
}
macro_rules! line_svg {
    ($body:literal) => {
        concat!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"##, $body, "</svg>")
    };
}

pub const GITHUB_SVG: &str = fill!("0 0 16 16", "M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8z");
pub const LINKEDIN_SVG: &str = fill!("0 0 24 24", "M20.45 20.45h-3.55v-5.57c0-1.33-.03-3.04-1.85-3.04-1.85 0-2.14 1.45-2.14 2.94v5.67H9.35V9h3.41v1.56h.05c.48-.9 1.64-1.85 3.37-1.85 3.6 0 4.27 2.37 4.27 5.46v6.28zM5.34 7.43a2.06 2.06 0 1 1 0-4.13 2.06 2.06 0 0 1 0 4.13zm1.78 13.02H3.56V9h3.56v11.45zM22.23 0H1.77C.79 0 0 .77 0 1.73v20.54C0 23.23.79 24 1.77 24h20.45c.98 0 1.78-.77 1.78-1.73V1.73C24 .77 23.2 0 22.22 0h.01z");
pub const X_SVG: &str = fill!("0 0 24 24", "M18.9 1.15h3.68l-8.04 9.19L24 22.85h-7.41l-5.8-7.58-6.64 7.58H.47l8.6-9.83L0 1.15h7.59l5.24 6.93 6.07-6.93zm-1.29 19.5h2.04L6.49 3.24H4.3l13.31 17.41z");
pub const INSTAGRAM_SVG: &str = line_svg!(r##"<rect x="2.75" y="2.75" width="18.5" height="18.5" rx="5.25"/><circle cx="12" cy="12" r="4.3"/><circle cx="17.4" cy="6.6" r="1.25" fill="#000" stroke="none"/>"##);
pub const YOUTUBE_SVG: &str = fill!("0 0 24 24", "M23.5 6.19a3.02 3.02 0 0 0-2.12-2.14C19.5 3.55 12 3.55 12 3.55s-7.5 0-9.38.5A3.02 3.02 0 0 0 .5 6.19C0 8.07 0 12 0 12s0 3.93.5 5.81a3.02 3.02 0 0 0 2.12 2.14c1.88.5 9.38.5 9.38.5s7.5 0 9.38-.5a3.02 3.02 0 0 0 2.12-2.14C24 15.93 24 12 24 12s0-3.93-.5-5.81zM9.55 15.57V8.43L15.82 12l-6.27 3.57z");
pub const WEBSITE_SVG: &str = line_svg!(r#"<circle cx="12" cy="12" r="9.25"/><path d="M2.75 12h18.5M12 2.75c2.45 2.55 3.7 5.63 3.7 9.25s-1.25 6.7-3.7 9.25c-2.45-2.55-3.7-5.63-3.7-9.25S9.55 5.3 12 2.75z"/>"#);
pub const LINK_SVG: &str = line_svg!(r#"<path d="M10.3 13.7a4 4 0 0 0 5.65 0l3.2-3.2a4 4 0 0 0-5.65-5.65l-1.1 1.1"/><path d="M13.7 10.3a4 4 0 0 0-5.65 0l-3.2 3.2a4 4 0 0 0 5.65 5.65l1.1-1.1"/>"#);

pub struct Site {
    pub id: &'static str,
    pub label: &'static str,
    pub glyph: &'static str,
    hosts: &'static [&'static str],
    /// What to tell when an address isn't one of the site's: how one looks.
    pub fix: &'static str,
}

/// In the order cards show them, GitHub first for developers.
pub const SITES: [Site; 6] = [
    Site { id: "github", label: "GitHub", glyph: GITHUB_SVG, hosts: &["github.com"], fix: "github.com/your-name" },
    Site { id: "linkedin", label: "LinkedIn", glyph: LINKEDIN_SVG, hosts: &["linkedin.com"], fix: "linkedin.com/in/your-name" },
    Site { id: "x", label: "X", glyph: X_SVG, hosts: &["x.com", "twitter.com"], fix: "x.com/your-name" },
    Site { id: "instagram", label: "Instagram", glyph: INSTAGRAM_SVG, hosts: &["instagram.com"], fix: "instagram.com/your-name" },
    Site { id: "youtube", label: "YouTube", glyph: YOUTUBE_SVG, hosts: &["youtube.com"], fix: "youtube.com/@your-channel" },
    Site { id: "website", label: "Website", glyph: WEBSITE_SVG, hosts: &[], fix: "https://your-site.com" },
];

pub const MAX_URL: usize = 200;

pub fn site(id: &str) -> Option<&'static Site> {
    SITES.iter().find(|s| s.id == id)
}

impl Site {
    /// "a GitHub profile".
    pub fn what(&self) -> String {
        t(&format!("profile.site.{}.what", self.id))
    }
}

struct Patterns {
    handle: [Regex; 5],
    path: [Regex; 5],
}

static PATTERNS: LazyLock<Patterns> = LazyLock::new(|| {
    let r = |s: &str| Regex::new(s).expect("pattern");
    Patterns {
        handle: [r(r"^[A-Za-z0-9][A-Za-z0-9-]{0,38}$"), r(r"^[A-Za-z0-9_-]{3,100}$"), r(r"^[A-Za-z0-9_]{1,15}$"), r(r"^[A-Za-z0-9._]{1,30}$"), r(r"^@?[A-Za-z0-9._-]{3,30}$")],
        path: [
            r(r"^/([A-Za-z0-9][A-Za-z0-9-]{0,38})/?$"),
            r(r"^/in/([A-Za-z0-9_-]{3,100})/?$"),
            r(r"^/([A-Za-z0-9_]{1,15})/?$"),
            r(r"^/([A-Za-z0-9._]{1,30})/?$"),
            r(r"^/(@[A-Za-z0-9._-]{3,30})/?$"),
        ],
    }
});

fn index(id: &str) -> Option<usize> {
    SITES.iter().position(|s| s.id == id).filter(|i| *i < 5)
}

fn page(id: &str, name: &str) -> String {
    match id {
        "linkedin" => format!("/in/{name}"),
        "youtube" => format!("/@{}", name.trim_start_matches('@')),
        _ => format!("/{name}"),
    }
}

/// The site's own host as a page of it shows it (www. and m. too, LinkedIn's country ones as tr.), x.com for twitter.com.
fn canon_host(s: &Site, host: &str) -> Option<&'static str> {
    let host = host.to_lowercase();
    let mut bare = host.as_str();
    for p in ["www.", "m.", "mobile."] {
        if let Some(rest) = bare.strip_prefix(p) {
            bare = rest;
            break;
        }
    }
    if s.id == "linkedin" && bare.len() > 3 && bare.as_bytes()[2] == b'.' && bare[..2].bytes().all(|b| b.is_ascii_lowercase()) {
        bare = &bare[3..];
    }
    s.hosts.contains(&bare).then(|| s.hosts[0])
}

fn parse(v: &str, any_scheme: bool) -> Option<url::Url> {
    let has_scheme = if any_scheme {
        v.find(':').is_some_and(|i| i > 0 && v[..i].chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && v[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c)))
    } else {
        v.to_lowercase().starts_with("http://") || v.to_lowercase().starts_with("https://")
    };
    url::Url::parse(&if has_scheme { v.to_owned() } else { format!("https://{v}") }).ok()
}

/// What was typed (a name, @name, an address with or without https://) as the page's full https address: Some("") for nothing,
/// None for something that isn't a page of that site.
pub fn normalize(id: &str, raw: &str) -> Option<String> {
    let s = site(id)?;
    let v = raw.trim();
    if v.is_empty() {
        return Some(String::new());
    }
    if v.len() > MAX_URL {
        return None;
    }
    if id == "website" {
        let u = parse(v, true)?;
        let host = u.host_str()?;
        let tld_ok = host.rsplit_once('.').is_some_and(|(_, t)| t.len() >= 2 && t.chars().all(|c| c.is_ascii_alphabetic()));
        if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() || !tld_ok {
            return None;
        }
        return (u.as_str().len() <= MAX_URL).then(|| u.to_string());
    }
    let i = index(id)?;
    let name = if id == "youtube" { v } else { v.strip_prefix('@').filter(|r| !r.is_empty()).unwrap_or(v) };
    if PATTERNS.handle[i].is_match(name) && !name.contains('/') {
        return Some(format!("https://{}{}", s.hosts[0], page(id, name)));
    }
    let u = parse(v, false)?;
    if !u.username().is_empty() || u.password().is_some() || u.port().is_some_and(|p| p != 443) {
        return None;
    }
    let host = canon_host(s, u.host_str()?)?;
    let caps = PATTERNS.path[i].captures(u.path())?;
    Some(format!("https://{host}{}", page(id, &caps[1])))
}

/// A site and its link, or what's wrong with an address typed into "Add a link".
pub enum Detect {
    /// A bare name: the sites it could be a page of (none: it isn't one).
    Names(Vec<&'static str>),
    Error { id: Option<&'static str>, text: String },
    Ok { id: &'static str, url: String },
}

pub fn detect(raw: &str) -> Option<Detect> {
    let v = raw.trim();
    if v.is_empty() {
        return None;
    }
    if v.len() > MAX_URL {
        return Some(Detect::Error { id: None, text: tp("profile.detect.tooLong", &[("max", &MAX_URL.to_string())]) });
    }
    if !v.contains(['.', '/', ':']) {
        return Some(Detect::Names(SITES.iter().filter(|s| s.id != "website" && normalize(s.id, v).is_some_and(|u| !u.is_empty())).map(|s| s.id).collect()));
    }
    let Some(u) = parse(v, true) else {
        return Some(Detect::Error { id: None, text: tp("profile.detect.notAddress", &[("fix", SITES[5].fix)]) });
    };
    let host = u.host_str().unwrap_or_default().to_owned();
    let s = SITES.iter().find(|x| !x.hosts.is_empty() && canon_host(x, &host).is_some()).unwrap_or(&SITES[5]);
    if let Some(url) = normalize(s.id, v).filter(|u| !u.is_empty()) {
        return Some(Detect::Ok { id: s.id, url });
    }
    if !u.username().is_empty() || u.password().is_some() {
        return Some(Detect::Error { id: Some(s.id), text: t("profile.detect.credentials") });
    }
    if s.id == "website" && u.scheme() == "http" {
        let rest = if u.path() == "/" { String::new() } else { u.path().to_owned() };
        return Some(Detect::Error { id: Some(s.id), text: tp("profile.detect.httpsOnly", &[("fix", &format!("https://{}{}", u.host_str().unwrap_or_default(), rest))]) });
    }
    Some(Detect::Error { id: Some(s.id), text: tp("profile.detect.wrongSite", &[("what", &s.what()), ("fix", s.fix)]) })
}

/// Someone's link as a card shows it: made again by `normalize`, so a card only links to an address of these sites.
pub fn safe(id: &str, url: &str) -> Option<String> {
    normalize(id, url).filter(|u| !u.is_empty())
}

pub fn short_text(id: &str, url: &str) -> String {
    let Ok(u) = url::Url::parse(url) else { return url.to_owned() };
    if id == "website" {
        return u.host_str().unwrap_or_default().trim_start_matches("www.").to_owned();
    }
    let p = u.path().trim_start_matches('/');
    let p = p.strip_prefix("in/").unwrap_or(p).trim_end_matches('/');
    p.to_owned()
}

/// GitHub's picture once yours is taken off (the server goes back to it once signed in with GitHub).
fn github_pic(a: &AccountInfo) -> Option<String> {
    a.github.as_ref().map(|g| format!("https://github.com/{g}.png?size=256"))
}

// ---------- the draft ----------

#[derive(Clone)]
enum Pic {
    /// As saved.
    Same,
    /// A new one, cut and not sent yet.
    New { jpeg: Vec<u8>, preview: Arc<RenderImage> },
    /// None of your own.
    Remove,
}

struct Draft {
    pic: Pic,
    small: bool,
    links: BTreeMap<&'static str, String>,
    base: BTreeMap<&'static str, String>,
    /// None: as saved; Some(None): no badge.
    featured: Option<Option<String>>,
    name: Option<String>,
    name_err: String,
    pic_err: String,
    link_err: String,
    show_err: bool,
    no_suggest: bool,
    busy: bool,
    status: String,
}

/// Who edits: the name and tag as the page has them and the rank's colour.
#[derive(Clone)]
pub struct Who {
    pub name: String,
    pub tag: String,
    pub rc: Hsla,
}

/// What the page shows while the panel is open: the picture and the links being edited.
pub struct LookNow {
    /// A picture cut but not sent.
    pub picture: Option<Arc<RenderImage>>,
    /// A picture address (the account's, or GitHub's after Remove).
    pub avatar_url: Option<String>,
    pub links: Vec<(&'static str, String)>,
}

pub enum EditEvent {
    /// Closed (saved, cancelled or discarded).
    Closed,
    /// The draft changed: the page shows it.
    Draft,
    /// Something was sent: the page asks the server again.
    Saved,
    /// "Keep editing" to the question whether to discard.
    Kept,
}

impl EventEmitter<EditEvent> for Edit {}

pub struct Edit {
    who: Who,
    account: Option<AccountInfo>,
    d: Draft,
    name_in: Entity<InputState>,
    add_in: Entity<InputState>,
    store: Entity<Store>,
    ask: bool,
    /// A picture is being read.
    reading: bool,
    focus: FocusHandle,
    first: FocusHandle,
    keep: FocusHandle,
    badge_focus: FocusHandle,
    scroll: ScrollHandle,
    crop: Option<Subscription>,
    _subs: Vec<Subscription>,
}

fn saved_links(a: Option<&AccountInfo>) -> BTreeMap<&'static str, String> {
    let mut out = BTreeMap::new();
    if let Some(a) = a.filter(|a| a.signed_in) {
        for s in &SITES {
            if let Some(url) = a.links.get(s.id).and_then(Value::as_str).and_then(|u| safe(s.id, u)) {
                out.insert(s.id, url);
            }
        }
    }
    out
}

impl Edit {
    pub fn new(who: Who, account: Option<AccountInfo>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let links = saved_links(account.as_ref());
        let name_in = cx.new(|cx| InputState::new(window, cx).default_value(who.name.clone()));
        let add_in = cx.new(|cx| InputState::new(window, cx));
        let store = store(cx);
        store.update(cx, |s, cx| s.want_mine(cx));
        let subs = vec![
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.subscribe_in(&name_in, window, |this, input, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => this.name_typed(input, window, cx),
                InputEvent::PressEnter { .. } => this.save(window, cx),
                InputEvent::PasteWithoutText => this.paste_picture(window, cx),
                _ => {}
            }),
            cx.subscribe_in(&add_in, window, |this, _, ev: &InputEvent, window, cx| match ev {
                InputEvent::Change => {
                    this.d.show_err = false;
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.add_typed(window, cx);
                }
                InputEvent::Blur if !this.add_in.read(cx).value().trim().is_empty() => {
                    this.d.show_err = true;
                    cx.notify();
                }
                InputEvent::PasteWithoutText => this.paste_picture(window, cx),
                _ => {}
            }),
        ];
        Edit {
            who,
            account,
            d: Draft { pic: Pic::Same, small: false, base: links.clone(), links, featured: None, name: None, name_err: String::new(), pic_err: String::new(), link_err: String::new(), show_err: false, no_suggest: false, busy: false, status: String::new() },
            name_in,
            add_in,
            store,
            ask: false,
            reading: false,
            focus: cx.focus_handle(),
            first: cx.focus_handle(),
            keep: cx.focus_handle(),
            badge_focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            crop: None,
            _subs: subs,
        }
    }

    /// Once the panel is on the page: its first control has the keys, and a badge picked on the page goes into the draft.
    pub fn begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(if self.takes() || !self.signed_in() { &self.first } else { &self.focus }, cx);
        self.show_badge(cx);
    }

    fn show_badge(&mut self, cx: &mut Context<Self>) {
        let (this, draft) = (cx.weak_entity(), self.d.featured.clone());
        let pick = Rc::new(move |id: Option<String>, _: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |e, cx| e.pick_badge(id, cx));
        });
        self.store.update(cx, |s, cx| s.set_preview(draft, Some(pick), cx));
    }

    fn pick_badge(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if !self.d.busy {
            self.d.featured = Some(id);
            self.show_badge(cx);
            self.changed(cx);
        }
    }

    /// The picture and links as they are being edited.
    pub fn look(&self) -> LookNow {
        let (picture, avatar_url) = match (&self.d.pic, &self.account) {
            (Pic::New { preview, .. }, _) => (Some(preview.clone()), None),
            (Pic::Remove, Some(a)) => (None, github_pic(a)),
            (_, Some(a)) if a.signed_in => (None, a.avatar.clone()),
            _ => (None, None),
        };
        LookNow { picture, avatar_url, links: SITES.iter().filter_map(|s| self.d.links.get(s.id).map(|u| (s.id, u.clone()))).collect() }
    }

    /// The account changed (a sign-in, a save): links not touched follow it.
    pub fn set_account(&mut self, account: Option<AccountInfo>, cx: &mut Context<Self>) {
        self.account = account;
        if self.d.links == self.d.base {
            let saved = saved_links(self.account.as_ref());
            self.d.links = saved.clone();
            self.d.base = saved;
        }
        cx.notify();
    }

    fn signed_in(&self) -> bool {
        self.account.as_ref().is_some_and(|a| a.signed_in)
    }

    fn takes(&self) -> bool {
        self.account.as_ref().is_some_and(|a| a.signed_in && a.methods.profile)
    }

    fn name_changed(&self) -> bool {
        self.d.name.as_ref().is_some_and(|n| n.trim() != self.who.name)
    }

    fn saved_featured(&self, cx: &App) -> Option<String> {
        self.store.read(cx).mine().and_then(|b| common::opt(b, "featured"))
    }

    fn typed(&self, cx: &App) -> bool {
        !self.add_in.read(cx).value().trim().is_empty()
    }

    pub fn dirty(&self, cx: &App) -> bool {
        self.d.links != self.d.base || !matches!(self.d.pic, Pic::Same) || self.name_changed() || self.typed(cx) || self.d.featured.as_ref().is_some_and(|f| *f != self.saved_featured(cx))
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.d.status.clear();
        cx.emit(EditEvent::Draft);
        cx.notify();
    }

    // ---------- close ----------

    /// Closed: at once with nothing changed, else after "Discard changes?".
    pub fn close(&mut self, force: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.d.busy {
            return;
        }
        if !force && self.dirty(cx) {
            self.ask = true;
            window.focus(&self.keep, cx);
            return cx.notify();
        }
        self.done(cx);
    }

    fn done(&mut self, cx: &mut Context<Self>) {
        self.store.update(cx, |s, cx| s.set_preview(None, None, cx));
        cx.emit(EditEvent::Closed);
    }

    fn keep(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask = false;
        window.focus(&self.focus, cx);
        cx.emit(EditEvent::Kept);
        cx.notify();
    }

    // ---------- the name ----------

    fn name_typed(&mut self, input: &Entity<InputState>, window: &mut Window, cx: &mut Context<Self>) {
        // Letters, digits, _ . - and single spaces between words, as the first launch takes it.
        let v = input.read(cx).value().to_string();
        let mut clean = String::new();
        for ch in v.chars().filter(|c| c.is_ascii_alphanumeric() || "_. -".contains(*c)) {
            if ch == ' ' && (clean.is_empty() || clean.ends_with(' ')) {
                continue;
            }
            clean.push(ch);
        }
        let clean: String = clean.chars().take(account::NAME_MAX).collect();
        if clean != v {
            input.update(cx, |i, cx| i.set_value(clean.clone(), window, cx));
        }
        self.d.name = Some(clean);
        self.d.name_err.clear();
        self.changed(cx);
    }

    // ---------- links ----------

    fn put(&mut self, id: &'static str, url: String, cx: &mut Context<Self>) {
        self.d.links.insert(id, url);
        self.d.link_err.clear();
        self.changed(cx);
    }

    /// Return, Add or Save with an address typed: it goes on the list, or what's wrong shows. False: something's wrong.
    fn add_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let raw = self.add_in.read(cx).value().to_string();
        match detect(&raw) {
            None => true,
            Some(Detect::Ok { id, url }) => {
                self.put(id, url, cx);
                self.add_in.update(cx, |i, cx| i.set_value("", window, cx));
                self.d.show_err = false;
                true
            }
            Some(_) => {
                self.d.show_err = true;
                self.add_in.update(cx, |i, cx| i.focus(window, cx));
                cx.notify();
                false
            }
        }
    }

    // ---------- the picture ----------

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.d.busy {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt: None, title: None, message: None });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = paths.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| this.take(move || read_file(&path), window, cx));
            }
        })
        .detach();
    }

    fn dropped(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(path) = paths.paths().first().cloned() {
            self.take(move || read_file(&path), window, cx);
        }
    }

    fn paste_picture(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        for entry in item.entries() {
            if let ClipboardEntry::Image(image) = entry {
                let bytes = image.bytes.clone();
                return self.take(move || Ok(bytes), window, cx);
            }
        }
    }

    /// A picture (a file, a drop, the clipboard), read and checked in the background, then the sheet to adjust it.
    fn take(&mut self, read: impl FnOnce() -> Result<Vec<u8>, String> + Send + 'static, window: &mut Window, cx: &mut Context<Self>) {
        if self.d.busy || self.reading || !self.takes() {
            return;
        }
        self.reading = true;
        let work = cx.background_spawn(async move { read().and_then(open_picture) });
        cx.spawn_in(window, async move |this, cx| {
            let got = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.reading = false;
                match got {
                    Err(code) => {
                        this.d.pic_err = error_text(&code);
                        this.d.small = false;
                    }
                    Ok((img, preview)) => {
                        this.d.pic_err.clear();
                        this.adjust(img, preview, window, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn adjust(&mut self, img: DynamicImage, preview: Arc<RenderImage>, window: &mut Window, cx: &mut Context<Self>) {
        let crop = cx.new(|cx| Crop::new(img, preview, self.who.rc, cx));
        self.crop = Some(cx.subscribe_in(&crop, window, |this, _, ev: &CropEvent, window, cx| {
            this.crop = None;
            layer::close_sheet(window, cx);
            if let CropEvent::Apply { jpeg, small, preview } = ev {
                this.d.pic = Pic::New { jpeg: jpeg.clone(), preview: preview.clone() };
                this.d.small = *small;
                this.d.pic_err.clear();
                this.changed(cx);
            }
        }));
        layer::sheet_veiled(crop, (0.6, 6.0), window, cx);
    }

    // ---------- save ----------

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.d.busy {
            return;
        }
        if !self.add_typed(window, cx) {
            return;
        }
        if self.name_changed() && self.d.name.as_deref().unwrap_or_default().trim().chars().count() < 2 {
            self.d.name_err = t("profile.edit.nameShort");
            self.name_in.update(cx, |i, cx| i.focus(window, cx));
            return cx.notify();
        }
        if !self.dirty(cx) {
            return self.done(cx);
        }
        self.d.busy = true;
        self.d.status = t("profile.edit.saving");
        self.d.pic_err.clear();
        self.d.link_err.clear();
        self.d.name_err.clear();
        cx.notify();
        let name = self.name_changed().then(|| self.d.name.clone().unwrap_or_default().trim().to_owned());
        let pic = self.d.pic.clone();
        let links = (self.d.links != self.d.base).then(|| self.d.links.clone());
        let featured = self.d.featured.clone().filter(|f| *f != self.saved_featured(cx));
        let online_ = Online::global(cx);
        let cloud = online_.as_ref().map(|o| o.read(cx).cloud.clone());
        let work = cx.background_spawn(async move {
            let Some(cloud) = cloud else { return Report { offline: true, ..Default::default() } };
            let client = cloud.client().clone();
            let mut r = Report::default();
            if let Some(name) = name {
                r.name = Some(match cloud.rename(&name) {
                    // What the name did: said once it is saved (cloud.js rename).
                    Outcome::Done => {
                        let s = cloud.state();
                        let now = format!("{}{}", s.hacker_name.unwrap_or_default(), s.tag.map(|t| format!("#{t:04}")).unwrap_or_default());
                        Ok(Some(tp("cloud.name.nowYou", &[("name", &now)])))
                    }
                    Outcome::Queued => Ok(Some(tp("cloud.name.queued", &[("machine", if cfg!(windows) { "PC" } else { "Mac" })]))),
                    Outcome::Failed(code) => Err(code),
                });
            }
            match pic {
                Pic::Same => {}
                Pic::Remove => r.pic = Some(api::remove_avatar(&client).map(drop).map_err(|e| (e.code, true))),
                Pic::New { jpeg, .. } => r.pic = Some(api::set_avatar(&client, &jpeg).map(drop).map_err(|e| (e.code, false))),
            }
            if let Some(links) = links {
                let mut m = Map::new();
                for s in &SITES {
                    m.insert(s.id.to_owned(), Value::String(links.get(s.id).cloned().unwrap_or_default()));
                }
                let ids: Vec<&str> = SITES.iter().map(|s| s.id).collect();
                r.links = Some(api::save_links(&client, &m, &ids).map(drop).map_err(|e| e.code));
            }
            if let Some(f) = featured {
                r.badge = Some(badges::feature(&client, f.as_deref()).map(drop).map_err(|e| e.code));
            }
            r.account = account::get(&client).ok();
            r
        });
        cx.spawn_in(window, async move |this, cx| {
            let r = work.await;
            let _ = this.update_in(cx, |this, _, cx| this.saved(r, cx));
        })
        .detach();
    }

    fn saved(&mut self, r: Report, cx: &mut Context<Self>) {
        self.d.busy = false;
        if r.offline {
            self.d.status = t("profile.err.offline");
            return cx.notify();
        }
        let mut failed = false;
        if let Some(res) = r.name {
            match res {
                Ok(said) => {
                    self.d.name = None;
                    if let Some(said) = said {
                        orbiterm_ui::layer::toast(said, cx);
                    }
                }
                Err(code) => {
                    failed = true;
                    self.d.name_err = if code.is_empty() { t("profile.edit.nameFailed") } else { error_text(&code) };
                }
            }
        }
        if let Some(res) = r.pic {
            match res {
                Ok(()) => {
                    self.d.pic = Pic::Same;
                    self.d.small = false;
                }
                Err((code, removing)) => {
                    failed = true;
                    self.d.pic_err = match code.as_str() {
                        "offline" | "rate_limited" | "sign_in" | "signed_out" => error_text(&code),
                        _ => t(if removing { "profile.edit.removeFailed" } else { "profile.err.upload" }),
                    };
                }
            }
        }
        if let Some(res) = r.links
            && let Err(code) = res
        {
            failed = true;
            self.d.link_err = if code == "bad_link" { t("profile.edit.badLink") } else { error_text(&code) };
        }
        match r.badge {
            Some(Err(code)) => {
                failed = true;
                self.d.status = if code == "not_yours" { t("profile.edit.notEarned") } else { t("profile.edit.badgeFailed") };
            }
            Some(Ok(())) => self.store.update(cx, |s, cx| s.load_mine(cx)),
            None => {}
        }
        if let Some(a) = r.account {
            self.d.base = saved_links(Some(&a));
            self.account = Some(a.clone());
            crate::mine::mine(cx).update(cx, |m, cx| m.set_account(a, cx));
        }
        if !failed {
            orbiterm_ui::layer::toast(t("profile.edit.saved"), cx);
            cx.emit(EditEvent::Saved);
            return self.done(cx);
        }
        if self.d.status.is_empty() {
            self.d.status = t("profile.edit.partial");
        }
        cx.emit(EditEvent::Saved);
        cx.notify();
    }
}

#[derive(Default)]
struct Report {
    offline: bool,
    name: Option<Result<Option<String>, String>>,
    pic: Option<Result<(), (String, bool)>>,
    links: Option<Result<(), String>>,
    badge: Option<Result<(), String>>,
    account: Option<AccountInfo>,
}

type Opened = (DynamicImage, Arc<RenderImage>);

fn read_file(path: &std::path::Path) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|_| "bad_image")?.len();
    if size > api::AVATAR_FILE_MAX as u64 {
        return Err("too_large".into());
    }
    std::fs::read(path).map_err(|_| "bad_image".into())
}

fn open_picture(bytes: Vec<u8>) -> Result<Opened, String> {
    if bytes.is_empty() {
        return Err("bad_image".into());
    }
    if bytes.len() > api::AVATAR_FILE_MAX {
        return Err("too_large".into());
    }
    let bytes = heic_to_jpeg(bytes);
    let kind = image::guess_format(&bytes).map_err(|_| "bad_type")?;
    if !matches!(kind, image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP | image::ImageFormat::Gif) {
        return Err("bad_type".into());
    }
    // A GIF's first frame: a picture moving on every card is too much.
    let img = upright(&bytes, kind).map_err(|_| "bad_image")?;
    let small = if img.width().max(img.height()) > 900 { img.resize(900, 900, image::imageops::FilterType::Triangle) } else { img.clone() };
    Ok((img, Arc::new(common::drawable(small.into_rgba8()))))
}

/// A phone writes which way it was held beside the pixels.
fn upright(bytes: &[u8], kind: image::ImageFormat) -> image::ImageResult<DynamicImage> {
    let mut decoder = image::ImageReader::with_format(std::io::Cursor::new(bytes), kind).into_decoder()?;
    let held = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(held);
    Ok(img)
}

/// Over the picture of the page while it is edited: one dropped there is taken.
pub fn drop_here(edit: Entity<Edit>, radius: f32) -> impl IntoElement {
    div()
        .id("pe-over")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .p(u(4.0))
        .rounded(u(radius))
        .border_2()
        .border_dashed()
        .border_color(c("accent"))
        .bg(ca("ink", 0.86))
        .text_color(c("hi"))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(u(12.0))
        .text_center()
        .opacity(0.0)
        .drag_over::<ExternalPaths>(|s, _, _, _| s.opacity(1.0))
        .on_drop(move |paths: &ExternalPaths, window, cx| edit.update(cx, |e, cx| e.dropped(paths, window, cx)))
        .child(t("profile.dropPicture"))
}

impl Focusable for Edit {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// ---------- drawing the panel ----------

fn section_head(text: String) -> Div {
    orbiterm_ui::shape::spaced(&common::upper(&text), 0.16, u(11.0)).mb(u(12.0)).text_color(c("accent")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(11.0))
}

fn hint(text: String) -> Div {
    div().mt(u(8.0)).text_color(c("txt3")).text_size(u(12.0)).child(text)
}

fn warn_line(text: String, color: Hsla) -> Div {
    div().flex().items_start().gap(u(6.0)).mt(u(8.0)).text_size(u(12.0)).text_color(color).child(div().flex_none().child("⚠")).child(div().flex_1().child(text))
}

const ERR: u32 = 0xff8a7a;

impl Edit {
    fn picture(&self, cx: &mut Context<Self>) -> Div {
        let look = self.look();
        let own = match (&self.d.pic, &self.account) {
            (Pic::Same, Some(a)) => a.avatar_custom,
            (Pic::Remove, _) => false,
            _ => true,
        };
        let pic = pic_square(look.picture, look.avatar_url.as_deref(), &self.who.name, 72.0, self.who.rc, cx);
        let github = self.account.as_ref().is_some_and(|a| a.github.is_some());
        let this2 = cx.weak_entity();
        let choose = act("pe-choose", t("profile.edit.choose"), Look::Plain).track_focus(&self.first);
        let choose = if self.d.busy { off(choose) } else { choose.on_click(cx.listener(|e, _, window, cx| e.choose(window, cx))) };
        let remove = own.then(|| {
            let b = act("pe-remove", if github { t("profile.edit.useGithub") } else { t("common.remove") }, Look::Plain);
            if self.d.busy {
                return off(b);
            }
            b.on_click(move |_, _, cx| {
                let _ = this2.update(cx, |e, cx| {
                    e.d.pic = if e.account.as_ref().is_some_and(|a| a.avatar_custom) { Pic::Remove } else { Pic::Same };
                    e.d.small = false;
                    e.d.pic_err.clear();
                    e.changed(cx);
                });
            })
        });
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("pe-drop")
                    .flex()
                    .items_center()
                    .gap(u(16.0))
                    .p(u(12.0))
                    .border_1()
                    .border_color(ca("accent", 0.3))
                    .border_dashed()
                    .rounded(u(4.0))
                    .bg(black().opacity(0.2))
                    .drag_over::<ExternalPaths>(|s, _, _, _| s.border_color(c("accent")).bg(ca("accent", 0.1)))
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, window, cx| this.dropped(paths, window, cx)))
                    .child(pic)
                    .child(div().flex().flex_col().gap(u(8.0)).child(div().text_color(c("txt2")).child(t("profile.edit.drop"))).child(div().flex().flex_wrap().gap(u(8.0)).child(choose).children(remove))),
            )
            .child(hint(t("profile.edit.formats")))
            .when(!self.d.pic_err.is_empty(), |d| d.child(warn_line(self.d.pic_err.clone(), rgb(ERR).into())))
            .when(self.d.pic_err.is_empty() && self.d.small, |d| d.child(warn_line(t("profile.edit.small"), c("amber"))))
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.crop.is_some() {
        } else if self.ask {
            self.keep(window, cx);
        } else {
            self.close(false, window, cx);
        }
    }

    fn name(&self, cx: &App) -> Div {
        let shown = self.name_in.read(cx).value().chars().count();
        div()
            .flex()
            .flex_col()
            .child(div().mb(u(6.0)).text_color(c("txt")).font_weight(FontWeight::SEMIBOLD).child(t("profile.edit.hackerName")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .h(u(36.0))
                    .pl(u(10.0))
                    .pr(u(4.0))
                    .rounded(u(6.0))
                    .border_1()
                    .border_color(if self.d.name_err.is_empty() { ca("accent", 0.4) } else { rgb(ERR).into() })
                    .bg(black().opacity(0.35))
                    .child(div().flex_1().min_w_0().text_color(c("hi")).child(Input::new(&self.name_in)))
                    .child(div().id("pe-tag").flex_none().text_color(c("txt3")).tooltip(tip(t("profile.edit.tagTitle"))).child(self.who.tag.clone()))
                    .child(div().flex_none().pr(u(6.0)).text_color(c("txt3")).text_size(u(11.0)).child(format!("{shown}/{}", account::NAME_MAX))),
            )
            .when(!self.d.name_err.is_empty(), |d| d.child(warn_line(self.d.name_err.clone(), rgb(ERR).into())))
            .child(hint(t("profile.edit.nameHint")))
    }

    fn links(&self, cx: &mut Context<Self>) -> Div {
        let ids: Vec<&'static Site> = SITES.iter().filter(|s| self.d.links.contains_key(s.id)).collect();
        let full = ids.len() >= SITES.len();
        let rows = ids.iter().map(|s| {
            let url = self.d.links[s.id].clone();
            let id = s.id;
            div()
                .flex()
                .items_center()
                .gap(u(10.0))
                .min_h(u(40.0))
                .pl(u(10.0))
                .pr(u(4.0))
                .rounded(u(4.0))
                .border_1()
                .border_color(ca("accent", 0.16))
                .bg(black().opacity(0.22))
                .child(icon(s.glyph, 1.2, c("accent-soft")))
                .child(div().flex().flex_col().flex_1().min_w_0().child(div().text_color(c("txt2")).font_weight(FontWeight::SEMIBOLD).text_size(u(11.0)).child(s.label)).child(div().id(SharedString::from(format!("pe-url-{id}"))).overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(c("hi")).tooltip(tip(url.clone())).child(short_text(s.id, &url))))
                .child(
                    icon_button(SharedString::from(format!("pe-del-{id}")), orbiterm_ui::icons::CLOSE, tp("profile.edit.removeLink", &[("site", s.label)])).on_click(cx.listener(move |this, _, window, cx| {
                        if this.d.busy {
                            return;
                        }
                        this.d.links.remove(id);
                        if id == "github" {
                            this.d.no_suggest = true;
                        }
                        this.add_in.update(cx, |i, cx| i.focus(window, cx));
                        this.changed(cx);
                    })),
                )
        });
        let github = self.account.as_ref().and_then(|a| a.github.clone()).filter(|_| !self.d.links.contains_key("github") && !self.d.no_suggest).and_then(|g| normalize("github", &g));
        let raw = self.add_in.read(cx).value().to_string();
        let det = detect(&raw);
        let glyph = match &det {
            Some(Detect::Ok { id, .. }) | Some(Detect::Error { id: Some(id), .. }) => site(id).map(|s| s.glyph).unwrap_or(LINK_SVG),
            _ => LINK_SVG,
        };
        let known = matches!(&det, Some(Detect::Ok { .. }) | Some(Detect::Error { id: Some(_), .. }));
        let mut bad = false;
        let live: Option<Div> = match &det {
            Some(Detect::Names(names)) if !names.is_empty() => Some(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(u(6.0))
                    .child(div().mr(u(2.0)).text_color(c("txt2")).text_size(u(12.0)).child(t("profile.edit.whichSite")))
                    .children(names.iter().map(|id| {
                        let s = site(id).unwrap();
                        let (id, raw) = (s.id, raw.clone());
                        div()
                            .id(SharedString::from(format!("pe-site-{id}")))
                            .flex()
                            .items_center()
                            .gap(u(6.0))
                            .h(u(28.0))
                            .px(u(10.0))
                            .rounded(u(14.0))
                            .border_1()
                            .border_color(ca("accent", 0.4))
                            .cursor(pointer())
                            .text_size(u(12.0))
                            .hover(|d| d.border_color(c("accent")).bg(ca("accent", 0.14)))
                            .aria_label(s.label)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(url) = normalize(id, &raw).filter(|u| !u.is_empty()) {
                                    this.put(id, url, cx);
                                    this.add_in.update(cx, |i, cx| i.set_value("", window, cx));
                                    this.add_in.update(cx, |i, cx| i.focus(window, cx));
                                }
                            }))
                            .child(icon(s.glyph, 0.95, c("accent-soft")))
                            .child(s.label)
                    })),
            ),
            Some(Detect::Names(_)) if self.d.show_err => {
                bad = true;
                Some(warn_line(tp("profile.edit.notLink", &[("fix", SITES[0].fix)]), rgb(ERR).into()))
            }
            Some(Detect::Error { text, id }) => {
                if self.d.show_err {
                    bad = true;
                    Some(warn_line(text.clone(), rgb(ERR).into()))
                } else {
                    id.and_then(site).map(|s| div().text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).text_size(u(12.0)).child(s.label))
                }
            }
            Some(Detect::Ok { id, url }) => {
                let s = site(id).unwrap();
                let had = self.d.links.get(id);
                Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap(u(2.0))
                        .text_size(u(12.0))
                        .text_color(c("txt2"))
                        .child(div().flex().gap(u(4.0)).child(div().text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).child(s.label)).child(format!("· {}", t("profile.edit.pressReturn"))))
                        .when(had == Some(url), |d| d.child(div().text_color(c("amber")).child(t("profile.edit.already"))))
                        .when(had.is_some() && had != Some(url), |d| d.child(div().text_color(c("amber")).child(tp("profile.edit.replaces", &[("site", s.label)])))),
                )
            }
            _ => None,
        };
        let this = cx.weak_entity();
        let add = act("pe-add", t("profile.edit.add"), Look::Plain);
        let add = if det.is_none() || self.d.busy {
            off(add)
        } else {
            add.on_click(move |_, window, cx| {
                let _ = this.update(cx, |e, cx| {
                    e.add_typed(window, cx);
                });
            })
        };
        div()
            .flex()
            .flex_col()
            .child(section_head(tp("profile.edit.linksCount", &[("n", &ids.len().to_string()), ("max", &SITES.len().to_string())])))
            .when(!ids.is_empty(), |d| d.child(div().flex().flex_col().gap(u(4.0)).mb(u(12.0)).children(rows)))
            .when(!self.d.link_err.is_empty(), |d| d.child(warn_line(self.d.link_err.clone(), rgb(ERR).into())))
            .children(github.map(|gh| {
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .mb(u(12.0))
                    .p(u(8.0))
                    .pl(u(10.0))
                    .rounded(u(4.0))
                    .border_1()
                    .border_color(ca("accent", 0.3))
                    .bg(ca("accent", 0.06))
                    .text_color(c("txt2"))
                    .child(icon(GITHUB_SVG, 1.2, c("accent-soft")))
                    .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().child(common::rich(&tp("profile.edit.suggest", &[("url", gh.trim_start_matches("https://"))]), FontWeight::SEMIBOLD)))
                    .child(act("pe-suggest", t("profile.edit.add"), Look::Plain).on_click(cx.listener(move |this, _, _, cx| this.put("github", gh.clone(), cx))))
            }))
            .when(!full, |d| {
                d.child(div().mb(u(6.0)).text_color(c("txt")).font_weight(FontWeight::SEMIBOLD).child(t("profile.edit.addLink"))).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(u(8.0))
                        .h(u(36.0))
                        .pl(u(10.0))
                        .pr(u(4.0))
                        .rounded(u(6.0))
                        .border_1()
                        .border_color(if bad { rgb(ERR).into() } else { ca("accent", 0.4) })
                        .bg(black().opacity(0.35))
                        .child(icon(glyph, 1.15, if known { c("accent-soft") } else { c("txt3") }))
                        .child(div().flex_1().min_w_0().text_color(c("hi")).child(Input::new(&self.add_in)))
                        .child(add),
                )
                .children(live.map(|l| div().mt(u(6.0)).child(l)))
                .child(hint(t("profile.edit.addHint")))
            })
            .when(full, |d| d.child(hint(tp("profile.edit.full", &[("max", &SITES.len().to_string())]))))
            .child(div().mt(u(12.0)).text_color(c("txt3")).text_size(u(12.0)).child(t("profile.edit.privacy")))
    }

    fn badge_pick(&self, cx: &mut Context<Self>) -> Div {
        let Some(m) = self.store.read(cx).mine().cloned() else { return div().text_color(c("txt3")).text_size(u(12.0)).child(t("common.loading")) };
        let mut list: Vec<&Value> = common::list(&m, "badges").iter().filter(|b| common::int(b, "tier") > 0).collect();
        list.sort_by(|a, b| common::n(a, "rare").partial_cmp(&common::n(b, "rare")).unwrap_or(std::cmp::Ordering::Equal));
        if list.is_empty() {
            return div().text_color(c("txt3")).text_size(u(12.0)).child(t("profile.edit.noBadges"));
        }
        let cur = self.d.featured.clone().unwrap_or_else(|| self.saved_featured(cx));
        let mut cells: Vec<AnyElement> = Vec::new();
        let opt = |id: String, art: AnyElement, name: String, selected: bool, cx: &mut Context<Self>| {
            let pick = id.clone();
            div()
                .id(SharedString::from(format!("pe-bdg-{id}")))
                .flex()
                .flex_col()
                .items_center()
                .gap(u(4.0))
                .min_w_0()
                .min_h(u(64.0))
                .pt(u(8.0))
                .pb(u(6.0))
                .px(u(4.0))
                .rounded(u(4.0))
                .border_1()
                .cursor(pointer())
                .text_size(u(11.0))
                .role(Role::RadioButton)
                .aria_label(name.clone())
                .aria_toggled(if selected { Toggled::True } else { Toggled::False })
                .tooltip(tip(name.clone()))
                // One stop for Tab: the arrows go on from there.
                .when(selected, |d| d.track_focus(&self.badge_focus).tab_index(0).focus_visible(|s| s.border_color(c("accent-pale"))))
                .map(|d| if selected { d.border_color(c("accent")).bg(ca("accent", 0.16)).text_color(c("hi")) } else { d.border_color(ca("accent", 0.16)).bg(black().opacity(0.22)).text_color(c("txt2")).hover(|s| s.border_color(ca("accent", 0.5)).text_color(c("hi"))) })
                .on_click(cx.listener(move |this, _, _, cx| this.pick_badge((!pick.is_empty()).then(|| pick.clone()), cx)))
                .child(art)
                .child(div().max_w_full().overflow_hidden().text_ellipsis().whitespace_nowrap().child(name))
                .into_any_element()
        };
        cells.push(opt(String::new(), div().size(u(30.0)).rounded_full().border_1().border_dashed().border_color(ca("accent", 0.45)).into_any_element(), t("profile.edit.noneBadge"), cur.is_none(), cx));
        let mut ids: Vec<Option<String>> = vec![None];
        for b in list {
            let id = common::s(b, "id");
            ids.push(Some(id.clone()));
            let art = crate::badge_art::view(&id, common::int(b, "tier"), 30.0 / 12.5, cx).into_any_element();
            let name = crate::badge_art::name(&id, &common::s(b, "name"), cx);
            cells.push(opt(id.clone(), art, name, cur.as_deref() == Some(id.as_str()), cx));
        }
        let at = ids.iter().position(|i| *i == cur).unwrap_or(0);
        let grid = div()
            .id("pe-badges")
            .flex()
            .flex_wrap()
            .gap(u(6.0))
            .role(Role::RadioGroup)
            .aria_label(t("profile.edit.badge"))
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                let to = match ev.keystroke.key.as_str() {
                    "right" | "down" => (at + 1) % ids.len(),
                    "left" | "up" => (at + ids.len() - 1) % ids.len(),
                    _ => return,
                };
                cx.stop_propagation();
                this.pick_badge(ids[to].clone(), cx);
                window.focus(&this.badge_focus, cx);
            }))
            .children(cells.into_iter().map(|c| div().w(u(72.0)).child(c)));
        div().flex().flex_col().child(grid).child(hint(t("profile.edit.badgeHint")))
    }
}

impl Render for Edit {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Until the name was typed, the saved one shows.
        let can = self.takes();
        let signin: Option<Div> = (!can).then(|| {
            if self.signed_in() {
                div().py(u(16.0)).text_color(c("txt2")).child(t("profile.edit.noServer"))
            } else {
                div().flex().flex_col().items_start().gap(u(12.0)).py(u(16.0)).child(div().text_color(c("txt2")).child(t("profile.edit.signInNote"))).child(act("pe-signin", t("profile.edit.signIn"), Look::Main).track_focus(&self.first).on_click(|_, window, cx| crate::account::open_sheet(window, cx)))
            }
        });
        let sec = |first: bool, d: Div| d.py(u(16.0)).when(!first, |d| d.border_t_1().border_color(hair()));
        let save = act("pe-save", t(if self.d.busy { "profile.edit.saving" } else { "common.save" }), Look::Main);
        let save = if self.d.busy || !self.dirty(cx) { off(save) } else { save.on_click(cx.listener(|this, _, window, cx| this.save(window, cx))) };
        let cancel = act("pe-cancel", t("common.cancel"), Look::Plain);
        let cancel = if self.d.busy { off(cancel) } else { cancel.on_click(cx.listener(|this, _, window, cx| this.close(false, window, cx))) };
        let ask = self.ask.then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .p(u(20.0))
                .bg(ca("surface", 0.78))
                .occlude()
                .child(
                    div()
                        .w_full()
                        .p(u(20.0))
                        .rounded(u(6.0))
                        .border_1()
                        .border_color(line())
                        .bg(c("panel"))
                        .shadow(vec![BoxShadow { color: black().opacity(0.6), offset: point(px(0.0), orbiterm_ui::scope::cpx(16.0)), blur_radius: orbiterm_ui::scope::cpx(40.0), spread_radius: px(0.0), inset: false }])
                        .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(15.0)).line_height(u(20.0)).child(t("profile.edit.discard.title")))
                        .child(div().mt(u(6.0)).mb(u(16.0)).text_color(c("txt2")).child(t("profile.edit.discard.body")))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(u(8.0))
                                .child(act("pe-keep", t("profile.edit.discard.keep"), Look::Plain).track_focus(&self.keep).on_click(cx.listener(|this, _, window, cx| this.keep(window, cx))))
                                .child(act("pe-discard", t("profile.edit.discard.go"), Look::Danger).on_click(cx.listener(|this, _, _, cx| {
                                    this.ask = false;
                                    this.done(cx)
                                }))),
                        ),
                )
                .backdrop(4.0, 1.0, px(0.0))
        });
        div()
            .id("pe")
            .track_focus(&self.focus)
            .key_context("ProfileEdit")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.escape(window, cx);
                }
            }))
            // A field with the keys says it with its own action.
            .on_action(cx.listener(|this, _: &gpui_base::input::Escape, window, cx| this.escape(window, cx)))
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(u(360.0))
            .h_full()
            .min_h_0()
            .rounded(u(4.0))
            .border_1()
            .border_color(line())
            .bg(c("panel"))
            .text_color(c("txt"))
            .font_family(sans())
            .text_size(u(13.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .h(u(48.0))
                    .pl(u(20.0))
                    .pr(u(12.0))
                    .border_b_1()
                    .border_color(hair())
                    .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(15.0)).child(t("profile.edit")))
                    .child(icon_button("pe-x", orbiterm_ui::icons::CLOSE, t("profile.edit.closeEsc")).on_click(cx.listener(|this, _, window, cx| this.close(false, window, cx)))),
            )
            .child(
                div()
                    .id("pe-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(u(20.0))
                    .pb(u(24.0))
                    .children(signin)
                    .when(can, |d| d.child(sec(true, div().child(section_head(t("profile.edit.picture"))).child(self.picture(cx)))))
                    .child(sec(!can, div().child(section_head(t("profile.edit.name"))).child(self.name(cx))))
                    .when(can, |d| d.child(sec(false, self.links(cx))))
                    .when(can, |d| d.child(sec(false, div().child(section_head(t("profile.edit.badge"))).child(self.badge_pick(cx))))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .gap(u(8.0))
                    .px(u(20.0))
                    .py(u(12.0))
                    .border_t_1()
                    .border_color(hair())
                    .bg(black().opacity(0.2))
                    .child(div().flex_1().min_w_0().text_color(if self.d.busy { c("txt3") } else { rgb(ERR).into() }).text_size(u(12.0)).child(self.d.status.clone()))
                    .child(cancel)
                    .child(save),
            )
            .children(ask)
            .with_animation("pe-in", Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()), |d, k| d.opacity(k).left(u(24.0 * (1.0 - k))))
    }
}

// ---------- a picture in its square ----------

/// A square picture (or the first letter on the rank's colour) with a thin frame of the rank's colour.
pub fn pic_square(drawn: Option<Arc<RenderImage>>, url: Option<&str>, name: &str, size_css: f32, rc: Hsla, cx: &mut App) -> Div {
    let picture = drawn.or_else(|| url.and_then(|u| orbiterm_ui::pictures::picture(u, (size_css * 4.0) as u32, cx)));
    let letter = name.trim().chars().next().map(|l| l.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    div()
        .relative()
        .flex_none()
        .size(u(size_css))
        .rounded(u(2.0))
        .overflow_hidden()
        .shadow(vec![BoxShadow { color: rc.opacity(0.7), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: false }])
        .bg(c("panel"))
        .child(div().absolute().inset_0().bg(linear_gradient(135.0, linear_color_stop(rc.opacity(0.6), 0.0), linear_color_stop(rc.opacity(0.2), 1.0))))
        .child(div().absolute().inset_0().flex().items_center().justify_center().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(size_css * 0.45)).child(letter))
        .when_some(picture, |d, p| d.child(img(p).absolute().inset_0().size_full().object_fit(ObjectFit::Cover)))
}

// ---------- Adjust picture ----------

pub enum CropEvent {
    Apply { jpeg: Vec<u8>, small: bool, preview: Arc<RenderImage> },
    Cancel,
}

impl EventEmitter<CropEvent> for Crop {}

const STAGE: f32 = 288.0;
const FRAME: f32 = 224.0;

pub struct Crop {
    img: Arc<DynamicImage>,
    preview: Arc<RenderImage>,
    w: f32,
    h: f32,
    /// Zoom 1 to 4 and the centre in the picture's pixels.
    z: f32,
    cx: f32,
    cy: f32,
    rc: Hsla,
    /// Where the drag began, and the centre then.
    drag: Option<(Point<Pixels>, f32, f32)>,
    /// The zoom's knob is held.
    sliding: bool,
    busy: bool,
    err: String,
    track: Bounds<Pixels>,
    focus: FocusHandle,
}

impl Crop {
    fn new(img: DynamicImage, preview: Arc<RenderImage>, rc: Hsla, cx: &mut Context<Self>) -> Self {
        let (w, h) = (img.width() as f32, img.height() as f32);
        Crop { img: Arc::new(img), preview, w, h, z: 1.0, cx: w / 2.0, cy: h / 2.0, rc, drag: None, sliding: false, busy: false, err: String::new(), track: Bounds::default(), focus: cx.focus_handle() }
    }

    fn base(&self) -> f32 {
        FRAME / self.w.min(self.h)
    }

    fn side(&self) -> f32 {
        self.w.min(self.h) / self.z
    }

    fn fit(&mut self) {
        let half = self.side() / 2.0;
        self.cx = self.cx.clamp(half, self.w - half);
        self.cy = self.cy.clamp(half, self.h - half);
    }

    fn zoom_to(&mut self, z: f32, reset: bool, cx: &mut Context<Self>) {
        self.z = z.clamp(1.0, 4.0);
        if reset {
            (self.cx, self.cy) = (self.w / 2.0, self.h / 2.0);
        }
        self.fit();
        cx.notify();
    }

    fn move_by(&mut self, dx: f32, dy: f32, cx: &mut Context<Self>) {
        let k = self.base() * self.z;
        self.cx += dx / k;
        self.cy += dy / k;
        self.fit();
        cx.notify();
    }

    /// The pointer while something is held: the picture follows it, or the zoom.
    fn dragged(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) {
        if self.sliding {
            let k = f32::from(at.x - self.track.left()) / f32::from(self.track.size.width).max(1.0);
            return self.zoom_to(1.0 + k.clamp(0.0, 1.0) * 3.0, false, cx);
        }
        let Some((from, cx0, cy0)) = self.drag else { return };
        let k = self.base() * self.z * f32::from(u(1.0).to_pixels(window.rem_size()));
        self.cx = cx0 - f32::from(at.x - from.x) / k;
        self.cy = cy0 - f32::from(at.y - from.y) / k;
        self.fit();
        cx.notify();
    }

    fn apply(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        let (img, side, x, y) = (self.img.clone(), self.side(), self.cx, self.cy);
        let work = cx.background_spawn(async move { cut(&img, side, x, y) });
        cx.spawn(async move |this, cx| {
            let made = work.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match made {
                    Some((jpeg, preview)) => cx.emit(CropEvent::Apply { jpeg, small: side < 256.0, preview }),
                    None => {
                        this.err = t("profile.crop.tooBig");
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}

/// The square around (x, y) as the JPEG that is sent, and its picture.
fn cut(img: &DynamicImage, side: f32, x: f32, y: f32) -> Option<(Vec<u8>, Arc<RenderImage>)> {
    let (left, top) = ((x - side / 2.0).max(0.0), (y - side / 2.0).max(0.0));
    let px = (side.round() as u32).max(1);
    let crop = img.crop_imm(left.round() as u32, top.round() as u32, px, px);
    let out = crop.width().min(crop.height()).clamp(1, api::AVATAR_PX);
    // On black, as a JPEG has no see-through parts.
    let mut flat = image::RgbaImage::from_pixel(out, out, image::Rgba([0, 0, 0, 255]));
    image::imageops::overlay(&mut flat, &crop.resize_exact(out, out, image::imageops::FilterType::Lanczos3).to_rgba8(), 0, 0);
    let sized = DynamicImage::ImageRgba8(flat).to_rgb8();
    [88u8, 78, 65].into_iter().find_map(|q| {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, q).encode_image(&sized).ok()?;
        let preview = (bytes.len() <= api::AVATAR_MAX_BYTES).then(|| common::picture_of(&bytes, 256)).flatten()?;
        Some((bytes, preview))
    })
}

impl Focusable for Crop {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Crop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let k = self.base() * self.z;
        let side = self.side();
        let (left, top) = (STAGE / 2.0 - self.cx * k, STAGE / 2.0 - self.cy * k);
        let margin = (STAGE - FRAME) / 2.0;
        let dim = black().opacity(0.62);
        let stage = div()
            .id("pe-stage")
            .relative()
            .size(u(STAGE))
            .flex_none()
            .overflow_hidden()
            .rounded(u(4.0))
            .bg(black())
            .cursor(if self.drag.is_some() { CursorStyle::ClosedHand } else { CursorStyle::OpenHand })
            .aria_label(t("profile.crop.label"))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                this.drag = Some((ev.position, this.cx, this.cy));
                window.focus(&this.focus, cx);
                cx.notify();
            }))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let dy = f32::from(ev.delta.pixel_delta(px(16.0)).y);
                this.zoom_to(this.z * (dy * 0.0025).exp(), false, cx);
            }))
            .child(img(self.preview.clone()).absolute().left(u(left)).top(u(top)).w(u(self.w * k)).h(u(self.h * k)))
            .child(div().absolute().top_0().left_0().right_0().h(u(margin)).bg(dim))
            .child(div().absolute().bottom_0().left_0().right_0().h(u(margin)).bg(dim))
            .child(div().absolute().top(u(margin)).left_0().w(u(margin)).h(u(FRAME)).bg(dim))
            .child(div().absolute().top(u(margin)).right_0().w(u(margin)).h(u(FRAME)).bg(dim))
            .child(div().absolute().top(u(margin)).left(u(margin)).size(u(FRAME)).rounded(u(2.0)).border_1().border_color(white().opacity(0.85)));
        let frac = (self.z - 1.0) / 3.0;
        let me = cx.weak_entity();
        let track = div()
            .id("pe-range")
            .relative()
            .flex_1()
            .h(u(28.0))
            .cursor(pointer())
            .role(Role::Slider)
            .aria_label(t("profile.crop.zoom"))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                this.sliding = true;
                this.dragged(ev.position, window, cx);
            }))
            .child(div().absolute().top(u(12.0)).left_0().right_0().h(u(4.0)).rounded(u(2.0)).bg(ca("accent", 0.25)))
            .child(div().absolute().top(u(12.0)).left_0().w(relative(frac)).h(u(4.0)).rounded(u(2.0)).bg(c("accent")))
            .child(div().absolute().top(u(6.0)).left(relative(frac)).ml(u(-8.0)).size(u(16.0)).rounded_full().border_2().border_color(c("ink")).bg(c("accent-soft")))
            .child(canvas(move |b, _, cx| { let _ = me.update(cx, |s, _| s.track = b); }, |_, _, _, _| {}).absolute().size_full());
        let thumb = |css: f32, label: String| {
            let (bx, by) = (self.cx - side / 2.0, self.cy - side / 2.0);
            let f = css / side;
                        div()
                .flex()
                .flex_col()
                .items_center()
                .gap(u(6.0))
                .child(div().relative().size(u(css)).overflow_hidden().rounded(u(2.0)).bg(black()).shadow(vec![BoxShadow { color: self.rc.opacity(0.7), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: false }]).child(img(self.preview.clone()).absolute().left(u(-bx * f)).top(u(-by * f)).w(u(self.w * f)).h(u(self.h * f))))
                .child(div().text_color(c("txt3")).text_size(u(11.0)).whitespace_nowrap().child(label))
        };
        let sizes = div().flex().items_end().gap(u(24.0)).mt(u(16.0)).child(thumb(96.0, t("profile.crop.sizeCard"))).child(thumb(40.0, t("profile.crop.sizeList"))).child(thumb(24.0, t("profile.crop.sizeBar")));
        // While held, the pointer counts wherever it goes.
        let held = (self.drag.is_some() || self.sliding).then(|| {
            let me = cx.weak_entity();
            canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let moved = me.clone();
                    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
                        if phase.capture() {
                            let _ = moved.update(cx, |s, cx| s.dragged(ev.position, window, cx));
                        }
                    });
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                        if phase.capture() {
                            let _ = me.update(cx, |s, cx| {
                                (s.drag, s.sliding) = (None, false);
                                cx.notify();
                            });
                        }
                    });
                },
            )
            .absolute()
            .size_0()
        });
        div()
            .id("pe-crop")
            .children(held)
            .track_focus(&self.focus)
            .key_context("ProfileCrop")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                let n = if ev.keystroke.modifiers.shift { 16.0 } else { 4.0 };
                match ev.keystroke.key.as_str() {
                    "left" => this.move_by(n, 0.0, cx),
                    "right" => this.move_by(-n, 0.0, cx),
                    "up" => this.move_by(0.0, n, cx),
                    "down" => this.move_by(0.0, -n, cx),
                    "+" | "=" => this.zoom_to(this.z + 0.25, false, cx),
                    "-" => this.zoom_to(this.z - 0.25, false, cx),
                    "enter" => this.apply(cx),
                    "escape" => cx.emit(CropEvent::Cancel),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .flex()
            .flex_col()
            .w(u(336.0))
            .p(u(20.0))
            .px(u(24.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(line())
            .bg(c("panel"))
            .shadow_lg()
            .font_family(sans())
            .text_size(u(13.0))
            .text_color(c("txt"))
            .role(Role::Dialog)
            .aria_label(t("profile.crop.title"))
            .child(div().mb(u(16.0)).text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(15.0)).child(t("profile.crop.title")))
            .child(stage)
            .child(hint(t("profile.crop.hint")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .mt(u(12.0))
                    .child(act("z-out", "−", Look::Plain).aria_label(t("profile.crop.zoomOut")).tooltip(tip(t("profile.crop.zoomOut"))).w(u(28.0)).px_0().on_click(cx.listener(|this, _, _, cx| this.zoom_to(this.z - 0.25, false, cx))))
                    .child(track)
                    .child(act("z-in", "+", Look::Plain).aria_label(t("profile.crop.zoomIn")).tooltip(tip(t("profile.crop.zoomIn"))).w(u(28.0)).px_0().on_click(cx.listener(|this, _, _, cx| this.zoom_to(this.z + 0.25, false, cx))))
                    .child(act("z-reset", t("profile.crop.reset"), Look::Plain).on_click(cx.listener(|this, _, _, cx| this.zoom_to(1.0, true, cx)))),
            )
            .child(sizes)
            .when(side < 256.0, |d| d.child(warn_line(t("profile.edit.small"), c("amber"))))
            .when(!self.err.is_empty(), |d| d.child(warn_line(self.err.clone(), rgb(ERR).into())))
            .child(div().flex().justify_end().gap(u(8.0)).mt(u(20.0)).child(act("c-cancel", t("common.cancel"), Look::Plain).on_click(cx.listener(|_, _, _, cx| cx.emit(CropEvent::Cancel)))).child(act("c-apply", t("profile.crop.apply"), Look::Main).on_click(cx.listener(|this, _, _, cx| this.apply(cx)))))
    }
}

/// An iPhone's HEIC/HEIF as a JPEG: today's Mac app opens it through WebKit, so here the system's `sips` does (a temporary
/// file, then gone). Windows has no decoder in the app today (Chromium can't open HEIC): the file reaches the check as it is and
/// is turned down as "must be a PNG, JPEG, WebP or GIF", as today. Anything that isn't HEIC is returned untouched.
fn heic_to_jpeg(bytes: Vec<u8>) -> Vec<u8> {
    let heic = bytes.len() > 12 && &bytes[4..8] == b"ftyp" && matches!(&bytes[8..12], b"heic" | b"heix" | b"hevc" | b"hevx" | b"heim" | b"heis" | b"mif1" | b"msf1");
    if !heic {
        return bytes;
    }
    #[cfg(target_os = "macos")]
    {
        let dir = std::env::temp_dir().join(format!("orbiterm-heic-{}", std::process::id()));
        let (src, out) = (dir.join("in.heic"), dir.join("out.jpg"));
        let done = std::fs::create_dir_all(&dir).is_ok()
            && std::fs::write(&src, &bytes).is_ok()
            && std::process::Command::new("/usr/bin/sips").args(["-s", "format", "jpeg", "-s", "formatOptions", "90"]).arg(&src).arg("--out").arg(&out).output().is_ok_and(|o| o.status.success());
        let jpeg = if done { std::fs::read(&out).ok() } else { None };
        let _ = std::fs::remove_dir_all(&dir);
        if let Some(j) = jpeg {
            return j;
        }
    }
    bytes
}
