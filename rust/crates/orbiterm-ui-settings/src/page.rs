//! The Settings page: the list of categories at the left, the one shown at the right.

use crate::kit::{self, sans, u};
use crate::{FRIENDS_BOARD, appearance, chats, claude, general, icons as mine, keys, notices};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, themes};
use orbiterm_ui::backdrop::{BackdropExt, DIALOG};
use orbiterm_ui::hand;
use orbiterm_ui::motion::ms;
use orbiterm_ui::notice::light;
use orbiterm_ui::online::Online;
use orbiterm_ui::pages::Page;
use orbiterm_ui::pictures::shining;
use orbiterm_ui::pinned::pinned;
use orbiterm_ui::scope::{cpx, zoom};
use orbiterm_ui::{c, ca, icon, layer, one_line, shape};
use std::collections::HashMap;

const KEY: &str = "settings.pane";
/// Under this width (44 times the browser's 16 pixels) the list shows its icons only.
const NARROW: f32 = 704.0;

/// The page and the sheet it is in.
struct Open(WeakEntity<SettingsPage>, EntityId);
impl Global for Open {}

/// A category in the list.
struct Pane {
    key: SharedString,
    title: SharedString,
    icon: &'static str,
}

pub struct SettingsPage {
    /// The page's own ground: a click beside every control leaves the keys here.
    focus: FocusHandle,
    /// The list of categories: one stop for Tab, the arrows move in it.
    list: FocusHandle,
    pub(crate) pane: SharedString,
    scroll: ScrollHandle,
    /// The friends' board comes into view once it is drawn.
    to_board: bool,
    narrow: bool,
    /// Views of other crates' panes and parts, made when first shown.
    ext: HashMap<SharedString, AnyView>,
    pub(crate) folds: std::collections::HashSet<&'static str>,
    pub(crate) look: appearance::State,
    pub(crate) saver: chats::State,
    pub(crate) acct: claude::State,
    pub(crate) keys: keys::State,
    pub(crate) general: general::State,
    _subs: Vec<Subscription>,
}

fn first_pane(cx: &App) -> &'static str {
    if crate::extras(cx).0.iter().any(|p| p.key == "account") { "account" } else { "appearance" }
}

impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let first = first_pane(cx);
        let pane = prefs::string(KEY).unwrap_or_else(|| first.to_owned());
        let bus = crate::bus(cx);
        let mut subs = vec![cx.subscribe(&bus, |this, _, what: &crate::Changed, cx| this.changed(what, cx)), cx.observe(&bus, |_, _, cx| cx.notify())];
        if let Some(online) = Online::global(cx) {
            // The updates and the token counts are the only ones here that follow the server.
            subs.push(cx.observe(&online, |this, _, cx| {
                if matches!(this.pane.as_ref(), "general" | "privacy") {
                    cx.notify();
                }
            }));
        }
        let mut page = SettingsPage {
            focus: cx.focus_handle(),
            list: cx.focus_handle().tab_index(0).tab_stop(true),
            pane: pane.into(),
            scroll: ScrollHandle::new(),
            to_board: false,
            narrow: false,
            ext: HashMap::new(),
            folds: Default::default(),
            look: appearance::State::new(window, cx),
            saver: chats::State::default(),
            acct: claude::State::new(window, cx),
            keys: keys::State::new(window, cx),
            general: general::State::new(window, cx),
            _subs: subs,
        };
        if !page.panes(cx).iter().any(|p| p.key == page.pane) {
            page.pane = first.into();
        }
        page.load(cx);
        page
    }

    /// What a pane reads from outside, read again in the background.
    fn load(&mut self, cx: &mut Context<Self>) {
        match self.pane.as_ref() {
            "appearance" => self.read_look(cx),
            "chats" => self.read_savers(cx),
            "claude" => {
                self.acct.error = None;
                self.read_accounts(cx);
                self.read_connections(cx);
            }
            "general" => notices::notices(cx).update(cx, |n, cx| n.load(false, cx)),
            _ => {}
        }
    }

    fn changed(&mut self, what: &crate::Changed, cx: &mut Context<Self>) {
        match what {
            crate::Changed::Language => {
                self.look.fill(cx);
                self.general.fill(cx);
            }
            crate::Changed::TerminalLook => self.look.fill(cx),
            crate::Changed::Pref("claudeAccounts") => self.read_accounts(cx),
            _ => {}
        }
        cx.notify();
    }

    /// Privacy, at the friends' board: where the attacks are switched on and off.
    pub(crate) fn show_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show("privacy", true, window, cx);
        self.to_board = true;
    }

    fn show(&mut self, key: &str, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.to_board = false;
        if keep {
            prefs::set(KEY, key);
        }
        if self.pane != key {
            // The search field of Shortcuts goes with its pane: the keyboard stays with the page, so Esc still closes it.
            if self.pane == "shortcuts" {
                self.list.focus(window, cx);
            }
            self.pane = key.to_owned().into();
            self.keys.stop();
            self.scroll.set_offset(point(px(0.0), px(0.0)));
            self.load(cx);
            cx.notify();
        }
    }

    /// Where the keys go when Settings is opened: the search of Shortcuts, else the list, on the pane shown.
    fn take_keys(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.pane == "shortcuts" { self.keys.focus_search(window, cx) } else { self.list.focus(window, cx) }
    }

    fn panes(&self, cx: &App) -> Vec<Pane> {
        let (extra, _) = crate::extras(cx);
        let mut out: Vec<Pane> = Vec::new();
        if let Some(a) = extra.iter().find(|p| p.key == "account") {
            out.push(Pane { key: a.key.clone(), title: t("settings.pane.account").into(), icon: a.icon });
        }
        for (key, icon) in [("appearance", mine::APPEARANCE), ("chats", mine::CHATS), ("claude", mine::CLAUDE), ("shortcuts", mine::KEYBOARD), ("privacy", mine::PRIVACY), ("general", mine::GENERAL)] {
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

    /// The arrows, Home and End in the list of categories.
    fn step(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let panes = self.panes(cx);
        let (at, n) = (panes.iter().position(|p| p.key == self.pane).unwrap_or(0), panes.len());
        let to = match key {
            "down" => (at + 1) % n,
            "up" => (at + n - 1) % n,
            "home" => 0,
            "end" => n - 1,
            _ => return false,
        };
        let key = panes[to].key.clone();
        self.show(&key, true, window, cx);
        true
    }

    /// The pane's groups, ours and the ones other crates put in, in their order.
    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut parts: Vec<(i32, AnyElement)> = match self.pane.as_ref() {
            "appearance" => self.appearance(cx),
            "chats" => self.chats(cx),
            "claude" => self.claude(cx),
            "shortcuts" => self.shortcuts(cx),
            "privacy" => self.privacy(cx),
            "general" => self.general(cx),
            _ => Vec::new(),
        };
        let (_, extra_parts) = crate::extras(cx);
        for (i, p) in extra_parts.iter().enumerate().filter(|(_, p)| p.pane == self.pane) {
            let key: SharedString = format!("part:{}:{i}", p.pane).into();
            let view = self.ext.entry(key).or_insert_with(|| (p.make)(window, cx)).clone();
            parts.push((p.order, view.into_any_element()));
        }
        parts.sort_by_key(|(o, _)| *o);
        let board = self.to_board && self.pane == "privacy";
        parts.into_iter().map(|(o, e)| if board && o == FRIENDS_BOARD { div().relative().flex().flex_col().child(e).child(self.scroll_here(cx)).into_any_element() } else { e }).collect()
    }

    /// Laid over a part, it brings the part to the top once its place is known.
    fn scroll_here(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (this, scroll) = (cx.weak_entity(), self.scroll.clone());
        canvas(
            move |part, _, cx| {
                let y = scroll.offset().y - (part.top() - scroll.bounds().top());
                cx.defer(move |cx| {
                    let _ = this.update(cx, |p, cx| {
                        p.to_board = false;
                        p.scroll.set_offset(point(px(0.0), y));
                        cx.notify();
                    });
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .size_full()
    }

    fn nav(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let narrow = self.narrow;
        let ring = window.last_input_was_keyboard() && self.list.is_focused(window);
        let accent = themes::current().rgb("accent").to_u32();
        div()
            .id("settings-list")
            .track_focus(&self.list)
            .role(Role::TabList)
            .aria_label(t("settings.title"))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if !ev.keystroke.modifiers.modified() && this.step(&ev.keystroke.key, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .flex_none()
            .w(u(if narrow { 57.6 } else { 184.0 }))
            .h_full()
            .overflow_y_scroll()
            .px(u(if narrow || hand::characters() { 8.0 } else { 10.0 }))
            .py(u(if hand::own() { 8.0 } else if narrow { 12.0 } else { 16.0 }))
            .gap(u(if hand::characters() { 0.0 } else { hand::either(3.0, 4.0) }))
            .border_r_1()
            .border_color(hand::rim(0.16))
            .bg(hand::well(0.2))
            .children(self.panes(cx).into_iter().map(|p| {
                let on = p.key == self.pane;
                let key = p.key.clone();
                let glyph = if hand::own() {
                    let color = if !on { c("sky") } else if hand::blocks() { c("ink") } else { hand::on() };
                    icon(p.icon, 16.0 / orbiterm_ui::TEXT, color).into_any_element()
                } else if on { shining(p.icon, (16.8, 16.8), accent, 4.0, accent, 0.6, cx).into_any_element() } else { icon(p.icon, 16.8 / orbiterm_ui::TEXT, c("txt2")).into_any_element() };
                div()
                    .id(SharedString::from(format!("pane-{}", p.key)))
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(11.0))
                    .h(u(40.0))
                    .when(!narrow, |d| if hand::characters() { d.pl(u(18.0)).pr(u(8.0)) } else { d.px(u(hand::either(12.0, 10.0))) })
                    .rounded(u(8.0))
                    .cursor(shape::pointer())
                    .line_height(relative(1.2))
                    .font_weight(if on { FontWeight::SEMIBOLD } else { FontWeight::MEDIUM })
                    .text_color(if on { c("hi") } else { c("txt2") })
                    .transition(ms(120).only(&[Fading::Background, Fading::Text]))
                    .map(|d| {
                        if hand::own() {
                            kit::own::part(d, on)
                        } else if on {
                            d.bg(hand::pick(0.17)).child(div().absolute().left_0().top(u(9.0)).bottom(u(9.0)).w(px(3.0)).rounded(px(2.0)).bg(c("accent")).shadow(vec![light(ca("accent", 0.75), 8.0)])).when(ring, |d| d.shadow(kit::ring_in("accent", 2.0)))
                        } else {
                            d.hover(|s| s.bg(hand::touch(0.08)).text_color(c("hi")))
                        }
                    })
                    .role(Role::Tab)
                    .aria_label(p.title.clone())
                    .aria_selected(on)
                    .when(narrow, |d| d.justify_center().tooltip(orbiterm_ui::tip(p.title.clone())))
                    .child(glyph)
                    .when(!narrow, |d| d.child(one_line(p.title).flex_1()))
                    .on_click(cx.listener(move |this, _, window, cx| this.show(&key, true, window, cx)))
            }))
    }

    /// The sentence under a pane's name.
    fn lead(&self) -> String {
        match self.pane.as_ref() {
            "shortcuts" => t("settings.keys.lead"),
            "privacy" => t("settings.privacy.lead"),
            "claude" => t("settings.claude.leadAccts"),
            _ => String::new(),
        }
    }
}

impl Page for SettingsPage {
    fn title(&self, _: &App) -> SharedString {
        t("settings.title").into()
    }
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.list.clone()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let own = is_builtin(&self.pane);
        let title = self.panes(cx).into_iter().find(|p| p.key == self.pane).map(|p| p.title).unwrap_or_default();
        let narrow = self.narrow;
        let wide = || div().w_full().max_w(u(820.0)).px(u(if narrow { 16.0 } else { 26.0 }));
        let head = wide().flex_none().pt(u(if hand::own() { 10.0 } else if narrow { 16.0 } else { 20.0 })).child(kit::title(title, self.lead()));
        let content = wide().pb(u(if narrow { 24.0 } else { 30.0 }));
        let content = if self.pane == "shortcuts" {
            let (body, search) = (self.body(window, cx), self.search(window, cx));
            content.pt(u(16.0)).child(pinned(div().h(u(36.0)), search, body))
        } else if own {
            content.children(self.body(window, cx))
        } else {
            let (panes, _) = crate::extras(cx);
            let view = self.ext.get(&self.pane).cloned().or_else(|| {
                let view = (panes.iter().find(|p| p.key == self.pane)?.make)(window, cx);
                self.ext.insert(self.pane.clone(), view.clone());
                Some(view)
            });
            content.children(view.map(|v| div().mt(u(20.0)).child(v)))
        };
        let this = cx.weak_entity();
        let was = self.narrow;
        div()
            .id("settings")
            .key_context("Settings")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .flex()
            .text_color(c("txt"))
            .font_family(sans())
            .text_size(u(14.0))
            .line_height(relative(1.45))
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key_down(ev, window, cx)))
            .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, _, cx| this.mouse_down(ev, cx)))
            // The page's own width decides whether the list has its names: a panel beside it takes room from it.
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let narrow = f32::from(bounds.size.width) < NARROW / orbiterm_ui::TEXT * f32::from(window.rem_size());
                        if narrow != was {
                            cx.defer(move |cx| {
                                let _ = this.update(cx, |p, cx| {
                                    p.narrow = narrow;
                                    cx.notify();
                                });
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(self.nav(window, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(div().id("settings-body").flex_1().min_h_0().w_full().overflow_y_scroll().scroll_bar(orbiterm_ui::scroll::thin()).track_scroll(&self.scroll).child(head).child(content)),
            )
    }
}

fn is_builtin(key: &str) -> bool {
    matches!(key, "appearance" | "chats" | "claude" | "shortcuts" | "privacy" | "general")
}

/// Opens Settings, on a category if asked to.
pub fn open(pane: Option<&str>, window: &mut Window, cx: &mut App) {
    with(window, cx, |p, window, cx| {
        if let Some(pane) = pane {
            p.show(pane, false, window, cx);
        }
        p.take_keys(window, cx);
    });
}

/// Settings > Claude with the form for one more account open.
pub fn open_add_account(window: &mut Window, cx: &mut App) {
    with(window, cx, |p, window, cx| {
        p.show("claude", false, window, cx);
        p.open_form(window, cx);
    });
}

fn with(window: &mut Window, cx: &mut App, act: impl FnOnce(&mut SettingsPage, &mut Window, &mut Context<SettingsPage>)) {
    let page = now(cx).unwrap_or_else(|| {
        let page = cx.new(|cx| SettingsPage::new(window, cx));
        let sheet = cx.new(|_| Sheet { page: page.clone() });
        cx.set_global(Open(page.downgrade(), sheet.entity_id()));
        layer::sheet_bare(sheet, window, cx);
        page
    });
    page.update(cx, |p, cx| act(p, window, cx));
}

/// The page that is open; one that goes off isn't any more.
fn now(cx: &App) -> Option<Entity<SettingsPage>> {
    let open = cx.try_global::<Open>().filter(|o| layer::is_sheet(o.1, cx))?;
    open.0.upgrade()
}

/// Whether Settings is open.
pub fn is_open(cx: &App) -> bool {
    now(cx).is_some()
}

/// Closes Settings.
pub fn close(window: &mut Window, cx: &mut App) {
    if let Some(sheet) = cx.try_global::<Open>().map(|o| o.1) {
        layer::close_view(sheet, window, cx);
    }
}

/// The window's size, and what stays free around it.
const SIZE: (f32, f32) = (860.0, 760.0);
const FREE: f32 = 24.0;

/// Where the window is.
pub(crate) fn bounds(window: &Window) -> Bounds<Pixels> {
    let (all, css) = (window.viewport_size(), window.rem_size() / orbiterm_ui::TEXT);
    let side = |want: f32, room: Pixels| (css * want).min(room - css * FREE * 2.0);
    Bounds::centered_at(point(all.width / 2.0, all.height / 2.0), size(side(SIZE.0, all.width), side(SIZE.1, all.height)))
}

/// The window Settings is in: a dialog over the app, with its title bar, the page, and a foot saying how to close it.
struct Sheet {
    page: Entity<SettingsPage>,
}

impl Focusable for Sheet {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.page.focus_handle(cx)
    }
}

impl Render for Sheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = kit::sheet_title(t("cloud.settings.title"), true);
        let foot = if hand::own() {
            kit::sheet_foot(t("cloud.settings.escClose"))
        } else {
            div()
            .flex()
            .flex_none()
            .items_center()
            .h(u(44.0))
            .px(u(14.0))
            .border_t_1()
            .border_color(hand::rim(0.3))
            .bg(hand::well(0.3))
            .text_size(u(12.0))
            .text_color(c("dim"))
            .font_family(orbiterm_ui::mono())
            .child(t("cloud.settings.escClose"))
        };
        let panel = kit::glass(div())
            .id("settings-box")
            .font_family(orbiterm_ui::mono())
            .text_size(u(12.0))
            .line_height(relative(1.4))
            .on_click(|_, _, cx| cx.stop_propagation())
            .relative()
            .flex()
            .flex_col()
            .w(u(SIZE.0))
            .max_w_full()
            .h(u(SIZE.1))
            .max_h_full()
            .overflow_hidden()
            .rounded(cpx(12.0))
            .shadow(vec![BoxShadow { offset: point(px(0.0), cpx(30.0)), ..light(black().opacity(0.6), 90.0 * zoom()) }, light(ca("accent", 0.3), 40.0 * zoom())])
            .text_color(c("txt"))
            .child(title)
            .child(div().flex_1().min_h_0().child(self.page.clone()))
            .child(foot)
            .child(kit::sheet_edge())
            .backdrop(DIALOG.0, DIALOG.1, cpx(12.0));
        div()
            .id("settings-sheet")
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(cpx(FREE))
            .bg(black().opacity(0.4))
            .on_click(|_, window, cx| layer::close_sheet(window, cx))
            .on_key_down(|ev, window, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    layer::close_sheet(window, cx);
                }
            })
            .child(layer::screen(panel, cx))
            .backdrop(4.0, 1.0, px(0.0))
    }
}
