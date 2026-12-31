//! The emoji of the message box: the picker, and the `:name` suggestions. The list is the app's own (emoji-data.js).

use crate::store::Messages;
use crate::{parts, sans, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEditorStyle, InputEvent, InputState};
use orbiterm_base::t;
use orbiterm_ui::hand::{self, Looks, either};
use orbiterm_ui::{self as ui, c, ca, shape::{spaced, upper}};
use serde_json::Value;
use std::sync::LazyLock;

static SOURCE: &str = include_str!("../../../../mac/Resources/web/emoji-data.js");

pub struct Emoji {
    pub group: usize,
    pub ch: String,
    pub name: String,
    pub words: String,
    pub codes: Vec<String>,
}

pub struct All {
    pub groups: Vec<String>,
    pub list: Vec<Emoji>,
}

pub static ALL: LazyLock<All> = LazyLock::new(|| {
    let start = SOURCE.find("window.EMOJI = ").map_or(0, |i| i + "window.EMOJI = ".len());
    let json = SOURCE[start..].trim_end().trim_end_matches(';');
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    let groups = v["groups"].as_array().into_iter().flatten().filter_map(|g| g.as_str().map(str::to_owned)).collect();
    let list = v["list"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| {
            let e = e.as_array()?;
            Some(Emoji {
                group: e.first()?.as_u64()? as usize,
                ch: e.get(1)?.as_str()?.to_owned(),
                name: e.get(2)?.as_str()?.to_owned(),
                words: e.get(3)?.as_str().unwrap_or("").to_owned(),
                codes: e.get(4).and_then(Value::as_str).unwrap_or("").split_whitespace().map(str::to_owned).collect(),
            })
        })
        .collect();
    All { groups, list }
});

/// How well an emoji fits a name typed after a colon: the lowest first. None: it doesn't.
fn score(e: &Emoji, q: &str) -> Option<usize> {
    if e.codes.iter().any(|c| c == q) {
        return Some(0);
    }
    let longest = |words: &mut dyn Iterator<Item = &str>| words.filter(|w| w.starts_with(q)).map(str::len).min();
    longest(&mut e.codes.iter().map(String::as_str))
        .map(|n| 100 + n)
        .or_else(|| longest(&mut e.name.split_whitespace()).map(|n| 200 + n))
        .or_else(|| longest(&mut e.words.split_whitespace()).map(|n| 300 + n))
}

/// The emoji offered while a name is typed.
pub fn suggest(name: &str) -> Vec<&'static Emoji> {
    let q = name.to_lowercase();
    let mut hits: Vec<(usize, &Emoji)> = ALL.list.iter().filter_map(|e| Some((score(e, &q)?, e))).collect();
    hits.sort_by_key(|(s, _)| *s);
    hits.into_iter().take(6).map(|(_, e)| e).collect()
}

/// The emoji with every word of a search in their name, words or short names.
fn search(q: &str) -> Vec<usize> {
    let q = q.to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let has = |e: &Emoji, w: &str| e.name.contains(w) || e.words.contains(w) || e.codes.iter().any(|c| c.contains(w));
    ALL.list.iter().enumerate().filter(|(_, e)| words.iter().all(|w| has(e, w))).map(|(i, _)| i).take(160).collect()
}

/// The name typed after a colon at the end of some text (`hi :fi` gives "fi"), when it is one.
pub fn typed_name(before_cursor: &str) -> Option<&str> {
    let at = before_cursor.rfind(':')?;
    let name = &before_cursor[at + 1..];
    let starts = at == 0 || before_cursor[..at].ends_with(char::is_whitespace);
    (starts && name.len() >= 2 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))).then_some(name)
}

// ----- the picker -----

pub struct Picked(pub String);
pub struct Closed;

enum Row {
    Heading(String),
    Cells(Vec<usize>),
    None,
}

/// A cell is at least this wide: as many stand in a row as have room.
const CELL: f32 = 32.0;
/// How tall a group's name is in the list.
const HEAD: f32 = 27.0;

pub struct Picker {
    search: Entity<InputState>,
    rows: Vec<Row>,
    /// How many emoji stand in a row.
    columns: usize,
    /// The tabs: an emoji, a name and the row its group starts at.
    tabs: Vec<(String, String, usize)>,
    list: ListState,
    /// Whose words the list uses: the chat's (`messages.emoji`) or the profile comments' (`comments.emoji`).
    words: &'static str,
    /// The words of the search box, as it has them now.
    holder: String,
    _search: Subscription,
}

impl EventEmitter<Picked> for Picker {}
impl EventEmitter<Closed> for Picker {}

impl Focusable for Picker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx).clone()
    }
}

