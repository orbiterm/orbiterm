//! The Themes page, in two tabs: the layouts (`layouts`) and the themes, each one a small picture of the app with the one in use
//! marked. A click puts another on.

use crate::appearance::{MASCOT_CREDIT, mascot_on, mascot_ready, mascot_slot, mischief, mischief_names, set_mascot, set_mischief};
use crate::kit::{segments, u};
use crate::layouts;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::themes::{self, Theme};
use orbiterm_base::{prefs, t, tp};
use orbiterm_ui::line::CssFont;
use orbiterm_ui::motion::{ms, toward};
use orbiterm_ui::pages::{self, Page};
use orbiterm_ui::{c, c_of, ca, hair, layer, mono, panel_numbered, shape, sound};
use std::time::Duration;

/// The tab last looked at, for the next time the page opens.
const TAB: &str = "themes.tab";

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Layouts,
    Themes,
}

pub struct ThemesPage {
    focus: FocusHandle,
    tab: Tab,
    scroll: ScrollHandle,
    /// The card the pointer or the arrows are on.
    lit: Option<usize>,
    _subs: [Subscription; 2],
}

pub fn open(window: &mut Window, cx: &mut App) {
    pages::show("themes", window, cx, |_, cx| cx.new(ThemesPage::new));
}

/// On its themes, whatever tab was last.
pub fn open_themes(window: &mut Window, cx: &mut App) {
    prefs::set(TAB, "themes");
    open(window, cx);
    // One that was open already hears of it.
    crate::redraw(cx);
}

impl ThemesPage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let bus = crate::bus(cx);
        let layout = orbiterm_ui::layout::Layout::global(cx);
        // Viktoria's download moves without a setting changing.
        let subs = [cx.observe(&bus, |p, _, cx| p.look(cx)), cx.observe(&layout, |_, _, cx| cx.notify())];
        ThemesPage { focus: cx.focus_handle(), tab: kept_tab(), scroll: ScrollHandle::new(), lit: None, _subs: subs }
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.turn(kept_tab(), cx);
        cx.notify();
    }

    fn turn(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.tab == tab {
            return;
        }
        (self.tab, self.lit) = (tab, None);
        self.scroll.set_offset(Point::default());
        prefs::set(TAB, if tab == Tab::Layouts { "layouts" } else { "themes" });
        cx.notify();
    }

    /// The pointer came over a card or left it.
    pub(crate) fn point(&mut self, i: usize, over: bool, cx: &mut Context<Self>) {
        let now = if over { Some(i) } else { self.lit.filter(|l| *l != i) };
        if self.lit != now {
            self.lit = now;
            cx.notify();
        }
    }

    /// Puts on what the card shows.
    fn pick(&mut self, i: usize, cx: &mut Context<Self>) {
        match self.tab {
            Tab::Themes => self.keep(i, cx),
            Tab::Layouts => {
                if let Some(id) = layouts::ids(cx).get(i) {
                    layouts::wear(id, cx);
                }
            }
        }
    }

    fn keep(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(theme) = themes::all().get(i) else { return };
        if themes::choose(&theme.spec.id) {
            sound::play("theme-kept");
            crate::changed(crate::Changed::Theme, cx);
        } else {
            layer::toast_error(t("cloud.themes.failed"), cx);
        }
    }

    /// The arrows start at the one in use, then move from card to card.
    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let (ids, now): (Vec<String>, String) = match self.tab {
            Tab::Themes => (themes::all().iter().map(|t| t.spec.id.clone()).collect(), themes::chosen().spec.id.clone()),
            Tab::Layouts => (layouts::ids(cx), orbiterm_ui::layout::Layout::global(cx).read(cx).on().to_owned()),
        };
        let kept = ids.iter().position(|id| *id == now).unwrap_or(0);
        let at = self.lit.map_or(kept, |i| i.saturating_add_signed(by).min(ids.len().saturating_sub(1)));
        self.lit = Some(at);
        self.scroll.scroll_to_item(at);
        cx.notify();
    }

    /// One theme: its picture and its name, the kept one framed in its own accent.
    fn card(&self, i: usize, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (on, lit) = (theme.spec.id == themes::chosen().spec.id, self.lit == Some(i));
        let own = c_of(theme, "accent");
        div()
            .id(("theme", i))
            .flex()
            .flex_col()
            .gap(u(6.0))
            .min_w_0()
            .cursor(shape::pointer())
            .role(Role::Button)
            .aria_label(if on { format!("{} \u{b7} {}", theme.spec.name, t("cloud.themes.active")) } else { theme.spec.name.clone() })
            .on_hover(cx.listener(move |p, over: &bool, _, cx| p.point(i, *over, cx)))
            .on_click(cx.listener(move |p, _, _, cx| p.keep(i, cx)))
            .child(framed(preview(theme), own, on, lit))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(u(6.0))
                    .px(u(2.0))
                    .css_font(mono(), 12.0)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(if on || lit { "hi" } else { "txt" }))
                    .child(theme.spec.name.clone())
                    .when(on, |d| d.child(shape::spaced(&t("cloud.themes.active"), 0.1).mb(u(1.0)).css_font(mono(), 9.0).text_color(c("accent")))),
            )
    }
}

