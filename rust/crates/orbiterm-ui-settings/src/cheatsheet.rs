//! The shortcuts sheet: every key of the app in a few columns, with a filter on top. Opened by `?`.

use crate::kit::{self, sans, u};
use crate::{find, icons as mine};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::backdrop::BackdropExt;
use gpui_base::input::{Input, InputEditorStyle, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_model::shortcuts::{Platform, Shortcuts};
use orbiterm_ui::controls::search_clear;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::notice::light;
use orbiterm_ui::{c, ca, icon, layer, line, mono, shape};

pub struct Cheatsheet {
    focus: FocusHandle,
    filter: Entity<InputState>,
    query: String,
    _sub: Subscription,
}

struct Open(WeakEntity<Cheatsheet>);
impl Global for Open {}

/// Opens it; asked for again in the same window it closes, from another one it gets the keyboard.
pub fn open(window: &mut Window, cx: &mut App) {
    let there = cx.try_global::<Open>().and_then(|o| o.0.upgrade()).filter(|s| layer::is_sheet(s.entity_id(), cx));
    if there.is_some() && window.is_window_active() {
        return layer::close_sheet(window, cx);
    }
    let sheet = there.unwrap_or_else(|| {
        let sheet = cx.new(|cx| Cheatsheet::new(window, cx));
        cx.set_global(Open(sheet.downgrade()));
        layer::sheet_bare(sheet.clone(), window, cx);
        sheet
    });
    let filter = sheet.read(cx).filter.clone();
    filter.update(cx, |s, cx| s.focus(window, cx));
}

impl Cheatsheet {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("cheatsheet.filter.placeholder")));
        let sub = cx.subscribe(&filter, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.query = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        Cheatsheet { focus: cx.focus_handle(), filter, query: String::new(), _sub: sub }
    }
}