impl Picker {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::worded("messages.emoji", window, cx)
    }

    /// The list under a comment box: its search, recents and empty result say what the comments' own page says.
    pub fn for_comments(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::worded("comments.emoji", window, cx)
    }

    fn worded(words: &'static str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let holder = t(&format!("{words}.find"));
        let find = cx.new(|cx| InputState::new(window, cx).placeholder(holder.clone()));
        find.update(cx, |s, _| s.set_editor_style(orbiterm_ui::hand::typed(InputEditorStyle { foreground: c("hi"), muted_foreground: ui::plain_hint(), ..InputEditorStyle::default() })));
        let sub = cx.subscribe_in(&find, window, |this, input, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().trim().to_owned();
                this.show(&q, cx);
            }
            InputEvent::PressEnter { .. } => {
                if let Some(first) = this.rows.iter().find_map(|r| if let Row::Cells(c) = r { c.first() } else { None }) {
                    Self::pick(*first, cx);
                }
            }
            _ => {}
        });
        let mut picker = Picker { search: find, rows: Vec::new(), columns: 10, tabs: Vec::new(), list: ListState::new(0, ListAlignment::Top, px(200.0)), words, holder, _search: sub };
        picker.show("", cx);
        picker
    }

    fn show(&mut self, q: &str, cx: &mut Context<Self>) {
        let all = &*ALL;
        let (mut rows, columns) = (Vec::new(), self.columns);
        let cells = |ids: Vec<usize>, rows: &mut Vec<Row>| rows.extend(ids.chunks(columns).map(|c| Row::Cells(c.to_vec())));
        if q.is_empty() {
            self.tabs.clear();
            let recent: Vec<usize> = Messages::recent_emoji().iter().filter_map(|r| all.list.iter().position(|e| e.ch == *r)).collect();
            if !recent.is_empty() {
                self.tabs.push(("🕘".into(), t("messages.emoji.recentTitle"), 0));
                rows.push(Row::Heading(t(&format!("{}.recent", self.words))));
                cells(recent, &mut rows);
            }
            for (g, name) in all.groups.iter().enumerate() {
                let ids: Vec<usize> = all.list.iter().enumerate().filter(|(_, e)| e.group == g).map(|(i, _)| i).collect();
                let Some(first) = ids.first() else { continue };
                self.tabs.push((all.list[*first].ch.clone(), name.clone(), rows.len()));
                rows.push(Row::Heading(name.clone()));
                cells(ids, &mut rows);
            }
        } else {
            cells(search(q), &mut rows);
            if rows.is_empty() {
                rows.push(Row::None);
            }
        }
        self.rows = rows;
        self.list.reset(self.rows.len());
        cx.notify();
    }

    fn pick(id: usize, cx: &mut Context<Self>) {
        let e = &ALL.list[id].ch;
        Messages::used_emoji(e);
        cx.emit(Picked(e.clone()));
    }

    fn heading(name: &str) -> Div {
        div().w_full().flex_none().h(u(HEAD)).pt(u(6.0)).px(u(2.0)).bg(c("bg")).text_size(u(either(10.0, 11.0))).line_height(u(18.0)).text_color(hand::heading(c(either("dim", "hi")))).when(hand::own(), |d| d.font_weight(FontWeight::BOLD)).child(spaced(&upper(name), if hand::blocks() { 0.14 } else { either(0.08, 0.04) }))
    }

    /// The name of the group in view stays at the top (`position: sticky`) until the next one pushes over it.
    fn stuck(&self, window: &Window) -> Option<Div> {
        let top = self.list.logical_scroll_top();
        let at = self.rows.iter().take(top.item_ix + 1).rposition(|r| matches!(r, Row::Heading(_)))?;
        let rem = window.rem_size();
        if top.item_ix == at && top.offset_in_item <= if at == 0 { u(2.0).to_pixels(rem) } else { px(0.0) } {
            return None;
        }
        let Some(Row::Heading(name)) = self.rows.get(at) else { return None };
        let next = self.rows.iter().skip(at + 1).position(|r| matches!(r, Row::Heading(_))).and_then(|n| self.list.bounds_for_item(at + 1 + n));
        let room = next.map_or(px(f32::MAX), |b| b.top() - self.list.viewport_bounds().top());
        Some(div().absolute().top_0().left(u(6.0)).right(u(6.0)).h(u(HEAD).to_pixels(rem).min(room)).overflow_hidden().child(Self::heading(name)))
    }

    fn row(&self, i: usize, cx: &mut Context<Self>) -> AnyElement {
        let line = div().w_full().when(i == 0, |d| d.pt(u(2.0)));
        match self.rows.get(i) {
            Some(Row::Heading(h)) => line.child(Self::heading(h)).into_any_element(),
            Some(Row::Cells(ids)) => line
                .flex()
                .children(ids.iter().enumerate().map(|(n, id)| {
                    let (id, e) = (*id, &ALL.list[*id]);
                    div()
                        // By its place: one used lately stands in two rows.
                        .id(("emoji", i * self.columns + n))
                        .flex()
                        .items_center()
                        .justify_center()
                        .w(relative(1.0 / self.columns as f32))
                        .h(u(32.0))
                        .rounded(u(4.0))
                        .map(|d| d.cursor(ui::shape::pointer()))
                        .hover(|s| s.bg(if hand::own() { hand::pick(0.0) } else { ca("accent", 0.18) }))
                        .aria_label(e.name.clone())
                        .tooltip(ui::tip(e.name.clone()))
                        .font_family(sans())
                        .text_size(u(21.0))
                        .child(e.ch.clone())
                        .on_click(cx.listener(move |_, _, _, cx| Self::pick(id, cx)))
                }))
                .into_any_element(),
            _ => line.px(u(10.0)).pt(u(32.0)).pb(u(30.0)).text_center().text_color(c(either("dim", "txt3"))).child(t(&format!("{}.none", self.words))).into_any_element(),
        }
    }
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // As wide as it was drawn last, without its 6 at both sides.
        let room = self.list.viewport_bounds().size.width / u(1.0).to_pixels(window.rem_size()) - 12.0;
        let columns = (room / CELL) as usize;
        // The words follow the language the app has now.
        let holder = t(&format!("{}.find", self.words));
        let said = self.holder != holder;
        if said {
            self.search.update(cx, |s, cx| s.set_placeholder(holder.clone(), window, cx));
            self.holder = holder;
        }
        let wider = columns > 0 && columns != self.columns;
        if said || wider {
            if wider {
                self.columns = columns;
            }
            let q = self.search.read(cx).value().trim().to_owned();
            self.show(&q, cx);
        }
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let tabs = self.tabs.iter().enumerate().map(|(i, (ch, name, at))| {
            let at = *at;
            div()
                .id(("emoji-tab", i))
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .h(u(26.0))
                .rounded(u(3.0))
                .map(|d| d.cursor(ui::shape::pointer()))
                .hover(|s| s.bg(if hand::own() { hand::pick(0.0) } else { ca("accent", 0.16) }))
                .aria_label(name.clone())
                .tooltip(ui::tip(name.clone()))
                .font_family(sans())
                .text_size(u(16.0))
                .child(ch.clone())
                .on_click(cx.listener(move |this, _, window, cx| {
                    if !this.search.read(cx).value().is_empty() {
                        this.search.update(cx, |i, cx| i.set_value("", window, cx));
                        this.show("", cx);
                    }
                    this.list.scroll_to(ListOffset { item_ix: at, offset_in_item: px(0.0) });
                    cx.notify();
                }))
        });
        div()
            .id("emoji-picker")
            .occlude()
            .flex()
            .flex_col()
            .size_full()
            .rounded(u(4.0))
            .border_1()
            .border_color(orbiterm_ui::hand::rim(0.4))
            .bg(c("bg"))
            .shadow(vec![BoxShadow::new(px(0.0), px(10.0), ca("deep", 0.85)).blur_radius(px(32.0))])
            .overflow_hidden()
            .when(hand::own(), |d| d.as_float())
            .text_size(u(12.0))
            .line_height(u(18.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(6.0))
                    .px(u(8.0))
                    .pt(u(7.0))
                    .pb(u(4.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .h(u(26.0))
                            .px(u(8.0))
                            .rounded(u(3.0))
                            .border_1()
                            .border_color(if focused { c("accent") } else { ca("accent", 0.35) })
                            .bg(ca("deep", 0.6))
                            .text_color(c("hi"))
                            .when(hand::own(), |d| d.border_color(if focused { hand::on() } else { ui::line() }).as_field())
                            .children(hand::prompt(true))
                            .child(div().flex_1().min_w_0().child(Input::new(&self.search))),
                    )
                    .child(parts::cross("emoji-close", t("messages.emoji.closeTitle")).on_click(cx.listener(|_, _, _, cx| cx.emit(Closed)))),
            )
            .child(div().flex().flex_none().gap(u(2.0)).px(u(6.0)).pb(u(4.0)).map(|d| if hand::own() { d.relative().child(hand::dashes().absolute().left_0().bottom_0()) } else { d.border_b_1().border_color(ca("accent", 0.16)) }).children(tabs))
            .child(div().relative().flex_1().min_h_0().child(list(self.list.clone(), cx.processor(|this, i, _, cx| this.row(i, cx))).scroll_bar(orbiterm_ui::scroll::thin()).size_full().px(u(6.0)).pb(u(8.0))).children(self.stuck(window)))
    }
}
