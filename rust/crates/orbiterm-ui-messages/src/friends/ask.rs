//! The friends page's own small boxes (`.mn-ask`): remove a friend, give one a nickname.

use crate::data;
use crate::store::{Messages, Place};
use crate::u;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEditorStyle, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_ui::{c, ca, layer, mono};

/// The API keeps this many letters of a nickname.
const NICK_MAX: usize = orbiterm_cloud::social::NICKNAME_MAX;

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Plain,
    Go,
    Danger,
}

/// `.mn-btn`, with `.go` (green) or `.danger` (red).
fn mn_btn(id: &'static str, label: String, tone: Tone) -> Stateful<Div> {
    let (edge, ink) = match tone {
        Tone::Plain => (ca("accent", 0.35), c("txt")),
        Tone::Go => (ca("green", 0.6), c("green")),
        Tone::Danger => (c("red"), c("red")),
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .min_w(u(28.0))
        .h(u(26.0))
        .px(u(7.0))
        .rounded(u(4.0))
        .border_1()
        .border_color(edge)
        .text_color(ink)
        .cursor_pointer()
        .hover(move |s| match tone {
            Tone::Plain => s.border_color(c("accent")).text_color(c("hi")).shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.35)).blur_radius(px(10.0))]),
            Tone::Go => s.bg(c("green")).text_color(c("ink")),
            Tone::Danger => s.bg(c("red")).text_color(c("ink")).shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("red", 0.45)).blur_radius(px(12.0))]),
        })
        .aria_label(label.clone())
        .child(label)
}

/// The box itself: `edge` is its border colour, `glow` the colour of the light around it.
fn shell(width: f32, edge: Hsla, glow: Hsla) -> Div {
    div()
        .flex()
        .flex_col()
        .w(u(width))
        .max_w_full()
        .pt(u(16.0))
        .px(u(18.0))
        .pb(u(14.0))
        .rounded(u(8.0))
        .border_1()
        .border_color(edge)
        .bg(ca("surface", 0.8))
        .font_family(mono())
        .text_size(u(10.0))
        .text_color(c("txt"))
        .shadow(vec![BoxShadow::new(px(0.0), px(0.0), glow).blur_radius(px(22.0)), BoxShadow::new(px(0.0), px(18.0), black().opacity(0.65)).blur_radius(px(44.0))])
}

fn head(title: String) -> Div {
    div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(10.8)).line_height(relative(1.35)).child(title)
}

/// A title with a person in it (`<b>name<i>#tag</i></b>` inside the bold title): the name is one more `b`, so it is 1.08 times
/// again as large and as heavy as can be, its tag italic.
fn head_of(key: &str, name: &str, tag: &str) -> Div {
    let line = tp(key, &[("who", "\u{1}")]);
    let (before, after) = line.split_once('\u{1}').unwrap_or((line.as_str(), ""));
    let part = |s: &str| (!s.is_empty()).then(|| div().child(s.to_owned()));
    let who = div().flex().items_baseline().text_size(u(11.664)).font_weight(FontWeight::BLACK).child(name.to_owned()).child(div().italic().child(tag.to_owned()));
    div().flex().flex_wrap().items_baseline().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(10.8)).line_height(relative(1.35)).children(part(before)).child(who).children(part(after))
}

fn text(body: String) -> Div {
    div().mt(u(8.0)).mb(u(14.0)).text_color(c("dim")).text_size(u(10.0)).line_height(relative(1.5)).child(body)
}

struct RemoveBox {
    focus: FocusHandle,
    title: String,
    body: String,
    store: Entity<Messages>,
    id: String,
    place: Place,
}

impl Focusable for RemoveBox {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for RemoveBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        shell(340.0, ca("red", 0.5), ca("red", 0.18))
            .id("mn-remove")
            .role(Role::AlertDialog)
            .aria_label(self.title.clone())
            .track_focus(&self.focus)
            .child(head(self.title.clone()))
            .child(text(self.body.clone()))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(u(8.0))
                    .child(mn_btn("mn-no", t("common.cancel"), Tone::Plain).on_click(|_, window, cx| layer::close_sheet(window, cx)))
                    .child(mn_btn("mn-yes", t("common.remove"), Tone::Danger).on_click(cx.listener(|this, _, window, cx| {
                        let (id, place) = (this.id.clone(), this.place);
                        this.store.update(cx, |m, cx| m.remove(&id, place, cx));
                        layer::close_sheet(window, cx);
                    }))),
            )
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "enter" {
                    layer::close_sheet(window, cx);
                }
            }))
    }
}

/// Asks before a friend goes (cloud.js confirmRemove). Cancel has the focus, as there.
pub fn remove_box(store: &Entity<Messages>, id: &str, place: Place, window: &mut Window, cx: &mut App) {
    let Some(name) = store.read(cx).friend(id).map(|f| f.handle()) else { return };
    let view = cx.new(|cx| RemoveBox { focus: cx.focus_handle(), title: tp("cloud.remove.title", &[("handle", &name)]), body: t("cloud.remove.body"), store: store.clone(), id: id.to_owned(), place });
    open(view, window, cx);
}