impl Page for ThemesPage {
    fn title(&self, _: &App) -> SharedString {
        t("cloud.view.themes").into()
    }
}

impl Focusable for ThemesPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// A card's picture in its frame: the one in use has a second line around it, in its `own` accent.
pub(crate) fn framed(picture: Div, own: Hsla, on: bool, lit: bool) -> AnyElement {
    let border = if on { own } else if lit { c("accent") } else { white().opacity(0.1) };
    let shot = div()
        .relative()
        .m(px(-1.0))
        .border_1()
        .rounded(u(7.0))
        .border_color(if on { own } else { transparent_black() })
        .when(on, |d| d.shadow(vec![BoxShadow::new(px(0.0), px(0.0), own.opacity(0.45)).blur_radius(px(16.0))]))
        .when(lit && !on, |d| d.shadow(vec![BoxShadow::new(px(0.0), px(0.0), c("accent").opacity(0.45)).blur_radius(px(14.0))]))
        .transition(ms(150))
        .child(picture.border_color(border).transition(ms(150).only(&[Fading::Border])));
    toward("lift", if lit { -1.0 } else { 0.0 }, Duration::from_millis(150), move |y| shot.top(px(y)).into_any_element()).into_any_element()
}

fn kept_tab() -> Tab {
    if prefs::string(TAB).as_deref() == Some("themes") { Tab::Themes } else { Tab::Layouts }
}

