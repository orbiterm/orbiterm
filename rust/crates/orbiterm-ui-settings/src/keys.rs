//! Settings > Shortcuts: the Ring's card and every key of the app, searchable; click one to record a new key, with the conflicts
//! told under it.

use crate::kit::{self, Look, sans, u};
use crate::page::SettingsPage;
use crate::{Changed, esc_ask, find, icons as mine};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEditorStyle, InputEvent, InputState};
use orbiterm_base::{t, themes, tp};
use orbiterm_model::shortcuts::{KeyPress, Platform, Recording, Row, Shortcuts};
use orbiterm_ui::ease::ease_in_out;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::notice::light;
use orbiterm_ui::pictures::shining;
use orbiterm_ui::{c, ca, controls, icon, line, mono, shape};
use std::time::Duration;

const WHEEL: &str = "shortcutsWheel";
/// A key that never comes ends the recording.
const WAIT: Duration = Duration::from_secs(10);

/// A shortcut waiting for its new keys.
struct Record {
    id: String,
    /// Every key press comes here first while this is held: the app's own shortcuts don't act on it.
    _keys: Subscription,
    _end: Task<()>,
}

impl Drop for Record {
    fn drop(&mut self) {
        Shortcuts::set_recording(false);
    }
}

pub struct State {
    sc: Shortcuts,
    search: Entity<InputState>,
    query: String,
    recording: Option<Record>,
    /// Why the last change didn't take, under the row it was for.
    /// Row, why it didn't take, and the language the words are in (a changed language drops it, as main's reloaded page does).
    msg: Option<(String, String, &'static str)>,
    _sub: Subscription,
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<SettingsPage>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder_from(|| t("settings.keys.search")));
        let sub = cx.subscribe(&search, |p, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                p.keys.query = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        State { sc: Shortcuts::default(), search, query: String::new(), recording: None, msg: None, _sub: sub }
    }

    pub fn stop(&mut self) {
        self.recording = None;
        self.msg = None;
    }

    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        self.search.update(cx, |s, cx| s.focus(window, cx));
    }
}

/// Whether the Ring's own keys may be a mouse button too: the Mac's; Windows has the middle button in its own setting.
fn takes_mouse(id: &str) -> bool {
    id == WHEEL && cfg!(target_os = "macos")
}

fn press(key: &str, m: Modifiers) -> KeyPress {
    let key = match key {
        "escape" => "esc",
        "enter" => "return",
        k => k,
    };
    KeyPress { key: key.to_owned(), ctrl: m.control, alt: m.alt, shift: m.shift, meta: m.platform }
}

