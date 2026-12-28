//! Settings > Shortcuts: every key of the app, searchable; click one to record a new key, with the conflicts told at once.

use crate::page::{RECORDING, SettingsPage};
use crate::{Changed, kit};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_model::shortcuts::{KeyPress, Platform, Recording, Row, Shortcuts};
use orbiterm_ui::controls::{Look, button, segments, switch};
use orbiterm_ui::{ask, c, ca, em, field, icon_button, kbd};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub struct State {
    pub sc: Shortcuts,
    search: Entity<InputState>,
    query: String,
    rec: Option<String>,
    msg: HashMap<String, String>,
    _sub: Subscription,
}

impl State {
    pub fn new(window: &mut Window, cx: &mut Context<SettingsPage>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t("settings.keys.search")));
        let sub = cx.subscribe(&search, |p, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                p.keys.query = input.read(cx).value().to_string();
                cx.notify();
            }
        });
        State { sc: Shortcuts::default(), search, query: String::new(), rec: None, msg: HashMap::new(), _sub: sub }
    }

    pub fn cancel(&mut self) {
        self.rec = None;
        RECORDING.store(false, Ordering::Relaxed);
    }

    pub fn is_recording(&self) -> bool {
        self.rec.is_some()
    }

    pub fn search_empty(&self, _: &App) -> bool {
        self.query.is_empty()
    }
}

/// A combo as its modifiers and its key ("cmd++" is the plus key).
fn parts(combo: &str) -> (Vec<&str>, &str) {
    let mut p: Vec<&str> = combo.split('+').collect();
    if p.len() >= 2 && p.last() == Some(&"") {
        p.pop();
        let n = p.len() - 1;
        p[n] = "+";
    }
    let key = p.pop().unwrap_or("");
    (p, key)
}

/// What a typed word means as a modifier, in this platform's combos.
fn modifier(word: &str, platform: Platform) -> Option<&'static str> {
    let m = match word {
        "cmd" | "command" | "\u{2318}" => "cmd",
        "shift" | "\u{21e7}" => "shift",
        "opt" | "option" | "\u{2325}" => "opt",
        "alt" => "alt",
        "ctrl" | "control" | "\u{2303}" => "ctrl",
        _ => return None,
    };
    Some(match (m, platform) {
        ("opt" | "alt", Platform::Mac) => "opt",
        ("opt" | "alt", Platform::Windows) => "alt",
        (m, _) => m,
    })
}

/// Whether a shortcut matches what was typed: modifier words and glyphs match keys only, a single letter matches the key or the
/// start of a word of the name, anything else the name or the key.
fn matches(row: &Row, query: &str, platform: Platform) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let (mods, key) = parts(&row.combo);
    let title = row.title.to_lowercase();
    q.split(|c: char| c.is_whitespace() || c == '+').filter(|w| !w.is_empty()).all(|w| {
        if let Some(m) = modifier(w, platform) {
            return mods.contains(&m);
        }
        if w.chars().count() == 1 {
            return key == w || title.split(|c: char| !c.is_alphanumeric()).any(|x| x.starts_with(w));
        }
        title.contains(w) || key.contains(w) || row.label.to_lowercase().contains(w)
    })
}

fn press(ev: &KeyDownEvent) -> KeyPress {
    let m = ev.keystroke.modifiers;
    let key = match ev.keystroke.key.as_str() {
        "escape" => "esc",
        "enter" => "return",
        k => k,
    };
    KeyPress { key: key.to_owned(), ctrl: m.control, alt: m.alt, shift: m.shift, meta: m.platform }
}