/// The little picture of the app in a theme's own colours.
fn preview(theme: &Theme) -> Div {
    let tc = |token: &str| c_of(theme, token);
    let accent = tc("accent");
    let says = |text: &'static str, token: &str| div().text_color(tc(token)).child(text);
    let bold = |text: &'static str, token: &str| says(text, token).font_weight(FontWeight::BOLD);
    let top = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(4.0))
        .h(u(15.0))
        .px(u(5.0))
        .border_1()
        .border_color(accent.opacity(0.35))
        .bg(tc("panel"))
        .text_color(accent)
        .font_weight(FontWeight::BOLD)
        .text_size(u(6.5))
        .child(div().flex_none().size(u(6.0)).rounded(px(1.0)).bg(accent).shadow(vec![BoxShadow::new(px(0.0), px(0.0), accent).blur_radius(px(5.0))]))
        .child(shape::spaced("ORBITERM", 0.12))
        .child(div().flex_1().ml(u(4.0)).h(px(2.0)).bg(linear_gradient(90.0, linear_color_stop(accent.opacity(0.5), 0.0), linear_color_stop(accent.opacity(0.0), 1.0))));
    let side = div()
        .flex()
        .flex_col()
        .flex_none()
        .w(relative(0.28))
        .gap(u(4.0))
        .children(["accent", "cyan", "warn"].map(|k| div().relative().flex_1().border_1().border_l_0().border_color(accent.opacity(0.28)).bg(tc("panel")).child(div().absolute().left_0().top(px(-1.0)).bottom(px(-1.0)).w(u(2.0)).bg(tc(k)))));
    let term = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(u(2.0))
        .px(u(7.0))
        .py(u(6.0))
        .border_1()
        .border_color(accent.opacity(0.28))
        .rounded(u(3.0))
        .overflow_hidden()
        .bg(tc("code-bg"))
        .text_color(tc("code-fg"))
        .text_size(u(9.5))
        .line_height(relative(1.35))
        .whitespace_nowrap()
        .child(div().flex().child(bold("\u{276f}", "a2")).child(" git status"))
        .child(says("  modified: app.js", "a1"))
        .child(says("  new file: themes.json", "a2"))
        .child(div().flex().items_center().child(bold("~/repo ", "a4")).child(bold("main ", "a5")).child(div().w(u(5.0)).h(u(10.0)).mb(u(2.0)).bg(tc("code-cursor"))));
    div()
        .flex()
        .flex_col()
        .gap(u(5.0))
        .h(u(150.0))
        .p(u(5.0))
        .overflow_hidden()
        .rounded(u(6.0))
        .border_1()
        .bg(tc("bg"))
        .font_family(mono())
        .child(top)
        .child(div().flex_1().min_h_0().flex().gap(u(5.0)).child(side).child(term))
        .child(div().flex().flex_none().gap(px(1.0)).h(u(8.0)).children((0..16).map(|i| div().flex_1().h_full().rounded(px(1.0)).bg(tc(&format!("a{i}"))))))
}

/// A row of the companion's, with what it does under its name.
fn named(name: impl Into<SharedString>, hint: String) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(u(2.0))
        .min_w_0()
        .child(div().text_size(u(12.0)).font_weight(FontWeight::SEMIBOLD).child(name.into()))
        .child(div().text_color(c("dim")).text_size(u(11.0)).child(hint))
}

/// Viktoria, over the themes: on or off, and how naughty she is.
fn mascot(cx: &App) -> Div {
    let on = mascot_on() && mascot_ready(cx);
    let switch = || {
        div()
            .id("th-mascot")
            .relative()
            .flex_none()
            .w(u(38.0))
            .h(u(20.0))
            .rounded_full()
            .border_1()
            .border_color(if on { c("accent") } else { ca("accent", 0.5) })
            .bg(ca("accent", if on { 0.28 } else { 0.1 }))
            .transition(ms(180))
            .cursor(shape::pointer())
            .tab_index(0)
            .hover(|s| s.border_color(c("accent")))
            .focus_visible(|s| s.border_color(c("hi")))
            .role(Role::Switch)
            .aria_label(t("settings.mascot.show"))
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .tooltip(orbiterm_ui::tip(t("settings.mascot.show")))
            .on_click(move |_, _, cx| set_mascot(!on, cx))
            .child(toward("knob", if on { 20.0 } else { 2.0 }, Duration::from_millis(180), move |x| {
                div().absolute().top(u(2.0)).left(u(x)).size(u(14.0)).rounded_full().bg(if on { c("accent") } else { c("dim") }).transition(ms(180)).into_any_element()
            }))
            .into_any_element()
    };
    let level = mischief();
    let levels = mischief_names().into_iter().map(|(n, name)| {
        let now = n == level;
        div()
            .id(("mischief", n as usize))
            .flex()
            .items_center()
            .h(u(26.0))
            .px(u(12.0))
            .when(n > 0, |d| d.border_l_1().border_color(ca("accent", 0.25)))
            .when(n == 0, |d| d.rounded_l(u(5.0)))
            .when(n == 3, |d| d.rounded_r(u(5.0)))
            .font_weight(FontWeight::BOLD)
            .text_size(u(11.0))
            .cursor(shape::pointer())
            .tab_index(0)
            .role(Role::RadioButton)
            .aria_label(name.clone())
            .aria_toggled(if now { Toggled::True } else { Toggled::False })
            .map(|d| if now { d.bg(c("accent")).text_color(c("ink")) } else { d.text_color(c("dim")).hover(|s| s.bg(ca("accent", 0.12)).text_color(c("txt"))) })
            .focus_visible(|s| s.underline())
            .on_click(move |_, window, cx| set_mischief(&n, window, cx))
            .child(name)
    });
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(u(10.0))
        .px(u(18.0))
        .py(u(12.0))
        .border_b_1()
        .border_color(hair())
        .child(div().flex().items_center().justify_between().gap(u(16.0)).child(named("Viktoria", t("settings.mascot.hint"))).child(mascot_slot(cx).unwrap_or_else(switch)))
        .when(on, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(u(8.0))
                    .child(named(t("settings.mascot.mischief"), t("settings.mascot.mischiefHint")))
                    .child(div().flex().rounded(u(6.0)).border_1().border_color(ca("accent", 0.5)).children(levels))
                    .child(div().text_color(c("dim")).text_size(u(10.0)).child(MASCOT_CREDIT)),
            )
        })
}

