//! Round the list and the terminals: the brand's row, the user's own corner, the foot with its buttons, and the column the
//! terminals are in (`mods/t3-chrome`).

use super::pops::Pop;
use super::T3;
use crate::host::{self, Ask, Part};
use crate::look::{self, On, Size, Words, ic, ink, thin, u};
use crate::lucide;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_ui::shape::pointer;

/// The key of the first tab, the app's dashboard: this layout's Home.

/// A bar the window is moved by.
pub(crate) fn drag(bar: Div) -> Div {
    bar.window_control_area(WindowControlArea::Drag).on_mouse_down(MouseButton::Left, |ev, window, _| if ev.click_count == 2 { window.titlebar_double_click() } else { window.start_window_move() })
}

/// Room for the window's own buttons at the left, where the system draws them there.
pub(crate) fn lights(window: &Window) -> f32 {
    if cfg!(target_os = "macos") && !window.is_fullscreen() { 78.0 } else { 8.0 }
}

impl T3 {
    pub(crate) fn side_toggle(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let name = t(if self.side { "t3.side.hide" } else { "t3.side.show" });
        look::icon_button("t3-side", lucide::PANEL_LEFT, name, Size::Sm, On::Chrome).on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_click(cx.listener(|this, _, _, cx| this.toggle_side(cx)))
    }

