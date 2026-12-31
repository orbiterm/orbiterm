//! The button that gives it: a plain one, one to hold down for what weighs more, and the question the keyboard gets instead.
use super::*;

fn round() -> Div {
    let pill = div().relative().flex().flex_none().items_center().justify_center().gap(rem(0.5)).h(rem(2.25)).px(rem(1.125)).rounded_full();
    pill.font_weight(FontWeight::BOLD).text_size(fs(13.0)).line_height(relative(1.0)).whitespace_nowrap().cursor(shape::pointer())
}

/// Curbing is red, and never filled: the red fills only as far as the press has gone.
fn red(b: Stateful<Div>) -> Stateful<Div> {
    if hand::own() {
        return b.text_color(red_text()).as_key().hover(|s| s.bg(redc(0.12)));
    }
    b.bg(redc(0.16)).shadow(vec![ring(redc(0.7))]).text_color(rgb(0xffd0d0)).hover(|s| s.bg(redc(0.26)).text_color(white()))
}

/// Helping is the app's own orange button.
fn helping(b: Stateful<Div>) -> Stateful<Div> {
    if hand::own() {
        return b.as_main_key().hover(|s| s.as_main_key_over());
    }
    let glow = BoxShadow { offset: point(px(0.0), rem_px(0.375)), ..light(Hsla::from(rgb(0xf88008)).opacity(0.3), 18.0) };
    let b = b.bg(down(rgb(0xff9a2a).into(), rgb(0xf88008).into())).shadow(vec![glow, lip(white().opacity(0.4))]).text_color(ink());
    b.hover(|s| s.bg(down(rgb(0xffad4d).into(), rgb(0xff8a14).into())))
}

impl Console {
    /// `label` on it; with nothing written as the reason it is off, and a press goes to the field.
    pub(super) fn give_button(&self, f: Form, ok: bool, label: String, cx: &mut Context<Self>) -> AnyElement {
        let hv = heavy(f);
        let hold_label = tp("admin.hold", &[("what", &label)]);
        if !ok {
            let text_ = if hv { hold_label } else { label };
            return round()
                .id("go")
                .when(hv, |d| self.wide(d))
                .bg(cream(0.05))
                .shadow(vec![ring(line())])
                .text_color(txt3())
                .when(hand::own(), |d| hand::resting(d).shadow(Vec::new()))
                .cursor_not_allowed()
                .aria_label(text_.clone())
                .child(text_)
                .on_click(cx.listener(|this, _, window, cx| this.reason.update(cx, |s, cx| s.focus(window, cx))))
                .into_any_element();
        }
        if hv && f.kb {
            return self.sure(cx);
        }
        if hv {
            return self.hold_button(hold_label, cx);
        }
        round()
            .id("go")
            .track_focus(&self.go)
            .role(Role::Button)
            .when(self.tier > 1, |d| d.flex_1())
            .map(if f.act == Kind::Shield { helping } else { red })
            .aria_label(label.clone())
            .child(label)
            .on_click(cx.listener(|this, _, window, cx| this.commit(window, cx)))
            .into_any_element()
    }

    /// The one to hold is wide, so that its filling is seen to move; a very narrow console it fills.
    fn wide(&self, b: Stateful<Div>) -> Stateful<Div> {
        if self.tier > 1 { b.w_full() } else { b.min_w(rem(17.0)) }
    }

    /// The question before a heavy one that wasn't held with the pointer.
    fn sure(&self, cx: &mut Context<Self>) -> AnyElement {
        let yes = red(round().id("kb-yes"))
            .role(Role::Button)
            .aria_label(text("admin.sure.yes"))
            .child(text("admin.sure.yes"))
            .on_click(cx.listener(|this, _, window, cx| this.commit(window, cx)));
        let no = small_button("kb-no", text("admin.cancel"), false).track_focus(&self.kb_no).on_click(cx.listener(|this, _, window, cx| {
            if let Some(f) = this.form.as_mut() {
                f.kb = false;
            }
            // The question is gone: the keys go to the button it was about.
            window.focus(&this.go, cx);
            cx.notify();
        }));
        div()
            .id("sure")
            .flex()
            .flex_wrap()
            .items_center()
            .justify_end()
            .gap(rem(0.5))
            .role(Role::Group)
            .aria_label(text("admin.sure.aria"))
            .child(div().w_full().text_right().text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).child(text("admin.sure")))
            .child(no)
            .child(yes)
            .into_any_element()
    }

    fn hold_button(&self, label: String, cx: &mut Context<Self>) -> AnyElement {
        let p = self.progress;
        self.wide(red(round().id("hold")))
            .track_focus(&self.go)
            .when(self.hold.is_some(), |d| d.text_color(if hand::own() { orbiterm_ui::c("hi") } else { white() }))
            .role(Role::Button)
            .aria_label(label.clone())
            .child(filling(18.0, None, p, if hand::own() { redc(0.45).into() } else { linear_gradient(90.0, linear_color_stop(rgb(0xb82a26), 0.0), linear_color_stop(rgb(0xd63a30), 1.0)) }))
            .child(div().relative().child(label))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.hold_start(window, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.hold_end(cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.hold_end(cx)))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                // Sliding off the button lets go too.
                if !*hovered {
                    this.hold_end(cx);
                }
            }))
            .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                // Pressed without a pointer (the keyboard, VoiceOver): ask once. A mouse click never gives.
                if ev.is_keyboard() {
                    if let Some(f) = this.form.as_mut() {
                        f.kb = true;
                    }
                    window.focus(&this.kb_no, cx);
                    cx.notify();
                } else if !this.just_held {
                    layer::toast(text("admin.hold.short"), cx);
                }
            }))
            .into_any_element()
    }
}