impl SettingsPage {
    /// Esc empties the search, or leaves a name as it was, before it does anything else.
    pub(crate) fn key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.keystroke.key != "escape" {
            return;
        }
        if self.pane == "claude" && self.renaming() {
            self.end_rename(false, cx);
            cx.stop_propagation();
        } else if self.pane == "shortcuts" && !self.keys.query.is_empty() && self.keys.search.focus_handle(cx).is_focused(window) {
            self.keys.search.update(cx, |s, cx| s.set_value("", window, cx));
            self.keys.query.clear();
            cx.stop_propagation();
            cx.notify();
        }
    }

    pub(crate) fn mouse_down(&mut self, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        let Some(id) = self.keys.recording.as_ref().map(|r| r.id.clone()).filter(|id| takes_mouse(id)) else { return };
        let button = match ev.button {
            MouseButton::Middle => 2,
            MouseButton::Navigate(NavigationDirection::Back) => 3,
            MouseButton::Navigate(NavigationDirection::Forward) => 4,
            _ => return,
        };
        if let Some(combo) = Shortcuts::mouse_combo(button, &press("", ev.modifiers)) {
            cx.stop_propagation();
            self.set_combo(&id, &combo, cx);
        }
    }

    fn set_combo(&mut self, id: &str, combo: &str, cx: &mut Context<Self>) {
        self.keys.stop();
        match self.keys.sc.set(id, combo) {
            Some(error) => self.keys.msg = Some((id.to_owned(), error, orbiterm_base::i18n::lang())),
            None => crate::changed(Changed::Shortcuts, cx),
        }
        cx.notify();
    }

    fn record(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.keys.stop();
        let here = window.window_handle().window_id();
        let this = cx.weak_entity();
        let keys = cx.intercept_keystrokes(move |ev, window, cx| {
            if window.window_handle().window_id() != here {
                return;
            }
            cx.stop_propagation();
            let k = press(&ev.keystroke.key, ev.keystroke.modifiers);
            let _ = this.update(cx, |p, cx| {
                let Some(id) = p.keys.recording.as_ref().map(|r| r.id.clone()) else { return };
                match p.keys.sc.record(&k) {
                    Recording::Pass => return,
                    Recording::Cancel => p.keys.stop(),
                    Recording::Clear => p.set_combo(&id, "", cx),
                    Recording::Combo(combo) => p.set_combo(&id, &combo, cx),
                }
                cx.notify();
            });
        });
        let end = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(WAIT).await;
            let _ = this.update(cx, |p, cx| {
                p.keys.stop();
                cx.notify();
            });
        });
        Shortcuts::set_recording(true);
        self.keys.recording = Some(Record { id: id.to_owned(), _keys: keys, _end: end });
        cx.notify();
    }

    /// Changes something of the shortcuts and tells the app; an old message goes.
    fn change_keys(&mut self, change: impl FnOnce(&Shortcuts), cx: &mut Context<Self>) {
        self.keys.stop();
        change(&self.keys.sc);
        crate::changed(Changed::Shortcuts, cx);
        cx.notify();
    }

    /// The search over the list, in sight while the list scrolls under it.
    pub(crate) fn search(&self, window: &Window, cx: &mut App) -> Div {
        let typing = self.keys.search.focus_handle(cx).is_focused(window);
        self.keys.search.update(cx, |s, _| s.set_editor_style(hand::typed(InputEditorStyle { foreground: c("hi"), muted_foreground: c("txt3"), caret: c("accent"), ..Default::default() })));
        div()
            .block_mouse_except_scroll()
            .flex()
            .items_center()
            .gap(u(10.0))
            .h(u(36.0))
            .px(u(12.0))
            .rounded(u(8.0))
            .border_1()
            .border_color(if typing { c("accent") } else { ca("accent", 0.35) })
            .bg(c("surface"))
            .when(hand::own(), |d| d.px(u(6.0)).gap(px(0.0)).border_color(if typing { hand::on() } else { line() }).as_field().bg(hand::over_page(black())))
            .child(hand::prompt(true).map_or_else(|| icon(mine::SEARCH, 15.2 / orbiterm_ui::TEXT, c("txt3")).into_any_element(), |sign| sign.text_size(u(14.0)).into_any_element()))
            .child(div().id("search-field").aria_label(t("settings.keys.searchAria")).flex_1().min_w_0().child(Input::new(&self.keys.search)))
            .children(controls::search_clear(&self.keys.search, cx))
    }

    /// The arrow that puts a shortcut back as it came.
    fn undo(&self, id: impl Into<ElementId>, name: String, cx: &mut Context<Self>, back: impl Fn(&Shortcuts) + 'static) -> Stateful<Div> {
        let this = cx.weak_entity();
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(u(30.0))
            .rounded(u(7.0))
            .cursor(shape::pointer())
            .text_color(c(hand::either("dim", "txt2")))
            .text_size(u(16.0))
            .font_family(mono())
            .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.bg(hand::touch(0.12)).text_color(c("accent")) })
            .tab_index(0)
            .focus_visible(|s| s.bg(hand::touch(0.12)).text_color(c("accent")))
            .role(Role::Button)
            .aria_label(name)
            .tooltip(orbiterm_ui::tip(t("cloud.keys.back")))
            .on_click(move |_, _, cx| {
                let _ = this.update(cx, |p, cx| p.change_keys(&back, cx));
            })
            .child("\u{21ba}")
    }

    /// The key cap: the keys as they are, or "press keys…" while it waits for new ones. `wide`: as wide as the Ring's choices.
    fn cap(&self, row: &Row, wide: bool, cx: &mut Context<Self>) -> AnyElement {
        let waits = self.keys.recording.as_ref().is_some_and(|r| r.id == row.id);
        let mouse = takes_mouse(&row.id);
        let text = match (waits, row.label.as_str()) {
            (true, _) => t(if mouse { "cloud.keys.recordMouse" } else { "cloud.keys.record" }),
            (false, "") => "\u{2014}".to_owned(),
            (false, keys) => keys.to_owned(),
        };
        let id = row.id.clone();
        let cap = div()
            .id(SharedString::from(format!("cap-{id}")))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(u(30.0))
            .map(|d| if wide { d.w(u(176.0)) } else { d.min_w(u(88.0)) })
            .px(u(12.0))
            .rounded(u(7.0))
            .border_1()
            .border_b_2()
            .border_color(if waits { c("accent") } else { line() })
            .bg(c("panel").opacity(0.9))
            .text_color(if waits { c("accent") } else if row.label.is_empty() { c("dim2") } else { c("hi") })
            .font_family(mono())
            .font_weight(FontWeight::MEDIUM)
            .text_size(u(13.0))
            .line_height(relative(1.0))
            .when(hand::own(), |d| {
                let color = if waits { hand::on() } else if row.label.is_empty() { c("txt3") } else { c("sky") };
                d.border_0().h(u(26.0)).text_color(color).font_weight(FontWeight::NORMAL).as_key().when(waits, |d| d.bg(hand::pick(0.0)))
            })
            .cursor(shape::pointer())
            .hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(c("accent")) })
            .tab_index(0)
            .focus_visible(|s| s.border_color(c("accent")))
            .role(Role::Button)
            .aria_label(format!("{}: {}", row.title, if row.label.is_empty() { t("cloud.keys.noKeys") } else { row.label.clone() }))
            .tooltip(orbiterm_ui::tip(t(if mouse { "cloud.keys.clickMouseHint" } else { "cloud.keys.clickHint" })))
            .on_click(cx.listener(move |p, _, window, cx| {
                if p.keys.recording.as_ref().is_none_or(|r| r.id != id) {
                    p.record(&id, window, cx);
                }
            }))
            .child(shape::spaced(&text, 0.06));
        if !waits || hand::own() || cx.reduce_motion() {
            return cap.into_any_element();
        }
        // `ks-rec`: a glow that comes and goes.
        cap.with_animation("waits", Animation::new(Duration::from_millis(900)).repeat(), |cap, at| {
            let k = ease_in_out(1.0 - (2.0 * at - 1.0).abs());
            cap.shadow(vec![light(ca("accent", 0.6 * k), 12.0 * k)])
        })
        .into_any_element()
    }

    /// Why a change of this row didn't take; not while the list is searched.
    fn problem(&self, id: &str) -> Option<Div> {
        let (_, text, _) = self.keys.msg.as_ref().filter(|(of, _, lang)| of == id && *lang == orbiterm_base::i18n::lang() && self.keys.query.trim().is_empty())?;
        Some(
            div()
                .mb(u(10.0))
                .px(u(10.0))
                .py(u(7.0))
                .rounded(u(6.0))
                .border_l_3()
                .border_color(c("red"))
                .bg(ca("red", 0.1))
                .text_color(c("red"))
                .text_size(u(13.0))
                .when(hand::own(), |d| d.px_0().border_0().bg(transparent_black()))
                .child(if hand::own() { format!("[!] {text}") } else { text.clone() }),
        )
    }

    /// How the Ring opens: a click of the trackpad (the Mac) or of the middle button (Windows) first, then keys.
    fn wheel_card(&self, wheel: &Row, cx: &mut Context<Self>) -> Div {
        let small = |text: String| div().text_color(c("txt3")).text_size(u(12.0)).child(text);
        // The page's ground under the slices, then their lines, all in one picture for its light.
        let accent = themes::current().rgb("accent").to_u32();
        let ground = mine::WHEEL_GROUND.replace("#000", &format!("#{:06x}", themes::current().rgb("panel").to_u32()));
        let wheel_icon = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">{ground}{}</svg>"#, mine::WHEEL);
        let this = cx.weak_entity();
        let (first, second, way, undo) = if self.keys.sc.platform == Platform::Mac {
            let now = Shortcuts::ring_fingers();
            let way = choices(&[(4, "cloud.ring.seg.four"), (3, "cloud.ring.seg.three"), (0, "common.off")], &now, move |n, cx| {
                let _ = this.update(cx, |p, cx| p.change_keys(|_| Shortcuts::set_ring_fingers(n), cx));
            });
            let undo = (now != 4).then(|| self.undo("back-fingers", t("cloud.ring.trackpadBack"), cx, |_| Shortcuts::set_ring_fingers(4)));
            ("cloud.ring.trackpadClick", "cloud.ring.keysOrMouse", way, undo)
        } else {
            let now = ring_mouse();
            let way = choices(&[("ctrl", "cloud.ring.seg.ctrl"), ("plain", "cloud.ring.seg.middle"), ("off", "common.off")], &now, move |m, cx| {
                let _ = this.update(cx, |p, cx| p.change_keys(|_| Shortcuts::set_ring_mouse(m), cx));
            });
            let undo = (now != "ctrl").then(|| self.undo("back-mouse", t("cloud.ring.middleBack"), cx, |_| Shortcuts::set_ring_mouse("ctrl")));
            ("cloud.ring.middleClick", "cloud.ring.keys", way, undo)
        };
        let off = if self.keys.sc.platform == Platform::Mac { Shortcuts::ring_fingers() == 0 } else { ring_mouse() == "off" };
        let help = if off && wheel.label.is_empty() {
            tp("cloud.ring.openFromMenu", &[("path", &menu_path(if cfg!(windows) { "menu.title.file" } else { "menu.title.chat" }, "menu.shortcutsWheel"))])
        } else if self.keys.sc.platform == Platform::Mac {
            t(&format!("cloud.ring.help.{}", Shortcuts::ring_fingers()))
        } else {
            t(&format!("cloud.ring.mouse.{}", ring_mouse()))
        };
        let how = |name: &str, undo: Option<Stateful<Div>>, control: AnyElement| div().flex().items_center().justify_end().gap(u(8.0)).child(small(t(name)).line_height(relative(1.0))).children(undo).child(control);
        let back = wheel.changed.then(|| self.undo("back-wheel", tp("cloud.keys.backAria", &[("title", &wheel.title)]), cx, |sc| sc.reset(Some(WHEEL))));
        div()
            .mt(u(16.0))
            .flex()
            // With large text in a narrow window the controls go below: the words would have a letter or two a line.
            .flex_wrap()
            .items_center()
            .gap(u(16.0))
            .px(u(16.0))
            .py(u(14.0))
            .rounded(u(10.0))
            .border_1()
            .border_color(hand::rim(0.2))
            .bg(hand::well(0.24))
            .when(hand::own(), kit::own::ground)
            .child(shining(&wheel_icon, (58.0, 58.0), accent, 8.0, accent, hand::either(0.35, 0.0), cx))
            .child(
                div()
                    .flex_1()
                    .min_w(u(140.0))
                    .flex()
                    .flex_col()
                    .gap(u(3.0))
                    .child(div().text_color(hand::heading(c("txt"))).font_weight(hand::either(FontWeight::MEDIUM, FontWeight::BOLD)).text_size(u(14.0)).line_height(relative(1.3)).child(t("menu.shortcutsWheel")))
                    .child(kit::hint(t("cloud.ring.lead")))
                    .child(small(help).line_height(relative(1.4))),
            )
            .child(
                div()
                    .flex_none()
                    .ml_auto()
                    .flex()
                    .flex_col()
                    .gap(u(6.0))
                    .child(how(first, undo, way.into_any_element()))
                    .child(how(second, back, self.cap(wheel, true, cx))),
            )
    }

    /// Esc and the close shortcut swap places: a switch a step in under "Close the tab or pane", asked about before it goes on.
    fn esc_row(&self, close: &str, cx: &mut Context<Self>) -> Div {
        let cmd = if close.is_empty() { t("cloud.keys.close") } else { close.to_owned() };
        let title = tp("cloud.keys.swap", &[("cmd", &cmd)]);
        let hint = if close.is_empty() { t("cloud.keys.swapNone") } else { tp("cloud.keys.swapHint", &[("keys", close)]) };
        let this = cx.weak_entity();
        let close = close.to_owned();
        let switch = kit::switch_low("esc-closes", Shortcuts::esc_closes(), title.clone(), move |on, window, cx| {
            let this = this.clone();
            let set = move |on: bool, cx: &mut App| {
                let _ = this.update(cx, |p, cx| p.change_keys(|_| Shortcuts::set_esc_closes(on), cx));
            };
            if !on {
                return set(false, cx);
            }
            esc_ask::ask(close.clone(), window, cx, move |cx| set(true, cx));
        });
        kit::sub(title, hint, switch).gap(u(8.0)).py(u(6.0))
    }

    pub(crate) fn shortcuts(&mut self, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let mut out: Vec<(i32, AnyElement)> = Vec::new();
        let all = self.keys.sc.list();
        let words = find::words(&self.keys.query);
        let mac = self.keys.sc.platform == Platform::Mac;

        if let Some(wheel) = all.iter().find(|r| r.id == WHEEL) {
            let what = format!("ring shortcut wheel chats {} {}", if mac { "3-finger 4-finger click trackpad" } else { "middle mouse click touchpad" }, find::lower(&wheel.label));
            if find::matches(&words, &what, &find::keys([wheel.label.as_str()])) {
                out.push((10, self.wheel_card(wheel, cx).into_any_element()));
                out.extend(self.problem(WHEEL).map(|p| (11, p.mt(u(8.0)).mb_0().into_any_element())));
            }
        }

        // The groups, in the order of the list.
        let mut groups: Vec<(&str, Vec<AnyElement>)> = Vec::new();
        for r in all.iter().filter(|r| r.id != WHEEL) {
            let at = groups.iter().position(|(name, _)| *name == r.group).unwrap_or_else(|| {
                groups.push((&r.group, Vec::new()));
                groups.len() - 1
            });
            let close = r.id == "closePane";
            let what = find::lower(&format!("{} {} {}{}", r.title, r.group, r.label, if close { " esc escape" } else { "" }));
            if find::matches(&words, &what, &find::keys([r.label.as_str()])) {
                let id = r.id.clone();
                let back = r.changed.then(|| self.undo(SharedString::from(format!("back-{id}")), tp("cloud.keys.backAria", &[("title", &r.title)]), cx, move |sc| sc.reset(Some(&id))));
                let row = div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .flex_1()
                    .min_h(u(43.0))
                    .py(u(6.0))
                    .child(div().flex_1().min_w_0().child(r.title.clone()))
                    .children(back)
                    .child(self.cap(r, false, cx));
                groups[at].1.push(div().flex().flex_col().flex_1().child(row).children(self.problem(&r.id)).into_any_element());
            }
            if close && find::matches(&words, &format!("{} swap esc and close escape", find::lower(&t("cloud.keys.swapFind"))), "esc escape") {
                groups[at].1.push(self.esc_row(&r.label, cx).into_any_element());
            }
        }
        for (name, rows) in groups.into_iter().filter(|(_, rows)| !rows.is_empty()) {
            out.push((20, kit::group_of(name.to_owned(), kit::bx_of(44.0, rows)).into_any_element()));
        }
        if out.is_empty() {
            let none = tp("cloud.keys.noMatch", &[("query", self.keys.query.trim())]);
            out.push((30, div().mt(u(20.0)).mx(u(2.0)).text_color(c("txt3")).child(none).into_any_element()));
        }

        // Where to see them all, and the way back.
        let sheet = all.iter().find(|r| r.id == "keyboardShortcuts").map(|r| r.label.clone()).unwrap_or_default();
        let changed = all.iter().any(|r| r.changed) || Shortcuts::esc_closes() || if mac { Shortcuts::ring_fingers() != 4 } else { ring_mouse() != "ctrl" };
        let this = cx.weak_entity();
        out.push((
            100,
            div()
                .mt(u(18.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(u(12.0))
                .child(see_all(&sheet))
                .when(changed, |d| {
                    d.child(
                        kit::button("reset-all", t("cloud.keys.resetAll"), Look::Plain, true, move |_, _, cx| {
                            let _ = this.update(cx, |p, cx| p.change_keys(|sc| sc.reset(None), cx));
                        })
                        .tooltip(orbiterm_ui::tip(t("cloud.keys.resetAllTip"))),
                    )
                })
                .into_any_element(),
        ));
        out
    }
}

fn ring_mouse() -> &'static str {
    match Shortcuts::ring_mouse().as_str() {
        "plain" => "plain",
        "off" => "off",
        _ => "ctrl",
    }
}