impl SettingsPage {
    pub(crate) fn key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.keys.rec.clone() else {
            if ev.keystroke.key == "escape" && !self.keys.query.is_empty() && self.pane == "shortcuts" {
                self.keys.query.clear();
                self.keys.msg.clear();
                cx.stop_propagation();
                cx.notify();
            }
            return;
        };
        // Whatever it is, the app's own keys don't get it.
        cx.stop_propagation();
        match self.keys.sc.record(&press(ev)) {
            Recording::Pass => {}
            Recording::Cancel => self.keys.cancel(),
            Recording::Clear => self.set_combo(&id, "", cx),
            Recording::Combo(combo) => self.set_combo(&id, &combo, cx),
        }
        cx.notify();
    }

    pub(crate) fn mouse_down(&mut self, ev: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.keys.rec.clone() else { return };
        if id != "shortcutsWheel" || !cfg!(target_os = "macos") {
            return;
        }
        let m = ev.modifiers;
        let p = KeyPress { key: String::new(), ctrl: m.control, alt: m.alt, shift: m.shift, meta: m.platform };
        if let Some(combo) = Shortcuts::mouse_combo(2, &p) {
            cx.stop_propagation();
            self.set_combo(&id, &combo, cx);
            cx.notify();
        }
    }

    fn set_combo(&mut self, id: &str, combo: &str, cx: &mut Context<Self>) {
        self.keys.cancel();
        match self.keys.sc.set(id, combo) {
            Some(error) => {
                self.keys.msg.insert(id.to_owned(), error);
            }
            None => {
                self.keys.msg.remove(id);
                crate::changed(Changed::Shortcuts, cx);
            }
        }
    }

    fn record(&mut self, id: &str, cx: &mut Context<Self>) {
        self.keys.rec = Some(id.to_owned());
        self.keys.msg.remove(id);
        RECORDING.store(true, Ordering::Relaxed);
        // Ten seconds at most.
        let id = id.to_owned();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(10)).await;
            let _ = this.update(cx, |p, cx| {
                if p.keys.rec.as_deref() == Some(id.as_str()) {
                    p.keys.cancel();
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn reset(&mut self, id: Option<&str>, cx: &mut Context<Self>) {
        self.keys.sc.reset(id);
        match id {
            Some(id) => {
                self.keys.msg.remove(id);
            }
            None => self.keys.msg.clear(),
        }
        crate::changed(Changed::Shortcuts, cx);
    }

    /// The key cap: what it says, or "press keys…" while it records.
    fn key_cap(&self, id: &str, label: &str, changed: bool, cx: &mut Context<Self>) -> Div {
        let recording = self.keys.rec.as_deref() == Some(id);
        let (rec_id, back_id) = (id.to_owned(), id.to_owned());
        let hint = t(if id == "shortcutsWheel" && cfg!(target_os = "macos") { "cloud.keys.clickMouseHint" } else { "cloud.keys.clickHint" });
        let text = if recording {
            t(if id == "shortcutsWheel" && cfg!(target_os = "macos") { "cloud.keys.recordMouse" } else { "cloud.keys.record" })
        } else if label.is_empty() {
            "\u{2014}".to_owned()
        } else {
            label.to_owned()
        };
        let aria = if label.is_empty() { t("cloud.keys.noKeys") } else { label.to_owned() };
        div()
            .flex()
            .items_center()
            .gap(em(0.5))
            .when(changed, |d| {
                d.child(icon_button(SharedString::from(format!("back-{id}")), crate::icons::UNDO, tp("cloud.keys.backAria", &[("title", &aria)])).on_click(cx.listener(move |p, _, _, cx| p.reset(Some(&back_id), cx))))
            })
            .child(
                div()
                    .id(SharedString::from(format!("cap-{id}")))
                    .min_w(em(6.0))
                    .flex()
                    .justify_center()
                    .px(em(0.9))
                    .py(em(0.35))
                    .rounded(em(0.4))
                    .border_1()
                    .cursor_pointer()
                    .when(recording, |d| d.border_color(c("accent")).bg(ca("accent", 0.18)).text_color(c("accent-soft")))
                    .when(!recording, |d| d.border_color(ca("accent", 0.4)).bg(black().opacity(0.25)).text_color(c("hi")).hover(|s| s.border_color(c("accent-soft"))))
                    .aria_label(aria)
                    .tooltip(orbiterm_ui::tip(hint))
                    .on_click(cx.listener(move |p, _, _, cx| p.record(&rec_id, cx)))
                    .child(text),
            )
    }

    pub(crate) fn shortcuts(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Vec<(i32, AnyElement)> {
        let mut out: Vec<(i32, AnyElement)> = Vec::new();
        let platform = self.keys.sc.platform;
        let all = self.keys.sc.list();
        let q = self.keys.query.clone();

        // The search stays at the top.
        out.push((0, div().mb(em(1.2)).child(field(Input::new(&self.keys.search))).into_any_element()));

        // The shortcut wheel.
        let wheel = all.iter().find(|r| r.id == "shortcutsWheel").cloned();
        let mut rows: Vec<AnyElement> = Vec::new();
        let show_wheel = wheel.as_ref().is_some_and(|r| q.is_empty() || matches(r, &q, platform) || t("menu.shortcutsWheel").to_lowercase().contains(&q.to_lowercase()));
        if show_wheel {
            let (seg, help): (AnyElement, String) = if platform == Platform::Mac {
                let n = Shortcuts::ring_fingers();
                let opts: Vec<(i64, SharedString)> = vec![(4, t("cloud.ring.seg.four").into()), (3, t("cloud.ring.seg.three").into()), (0, t("common.off").into())];
                (
                    segments("ring-fingers", &n, &opts, |n, _, cx| {
                        Shortcuts::set_ring_fingers(*n);
                        crate::changed(Changed::Shortcuts, cx);
                    })
                    .into_any_element(),
                    t(&format!("cloud.ring.help.{n}")),
                )
            } else {
                let m = Shortcuts::ring_mouse();
                let opts: Vec<(&'static str, SharedString)> = vec![("ctrl", t("cloud.ring.seg.ctrl").into()), ("plain", t("cloud.ring.seg.middle").into()), ("off", t("common.off").into())];
                let now: &'static str = match m.as_str() {
                    "plain" => "plain",
                    "off" => "off",
                    _ => "ctrl",
                };
                (
                    segments("ring-mouse", &now, &opts, |m, _, cx| {
                        Shortcuts::set_ring_mouse(m);
                        crate::changed(Changed::Shortcuts, cx);
                    })
                    .into_any_element(),
                    t(&format!("cloud.ring.mouse.{now}")),
                )
            };
            rows.push(kit::line(t("menu.shortcutsWheel"), t("cloud.ring.lead"), seg).into_any_element());
            rows.push(kit::note(help).into_any_element());
            if let Some(w) = &wheel {
                let cap = self.key_cap("shortcutsWheel", &w.label, w.changed, cx);
                rows.push(kit::line(t(if platform == Platform::Mac { "cloud.ring.keysOrMouse" } else { "cloud.ring.keys" }), "", cap).into_any_element());
                if let Some(e) = self.keys.msg.get("shortcutsWheel") {
                    rows.push(div().pb(em(0.6)).text_color(c("red")).child(e.clone()).into_any_element());
                }
            }
            out.push((10, kit::group(t("menu.shortcutsWheel"), rows).into_any_element()));
        }

        // The groups, in the order of the list.
        let swap_on = Shortcuts::esc_closes();
        let close_label = all.iter().find(|r| r.id == "closePane").map(|r| r.label.clone()).unwrap_or_default();
        let mut order: Vec<String> = Vec::new();
        for r in all.iter().filter(|r| r.id != "shortcutsWheel") {
            if !order.contains(&r.group) {
                order.push(r.group.clone());
            }
        }
        let mut any = show_wheel;
        for (gi, group) in order.iter().enumerate() {
            let mut rows: Vec<AnyElement> = Vec::new();
            for r in all.iter().filter(|r| r.id != "shortcutsWheel" && &r.group == group && matches(r, &q, platform)) {
                let cap = self.key_cap(&r.id, &r.label, r.changed, cx);
                rows.push(
                    div()
                        .child(kit::line(r.title.clone(), "", cap))
                        .when_some(self.keys.msg.get(&r.id).cloned(), |d, e| d.child(div().pb(em(0.6)).text_color(c("red")).child(e)))
                        .into_any_element(),
                );
                if r.id == "closePane" {
                    let (hint, enabled) = if close_label.is_empty() { (t("cloud.keys.swapNone"), false) } else { (tp("cloud.keys.swapHint", &[("keys", &close_label)]), true) };
                    let sw = switch("esc-closes", swap_on, tp("cloud.keys.swap", &[("cmd", &close_label)]), move |on, window, cx| {
                        let label = Shortcuts::default().label(&Shortcuts::default().combo("closePane"));
                        if on && enabled {
                            ask::ask(
                                tp("cloud.keys.askTitle", &[("cmd", &label)]),
                                format!("{}\n{}", tp("cloud.keys.askBody", &[("cmd", &label)]), tp("cloud.keys.askSend", &[("cmd", &label)])),
                                vec![(t("common.cancel"), ask::Kind::Plain), (t("cloud.keys.askSwap"), ask::Kind::Main)],
                                window,
                                cx,
                                |answer, _, cx| {
                                    if answer == Some(1) {
                                        Shortcuts::set_esc_closes(true);
                                        crate::changed(Changed::Shortcuts, cx);
                                    }
                                },
                            );
                        } else if !on {
                            Shortcuts::set_esc_closes(false);
                            crate::changed(Changed::Shortcuts, cx);
                        }
                    });
                    rows.push(kit::sub(kit::line(tp("cloud.keys.swap", &[("cmd", &close_label)]), hint, if enabled { sw.into_any_element() } else { sw.opacity(0.4).into_any_element() })).into_any_element());
                }
            }
            if !rows.is_empty() {
                any = true;
                out.push((20 + gi as i32, kit::group(group.clone(), rows).into_any_element()));
            }
        }
        if !any {
            out.push((20, kit::note(tp("cloud.keys.noMatch", &[("query", &q)])).into_any_element()));
        }

        // The footer: where to see them all, and the way back.
        let anything = all.iter().any(|r| r.changed);
        let seen = if platform == Platform::Mac { "?".to_owned() } else { "?".to_owned() };
        out.push((
            100,
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(em(1.0))
                .child(div().flex().items_center().gap(em(0.4)).text_color(c("txt3")).child(t("cloud.keys.seeAllWith").split("<kbd>").next().unwrap_or_default().to_owned()).child(kbd(seen)))
                .when(anything, |d| {
                    d.child(button("reset-all", t("cloud.keys.resetAll"), Look::Plain).tooltip(orbiterm_ui::tip(t("cloud.keys.resetAllTip"))).on_click(cx.listener(|p, _, _, cx| p.reset(None, cx))))
                })
                .into_any_element(),
        ));
        out
    }
}
