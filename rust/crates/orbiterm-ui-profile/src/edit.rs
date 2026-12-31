//! "Edit profile" (profile-edit.js, profile.js): the panel on the page's right with the picture, the hacker name, the links
//! and the badge shown beside the name, and the "Adjust picture" sheet. One Save sends it all.
//!
//! The sites (what a link may be) and the way an address is read live in `sites`: `normalize`, `detect`, `safe`, `short_text`.

mod crop;
mod form;
mod parts;
mod picture;
mod sites;
mod work;

pub use form::drop_here;
pub use crop::{CropEvent, Crop};
pub use sites::{Site, SITES, MAX_URL, site, normalize, Detect, detect, safe, short_text};
use parts::*;
use picture::*;
use crate::badges::{Store, store};
use crate::common::{self, sans, u};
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
use orbiterm_ui::hand::{self, Column, Looks};
use orbiterm_ui::notice::light;
use orbiterm_ui::online::Online;
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, hair, icon, layer, line, mono, tip};
use orbiterm_ui_moments::words::{Look, Pose, Shade, Shelf};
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

/// The triangle beside what is wrong.
const WARN_SVG: &str = concat!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round">"##, r#"<path d="M8 1.8 15.2 14.2H.8z"/><path d="M8 6.3v3.7M8 11.9v.2"/></svg>"#);

/// A site's picture, `size` css pixels. A line picture comes out two smaller: style.css's `.ln`, meant for a log's lines, puts
/// a pixel over and under it too.
pub fn mark(glyph: &'static str, size: f32, color: Hsla) -> Svg {
    let size = if glyph.contains("stroke-width") { size - 2.0 } else { size };
    icon(glyph, 1.0, color).size(u(size))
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
    letter: Shelf,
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
            letter: Shelf::default(),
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
}

impl Focusable for Edit {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