fn menu_path(menu: &str, item: &str) -> String {
    format!("{} \u{203a} {}", t(menu), t(item))
}

/// "see them all any time with [key]", or in which menu when that has no keys.
fn see_all(keys: &str) -> Div {
    let note = kit::note(div()).mt_0();
    if keys.is_empty() {
        return note.child(tp("cloud.keys.seeAllMenu", &[("path", &menu_path("menu.title.help", "menu.keyboardShortcuts"))]));
    }
    let text = tp("cloud.keys.seeAllWith", &[("keys", keys)]);
    let (before, rest) = text.split_once("<kbd>").unwrap_or((&text, ""));
    let (key, after) = rest.split_once("</kbd>").unwrap_or((rest, ""));
    let cap = div().px(u(6.0)).py(px(1.0)).rounded(u(4.0)).border_1().border_b_2().border_color(hand::rim(0.35)).text_color(c("hi")).font_family(mono()).font_weight(FontWeight::MEDIUM).text_size(u(12.0)).line_height(relative(1.2)).child(key.to_owned());
    // The key in it reads as one line's own letters turned over.
    let cap = if hand::own() { cap.border_0().px(u(4.0)).bg(c("txt2")).text_color(c("bg")).font_weight(FontWeight::BOLD) } else { cap };
    note.flex().items_center().gap(u(3.5)).child(before.trim().to_owned()).child(cap).child(after.trim().to_owned())
}

