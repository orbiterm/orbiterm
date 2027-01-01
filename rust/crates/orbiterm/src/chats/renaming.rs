//! A chat renamed in place, in its row or on its card.

use super::*;

pub(super) struct Renaming {
    pub id: String,
    /// The field is on the live chat's card, not in its row.
    pub card: bool,
    input: Entity<InputState>,
    _watch: Subscription,
}

impl ChatsView {
    pub(super) fn start_rename(&mut self, id: String, card: bool, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |state, cx| {
            // Set the way a typed change does (a default value is not in the field's own text until it is drawn: an Enter before
            // that read an empty name and cleared the one the chat had).
            state.set_value(title.clone(), window, cx);
            state.focus(window, cx);
            state.select_all(window, cx);
        });
        // Streamer mode fills the field with a made-up title: left as it is, it is not a name.
        let made_up = orbiterm_model::streamer::on().then(|| title.trim().to_owned());
        // Enter keeps what the field held before the key: an Enter that is also fed to the text handler as a character
        // (a newline, dropped by a one-line field) would first empty a selected field, so the last typed state is tracked here.
        let typed = Rc::new(RefCell::new(title));
        // Enter keeps the name (as main, also an unchanged one); Esc or a click elsewhere leaves it.
        let watch = cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                *typed.borrow_mut() = input.read(cx).value().to_string();
            } else if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur)
                && let Some(Renaming { id, .. }) = this.rename.take()
            {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    let name = typed.borrow().trim().to_owned();
                    if made_up.as_ref() != Some(&name) {
                        this.hub.update(cx, |hub, cx| hub.rename(&id, &name, cx));
                    }
                }
                this.rebuild(cx);
            }
        });
        self.rename = Some(Renaming { id, card, input, _watch: watch });
        self.rebuild(cx);
    }

    /// The chat keeps the name it had.
    fn leave_name(&mut self, cx: &mut Context<Self>) {
        self.rename = None;
        self.rebuild(cx);
    }

    /// `.sl-ren`: the field of the chat being renamed; `card`: the one over a card's title.
    pub(super) fn rename_field(&self, id: &str, card: bool, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let renamed = self.rename.as_ref().filter(|r| r.id == id && r.card == card)?;
        let field = div()
            .id("rename")
            .aria_label(t("chats.rename.aria"))
            .px(em(0.4))
            .py(em(0.1))
            .border_1()
            .border_color(c("accent"))
            .rounded(em(0.3))
            .text_color(c("hi"))
            .cursor_text()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // A click on what takes no focus leaves it too.
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                window.blur(cx);
                this.leave_name(cx);
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                if ev.keystroke.key == "escape" {
                    cx.stop_propagation();
                    this.leave_name(cx);
                }
            }))
            .child(Input::new(&renamed.input));
        Some(if card { field.absolute().left(em(0.9)).right(em(0.7)).top(em(2.3)).bg(c("panel")) } else { field.flex_1().min_w_0().bg(ca("accent", 0.08)) })
    }
}