    /// The row over the list: the button that hides it, and the app's mark and name, which lead Home.
    pub(crate) fn brand(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let logo = orbiterm_ui::pictures::logo().map(|p| img(p).h(u(16.0)).w(u(16.0 * 404.0 / 320.0)).flex_none().object_fit(ObjectFit::Contain));
        let home = div()
            .id("t3-brand")
            .flex()
            .flex_none()
            .items_center()
            .h(u(28.0))
            .px(u(6.0))
            .gap(u(6.0))
            .rounded(u(6.0))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink("muted"))
            .cursor(pointer())
            .role(Role::Button)
            .aria_label(t("t3.home"))
            .tooltip(look::tip(t("t3.home")))
            .hover(|s| s.bg(look::lights(On::Chrome).0).text_color(ink("foreground")))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| this.go_home(window, cx)))
            .children(logo)
            .child("Orbiterm");
        drag(div().flex().flex_none().items_center().h(u(40.0)).pl(u(lights(window))).pr(u(8.0)).gap(u(8.0))).child(self.side_toggle(cx)).child(home)
    }

    /// Ours, over the foot: the user's picture, name and level, which open the account's menu, and the bell.
    pub(crate) fn ours(&self, cx: &mut Context<Self>) -> Div {
        let Some(host) = host::host(cx) else { return div() };
        let Some(bell) = host.places(cx).into_iter().find(|p| p.part == Part::Notifications) else { return div() };
        let (key, unread) = (bell.key, bell.badge);
        let bell = div()
            .relative()
            .flex_none()
            .child(look::icon_button("t3-bell", orbiterm_ui::icons::BELL, t("git.ab.notifications"), Size::Default, On::Chrome).on_click(move |_, window, cx| host::ask(Ask::Place(key), window, cx)))
            .children((unread > 0).then(|| {
                div().absolute().top(u(2.0)).right(u(2.0)).flex().items_center().justify_center().h(u(14.0)).min_w(u(14.0)).px(u(3.0)).rounded_full().bg(ink("accent")).text_color(ink("accent_foreground")).font_weight(FontWeight::BOLD).words(10.0, 14.0).child(unread.min(99).to_string())
            }));
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(u(48.0))
            .px(u(8.0))
            .gap(u(8.0))
            .border_t_1()
            .border_color(ink("border"))
            .child(div().flex().flex_1().min_w_0().items_center().overflow_hidden().children(host.account(cx)))
            .child(bell)
    }

    /// The foot: settings, clean up, the app's other screens, what was just done with its way back, and an update that waits.
    pub(crate) fn footer(&self, cx: &mut Context<Self>) -> Div {
        let note = self.note.as_ref().map(|(said, _, _)| {
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .justify_end()
                .gap(u(6.0))
                .words(11.0, 14.0)
                .text_color(ink("dim"))
                .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(said.clone()))
                .child(look::button("t3-undo", Size::Micro, On::Chrome).text_color(ink("foreground")).child(t("layout.undo")).on_click(cx.listener(|this, _, _, cx| this.undo(cx))))
        });
        let update = host::host(cx).and_then(|h| h.update(cx));
        div().flex().flex_none().px(u(8.0)).pt(u(4.0)).h(u(44.0)).child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .h(u(32.0))
                .gap(u(8.0))
                .child(look::icon_button("t3-settings", lucide::SETTINGS, t("settings.title"), Size::Default, On::Chrome).on_click(|_, window, cx| host::ask(Ask::Settings, window, cx)))
                .child(look::icon_button("t3-cleanup", lucide::TRASH_2, t("t3.cleanup"), Size::Default, On::Chrome).on_click(|_, window, cx| host::ask(Ask::CleanUp, window, cx)))
                .child(look::icon_button("t3-places", lucide::PLACES, t("t3.places"), Size::Default, On::Chrome).on_click(cx.listener(|this, _, window, cx| {
                    // Over the foot, its corner on the row's.
                    this.pop = Some(Pop::Places(point(u(8.0), window.viewport_size().height - u(44.0))));
                    cx.notify();
                })))
                .child(note.unwrap_or_else(|| div().flex_1()))
                .children(update),
        )
    }

    /// The column of the terminals: the row of what is open over them, then the tab in front.
    pub(crate) fn work(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let front = self.front_tab(cx);
        let home = front.as_ref().is_none_or(|t| t.home);
        let page = front.as_ref().is_some_and(|t| t.page.is_some());
        let host = host::host(cx);
        let stage = host.as_ref().and_then(|h| h.stage(cx));
        let body = if home && !self.map {
            // The page behind Home isn't drawn: the keys it has would go nowhere.
            if self.pop.is_none() && host.is_some_and(|h| h.holds_keys(window, cx)) {
                window.focus(&self.focus, cx);
            }
            self.home(cx).into_any_element()
        } else if page {
            div().size_full().rounded(u(8.0)).overflow_hidden().bg(orbiterm_ui::c("bg")).children(stage).into_any_element()
        } else {
            div().size_full().children(stage).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(ink("chrome"))
            .child(self.tabs_row(front.as_ref(), window, cx))
            .child(div().flex_1().min_h_0().px(u(8.0)).pb(u(8.0)).child(body))
    }

    /// A page's or a terminal's tab as a chip of the row.
    pub(crate) fn chip(&self, index: usize, title: String, front: bool, fixed: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let fg = ink("foreground");
        let close = (!fixed).then(|| {
            div()
                .id("close")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(u(16.0))
                .rounded(u(4.0))
                .hover(move |s| s.bg(thin(fg, 0x1f)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    host::ask(Ask::CloseTab(index), window, cx)
                })
                .child(ic(lucide::X, 12.0, ink("dim")))
        });
        div()
            .id(("t3-tab", index))
            .flex()
            .flex_none()
            .items_center()
            .h(u(24.0))
            .max_w(u(240.0))
            .pl(u(8.0))
            .pr(u(if fixed { 8.0 } else { 4.0 }))
            .gap(u(6.0))
            .rounded(u(6.0))
            .words(12.0, 16.0)
            .cursor(pointer())
            .role(Role::Tab)
            .aria_label(title.clone())
            .text_color(ink(if front { "foreground" } else { "muted" }))
            .when(front, |d| d.bg(thin(fg, 0x12)))
            .when(!front, |d| d.hover(move |s| s.bg(thin(fg, 0x0a)).text_color(fg)))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(move |this, _, window, cx| {
                this.map = false;
                host::ask(Ask::SelectTab(index), window, cx);
                cx.notify();
            }))
            .child(div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(title))
            .children(close)
    }
}