impl Focusable for Cheatsheet {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// One line of the sheet: a name and its keys, any of which does it.
struct Line {
    name: String,
    keys: Vec<String>,
}

fn lines() -> Vec<(&'static str, Vec<Line>)> {
    let sc = Shortcuts::default();
    let mac = sc.platform == Platform::Mac;
    let swapped = Shortcuts::esc_closes();
    let close = sc.label(&sc.combo("closePane"));
    let keys_of = |keys: Vec<String>| keys.into_iter().filter(|k| !k.is_empty()).collect::<Vec<_>>();
    // The groups in the order the actions name them.
    let mut out: Vec<(&'static str, Vec<Line>)> = Vec::new();
    let mut put = |group: &'static str, name: String, keys: Vec<String>| {
        let line = Line { name, keys: keys_of(keys) };
        match out.iter_mut().find(|(g, _)| *g == group) {
            Some((_, rows)) => rows.push(line),
            None => out.push((group, vec![line])),
        }
    };
    for a in sc.actions() {
        let label = sc.label(&sc.combo(a.id));
        match a.id {
            // The Ring opens with the trackpad or the mouse first, then with its keys.
            "shortcutsWheel" => {
                let first = if mac {
                    let n = Shortcuts::ring_fingers();
                    if n == 0 { String::new() } else { tp("cheatsheet.ring.fingers", &[("n", &n.to_string())]) }
                } else {
                    match Shortcuts::ring_mouse().as_str() {
                        "off" => String::new(),
                        "plain" => t("cheatsheet.ring.mouse.plain"),
                        _ => t("cheatsheet.ring.mouse.ctrl"),
                    }
                };
                put(a.group, a.title(), vec![first, label]);
            }
            // Swapped: Esc closes, the close keys send Esc to the terminal.
            "closePane" if swapped => {
                put(a.group, a.title(), vec!["Esc".into()]);
                if !label.is_empty() {
                    put(a.group, t("cheatsheet.sendEsc"), vec![label]);
                }
            }
            _ => put(a.group, a.title(), vec![label]),
        }
    }
    // The ones nobody changes.
    put("tabs", t("cheatsheet.fixed.tab19"), vec![if mac { "\u{2318}1 \u{2026} \u{2318}9" } else { "Ctrl+1 \u{2026} Ctrl+9" }.into()]);
    if !mac {
        put("tabs", t("cheatsheet.fixed.tabNext"), vec!["Ctrl+Tab \u{b7} Ctrl+Shift+Tab".into()]);
    }
    let rewind = match (swapped, mac) {
        (false, _) => "Esc Esc".into(),
        (_, true) => "\u{2318}W \u{2318}W".into(),
        _ if close.is_empty() => String::new(),
        _ => format!("{close} {close}"),
    };
    put("chats", t("cheatsheet.fixed.rewind"), vec![rewind]);
    out
}

fn cap(text: String) -> Div {
    div()
        .flex()
        .justify_center()
        .min_w(u(25.6))
        .px(u(7.0))
        .py(u(3.0))
        .rounded(u(5.0))
        .border_1()
        .border_b_2()
        .border_color(line())
        .bg(c("panel").opacity(0.9))
        .text_color(c("hi"))
        .font_family(mono())
        .font_weight(FontWeight::MEDIUM)
        .text_size(u(12.0))
        .line_height(relative(1.2))
        .whitespace_nowrap()
        .when(hand::own(), |d| d.min_w_0().px(u(8.0)).border_1().border_color(transparent_black()).text_color(c("accent")).font_weight(FontWeight::BOLD).as_key())
        .child(text)
}

/// A group's name, a line after it to the column's end in LuNiZz and Marcus7z.
fn group_name(name: &str) -> Div {
    if !hand::own() {
        return kit::caps(name).line_height(u(13.0)).mb(u(6.0)).ml(u(2.0));
    }
    let name = shape::spaced(&shape::upper(name), if hand::blocks() { 0.14 } else { 0.04 }).flex_none().text_color(hand::heading(c("hi")));
    div().flex().items_center().gap(u(8.0)).h(u(13.0)).mb(u(6.0)).ml(u(2.0)).font_weight(FontWeight::BOLD).text_size(u(12.0)).child(name).child(div().flex_1().h(px(1.0)).bg(orbiterm_ui::hair()))
}

fn row(l: &Line) -> Div {
    let quiet = |text: String| div().text_color(c("txt3")).text_size(u(12.0)).child(text);
    let mut keys: Vec<AnyElement> = Vec::new();
    for (i, k) in l.keys.iter().enumerate() {
        if i > 0 {
            keys.push(quiet(t("cheatsheet.or")).into_any_element());
        }
        keys.push(cap(k.clone()).into_any_element());
    }
    if keys.is_empty() {
        keys.push(quiet(t("cheatsheet.none")).into_any_element());
    }
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(u(12.0))
        .gap_y(u(4.0))
        .min_h(u(32.0))
        .py(u(3.0))
        .px(u(2.0))
        .map(|d| if hand::own() { d.pt(u(4.0)).hover(|s| s.bg(hand::touch(0.0))) } else { d.border_t_1().border_color(hand::rim(0.1)) })
        // Keys too wide beside the name go under it, at the right.
        .child(div().flex_grow(1.0).flex_shrink(1.0).flex_basis(u(128.0)).min_w_0().text_size(u(hand::either(13.0, 12.0))).line_height(relative(1.35)).child(l.name.clone()))
        .child(div().ml_auto().flex().flex_none().items_center().gap(u(6.0)).children(keys))
}

/// What stays together in a column: a group's name with its first two rows, or one row.
struct Block {
    head: bool,
    height: f32,
    parts: Vec<Div>,
}

/// How the blocks stand in columns no higher than `most`: a group that follows another keeps 18 px from it.
fn fill(blocks: &[Block], most: f32) -> Vec<Vec<usize>> {
    let (mut cols, mut at) = (vec![Vec::new()], 0.0);
    for (i, b) in blocks.iter().enumerate() {
        let gap = if b.head && at > 0.0 { 18.0 } else { 0.0 };
        if at > 0.0 && at + gap + b.height > most {
            cols.push(vec![i]);
            at = b.height;
        } else if let Some(col) = cols.last_mut() {
            col.push(i);
            at += gap + b.height;
        }
    }
    cols
}

/// `columns: 3 17rem; column-gap: 28px`: the groups one after the other, in columns as low as they go.
fn columns(groups: Vec<(String, Vec<Line>)>, window: &mut Window, cx: &mut App) -> Div {
    let one = f32::from(u(1.0).to_pixels(window.rem_size()));
    let room = (f32::from(window.viewport_size().width) / one * 0.94).min(1060.0) - if hand::characters() { 50.0 } else { 40.0 };
    let count = (((room + 28.0) / 300.0) as usize).clamp(1, 3);
    let wide = u((room - 28.0 * (count - 1) as f32) / count as f32);
    let mut tall = |part: &dyn Fn() -> Div| {
        let probe = div().w(wide).font_family(sans()).text_size(u(12.0)).line_height(relative(1.4)).child(part());
        let space = size(AvailableSpace::Definite(wide.to_pixels(window.rem_size())), AvailableSpace::MinContent);
        f32::from(probe.into_any_element().layout_as_root(space, window, cx).height) / one
    };
    let mut blocks: Vec<Block> = Vec::new();
    for (name, rows) in groups {
        blocks.push(Block { head: true, height: 19.0, parts: vec![group_name(&name)] });
        for (i, l) in rows.iter().enumerate() {
            let height = tall(&|| row(l));
            match blocks.last_mut() {
                Some(b) if i < 2 => {
                    b.height += height;
                    b.parts.push(row(l));
                }
                _ => blocks.push(Block { head: false, height, parts: vec![row(l)] }),
            }
        }
    }
    // The last group keeps its margin too.
    blocks.push(Block { head: false, height: 18.0, parts: Vec::new() });
    let (mut low, mut high) = (0.0_f32, blocks.iter().map(|b| b.height + 18.0).sum::<f32>());
    while high - low > 0.5 {
        let mid = (low + high) / 2.0;
        if fill(&blocks, mid).len() > count { low = mid } else { high = mid }
    }
    let cols = fill(&blocks, high);
    let mut blocks = blocks.into_iter();
    div().flex().items_start().gap(u(28.0)).children(cols.into_iter().map(|col| {
        let col = blocks.by_ref().take(col.len()).enumerate();
        div().flex().flex_col().flex_none().w(wide).children(col.map(|(i, b)| div().flex().flex_col().when(b.head && i > 0, |d| d.mt(u(18.0))).children(b.parts)))
    }))
}

impl Render for Cheatsheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let words = find::words(&self.query);
        let mut groups: Vec<(String, Vec<Line>)> = Vec::new();
        for (g, rows) in lines() {
            let name = t(&format!("cheatsheet.group.{g}"));
            let hit = |l: &Line| find::matches(&words, &find::lower(&format!("{} {name} {}", l.name, l.keys.join(" "))), &find::keys(l.keys.iter().map(String::as_str)));
            let rows: Vec<Line> = rows.into_iter().filter(hit).collect();
            if !rows.is_empty() {
                groups.push((name, rows));
            }
        }
        let empty = groups.is_empty();
        let columns = (!empty).then(|| columns(groups, window, cx));

