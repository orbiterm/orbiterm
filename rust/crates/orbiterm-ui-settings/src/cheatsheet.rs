//! The shortcuts sheet: every key of the app in a few columns, with a filter on top. Opened by `?`.

use crate::kit::{self, sans, u};
use crate::{find, icons as mine};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::backdrop::BackdropExt;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_model::shortcuts::{Platform, Shortcuts};
use orbiterm_ui::{c, ca, icon, layer, line, mono, shape};

const GROUPS: [&str; 5] = ["chats", "editor", "tabs", "terminal", "view"];

pub struct Cheatsheet {
    focus: FocusHandle,
    filter: Entity<InputState>,
    query: String,
    _sub: Subscription,
}

struct Open(WeakEntity<Cheatsheet>);
impl Global for Open {}

/// Opens it; asked for again while it is open, the filter gets the keyboard.
pub fn open(window: &mut Window, cx: &mut App) {
    let sheet = cx.try_global::<Open>().and_then(|o| o.0.upgrade()).unwrap_or_else(|| {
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
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder(t("cheatsheet.filter.placeholder")));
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
    let mut out: Vec<(&'static str, Vec<Line>)> = GROUPS.iter().map(|g| (*g, Vec::new())).collect();
    let mut put = |group: &str, name: String, keys: Vec<String>| {
        if let Some((_, rows)) = out.iter_mut().find(|(g, _)| *g == group) {
            rows.push(Line { name, keys: keys_of(keys) });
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
        .child(text)
}

fn row(l: Line) -> Div {
    let quiet = |text: String| div().text_color(c("txt3")).text_size(u(12.0)).child(text);
    let mut keys: Vec<AnyElement> = Vec::new();
    for (i, k) in l.keys.into_iter().enumerate() {
        if i > 0 {
            keys.push(quiet(t("cheatsheet.or")).into_any_element());
        }
        keys.push(cap(k).into_any_element());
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
        .border_t_1()
        .border_color(ca("accent", 0.1))
        // Keys too wide beside the name go under it, at the right.
        .child(div().flex_grow(1.0).flex_shrink(1.0).flex_basis(u(128.0)).min_w_0().text_size(u(13.0)).line_height(relative(1.35)).child(l.name))
        .child(div().ml_auto().flex().flex_none().items_center().gap(u(6.0)).children(keys))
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
        // Side by side in as many columns as fit, filled one after the other; a group's name stays with its first rows.
        let room = (f32::from(window.viewport_size().width) * 0.94).min(1060.0);
        let columns = ((room / 300.0) as usize).clamp(1, 3);
        let all: usize = groups.iter().map(|(_, r)| r.len() + 2).sum();
        let tall = all.div_ceil(columns);
        let mut cols: Vec<Vec<Div>> = vec![Vec::new()];
        let mut at = 0;
        for (name, rows) in groups {
            if at > 0 && at + 4 > tall && cols.len() < columns {
                cols.push(Vec::new());
                at = 0;
            }
            let head = kit::caps(&name).mt(u(if at > 0 { 18.0 } else { 0.0 })).mb(u(6.0)).ml(u(2.0));
            at += 2;
            if let Some(col) = cols.last_mut() {
                col.push(head);
            }
            for (i, l) in rows.into_iter().enumerate() {
                if i >= 2 && at >= tall && cols.len() < columns {
                    cols.push(Vec::new());
                    at = 0;
                }
                at += 1;
                if let Some(col) = cols.last_mut() {
                    col.push(row(l));
                }
            }
        }
        let empty = cols.iter().all(Vec::is_empty);
        cols.resize_with(columns, Vec::new);

        let filter = div()
            .flex()
            .items_center()
            .gap(u(10.0))
            .h(u(36.0))
            .px(u(12.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(ca("accent", 0.35))
            .bg(black().opacity(0.3))
            .font_family(sans())
            .text_size(u(14.0))
            .child(icon(mine::SEARCH, 1.2, c("txt3")))
            .child(div().id("filter").aria_label(t("cheatsheet.filter.label")).flex_1().min_w_0().child(Input::new(&self.filter)));
        let body = div()
            .id("cheat-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(u(20.0))
            .pt(u(8.0))
            .pb(u(18.0))
            .font_family(sans())
            .when(empty, |d| d.child(div().my(u(16.0)).mx(u(2.0)).text_color(c("txt3")).text_size(u(14.0)).child(tp("cheatsheet.nomatch", &[("q", self.query.trim())]))))
            .when(!empty, |d| d.child(div().flex().items_start().gap(u(28.0)).children(cols.into_iter().map(|col| div().flex_1().min_w_0().flex().flex_col().children(col)))));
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
            .hover(|s| s.bg(ca("accent", 0.12)).text_color(c("hi")).underline())
            .focus_visible(|s| s.bg(ca("accent", 0.12)).text_color(c("hi")))
            .on_click(|_, window, cx| {
                layer::close_sheet(window, cx);
                crate::open_settings(Some("shortcuts"), window, cx);
            })
            .child(t("cheatsheet.change"));
        kit::over(true, &self.focus).child(
            kit::sheet(u(1060.0))
                .aria_label(t("cheatsheet.title"))
                .max_h(px((f32::from(window.viewport_size().height) * 0.9).min(f32::from(u(780.0).to_pixels(window.rem_size())))))
                .child(kit::sheet_title(t("cheatsheet.title"), true, cx))
                .child(div().flex_none().px(u(20.0)).pt(u(14.0)).pb(u(6.0)).child(filter))
                .child(body)
                .child(kit::sheet_foot(t("cheatsheet.foot.esc")).child(change)),
        )
        .backdrop(6.0, 1.0, px(0.0))
    }
}