/// Over the friends page only and centred in it; when its place isn't known, over the window.
fn open<V: Render + Focusable>(view: Entity<V>, window: &mut Window, cx: &mut App) {
    match cx.try_global::<crate::friends::FriendsArea>().map(|a| a.0) {
        Some(area) => layer::sheet_deep_in(view, (0.6, 3.0), area, window, cx),
        None => layer::sheet_deep(view, (0.6, 3.0), window, cx),
    }
}

struct NickBox {
    store: Entity<Messages>,
    id: String,
    place: Place,
    title: String,
    key: &'static str,
    who: (String, String),
    had: String,
    input: Entity<InputState>,
    _sub: Subscription,
}

impl Focusable for NickBox {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx).clone()
    }
}

impl NickBox {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nick = self.input.read(cx).value().trim().to_owned();
        layer::close_sheet(window, cx);
        if nick == self.had {
            return;
        }
        let (id, place) = (self.id.clone(), self.place);
        self.store.update(cx, |m, cx| m.nickname(&id, &nick, place, cx));
    }
}

impl Render for NickBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let value = self.input.read(cx).value();
        let (n, empty) = (value.chars().count(), value.is_empty());
        let focused = self.input.read(cx).focus_handle(cx).contains_focused(window, cx);
        // `.hk-input::placeholder`: dim2 and regular, where what is typed is bold.
        let field = div()
            .flex()
            .items_center()
            .gap(u(9.0))
            .h(u(44.0))
            .mt(u(4.0))
            .mb(u(14.0))
            .px(u(12.0))
            .border_1()
            .border_color(if focused { c("accent") } else { ca("accent", 0.4) })
            .bg(black().opacity(0.42))
            .when(focused, |d| d.shadow(vec![BoxShadow { color: ca("accent", 0.35), offset: point(px(0.0), px(0.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false }, BoxShadow { color: ca("accent", 0.1), offset: point(px(0.0), px(0.0)), blur_radius: px(14.0), spread_radius: px(0.0), inset: true }]))
            .child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).child("✎"))
            .child(div().flex_1().min_w_0().text_size(u(18.0)).font_weight(if empty { FontWeight::NORMAL } else { FontWeight::BOLD }).text_color(if empty { c("dim2") } else { c("hi") }).child(Input::new(&self.input)))
            .child(div().text_color(c("dim")).text_size(u(9.0)).child(format!("{n}/{NICK_MAX}")));
        shell(420.0, ca("accent", 0.55), ca("accent", 0.18))
            .id("mn-nick")
            .role(Role::Dialog)
            .aria_label(self.title.clone())
            .child(head_of(self.key, &self.who.0, &self.who.1))
            .child(text(t("cloud.nick.body")))
            .child(field)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(u(8.0))
                    .child(mn_btn("mn-close", t("common.cancel"), Tone::Plain).on_click(|_, window, cx| layer::close_sheet(window, cx)))
                    .child(mn_btn("mn-save", t("common.save"), Tone::Go).on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))),
            )
    }
}

/// A nickname for a friend, as on Steam (cloud.js nickBox).
pub fn nick_box(store: &Entity<Messages>, id: &str, place: Place, window: &mut Window, cx: &mut App) {
    let Some((name, who, nick)) = store.read(cx).friend(id).map(|f| (f.handle(), (f.name.to_string(), data::tag4(f.tag)), f.nick.clone())) else { return };
    let key = if nick.is_some() { "cloud.nick.changeFor" } else { "cloud.nick.addFor" };
    let title = tp(key, &[("who", &name)]);
    let (store, id) = (store.clone(), id.to_owned());
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("cloud.nick.placeholder")).default_value(nick.clone().unwrap_or_default()));
        // `.hk-input`: 0.12em between letters (0.06em in the placeholder, regular), a glow in the accent.
        input.update(cx, |s, _| s.set_editor_style(InputEditorStyle { foreground: c("hi"), muted_foreground: c("dim2"), background: black().opacity(0.004), border: black().opacity(0.004), caret: c("accent"), letter_spacing: 0.12, placeholder_spacing: 0.06, placeholder_weight: Some(FontWeight::NORMAL), glow: Some((ca("accent", 0.55), 12.0)), ..InputEditorStyle::default() }));
        let sub = cx.subscribe_in(&input, window, |this: &mut NickBox, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.save(window, cx),
            InputEvent::Change => {
                let v = input.read(cx).value();
                if v.chars().count() > NICK_MAX {
                    let cut: String = v.chars().take(NICK_MAX).collect();
                    input.update(cx, |i, cx| {
                        i.set_value(cut.clone(), window, cx);
                        i.set_selected_range(cut.len()..cut.len(), cx);
                    });
                }
                cx.notify();
            }
            _ => {}
        });
        NickBox { store, id, place, title, key, who, had: nick.unwrap_or_default(), input, _sub: sub }
    });
    open(view.clone(), window, cx);
    view.update(cx, |v, cx| v.input.update(cx, |i, cx| i.select_all(window, cx)));
}
