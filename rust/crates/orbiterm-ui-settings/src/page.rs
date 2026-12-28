//! The Settings page: the list of categories at the left, the one shown at the right.

use crate::{appearance, chats, claude, general, icons as mine, keys, kit, privacy};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::{c, ca, em, icon, icons, one_line};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

const KEY: &str = "settings.pane";

/// Whether a shortcut is being recorded: the app's own keys must let everything through meanwhile.
pub(crate) static RECORDING: AtomicBool = AtomicBool::new(false);

struct Open(WeakEntity<SettingsPage>);
impl Global for Open {}

/// A category in the list.
struct Pane {
    key: SharedString,
    title: SharedString,
    icon: &'static str,
}

pub struct SettingsPage {
    pub(crate) focus: FocusHandle,
    pub(crate) pane: SharedString,
    scroll: ScrollHandle,
    /// Views of other crates' panes and parts, made when first shown.
    ext: HashMap<SharedString, AnyView>,
    pub(crate) folds: std::collections::HashSet<&'static str>,
    pub(crate) look: appearance::State,
    pub(crate) saver: chats::State,
    pub(crate) acct: claude::State,
    pub(crate) keys: keys::State,
    pub(crate) general: general::State,
    pub(crate) privacy: privacy::State,
    _subs: Vec<Subscription>,
}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let first = if crate::extras(cx).0.iter().any(|p| p.key == "account") { "account" } else { "appearance" };
        let pane = prefs::string(KEY).unwrap_or_else(|| first.to_owned());
        let bus = crate::bus(cx);
        let subs = vec![cx.subscribe(&bus, |this, _, what: &crate::Changed, cx| {
            this.changed(what, cx);
        })];
        let mut page = SettingsPage {
            focus: cx.focus_handle(),
            pane: pane.into(),
            scroll: ScrollHandle::new(),
            ext: HashMap::new(),
            folds: Default::default(),
            look: appearance::State::new(window, cx),
            saver: chats::State::default(),
            acct: claude::State::new(window, cx),
            keys: keys::State::new(window, cx),
            general: general::State::new(window, cx),
            privacy: privacy::State::default(),
            _subs: subs,
        };
        if !page.panes(cx).iter().any(|p| p.key == page.pane) {
            page.pane = first.into();
        }
        page.load(cx);
        page
    }

    /// What a pane reads from outside, read again (in the background where it takes a while).
    fn load(&mut self, cx: &mut Context<Self>) {
        match self.pane.as_ref() {
            "chats" => self.read_savers(cx),
            "claude" => self.read_accounts(cx),
            _ => {}
        }
    }

    fn changed(&mut self, what: &crate::Changed, cx: &mut Context<Self>) {
        if matches!(what, crate::Changed::Language) {
            self.look.language_changed(cx);
            self.general.language_changed(cx);
        }
        cx.notify();
    }

    /// Shows a category.
    pub fn show_pane(&mut self, key: &str, cx: &mut Context<Self>) {
        self.show(key, cx);
    }

    pub(crate) fn show(&mut self, key: &str, cx: &mut Context<Self>) {
        if self.pane == key {
            return;
        }
        self.pane = key.to_owned().into();
        prefs::set(KEY, key);
        self.keys.cancel();
        self.scroll.set_offset(point(px(0.0), px(0.0)));
        self.load(cx);
        cx.notify();
    }

    fn panes(&self, cx: &App) -> Vec<Pane> {
        let (extra, _) = crate::extras(cx);
        let mut out: Vec<Pane> = Vec::new();
        let ext = |key: &str| extra.iter().find(|p| p.key == key);
        if let Some(a) = ext("account") {
            out.push(Pane { key: a.key.clone(), title: t(&a.title_key).into(), icon: a.icon });
        }
        for (key, icon) in [("appearance", icons::PALETTE), ("chats", mine::CHAT), ("claude", mine::SPARK), ("shortcuts", mine::KEYBOARD), ("privacy", mine::SHIELD), ("general", icons::GEAR)] {
            out.push(Pane { key: key.into(), title: t(&format!("settings.pane.{key}")).into(), icon });
        }
        for p in extra.iter().filter(|p| p.key != "account") {
            out.push(Pane { key: p.key.clone(), title: t(&p.title_key).into(), icon: p.icon });
        }
        out
    }

    /// What a fold's header calls: opens or closes it and draws again.
    pub(crate) fn fold_toggle(&self, key: &'static str, cx: &mut Context<Self>) -> impl Fn(bool, &mut Window, &mut App) + 'static {
        let this = cx.weak_entity();
        move |open, _, cx| {
            let _ = this.update(cx, |p, cx| {
                if open { p.folds.insert(key) } else { p.folds.remove(key) };
                cx.notify();
            });
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let panes = self.panes(cx);
        let at = panes.iter().position(|p| p.key == self.pane).unwrap_or(0) as isize;
        let next = (at + by).rem_euclid(panes.len() as isize) as usize;
        self.show(&panes[next].key.clone(), cx);
    }

    /// The pane's groups, ours and the ones other crates put in, in their order.
    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts: Vec<(i32, AnyElement)> = match self.pane.as_ref() {
            "appearance" => self.appearance(window, cx),
            "chats" => self.chats(window, cx),
            "claude" => self.claude(window, cx),
            "shortcuts" => self.shortcuts(window, cx),
            "privacy" => self.privacy(window, cx),
            "general" => self.general(window, cx),
            _ => Vec::new(),
        };
        let (_, extra_parts) = crate::extras(cx);
        for (i, p) in extra_parts.iter().enumerate().filter(|(_, p)| p.pane == self.pane) {
            let key: SharedString = format!("part:{}:{i}", p.pane).into();
            let view = self.ext.entry(key).or_insert_with(|| (p.make)(window, cx)).clone();
            parts.push((p.order, view.into_any_element()));
        }
        parts.sort_by_key(|(o, _)| *o);
        parts.into_iter().map(|(_, e)| e).collect()
    }

    fn nav(&mut self, narrow: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let panes = self.panes(cx);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(if narrow { em(4.4) } else { em(14.7) })
            .h_full()
            .py(em(1.0))
            .gap(em(0.2))
            .border_r_1()
            .border_color(ca("accent", 0.13))
            .children(panes.into_iter().map(|p| {
                let on = p.key == self.pane;
                let key = p.key.clone();
                div()
                    .id(SharedString::from(format!("pane-{}", p.key)))
                    .relative()
                    .flex()
                    .items_center()
                    .gap(em(0.8))
                    .h(em(2.7))
                    .px(em(1.2))
                    .cursor_pointer()
                    .text_color(if on { c("hi") } else { c("txt2") })
                    .when(on, |d| d.bg(ca("accent", 0.17)).child(div().absolute().left_0().top_0().bottom_0().w(px(3.0)).bg(c("accent"))))
                    .when(!on, |d| d.hover(|s| s.bg(ca("accent", 0.08)).text_color(c("hi"))))
                    .aria_label(p.title.clone())
                    .when(narrow, |d| d.justify_center().tooltip(orbiterm_ui::tip(p.title.clone())))
                    .child(icon(p.icon, 1.15, if on { c("accent") } else { c("txt3") }))
                    .when(!narrow, |d| d.child(one_line(p.title.clone()).flex_1().font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })))
                    .on_click(cx.listener(move |this, _, _, cx| this.show(&key, cx)))
            }))
    }
}

