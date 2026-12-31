//! The chat's own small boxes over it (messages.js `ask`): remove a friend, give one a nickname.

use crate::store::{Messages, Place};
use crate::{sans, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Escape, Input, InputEditorStyle, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::social::NICKNAME_MAX;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::{c, ca, layer, lit, plain_hint, shape::pointer};

struct Ask {
    store: Entity<Messages>,
    id: String,
    title: String,
    /// The field of a nickname; removing a friend has none.
    nick: Option<(Entity<InputState>, Subscription)>,
    focus: FocusHandle,
}

impl Focusable for Ask {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.nick.as_ref().map_or_else(|| self.focus.clone(), |(input, _)| input.read(cx).focus_handle(cx).clone())
    }
}

/// Asks before a friend goes.
pub(crate) fn remove(store: &Entity<Messages>, id: &str, window: &mut Window, cx: &mut App) {
    let Some(name) = store.read(cx).friend(id).map(|f| f.handle()) else { return };
    let view = cx.new(|cx| Ask { store: store.clone(), id: id.to_owned(), title: tp("messages.remove.title", &[("name", &name)]), nick: None, focus: cx.focus_handle() });
    layer::sheet_bare(view, window, cx);
}

pub(crate) fn nickname(store: &Entity<Messages>, id: &str, window: &mut Window, cx: &mut App) {
    let Some((name, nick)) = store.read(cx).friend(id).map(|f| (f.handle(), f.nick.clone())) else { return };
    let title = tp(if nick.is_some() { "messages.nick.change" } else { "messages.nick.add" }, &[("name", &name)]);
    let (store, id) = (store.clone(), id.to_owned());
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("messages.nick.placeholder")).default_value(nick.unwrap_or_default()));
        input.update(cx, |s, _| s.set_editor_style(orbiterm_ui::hand::typed(InputEditorStyle { foreground: c("hi"), muted_foreground: plain_hint(), ..InputEditorStyle::default() })));
        let sub = cx.subscribe_in(&input, window, |this: &mut Ask, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.yes(window, cx),
            InputEvent::Change => {
                let v = input.read(cx).value();
                if v.chars().count() > NICKNAME_MAX {
                    let cut: String = v.chars().take(NICKNAME_MAX).collect();
                    input.update(cx, |i, cx| {
                        i.set_value(cut.clone(), window, cx);
                        i.set_selected_range(cut.len()..cut.len(), cx);
                    });
                }
            }
            _ => {}
        });
        Ask { store, id, title, nick: Some((input, sub)), focus: cx.focus_handle() }
    });
    layer::sheet_bare(view.clone(), window, cx);
    view.update(cx, |v, cx| {
        if let Some((input, _)) = &v.nick {
            input.update(cx, |i, cx| i.select_all(window, cx));
        }
    });
}

impl Ask {
    fn yes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nick = self.nick.as_ref().map(|(input, _)| input.read(cx).value().trim().to_owned());
        layer::close_sheet(window, cx);
        self.store.update(cx, |m, cx| match nick {
            Some(nick) => m.nickname(&self.id, &nick, Place::Chat, cx),
            None => m.remove(&self.id, Place::Chat, cx),
        });
    }

    /// `.fc-ask-btns button`: framed, or filled with its colour for what it does.
    fn button(id: &'static str, label: String, fill: Option<Hsla>) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .h(u(28.0))
            .px(u(14.0))
            .rounded(u(4.0))
            .border_1()
            .text_size(u(12.5))
            .line_height(relative(1.0))
            .cursor(pointer())
            .map(|d| match fill {
                Some(col) if hand::own() && col == c("accent") => d.text_size(u(12.0)).font_weight(FontWeight::BOLD).text_color(col).as_main_key().hover(|s| s.as_main_key_over()),
                _ if hand::own() => {
                    let red = fill.is_some();
                    d.text_size(u(12.0)).font_weight(FontWeight::BOLD).text_color(fill.unwrap_or(c("txt2"))).as_key().hover(move |s| if red { s.as_key_over().text_color(c("red")) } else { s.as_key_over() })
                }
                Some(col) => d.border_color(col).bg(col).text_color(c("ink")).font_weight(FontWeight::SEMIBOLD).hover(move |s| s.bg(lit(col, 1.1)).border_color(lit(col, 1.1))),
                None => d.border_color(orbiterm_ui::hand::rim(0.4)).text_color(c("txt")).hover(|s| s.border_color(c("accent")).text_color(c("hi"))),
            })
            .aria_label(label.clone())
            .child(label)
    }
}

impl Render for Ask {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let naming = self.nick.is_some();
        let field = self.nick.as_ref().map(|(input, _)| {
            let focused = input.read(cx).focus_handle(cx).is_focused(window);
            div().flex().items_center().h(u(30.0)).mb(u(12.0)).px(u(8.0)).rounded(u(4.0)).border_1().border_color(if focused { c("accent") } else { ca("accent", 0.35) }).bg(ca("deep", 0.7)).text_size(u(13.0)).text_color(c("hi")).when(hand::own(), |d| d.text_size(u(12.0)).border_color(if focused { hand::on() } else { orbiterm_ui::line() }).as_field()).children(hand::prompt(false)).child(div().flex_1().min_w_0().child(Input::new(input)))
        });
        let (text, yes, fill) = if naming { ("messages.nick.text", "messages.save", c("accent")) } else { ("messages.remove.text", "messages.removeBtn", c("red")) };
        let close = |_: &ClickEvent, window: &mut Window, cx: &mut App| layer::close_sheet(window, cx);
        let inside = div()
            .id("ask")
            .role(if naming { Role::Dialog } else { Role::AlertDialog })
            .aria_label(self.title.clone())
            .occlude()
            .w(u(340.0))
            .max_w_full()
            .pt(u(16.0))
            .px(u(18.0))
            .pb(u(14.0))
            .rounded(u(6.0))
            .border_1()
            .border_color(orbiterm_ui::hand::rim(0.35))
            .bg(c("panel"))
            .shadow(vec![BoxShadow::new(px(0.0), px(10.0), ca("deep", 0.85)).blur_radius(px(32.0))])
            .when(hand::own(), |d| d.as_float())
            // A click beside it closes it, one inside doesn't.
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(div().text_size(u(14.0)).line_height(relative(1.35)).font_weight(FontWeight::BOLD).text_color(hand::heading(c("hi"))).when(hand::own(), |d| d.text_size(u(12.0))).child(self.title.clone()))
            .child(div().mt(u(8.0)).mb(u(12.0)).text_size(u(12.5)).line_height(relative(1.45)).text_color(c("txt2")).child(t(text)))
            .children(field)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(u(8.0))
                    .child(Self::button("no", t("messages.cancel"), None).on_click(close))
                    .child(Self::button("yes", t(yes), Some(fill)).on_click(cx.listener(|this, _, window, cx| this.yes(window, cx)))),
            );
        div()
            .id("ask-veil")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(u(20.0))
            .rounded(px(10.0))
            .bg(if hand::own() { ca("bg", 0.72) } else { ca("deep", 0.6) })
            .font_family(sans())
            .on_click(close)
            .capture_action(|_: &Escape, window, cx| {
                cx.stop_propagation();
                layer::close_sheet(window, cx);
            })
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                // Without a field "cancel" has the keys.
                if ev.keystroke.key == "escape" || (matches!(ev.keystroke.key.as_str(), "enter" | "space") && this.nick.is_none()) {
                    cx.stop_propagation();
                    layer::close_sheet(window, cx);
                }
            }))
            .child(inside)
    }
}
