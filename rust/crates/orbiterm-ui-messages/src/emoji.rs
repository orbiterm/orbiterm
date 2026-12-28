//! The emoji of the message box: the picker, and the `:name` suggestions. The list is the app's own (emoji-data.js).

use crate::store::Messages;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::t;
use orbiterm_ui::{self as ui, c, ca, em};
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

/// A group's name, as the emoji list itself names it.
fn group_name(i: usize) -> String {
    ALL.groups.get(i).cloned().unwrap_or_default()
}

/// A tab's emoji: its first.
fn group_icon(i: usize) -> &'static str {
    ["😀", "👋", "🐻", "🍔", "🚗", "⚽", "💡", "🔣", "🏁"].get(i).copied().unwrap_or("😀")
}

fn fold(s: &str) -> String {
    s.to_lowercase()
}

/// The emoji that fit what was typed (name, a word of it, a short name), best first.
pub fn find(q: &str, max: usize) -> Vec<&'static Emoji> {
    let q = fold(q.trim().trim_matches(':'));
    if q.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<(u8, &Emoji)> = ALL
        .list
        .iter()
        .filter_map(|e| {
            let rank = if e.codes.iter().any(|c| *c == q) {
                0
            } else if e.codes.iter().any(|c| c.starts_with(&q)) {
                1
            } else if e.name.starts_with(&q) {
                2
            } else if e.name.contains(&q) {
                3
            } else if e.words.split_whitespace().any(|w| w.starts_with(&q)) {
                4
            } else {
                return None;
            };
            Some((rank, e))
        })
        .collect();
    hits.sort_by_key(|(r, _)| *r);
    hits.into_iter().take(max).map(|(_, e)| e).collect()
}

/// The name typed after a colon at the end of some text (`hi :fi` gives "fi"), when it is one.
pub fn typed_name(before_cursor: &str) -> Option<String> {
    let at = before_cursor.rfind(':')?;
    let name = &before_cursor[at + 1..];
    let starts = at == 0 || before_cursor[..at].ends_with(char::is_whitespace);
    (starts && name.chars().count() >= 2 && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '+' || c == '-')).then(|| name.to_owned())
}

// ----- the picker -----

pub struct Picked(pub String);
pub struct Closed;

#[derive(Clone)]
enum Row {
    Heading(String),
    Cells(Vec<usize>),
    Message(String),
}

const COLUMNS: usize = 10;