impl Render for ThemesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (meta, cards): (String, Vec<AnyElement>) = match self.tab {
            Tab::Layouts => {
                let ids = layouts::ids(cx);
                (tp("layout.meta", &[("count", &ids.len().to_string())]), ids.into_iter().enumerate().map(|(i, id)| layouts::card(i, id, self.lit == Some(i), cx)).collect())
            }
            Tab::Themes => {
                let all = themes::all();
                let meta = tp("cloud.themes.meta", &[("count", &all.len().to_string())]);
                let meta = if cfg!(windows) { format!("{meta} \u{b7} {}", t("cloud.themes.orbitKeeps")) } else { meta };
                (meta, all.iter().enumerate().map(|(i, theme)| self.card(i, theme, cx).into_any_element()).collect())
            }
        };
        let columns: usize = if self.tab == Tab::Layouts { 3 } else { 4 };
        let page = cx.weak_entity();
        let names = [(Tab::Layouts, t("layout.tab").into()), (Tab::Themes, t("cloud.view.themes").into())];
        let tabs = segments("themes-tabs", Some(&self.tab), &names, true, move |tab, _, cx| _ = page.update(cx, |p, cx| p.turn(*tab, cx)));
        let tabs = div().flex().flex_none().px(u(18.0)).py(u(10.0)).border_b_1().border_color(hair()).child(tabs);
        let grid = div()
            .id("themes-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(u(14.0))
            .py(u(12.0))
            .grid()
            .grid_cols(columns as u16)
            .content_start()
            .gap_x(u(16.0))
            .gap_y(u(20.0))
            .children(cards);
        div()
            .id("themes")
            .key_context("Themes")
            .track_focus(&self.focus)
            .size_full()
            .text_color(c("txt"))
            .on_key_down(cx.listener(move |p, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                match k.key.as_str() {
                    _ if k.modifiers.modified() => return,
                    "left" => p.step(-1, cx),
                    "right" => p.step(1, cx),
                    "up" => p.step(-(columns as isize), cx),
                    "down" => p.step(columns as isize, cx),
                    "enter" if p.focus.is_focused(window) => match p.lit {
                        Some(i) => p.pick(i, cx),
                        None => return,
                    },
                    "backspace" | "delete" if p.tab == Tab::Layouts && p.focus.is_focused(window) => match p.lit.and_then(|i| layouts::ids(cx).get(i).cloned()) {
                        Some(id) => layouts::forget(&id, cx),
                        None => return,
                    },
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(panel_numbered(t("cloud.view.themes"), meta, Some(1)).size_full().child(tabs).when(self.tab == Tab::Themes, |d| d.child(mascot(cx))).child(grid))
    }
}