        let typing = self.filter.focus_handle(cx).is_focused(window);
        self.filter.update(cx, |f, _| f.set_editor_style(hand::typed(InputEditorStyle { foreground: c("hi"), muted_foreground: c("txt3"), caret: c("accent"), ..Default::default() })));
        let filter = div()
            .flex()
            .items_center()
            .gap(u(10.0))
            .h(u(36.0))
            .px(u(12.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(if typing { c("accent") } else { ca("accent", 0.35) })
            .when(typing, |d| d.shadow(vec![light(ca("accent", 0.25), 10.0)]))
            .bg(hand::well(0.3))
            .font_family(sans())
            .text_size(u(14.0))
            .when(hand::own(), |d| d.gap(px(0.0)).px(u(6.0)).text_size(u(13.0)).border_color(if typing { hand::on() } else { line() }).as_field())
            .child(hand::prompt(true).map_or_else(|| icon(mine::SEARCH, 1.2, c("txt3")).into_any_element(), IntoElement::into_any_element))
            .child(div().id("filter").aria_label(t("cheatsheet.filter.label")).flex_1().min_w_0().child(Input::new(&self.filter)))
            .children(search_clear(&self.filter, cx));
        let body = div()
            .id("cheat-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .scroll_bar(orbiterm_ui::scroll::thin())
            .px(u(20.0))
            .pt(u(8.0))
            .pb(u(18.0))
            .font_family(sans())
            .when(empty, |d| d.child(div().my(u(16.0)).mx(u(2.0)).text_color(c("txt3")).text_size(u(hand::either(14.0, 12.0))).map(|d| {
                let words = tp("cheatsheet.nomatch", &[("q", self.query.trim())]);
                match hand::waits(&words, false) {
                    Some(words) => d.child(words),
                    None => d.child(words),
                }
            })))
            .children(columns);
        let change = div()
            .id("cheat-change")
            .flex()
            .items_center()
            .h(u(28.0))
            .px(u(10.0))
            .rounded(u(6.0))
            .cursor(shape::pointer())
            .text_color(c("accent"))
            .font_family(sans())
            .font_weight(FontWeight::MEDIUM)
            .text_size(u(13.0))
            .tab_index(0)
            .role(Role::Link)
            .aria_label(t("cheatsheet.change"))
            .when(hand::own(), |d| d.border_1().border_color(transparent_black()).text_color(c("sky")).text_size(u(12.0)).font_weight(FontWeight::BOLD).as_key())
            .hover(|s| if hand::own() { s.as_key_over() } else { s.bg(hand::touch(0.12)).text_color(c("hi")).underline() })
            .focus_visible(|s| s.bg(hand::touch(0.12)).text_color(c("hi")))
            .on_click(|_, window, cx| {
                layer::close_sheet(window, cx);
                crate::open_settings(Some("shortcuts"), window, cx);
            })
            .child(t("cheatsheet.change"));
        let panel = kit::sheet(u(1060.0))
            .aria_label(t("cheatsheet.title"))
            .max_h(px((f32::from(window.viewport_size().height) * 0.9).min(f32::from(u(780.0).to_pixels(window.rem_size())))))
            .child(kit::sheet_title(t("cheatsheet.title"), true))
            .child(div().flex_none().px(u(20.0)).pt(u(14.0)).pb(u(6.0)).child(filter))
            .child(body)
            .child(kit::sheet_foot(t("cheatsheet.foot.esc")).child(change))
            .child(kit::sheet_edge());
        kit::over(true, &self.focus).child(layer::screen(panel, cx)).backdrop(6.0, 1.0, px(0.0))
    }
}