/// The Ring card's own small choice of three.
fn choices<T: Copy + PartialEq + 'static>(all: &[(T, &'static str)], now: &T, pick: impl Fn(T, &mut App) + Clone + 'static) -> Div {
    let row = div().flex().w(u(176.0)).h(u(30.0)).p(px(2.0)).rounded(u(7.0)).border_1().border_color(line()).bg(c("panel").opacity(0.9));
    // A monospaced face is wider: as wide as the words there.
    let row = if hand::own() { row.w_auto().min_w(u(176.0)).p_0().border_0().bg(transparent_black()) } else { row };
    row.children(all.iter().enumerate().map(|(i, (value, name))| {
        let (value, on, pick) = (*value, value == now, pick.clone());
        div()
            .id(("ring", i))
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .px(u(4.0))
            .rounded(u(5.0))
            .cursor(shape::pointer())
            .font_family(sans())
            .font_weight(FontWeight::MEDIUM)
            .text_size(u(12.48))
            .line_height(relative(1.0))
            .whitespace_nowrap()
            .tab_index(0)
            .role(Role::RadioButton)
            .aria_label(t(name))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .map(|d| if on { d.bg(hand::pick(0.18)).text_color(c("accent")) } else { d.text_color(c("dim")).hover(|s| s.text_color(if hand::own() { hand::on() } else { c("hi") })) })
            .when(hand::own(), |d| kit::own::segment(d, on, i == 0).text_size(u(12.0)).px(u(6.0)))
            .focus_visible(|s| s.shadow(kit::ring_in("accent", 1.0)))
            .on_click(move |_, _, cx| pick(value, cx))
            .child(t(name))
    }))
}
