//! The shortcuts sheet: every key of the app in a few columns, with a filter on top. Opened by `?`.

use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_model::shortcuts::{Platform, Shortcuts};
use orbiterm_ui::controls::{Look, button};
use orbiterm_ui::{c, ca, em, field, kbd, layer};

const GROUPS: [&str; 5] = ["chats", "editor", "tabs", "terminal", "view"];

pub struct Cheatsheet {
    focus: FocusHandle,
    filter: Entity<InputState>,
    query: String,
    _sub: Subscription,
}

pub fn open(window: &mut Window, cx: &mut App) {
    let sheet = cx.new(|cx| Cheatsheet::new(window, cx));
    let focus = sheet.read(cx).filter.clone();
    layer::sheet(sheet, window, cx);
    focus.update(cx, |s, cx| s.focus(window, cx));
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

/// One line of the sheet: a name and the key caps of its keys.
struct Line {
    name: String,
    keys: Vec<String>,
}

fn lines() -> Vec<(&'static str, Vec<Line>)> {
    let sc = Shortcuts::default();
    let mac = sc.platform == Platform::Mac;
    let swapped = Shortcuts::esc_closes();
    let mut groups: Vec<(&'static str, Vec<Line>)> = GROUPS.iter().map(|g| (*g, Vec::new())).collect();
    for a in sc.actions() {
        let Some((_, rows)) = groups.iter_mut().find(|(g, _)| *g == a.group) else { continue };
        let combo = sc.combo(a.id);
        let keys = if a.id == "shortcutsWheel" {
            vec![sc.ring_hint()]
        } else if a.id == "closePane" && swapped {
            vec!["Esc".to_owned()]
        } else if combo.is_empty() {
            Vec::new()
        } else {
            vec![sc.label(&combo)]
        };
        rows.push(Line { name: if a.id == "closePane" && swapped { t("cheatsheet.sendEsc") } else { a.title() }, keys });
        if a.id == "closePane" && swapped {
            let close = sc.label(&combo);
            rows.push(Line { name: a.title(), keys: if close.is_empty() { Vec::new() } else { vec![close] } });
        }
    }
    let put = |groups: &mut Vec<(&'static str, Vec<Line>)>, g: &str, line: Line| {
        if let Some((_, rows)) = groups.iter_mut().find(|(k, _)| *k == g) {
            rows.push(line);
        }
    };
    put(&mut groups, "tabs", Line { name: t("cheatsheet.fixed.tab19"), keys: vec![if mac { "\u{2318}1 \u{2026} \u{2318}9".into() } else { "Ctrl+1 \u{2026} Ctrl+9".into() }] });
    if !mac {
        put(&mut groups, "tabs", Line { name: t("cheatsheet.fixed.tabNext"), keys: vec!["Ctrl+Tab".into(), "Ctrl+Shift+Tab".into()] });
    }
    let close = sc.label(&sc.combo("closePane"));
    put(&mut groups, "chats", Line { name: t("cheatsheet.fixed.rewind"), keys: vec![if swapped && !close.is_empty() { format!("{close} {close}") } else { "Esc Esc".into() }] });
    groups
}

impl Render for Cheatsheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let q = self.query.trim().to_lowercase();
        let groups: Vec<(String, Vec<Line>)> = lines()
            .into_iter()
            .map(|(g, rows)| {
                let rows: Vec<Line> = rows.into_iter().filter(|l| q.is_empty() || l.name.to_lowercase().contains(&q) || l.keys.iter().any(|k| k.to_lowercase().contains(&q))).collect();
                (t(&format!("cheatsheet.group.{g}")), rows)
            })
            .filter(|(_, rows)| !rows.is_empty())
            .collect();
        let width = f32::from(window.viewport_size().width);
        let ncols = if width > 1000.0 { 3 } else if width > 640.0 { 2 } else { 1 };
        // Groups into columns, each to the shortest one so far.
        let mut cols: Vec<Vec<(String, Vec<Line>)>> = (0..ncols).map(|_| Vec::new()).collect();
        let mut heights = vec![0usize; ncols];
        for g in groups {
            let at = (0..ncols).min_by_key(|i| heights[*i]).unwrap_or(0);
            heights[at] += g.1.len() + 2;
            cols[at].push(g);
        }
        let none = t("cheatsheet.none");
        let empty = cols.iter().all(|c| c.is_empty());
        layer::frame(t("cheatsheet.title"), if ncols == 3 { 80.0 } else { 56.0 })
            .track_focus(&self.focus)
            .max_h(relative(0.9))
            .child(field(Input::new(&self.filter)))
            .child(
                div()
                    .id("cheat-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .gap(em(2.0))
                    .items_start()
                    .children(cols.into_iter().map(|col| {
                        div().flex_1().min_w_0().flex().flex_col().gap(em(1.2)).children(col.into_iter().map(|(name, rows)| {
                            div()
                                .flex()
                                .flex_col()
                                .child(div().pb(em(0.4)).text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(em(0.88)).child(name.to_uppercase()))
                                .children(rows.into_iter().map(|l| {
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(em(1.0))
                                        .py(em(0.3))
                                        .border_b_1()
                                        .border_color(ca("accent", 0.08))
                                        .child(div().flex_1().min_w_0().text_color(c("txt")).child(l.name))
                                        .child(div().flex().flex_none().items_center().gap(em(0.4)).when(l.keys.is_empty(), |d| d.child(div().text_color(c("dim")).child(none.clone()))).children(
                                            l.keys.into_iter().enumerate().flat_map(|(i, k)| {
                                                let mut v: Vec<AnyElement> = Vec::new();
                                                if i > 0 {
                                                    v.push(div().text_color(c("dim")).text_size(em(0.85)).child(t("cheatsheet.or")).into_any_element());
                                                }
                                                v.push(kbd(k).into_any_element());
                                                v
                                            }),
                                        ))
                                }))
                        }))
                    }))
                    .when(empty, |d| d.child(div().text_color(c("txt3")).child(tp("cheatsheet.nomatch", &[("q", &self.query)])))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_color(c("txt3"))
                    .child(t("cheatsheet.foot.esc"))
                    .child(button("cheat-change", t("cheatsheet.change"), Look::Quiet).on_click(|_, window, cx| {
                        layer::close_sheet(window, cx);
                        crate::open_settings(Some("shortcuts"), window, cx);
                    })),
            )
    }
}