pub struct Picker {
    search: Entity<InputState>,
    rows: Vec<Row>,
    /// The row each group starts at, for the tabs.
    starts: Vec<usize>,
    scroll: UniformListScrollHandle,
    focus: FocusHandle,
    query: String,
    _subscription: Subscription,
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
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("messages.emoji.find")));
        let sub = cx.subscribe_in(&search, window, |this, input, ev: &InputEvent, _, cx| match ev {
            InputEvent::Change => {
                this.query = input.read(cx).value().to_string();
                this.rows = Self::build(&this.query);
                this.starts = Self::starts_of(&this.rows);
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let first = find(&this.query, 1).first().map(|e| e.ch.clone()).or_else(|| Messages::recent_emoji().first().cloned().filter(|_| this.query.is_empty()));
                if let Some(e) = first {
                    this.pick(&e, cx);
                }
            }
            _ => {}
        });
        let rows = Self::build("");
        let starts = Self::starts_of(&rows);
        Picker { search, rows, starts, scroll: UniformListScrollHandle::new(), focus: cx.focus_handle(), query: String::new(), _subscription: sub }
    }

    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        let f = self.search.read(cx).focus_handle(cx).clone();
        window.focus(&f, cx);
    }

    fn starts_of(rows: &[Row]) -> Vec<usize> {
        let mut out = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            if let Row::Heading(_) = r {
                out.push(i);
            }
        }
        out
    }

    fn chunk(ids: Vec<usize>, rows: &mut Vec<Row>) {
        for c in ids.chunks(COLUMNS) {
            rows.push(Row::Cells(c.to_vec()));
        }
    }

    fn build(q: &str) -> Vec<Row> {
        let all = &*ALL;
        let mut rows = Vec::new();
        if !q.trim().is_empty() {
            let hits: Vec<usize> = find(q, 120).iter().filter_map(|e| all.list.iter().position(|x| std::ptr::eq(x, *e))).collect();
            if hits.is_empty() {
                rows.push(Row::Message(t("messages.emoji.none")));
            } else {
                Self::chunk(hits, &mut rows);
            }
            return rows;
        }
        let recent: Vec<usize> = Messages::recent_emoji().iter().filter_map(|r| all.list.iter().position(|e| &e.ch == r)).collect();
        if !recent.is_empty() {
            rows.push(Row::Heading(t("messages.emoji.recent")));
            Self::chunk(recent, &mut rows);
        }
        for g in 0..all.groups.len() {
            let ids: Vec<usize> = all.list.iter().enumerate().filter(|(_, e)| e.group == g).map(|(i, _)| i).collect();
            if ids.is_empty() {
                continue;
            }
            rows.push(Row::Heading(group_name(g)));
            Self::chunk(ids, &mut rows);
        }
        rows
    }

    fn pick(&mut self, e: &str, cx: &mut Context<Self>) {
        Messages::used_emoji(e);
        cx.emit(Picked(e.to_owned()));
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows.clone();
        let count = rows.len();
        let searching = !self.query.trim().is_empty();
        let tabs = div().flex().flex_none().gap(em(0.1)).px(em(0.4)).pb(em(0.3)).children((0..ALL.groups.len()).map(|g| {
            let at = self.starts.get(g + usize::from(!searching && !Messages::recent_emoji().is_empty())).copied();
            let name = group_name(g);
            div()
                .id(("emoji-tab", g))
                .flex()
                .items_center()
                .justify_center()
                .size(em(2.1))
                .rounded(em(0.3))
                .cursor_pointer()
                .hover(|s| s.bg(ca("accent", 0.14)))
                .aria_label(name.clone())
                .tooltip(ui::tip(name))
                .text_size(em(1.2))
                .child(group_icon(g))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(at) = at {
                        this.scroll.scroll_to_item(at, ScrollStrategy::Top);
                        cx.notify();
                    }
                }))
        }));
        div()
            .id("emoji-picker")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    cx.emit(Closed);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .w(em(30.0))
            .h(em(25.0))
            .rounded(em(0.5))
            .border_1()
            .border_color(ui::line())
            .bg(c("panel"))
            .shadow_lg()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(em(0.4))
                    .p(em(0.5))
                    .child(div().flex_1().child(ui::field(Input::new(&self.search))))
                    .child(
                        ui::icon_button("emoji-close", ui::icons::CLOSE, t("messages.emoji.closeTitle"))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Closed))),
                    ),
            )
            .child(tabs)
            .child(
                uniform_list("emoji-rows", count, cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|i| match &this.rows[i] {
                            Row::Heading(h) => div()
                                .h(em(2.1))
                                .flex()
                                .items_end()
                                .px(em(0.7))
                                .pb(em(0.2))
                                .text_size(em(0.82))
                                .text_color(c("dim"))
                                .font_weight(FontWeight::BOLD)
                                .child(h.to_uppercase())
                                .into_any_element(),
                            Row::Message(m) => div().h(em(2.1)).px(em(0.7)).text_color(c("dim")).child(m.clone()).into_any_element(),
                            Row::Cells(ids) => div()
                                .h(em(2.1))
                                .flex()
                                .px(em(0.4))
                                .children(ids.iter().map(|id| {
                                    let e = &ALL.list[*id];
                                    let ch = e.ch.clone();
                                    div()
                                        .id(("emoji", *id))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .size(em(2.1))
                                        .rounded(em(0.3))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(ca("accent", 0.2)))
                                        .aria_label(e.name.clone())
                                        .tooltip(ui::tip(e.name.clone()))
                                        .font_family(crate::emoji_font())
                                        .text_size(em(1.6))
                                        .child(e.ch.clone())
                                        .on_click(cx.listener(move |this, _, _, cx| this.pick(&ch, cx)))
                                }))
                                .into_any_element(),
                        })
                        .collect()
                }))
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h_0(),
            )
    }
}
