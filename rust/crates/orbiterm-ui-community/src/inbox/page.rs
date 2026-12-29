//! The inbox page: the filter, the list under its days, the reading pane.

use super::hooks;
use super::items::{self, Filter, Item, Kind, collect, find, flat};
use super::model::{Model, ModelEvent};
use super::parts::*;
use crate::common::{app_version, arrive, in_front, read_font, upper};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::{Link, State};
use orbiterm_ui::online::{Online, OnlineEvent};
use orbiterm_ui::pages::Page;
use orbiterm_ui::{c, ca, em, icon, icons, mono, one_line};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// One line of the list.
#[derive(Clone, Debug)]
pub(super) enum Entry {
    Section(String, usize),
    Row(String),
    Closed(String),
    Head(String),
    Kid(String),
    Plain(String),
    Skeleton,
}

pub struct InboxPage {
    pub(super) model: Entity<Model>,
    focus: FocusHandle,
    pub(super) filter: Filter,
    pub(super) sel: Option<String>,
    open: HashSet<String>,
    pub(super) reading: bool,
    pub(super) items: Vec<Item>,
    entries: Vec<Entry>,
    list: ListState,
    pub(super) detail: ScrollHandle,
    /// Came while you were scrolled down: the pill's number.
    waiting: usize,
    /// When the page was made, and what came in since and when: their rows move in once.
    born: Instant,
    came: Option<(Instant, HashSet<String>)>,
    /// One pane at a time: the list, or what is read.
    pub(super) narrow: bool,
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
            reading: false,
            items: Vec::new(),
            entries: Vec::new(),
            list,
            detail: ScrollHandle::new(),
            waiting: 0,
            born: Instant::now(),
            came: None,
            narrow: false,
            busy: HashSet::new(),
            signing: None,
            st: State::default(),
            _subs: subs,
        };
        this.rebuild(cx);
        this
    }

    fn filters(&self, cx: &App) -> Vec<Filter> {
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
        let mut entries = Vec::new();
        if m.notes.is_none() && !self.offline(cx) && self.items.is_empty() {
            entries.push(Entry::Skeleton);
        } else if shown.is_empty() {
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

    /// Shows one item in the reading pane (by its id, as the list knows it).
    pub fn show(&mut self, id: &str, cx: &mut Context<Self>) {
        self.filter = Filter::All;
        self.rebuild(cx);
        self.select(id, cx);
    }

    pub(super) fn select(&mut self, id: &str, cx: &mut Context<Self>) {
        self.sel = Some(id.to_owned());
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

    fn click_row(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        // A closed stack opens where it is; in a narrow window that is all a click does.
        if find(&self.items, &id).is_some_and(|i| i.kind == Kind::Stack) && !self.open.contains(&id) {
            self.open.insert(id.clone());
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

    fn set_filter(&mut self, f: Filter, cx: &mut Context<Self>) {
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
    fn fold(&mut self, id: &str, cx: &mut Context<Self>) {
        self.open.remove(id);
        if let Some(g) = find(&self.items, id)
            && self.sel.as_ref().is_some_and(|s| g.kids.iter().any(|k| k.id == *s))
        {
            self.sel = Some(id.to_owned());
        }
        self.rebuild(cx);
    }

    // ----- drawing -----

    fn bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filters = self.filters(cx);
        let lit = items::unread_by(&self.items);
        div().flex().flex_none().p(em(0.75)).child(
            div().id("nf-seg").flex().flex_1().role(Role::RadioGroup).aria_label(t("inbox.show")).p(em(0.19)).rounded_full().bg(ca("glass-top", 0.55)).border_1().border_color(ca("accent", 0.14)).children(filters.into_iter().enumerate().map(|(i, f)| {
                let on = f == self.filter;
                let dot = f != Filter::All && lit.contains_key(f.key());
                let label = t(&format!("inbox.filter.{}", f.key()));
                div()
                    .id(("nf-seg", i))
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .gap(em(0.375))
                    .h(em(1.875))
                    .px(em(0.5))
                    .rounded_full()
                    .cursor_pointer()
                    .text_size(em(0.8125))
                    .font_weight(FontWeight::SEMIBOLD)
                    .role(Role::RadioButton)
                    .aria_label(if dot { format!("{label}, {}", t("inbox.srNew")) } else { label.clone() })
                    .map(|d| if on { d.bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.46), 0.0), linear_color_stop(ca("accent", 0.28), 1.0))).border_1().border_color(ca("accent", 0.55)).text_color(c("hi")) } else { d.text_color(c("txt2")).hover(|s| s.text_color(c("hi"))) })
                    .child(label)
                    .when(dot, |d| d.child(div().size(em(0.375)).rounded_full().bg(c("accent"))))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_filter(f, cx)))
            })),
        )
    }

    pub(super) fn with_model<R>(&self, cx: &mut Context<Self>, f: impl FnOnce(&Model, &mut App) -> R) -> R {
        self.model.clone().update(cx, |m, cx| f(m, cx))
    }

    fn icon_of(&self, it: &Item, kid: bool, cx: &mut Context<Self>) -> AnyElement {
        self.with_model(cx, |m, cx| Self::icon_in(m, it, kid, cx))
    }

    fn icon_in(m: &Model, it: &Item, kid: bool, cx: &mut App) -> AnyElement {
        let size = if kid { 2.25 } else { 2.5 };
        let dark: Hsla = rgb(0x1a0d00).into();
        let warm_tile = |k: Hsla| tile(2.5, 0.75, k, k.opacity(0.55)).text_color(dark).font_weight(FontWeight::EXTRA_BOLD);
        let k = items::accent_of(it, m, cx);
        match it.kind {
            Kind::Release | Kind::Update => {
                let v = items::short_version(it.rel.as_ref().map_or("", |r| r.version.as_str()));
                tile(2.5, 0.75, rgb(0xffe08a).into(), rgb(0xb83c00).into()).text_color(dark).text_size(em(0.8125)).font_weight(FontWeight::EXTRA_BOLD).child(v).into_any_element()
            }
            Kind::Dev => dev_avatar(2.5, 1.5).into_any_element(),
            Kind::Comment => {
                let w = items::comment_who(m, &it.v);
                div().relative().size(em(2.5)).child(av_tile(&w, 2.5, cx)).child(sub(icon(icons::FEEDBACK, 0.8, c("accent")))).into_any_element()
            }
            Kind::Badge => div().flex().items_center().justify_center().size(em(2.5)).child(art(it.v["id"].as_str().unwrap_or_default(), it.v["tier"].as_i64().unwrap_or(1), 2.875, cx)).into_any_element(),
            Kind::Level => warm_tile(k).text_size(em(0.9375)).child(it.v["level"].as_i64().unwrap_or(1).to_string()).into_any_element(),
            Kind::Week => warm_tile(k).text_size(em(0.875)).child(format!("#{}", it.v["place"].as_i64().unwrap_or(0))).into_any_element(),
            Kind::Goal => warm_tile(k).child(icon(icons::TROPHY, 1.3, dark)).into_any_element(),
            Kind::NoteInvite => {
                let w = items::who(m, &it.v["owner"]);
                div().relative().size(em(2.5)).child(av_tile(&w, 2.5, cx)).child(sub("✎")).into_any_element()
            }
            Kind::EnvInvite => {
                let from = if it.v["invitedBy"].is_object() { &it.v["invitedBy"] } else { &it.v["owner"] };
                let w = items::who(m, from);
                div()
                    .relative()
                    .size(em(2.5))
                    .child(env_tile(it.v["id"].as_str().unwrap_or_default(), it.v["title"].as_str().unwrap_or_default(), 2.5, false))
                    .child(sub(div().size(em(1.1)).rounded_full().overflow_hidden().child(av_tile(&w, 1.1, cx))))
                    .into_any_element()
            }
            Kind::Stack => {
                let ppl = items::stack_people(m, it);
                let mut e = div().relative().size(em(size));
                for (i, p) in ppl.iter().take(2).enumerate() {
                    let tile = av_tile(p, 1.75, cx).absolute().border_2().border_color(c("panel"));
                    e = e.child(if i == 0 { tile.top(em(-0.125)).left(em(-0.125)) } else { tile.right(em(-0.125)).bottom(em(-0.125)) });
                }
                e.into_any_element()
            }
            Kind::Friend => {
                let w = items::who(m, &it.v["who"]);
                let corner: Option<AnyElement> = match it.what.as_str() {
                    "badge" if !it.v["badge"].is_null() => Some(art(it.v["badge"]["id"].as_str().unwrap_or_default(), it.v["badge"]["tier"].as_i64().unwrap_or(1), 1.2, cx)),
                    "fire" => Some(div().child("🔥").into_any_element()),
                    "top" => Some(icon(icons::TROPHY, 0.8, c("amber")).into_any_element()),
                    "accepted" => Some(div().text_color(c("green")).font_weight(FontWeight::BOLD).child("✓").into_any_element()),
                    _ => None,
                };
                div().relative().size(em(size)).child(av_tile(&w, size, cx)).when_some(corner, |d, e| d.child(sub(e))).into_any_element()
            }
        }
    }

    fn row(&self, it: &Item, kid: bool, ix: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let (title, prev, voted, k) = self.with_model(cx, |m, cx| {
            let title = items::title_of(m, it, cx);
            let prev = items::prev_of(m, it, cx);
            let r = it.rel.as_ref();
            let voted = it.kind == Kind::Release && crate::notes::arrange(r.map_or("", |r| r.notes.as_str()), &m.votes_for(r.map_or("", |r| r.version.as_str()))).0.iter().any(|l| l.voted);
            (title, prev, voted, items::accent_of(it, m, cx))
        });
        let on = self.sel.as_deref() == Some(it.id.as_str());
        let more = if it.kind == Kind::Comment { items::comment_more(it) } else { String::new() };
        let label = format!("{}{title}. {prev}{}{}", if it.unread { format!("{}. ", t("inbox.unread")) } else { String::new() }, if more.is_empty() { String::new() } else { format!(". {more}") }, if it.at > 0.0 { format!(". {}", items::full_time(it.at)) } else { String::new() });
        let (id, narrow) = (it.id.clone(), self.narrow);
        let icon_el = self.icon_of(it, kid, cx);
        div()
            .id(("nf-row", ix))
            .flex()
            .w_full()
            .items_start()
            .gap(em(0.625))
            .pt(em(0.69))
            .pb(em(0.75))
            .pr(em(0.75))
            .pl(em(if kid { 1.125 } else { 0.375 }))
            .rounded(em(0.875))
            .cursor_pointer()
            .role(Role::ListItem)
            .aria_label(label)
            .map(|d| if on && (kid || !narrow) { d.bg(linear_gradient(180.0, linear_color_stop(k.opacity(0.22), 0.0), linear_color_stop(k.opacity(0.11), 1.0))).border_1().border_color(k.opacity(0.4)) } else { d.border_1().border_color(transparent_black()).hover(|s| s.bg(ca("accent", 0.07))) })
            .child(div().flex_none().size(em(0.5)).mt(em(1.0)).rounded_full().when(it.unread, |d| d.bg(c("accent")).shadow(vec![BoxShadow { color: ca("accent", 0.85), offset: point(px(0.0), px(0.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }])))
            .child(div().flex_none().size(em(if kid { 2.25 } else { 2.5 })).child(icon_el))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pt(px(1.0))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(em(0.5))
                            .child(one_line(title).flex_1().text_size(em(0.9375)).when(it.unread, |d| d.text_color(c("hi")).font_weight(FontWeight::SEMIBOLD)).when(!it.unread, |d| d.text_color(c("txt"))))
                            .child(div().flex_none().text_color(c("txt3")).text_size(em(0.75)).child(items::row_time(it.at))),
                    )
                    .child(div().mt(em(0.19)).text_color(c("txt2")).text_size(em(0.8125)).line_clamp(2).child(prev))
                    .when(voted, |d| d.child(chip(&t("inbox.voted"), true)))
                    .when(!more.is_empty(), |d| d.child(chip(&format!("+{}", it.more), false))),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.click_row(id.clone(), window, cx)))
    }

    /// A row that moves in: the first ones as the page opens, one after the other, and what comes while you look.
    fn moving(&self, it: &Item, ix: usize, row: Div) -> AnyElement {
        let new = self.came.as_ref().is_some_and(|(at, ids)| at.elapsed() < Duration::from_secs(1) && (ids.contains(&it.id) || it.kids.iter().any(|k| ids.contains(&k.id))));
        let first = ix < 12 && self.born.elapsed() < Duration::from_millis(600);
        if !new && !first {
            return row.into_any_element();
        }
        arrive(SharedString::from(format!("nf-in-{new}-{}", it.id)), if new { 0 } else { ix as u64 * 24 }, row).into_any_element()
    }

    fn render_entry(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(e) = self.entries.get(ix).cloned() else { return div().into_any_element() };
        let pad = |d: Div| d.px(em(0.5));
        match e {
            Entry::Section(s, n) => div()
                .flex()
                .w_full()
                .items_baseline()
                .justify_between()
                .pt(em(if ix == 0 { 0.25 } else { 1.125 }))
                .pr(em(1.25))
                .pb(em(0.5))
                .pl(em(1.875))
                .text_color(c("accent-soft"))
                .text_size(em(0.6875))
                .font_weight(FontWeight::BOLD)
                .child(upper(&t(&format!("inbox.sec.{s}"))))
                .when(n > 0, |d| d.child(div().text_color(c("txt3")).font_weight(FontWeight::SEMIBOLD).child(tp("inbox.newCount", &[("n", &n.to_string())]))))
                .into_any_element(),
            Entry::Row(id) | Entry::Kid(id) => {
                let kid = matches!(self.entries[ix], Entry::Kid(_));
                let it = find(&self.items, &id).cloned();
                match it {
                    Some(it) => {
                        let row = pad(div()).pt(em(0.125)).child(self.row(&it, kid, ix, cx));
                        self.moving(&it, ix, row)
                    }
                    None => div().into_any_element(),
                }
            }
            Entry::Closed(id) => {
                let Some(it) = find(&self.items, &id).cloned() else { return div().into_any_element() };
                let plate = |l: f32, bottom: f32, op: f32| div().absolute().left(em(l)).right(em(l)).bottom(em(bottom)).h(em(1.5)).rounded_b(em(0.75)).opacity(op).bg(c("glass-top")).border_1().border_color(ca("accent", 0.1));
                let row = pad(div()).pt(em(0.125)).child(div().relative().pb(em(0.875)).child(plate(0.5, 0.4375, 1.0)).child(plate(1.125, 0.0, 0.55)).child(self.row(&it, false, ix, cx).relative().bg(c("panel"))));
                self.moving(&it, ix, row)
            }
            Entry::Head(id) => {
                let Some(it) = find(&self.items, &id).cloned() else { return div().into_any_element() };
                let title = self.with_model(cx, |m, cx| items::title_of(m, &it, cx));
                let on = self.sel.as_deref() == Some(id.as_str());
                let (a, b) = (id.clone(), id.clone());
                pad(div())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(em(0.5))
                    .pl(em(0.75))
                    .child(
                        one_line(title.clone())
                            .id(("nf-head", ix))
                            .flex_1()
                            .h(em(1.75))
                            .flex()
                            .items_center()
                            .px(em(0.625))
                            .rounded(em(0.5))
                            .cursor_pointer()
                            .aria_label(title)
                            .text_size(em(0.8125))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c("hi"))
                            .map(|d| if on { d.bg(ca("accent", 0.12)) } else { d.hover(|s| s.bg(ca("accent", 0.12))) })
                            .on_click(cx.listener(move |this, _, window, cx| this.click_row(a.clone(), window, cx))),
                    )
                    .child(
                        div()
                            .id(("nf-less", ix))
                            .flex_none()
                            .flex()
                            .items_center()
                            .h(em(1.375))
                            .px(em(0.5))
                            .rounded_full()
                            .cursor_pointer()
                            .bg(rgba(0xfff4e614))
                            .text_color(c("txt2"))
                            .text_size(em(0.6875))
                            .font_weight(FontWeight::BOLD)
                            .hover(|s| s.bg(rgba(0xfff4e624)).text_color(c("hi")))
                            .aria_label(t("inbox.stack.less"))
                            .child(t("inbox.stack.less"))
                            .on_click(cx.listener(move |this, _, _, cx| this.fold(&b, cx))),
                    )
                    .into_any_element()
            }
            Entry::Plain(text) => div().mt(em(3.5)).mx(em(1.0)).text_center().text_color(c("txt3")).text_size(em(0.8125)).child(text).into_any_element(),
            Entry::Skeleton => div()
                .id("nf-skel")
                .role(Role::Status)
                .aria_label(t("inbox.loading"))
                .children((0..3).map(|_| {
                    div().flex().gap(em(0.625)).p(em(0.75)).child(div().size(em(2.5)).ml(em(1.0)).rounded(em(0.75)).bg(ca("accent", 0.12))).child(
                        div().flex_1().child(div().h(em(0.9)).w(relative(0.55)).rounded(em(0.375)).bg(ca("accent", 0.12))).child(div().mt(em(0.5)).h(em(0.75)).w(relative(0.85)).rounded(em(0.375)).bg(ca("accent", 0.12))),
                    )
                }))
                .into_any_element(),
        }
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
            .child(orbit(offline))
            .child(div().mt(em(1.25)).mb(em(0.5)).text_color(c("hi")).text_size(em(1.375)).font_weight(FontWeight::BOLD).child(t(if offline { "inbox.offline.title" } else { "inbox.empty.title" })))
            .child(div().max_w(em(26.0)).text_color(c("txt2")).text_size(em(0.9375)).child(t(if offline { "inbox.offline.text" } else { "inbox.empty.text" })))
            .when(whatsnew, |d| {
                d.child(
                    pill_btn("nf-wn", tp("inbox.empty.whatsnew", &[("version", &version)]), false)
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

fn chip(text: &str, star: bool) -> Div {
    // The outer row lets the pill be as wide as its words, not the column.
    div().flex().mt(em(0.44)).child(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(em(0.25))
            .px(em(0.5))
            .py(em(0.125))
            .rounded_full()
            .bg(ca("amber", 0.12))
            .border_1()
            .border_color(ca("amber", 0.38))
            .text_color(c("amber"))
            .text_size(em(0.6875))
            .font_weight(FontWeight::BOLD)
            .when(star, |d| d.child(icon(icons::STAR_FILL, 0.7, c("amber"))))
            .child(text.to_owned()),
    )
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

    fn icon(&self) -> &'static str {
        icons::BELL
    }
}

impl Render for InboxPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = self.narrow;
        let this = cx.weak_entity();
        // The tab is in front again after something came behind it: a new reading.
        if !self.model.read(cx).is_open && in_front(super::KEY, cx) {
            self.waiting = 0;
            let model = self.model.clone();
            cx.defer(move |cx| model.update(cx, |m, cx| m.opened(cx)));
        }
        let m = self.model.read(cx);
        let new = items::flat(&self.items).iter().filter(|i| i.unread && !i.pinned).count();
        let n = items::flat(&self.items).iter().filter(|i| !i.pinned).count();
        let meta = if n > 0 { tp(if new > 0 { "inbox.meta.new" } else { "inbox.meta.read" }, &[("k", &new.to_string()), ("n", &n.to_string())]) } else if m.notes.is_some() { t("inbox.meta.allRead") } else { String::new() };
        let k = self.sel.as_ref().and_then(|s| find(&self.items, s)).map(|it| items::accent_of(it, self.model.read(cx), cx));
        let body: AnyElement = if self.items.is_empty() && !matches!(self.entries.first(), Some(Entry::Skeleton)) {
            let offline = self.model.read(cx).notes.is_none();
            self.empty(offline, cx).into_any_element()
        } else {
            let show_list = !(narrow && self.reading);
            let show_detail = !narrow || self.reading;
            let list = list(self.list.clone(), cx.processor(|this, ix, _, cx| this.render_entry(ix, cx))).flex_1().min_h_0();
            let pill = (self.waiting > 0).then(|| {
                super::parts::fresh_pill("nf-fresh", format!("↑ {}", tp("inbox.newCount", &[("n", &self.waiting.to_string())]))).on_click(cx.listener(|this, _, _, cx| {
                    this.waiting = 0;
                    this.list.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.0) });
                    cx.notify();
                }))
            });
            let pill = pill.map(|p| div().absolute().top(em(3.5)).left_0().right_0().flex().justify_center().child(p));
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
                            .when(!narrow, |d| d.w(em(27.0)).min_w(em(20.0)).border_r_1().border_color(ca("accent", 0.14)))
                            .when(narrow, |d| d.flex_1())
                            .child(self.bar(cx))
                            .child(div().relative().flex_1().min_h_0().child(list.size_full()))
                            .children(pill),
                    )
                })
                .when(show_detail, |d| d.child(self.detail_pane(narrow, k, window, cx)))
                .into_any_element()
        };
        orbiterm_ui::panel(t("cloud.view.notifications"), meta)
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
            .child(orbiterm_ui::scope::rem(div().flex().flex_col().flex_1().min_h_0().font_family(read_font()).child(body)))
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let narrow = bounds.size.width <= px(16.0 * orbiterm_ui::scope::zoom()) * 52.0;
                        let _ = this.update(cx, |s, cx| {
                            if s.narrow != narrow {
                                s.narrow = narrow;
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
