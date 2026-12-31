//! Signatures on a profile (comments.js): the newest six in pages, "View all" for fifty a page, a box to write in (x/1000,
//! emoji), Delete on yours and on any on your own profile, "Hide and report" on the others, BBCode drawn strictly. The rules
//! (who may write, who sees them) are `mine`'s, their switches in Settings `privacy`'s.

mod all;
mod compose;
mod draw;
mod markup;

use all::*;
use draw::*;
use markup::*;
use crate::common;
use crate::mine::{Mine, mine};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEditorStyle, InputEvent, TextareaState, Textarea};
use orbiterm_base::{i18n, now_ms, t, tp};
use orbiterm_cloud::client::{ApiError, ApiResult, Client};
use orbiterm_cloud::comments::{self as api, Comment, HEAD, MAX, PAGE, Page};
use orbiterm_ui::hand::{self, Column, Looks};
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

impl Builder<'_> {
}

// ---------- times ----------

// ---------- the pager ----------

// ---------- one comment ----------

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
            let mut s = TextareaState::new(window, cx).placeholder_from(|| t("comments.placeholder"));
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

    fn open_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let owner = cx.entity();
        let sheet = cx.new(|cx| AllSheet::new(owner, self.id.clone(), self.color, self.data.total, cx));
        layer::sheet(sheet, window, cx);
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
/// A small button of the comments (`.cm-more`), `quiet` without its edge.
fn small(id: &'static str, label: String, quiet: bool) -> Stateful<Div> {
    if hand::own() {
        let key = div().id(id).flex().flex_none().items_center().h(p(28.0)).px(p(12.0)).text_color(c("txt2")).text_size(p(12.5)).font_weight(FontWeight::BOLD).as_key();
        return key.cursor(orbiterm_ui::shape::pointer()).role(Role::Button).tab_index(0).aria_label(label.clone()).hover(|s| s.as_key_over()).child(label);
    }
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(p(28.0))
        .px(p(12.0))
        .rounded(p(4.0))
        .border_1()
        .border_color(if quiet { transparent_black() } else { ca("accent", 0.35) })
        .text_color(c(if quiet { "dim" } else { "accent-soft" }))
        .text_size(p(12.0))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor(orbiterm_ui::shape::pointer())
        .role(Role::Button)
        .tab_index(0)
        .aria_label(label.clone())
        .hover(move |s| s.text_color(c("hi")).border_color(if quiet { transparent_black() } else { c("accent") }))
        .child(label)
}

fn note(text: String, link: Option<&str>) -> Div {
    let text = if hand::characters() { StyledText::new(format!("\u{2502}  {text}")).with_highlights([(0..3, HighlightStyle::color(c("amber")))]) } else { StyledText::new(text) };
    let base = div().px(p(12.0)).py(p(10.0)).rounded(p(4.0)).border_1().border_dashed().border_color(if hand::own() { orbiterm_ui::hair() } else { hand::rim(0.28) }).text_color(c(hand::either("dim", "txt2"))).text_size(p(13.0)).line_height(p(18.0)).child(text);
    base.children(link.map(|l| {
        div()
            .id("cm-setting")
            .mt(p(2.0))
            .cursor_pointer()
            .text_color(c(hand::either("accent", "sky")))
            .hover(|s| s.text_color(if hand::own() { hand::on() } else { c("hi") }))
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
        let column = Column::of_page(c("lime"));
        let title = |view_all: Option<AnyElement>| {
            if hand::own() {
                let count = (ok && total > 0).then(|| div().child(i18n::grouped(total)).into_any_element());
                return column.head_with(&t("comments.title"), count, view_all);
            }
            div()
            .flex()
            .items_baseline()
            .line_height(p(18.0))
            .child(crate::stats::heading(t("comments.title"), None))
            .when(ok && total > 0, |d| d.child(div().ml(p(8.0)).text_color(c("txt3")).text_size(p(13.0)).font_features(common::tabular()).child(i18n::grouped(total))))
        };
        let view_all = (ok && total > 0).then(|| {
            div()
                .id("cm-viewall")
                .when(!hand::own(), |d| d.absolute().top(p(12.0)).right(p(20.0)))
                .cursor_pointer()
                .text_color(c(hand::either("accent-soft", "sky")))
                .when(hand::own(), |d| d.flex_none().font_weight(FontWeight::NORMAL))
                .text_size(p(12.0))
                .line_height(p(18.0))
                .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.text_color(c("hi")).underline() })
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
            div().text_color(c("dim")).text_size(p(13.0)).line_height(p(18.0)).child(t("comments.empty") + &more)
        });
        let this = cx.weak_entity();
        let pager = pager(self.page, total, HEAD, "cmp", move |target, _, cx| {
            let _ = this.update(cx, |me, cx| me.fetch(Some(target), cx));
        });
        let failed = (!ok).then(|| {
            div()
                .flex()
                .items_center()
                .gap(p(16.0))
                .child(div().text_color(c("dim")).text_size(p(13.0)).line_height(p(18.0)).child(t("comments.loadFailed")))
                .child(small("cm-retry", t("common.retry"), false).on_click(cx.listener(|this, _, _, cx| this.fetch(None, cx))))
        });
        let whole = if hand::own() { column.boxed() } else { crate::stats::boxed(self.color).relative().pt(p(14.0)) };
        let view_all = view_all.map(IntoElement::into_any_element);
        let (in_line, over) = if hand::own() { (view_all, None) } else { (None, view_all) };
        whole
            .id("cm-box")
            .gap(p(14.0))
            .px(p(20.0))
            .pb(p(16.0))
            .font_family(common::sans())
            .aria_label(t("comments.title"))
            .child(title(in_line))
            .children(over)
            .children(top)
            .child(div().flex().flex_col().children(rows))
            .child(div().flex().flex_wrap().items_center().gap_x(p(16.0)).gap_y(p(8.0)).children(empty).children(failed).children(pager.filter(|_| ok)))
            .children(self.flag_in("head"))
            .into_any_element()
    }
}