impl Page for SettingsPage {
    fn title(&self, _: &App) -> SharedString {
        t("settings.title").into()
    }

    fn icon(&self) -> &'static str {
        icons::GEAR
    }
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = f32::from(window.viewport_size().width) < 44.0 * 16.0 + 140.0;
        let body = self.body(window, cx);
        let current = self.panes(cx).into_iter().find(|p| p.key == self.pane);
        let ext = self.ext.get(&self.pane).cloned();
        let ext = ext.or_else(|| {
            let (panes, _) = crate::extras(cx);
            let p = panes.into_iter().find(|p| p.key == self.pane)?;
            let view = (p.make)(window, cx);
            self.ext.insert(self.pane.clone(), view.clone());
            Some(view)
        });
        let (outer, inner) = orbiterm_ui::controls::column("settings-body", &self.scroll, 56.0);
        let title = current.map(|p| p.title).unwrap_or_default();
        let content = match ext {
            Some(view) if !is_builtin(&self.pane) => inner.pt(em(1.4)).child(view),
            _ => inner.pt(em(1.4)).child(kit::title(title, self.lead())).children(body),
        };
        div()
            .id("settings")
            .key_context("Settings")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .bg(c("bg"))
            .text_color(c("txt"))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key_down(ev, window, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(|this, ev: &MouseDownEvent, window, cx| this.mouse_down(ev, window, cx)))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if this.keys.is_recording() || ev.keystroke.modifiers.modified() {
                    return;
                }
                match ev.keystroke.key.as_str() {
                    "down" if this.keys.search_empty(cx) => this.step(1, cx),
                    "up" if this.keys.search_empty(cx) => this.step(-1, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(self.nav(narrow, cx))
            .child(div().flex_1().min_w_0().h_full().child(outer.child(content)))
    }
}

fn is_builtin(key: &str) -> bool {
    matches!(key, "appearance" | "chats" | "claude" | "shortcuts" | "privacy" | "general")
}

impl SettingsPage {
    /// The sentence under a pane's name.
    fn lead(&self) -> String {
        match self.pane.as_ref() {
            "shortcuts" => t("settings.keys.lead"),
            "privacy" => t("settings.privacy.lead"),
            "claude" => self.claude_lead(),
            _ => String::new(),
        }
    }
}

/// Opens Settings, on a category if asked to.
pub fn open(pane: Option<&str>, window: &mut Window, cx: &mut App) {
    pages::show("settings", window, cx, |window, cx| {
        let page = cx.new(|cx| SettingsPage::new(window, cx));
        cx.set_global(Open(page.downgrade()));
        page
    });
    if let Some(pane) = pane
        && let Some(page) = cx.try_global::<Open>().and_then(|o| o.0.upgrade())
    {
        let pane = pane.to_owned();
        page.update(cx, |p, cx| p.show(&pane, cx));
    }
}
