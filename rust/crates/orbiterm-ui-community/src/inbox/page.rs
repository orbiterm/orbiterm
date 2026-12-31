//! The inbox page: what it holds, what is picked in it, and its two panes.

use super::hooks;
use super::items::{self, Filter, Item, Kind, collect, find, flat};
use super::model::{Model, ModelEvent};
use super::heroes::{orbit, out};
use super::parts::{Pill, fresh_pill, heading, pill_btn};
use crate::common::{app_version, in_front, read_font};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::{Link, State};
use orbiterm_ui::hand;
use orbiterm_ui::online::{Online, OnlineEvent};
use orbiterm_ui::pages::Page;
use orbiterm_ui::{c, em, mono};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// One line of the list.
#[derive(Clone, Debug)]
pub(super) enum Entry {
    /// Room for the floating filter above the first row.
    Pad,
    Section(String, usize),
    Row(String),
    Closed(String),
    Head(String),
    Kid(String),
    Plain(String),
    Skeleton,
    /// The room under the last row.
    End,
}

pub struct InboxPage {
    pub(super) model: Entity<Model>,
    focus: FocusHandle,
    pub(super) filter: Filter,
    pub(super) sel: Option<String>,
    open: HashSet<String>,
    /// The stack that was opened last, and when: its rows come out from under it once.
    pub(super) unfolded: Option<(String, Instant)>,
    /// The badges and levels whose flames have burned: they do so only the first time one is opened unread.
    pub(super) burned: HashSet<String>,
    /// The one that burns now.
    pub(super) burning: Option<String>,
    pub(super) reading: bool,
    pub(super) items: Vec<Item>,
    pub(super) entries: Vec<Entry>,
    list: ListState,
    pub(super) detail: ScrollHandle,
    /// Came while you were scrolled down: the pill's number.
    waiting: usize,
    /// When the page was made, and what came in since and when: their rows move in once.
    pub(super) born: Instant,
    pub(super) came: Option<(Instant, HashSet<String>)>,
    /// One pane at a time: the list, or what is read.
    pub(super) narrow: bool,
    /// Narrower still: a week's card stands over its words.
    pub(super) slim: bool,
    /// How many of a release's highlights fit beside each other.
    pub(super) abreast: u16,
    pub(super) busy: HashSet<String>,
    /// An invite whose sign-in card is drawn in place of its buttons: its item and the card.
    pub(super) signing: Option<(String, AnyView)>,
    pub(super) st: State,
    _subs: Vec<Subscription>,
}

impl InboxPage {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = Model::global(cx);
        let mut subs = vec![cx.subscribe(&model, |this, _, ev: &ModelEvent, cx| match ev {
            ModelEvent::Changed => this.rebuild(cx),
            ModelEvent::Arrived(ids) => {
                // A screen reader hears the first one's title, as the live line of main's page says it.
                if let Some(it) = ids.first().and_then(|id| find(&this.items, id)).cloned() {
                    let title = this.with_model(cx, |m, cx| items::title_of(m, &it, cx));
                    orbiterm_ui::announce::announce(tp("inbox.live", &[("title", &title)]), orbiterm_ui::announce::Weight::Soon, cx);
                }
                if this.list.logical_scroll_top().item_ix > 0 {
                    this.waiting += ids.len();
                } else {
                    this.came = Some((Instant::now(), ids.iter().cloned().collect()));
                }
                cx.notify();
            }
            ModelEvent::WhatsNewRead => {}
        })];
        if let Some(online) = Online::global(cx) {
            subs.push(cx.subscribe(&online, |this, _, ev: &OnlineEvent, cx| {
                if matches!(ev, OnlineEvent::State) {
                    this.rebuild(cx);
                }
            }));
        }
        let m = model.clone();
        cx.on_release(move |_, cx| m.update(cx, |m, cx| m.closed(cx))).detach();
        model.update(cx, |m, cx| m.opened(cx));
        let list = ListState::new(0, ListAlignment::Top, px(400.0));
        let this = cx.weak_entity();
        list.set_scroll_handler(move |ev, _, cx| {
            if ev.visible_range.start == 0 {
                let _ = this.update(cx, |this, cx| {
                    if std::mem::take(&mut this.waiting) > 0 {
                        cx.notify();
                    }
                });
            }
        });
        let mut this = InboxPage {
            model,
            focus: cx.focus_handle(),
            filter: Filter::All,
            sel: None,
            open: HashSet::new(),
            unfolded: None,
            burned: HashSet::new(),
            burning: None,
            reading: false,
            items: Vec::new(),
            entries: Vec::new(),
            list,
            detail: ScrollHandle::new(),
            waiting: 0,
            born: Instant::now(),
            came: None,
            narrow: false,
            slim: false,
            abreast: 3,
            busy: HashSet::new(),
            signing: None,
            st: State::default(),
            _subs: subs,
        };
        this.rebuild(cx);
        this
    }

    pub(super) fn filters(&self, cx: &App) -> Vec<Filter> {
        if self.model.read(cx).feed_on { Filter::ALL.to_vec() } else { Filter::ALL[..3].to_vec() }
    }

    /// Reads the model again and builds the list.
    pub(super) fn rebuild(&mut self, cx: &mut Context<Self>) {
        let build = Online::global(cx).map_or(0, |o| i64::from(o.read(cx).cloud.build()));
        let version = app_version(cx);
        self.st = Online::global(cx).map(|o| o.read(cx).state.clone()).unwrap_or_default();
        let m = self.model.read(cx);
        self.items = collect(m, &self.st, build, &version);
        if !self.filters(cx).contains(&self.filter) {
            self.filter = Filter::All;
        }
        let m = self.model.read(cx);
        let shown: Vec<&Item> = self.items.iter().filter(|i| self.filter == Filter::All || i.f == self.filter || i.pinned).collect();
        let mut entries = vec![Entry::Pad];
        if m.notes.is_none() && !self.offline(cx) && self.items.is_empty() {
            entries.push(Entry::Skeleton);
        } else if shown.is_empty() && self.filter != Filter::All {
            entries.push(Entry::Plain(t(&format!("inbox.none.{}", self.filter.key()))));
        }
        if !shown.is_empty() {
            if self.sel.as_ref().is_none_or(|s| find(&self.items, s).is_none() || !shown.iter().any(|i| i.id == *s || i.kids.iter().any(|k| k.id == *s))) {
                let pick = shown.iter().find(|i| i.unread && !i.pinned).or_else(|| shown.iter().find(|i| !i.pinned)).or(shown.first());
                self.sel = pick.map(|i| i.id.clone());
            }
            let mut sec = "";
            for it in &shown {
                let s = if it.pinned { "" } else { items::section(it.at) };
                if !s.is_empty() && s != sec {
                    let n = if s == "today" { flat(&shown.iter().filter(|x| !x.pinned && items::section(x.at) == "today").map(|x| (*x).clone()).collect::<Vec<_>>()).iter().filter(|x| x.unread).count() } else { 0 };
                    entries.push(Entry::Section(s.to_owned(), n));
                    sec = s;
                }
                if it.kind == Kind::Stack {
                    if self.open.contains(&it.id) {
                        entries.push(Entry::Head(it.id.clone()));
                        entries.extend(it.kids.iter().map(|k| Entry::Kid(k.id.clone())));
                    } else {
                        entries.push(Entry::Closed(it.id.clone()));
                    }
                } else {
                    entries.push(Entry::Row(it.id.clone()));
                }
            }
            entries.push(Entry::End);
        } else {
            self.sel = None;
        }
        let at = self.list.logical_scroll_top();
        self.entries = entries;
        self.list.reset(self.entries.len());
        if at.item_ix < self.entries.len() {
            self.list.scroll_to(at);
        }
        cx.notify();
    }

    fn offline(&self, cx: &App) -> bool {
        self.model.read(cx).unreachable || self.st.link == Link::Unreachable
    }

    /// The tab is in front again: a new reading, from the top.
    fn reopen(&mut self, cx: &mut Context<Self>) {
        self.filter = Filter::All;
        self.sel = None;
        self.open.clear();
        self.unfolded = None;
        self.burning = None;
        self.reading = false;
        self.waiting = 0;
        self.came = None;
        self.signing = None;
        self.born = Instant::now();
        self.list.scroll_to(ListOffset::default());
        self.model.update(cx, |m, cx| m.opened(cx));
    }

    pub(super) fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        self.sel = Some(id.to_owned());
        self.burning = None;
        self.detail.set_offset(point(px(0.0), px(0.0)));
        if let Some(it) = find(&self.items, id)
            && it.kind == Kind::Release
            && it.current
            && self.model.read(cx).wn_unread
        {
            self.model.update(cx, |m, cx| m.read_release(cx));
        }
        cx.notify();
    }

    pub(super) fn click_row(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        // A closed stack opens where it is; in a narrow window that is all a click does.
        if find(&self.items, &id).is_some_and(|i| i.kind == Kind::Stack) && !self.open.contains(&id) {
            self.open.insert(id.clone());
            self.unfolded = Some((id.clone(), Instant::now()));
            self.sel = Some(id);
            return self.rebuild(cx);
        }
        self.select(&id, cx);
        // A comment's row opens your profile at its comments.
        if id == "cm" {
            if let Some(f) = hooks::get(cx).open_comments.clone() {
                f(window, cx);
            }
            return;
        }
        if self.narrow {
            self.reading = true;
            cx.notify();
        }
    }

    pub(super) fn set_filter(&mut self, f: Filter, cx: &mut Context<Self>) {
        if f != self.filter {
            self.filter = f;
            self.sel = None;
            self.rebuild(cx);
            self.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.0) });
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows: Vec<&String> = self.entries.iter().filter_map(|e| if let Entry::Row(i) | Entry::Closed(i) | Entry::Head(i) | Entry::Kid(i) = e { Some(i) } else { None }).collect();
        let at = self.sel.as_ref().and_then(|s| rows.iter().position(|r| *r == s)).map_or(0, |i| (i as isize + by).clamp(0, rows.len() as isize - 1) as usize);
        if let Some(id) = rows.get(at).map(|s| (*s).clone()) {
            if let Some(ix) = self.entries.iter().position(|e| matches!(e, Entry::Row(i) | Entry::Closed(i) | Entry::Head(i) | Entry::Kid(i) if *i == id)) {
                self.list.scroll_to_reveal_item(ix);
            }
            self.select(&id, cx);
        }
    }

    /// Folds an open stack; what was picked in it becomes the stack itself.
    pub(super) fn fold(&mut self, id: &str, cx: &mut Context<Self>) {
        self.open.remove(id);
        if let Some(g) = find(&self.items, id)
            && self.sel.as_ref().is_some_and(|s| g.kids.iter().any(|k| k.id == *s))
        {
            self.sel = Some(id.to_owned());
        }
        self.rebuild(cx);
    }

    // ----- drawing -----

    pub(super) fn with_model<R>(&self, cx: &mut Context<Self>, f: impl FnOnce(&Model, &mut App) -> R) -> R {
        self.model.clone().update(cx, |m, cx| f(m, cx))
    }

    fn empty(&self, offline: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let version = app_version(cx);
        let whatsnew = !offline && !cfg!(windows) && !version.is_empty();
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .p(em(2.0))
            .text_center()
            .child(orbit(offline, cx.reduce_motion()))
            .child(heading(&[(&t(if offline { "inbox.offline.title" } else { "inbox.empty.title" }), hand::heading(c("hi")))], -0.01).justify_center().mt(em(1.25)).mb(em(0.5)).text_size(em(1.375)))
            .child(div().max_w(em(26.0)).text_color(c("txt2")).text_size(em(0.9375)).line_height(relative(1.55)).child(t(if offline { "inbox.offline.text" } else { "inbox.empty.text" })))
            .when(whatsnew, |d| {
                d.child(
                    pill_btn("nf-wn", tp("inbox.empty.whatsnew", &[("version", &version)]), Pill::Glass)
                        .mt(em(1.5))
                        .on_click(cx.listener(|this, _, window, cx| this.whats_new(window, cx))),
                )
            })
    }

    /// "See what's new in …": the version you have, in the list; else the app's window.
    fn whats_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cur = self.items.iter().find(|i| i.kind == Kind::Release && i.current).map(|i| i.id.clone());
        match cur {
            Some(id) => {
                self.filter = Filter::All;
                self.sel = Some(id);
                self.rebuild(cx);
            }
            None => {
                if let Some(f) = hooks::get(cx).open_whatsnew.clone() {
                    f(window, cx);
                }
            }
        }
    }
}

impl Focusable for InboxPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Page for InboxPage {
    fn title(&self, _: &App) -> SharedString {
        t("inbox.title").into()
    }
}

impl Render for InboxPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = self.narrow;
        let (this, again) = (cx.weak_entity(), cx.weak_entity());
        if !self.model.read(cx).is_open && in_front(super::KEY, cx) {
            cx.defer(move |cx| _ = again.update(cx, |this, cx| this.reopen(cx)));
        }
        let m = self.model.read(cx);
        let new = items::flat(&self.items).iter().filter(|i| i.unread && !i.pinned).count();
        let n = items::flat(&self.items).iter().filter(|i| !i.pinned).count();
        let meta = if n > 0 { tp(if new > 0 { "inbox.meta.new" } else { "inbox.meta.read" }, &[("k", &new.to_string()), ("n", &n.to_string())]) } else if m.notes.is_some() { t("inbox.meta.allRead") } else { String::new() };
        let k = self.sel.as_ref().and_then(|s| find(&self.items, s)).map(|it| items::accent_of(it, self.model.read(cx), cx));
        let body: AnyElement = if self.items.is_empty() && !matches!(self.entries.get(1), Some(Entry::Skeleton)) {
            let offline = self.model.read(cx).notes.is_none();
            self.empty(offline, cx).into_any_element()
        } else {
            let show_list = !(narrow && self.reading);
            let show_detail = !narrow || self.reading;
            let list = list(self.list.clone(), cx.processor(|this, ix, _, cx| this.render_entry(ix, cx))).scroll_bar(orbiterm_ui::scroll::thin()).flex_1().min_h_0();
            let pill = (self.waiting > 0).then(|| {
                fresh_pill("nf-fresh", format!("↑ {}", tp("inbox.newCount", &[("n", &self.waiting.to_string())]))).on_click(cx.listener(|this, _, _, cx| {
                    this.waiting = 0;
                    this.list.glide_to(ListOffset { item_ix: 0, offset_in_item: px(0.0) }, cx);
                    cx.notify();
                }))
            });
            let drop = Animation::new(Duration::from_millis(480)).with_easing(out);
            let pill = pill.map(|p| div().absolute().left_0().right_0().flex().justify_center().child(p).with_animation("nf-drop", drop, |d, t| d.opacity(t).top(em(3.0 + 0.5 * t))));
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .when(show_list, |d| {
                    d.child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .min_h_0()
                            .when(!narrow, |d| d.flex_none().w(em(27.0)).border_r_1().border_color(orbiterm_ui::hand::rim(0.14)))
                            .when(narrow, |d| d.flex_1())
                            // Nothing lies under the filter in the two themes: the list begins below it.
                            .child(div().relative().flex_1().min_h_0().when(hand::own(), |d| d.mt(em(3.0))).child(list.size_full()))
                            .child(self.bar(cx))
                            .children(pill),
                    )
                })
                .when(show_detail, |d| d.child(self.detail_pane(narrow, k, window, cx)))
                .into_any_element()
        };
        orbiterm_ui::panel_numbered(t("cloud.view.notifications"), meta, Some(1))
            .id("inbox")
            .track_focus(&self.focus)
            .key_context("Inbox")
            .size_full()
            .text_color(c("txt"))
            .font_family(mono())
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| match ev.keystroke.key.as_str() {
                "down" => this.step(1, cx),
                "up" => this.step(-1, cx),
                "left" | "right" => {
                    let fs = this.filters(cx);
                    let i = fs.iter().position(|f| *f == this.filter).unwrap_or(0) as isize + if ev.keystroke.key == "right" { 1 } else { -1 };
                    if let Some(f) = fs.get(i.clamp(0, fs.len() as isize - 1) as usize) {
                        this.set_filter(*f, cx);
                    }
                }
                "escape" if this.reading && this.narrow => {
                    this.reading = false;
                    cx.notify();
                    cx.stop_propagation();
                }
                _ => {}
            }))
            .child(orbiterm_ui::scope::rem(div().flex().flex_col().flex_1().min_h_0().font_family(read_font()).line_height(relative(1.35)).child(body)))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let wide = bounds.size.width / px(16.0 * orbiterm_ui::scope::zoom());
                        let (narrow, slim) = (wide <= 52.0, wide <= 44.0);
                        // The sheet's words: beside the list of 27 rem, 46 at most. A highlight has 12.5 and 0.75 between.
                        let words = if narrow { wide.min(46.0) - 2.5 } else { (wide - 27.0).min(46.0) - 5.0 };
                        let abreast = ((words + 0.75) / 13.25).max(1.0) as u16;
                        let _ = this.update(cx, |s, cx| {
                            if (s.narrow, s.slim, s.abreast) != (narrow, slim, abreast) {
                                (s.narrow, s.slim, s.abreast) = (narrow, slim, abreast);
                                cx.notify();
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
    }
}
