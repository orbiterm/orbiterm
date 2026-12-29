//! The button that gives it: a plain one, one to hold down for what weighs more, and the question the keyboard gets instead.
use super::*;

fn round() -> Div {
    div().relative().flex().flex_none().items_center().justify_center().h(rem(2.25)).px(rem(1.125)).overflow_hidden().rounded_full().font_weight(FontWeight::BOLD).text_size(fs(13.0)).whitespace_nowrap().cursor_pointer()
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
                .when(hv, |d| d.min_w(rem(17.0)))
                .bg(cream(0.05))
                .border_1()
                .border_color(line())
                .text_color(txt3())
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
        let ok_look = f.act == Kind::Shield;
        round()
            .id("go")
            .track_focus(&self.go)
            .map(|d| if ok_look { d.bg(orange()).text_color(ink()).hover(|s| s.bg(rgb(0xffad4d))) } else { d.bg(redc(0.16)).border_1().border_color(redc(0.7)).text_color(rgb(0xffd0d0)).hover(|s| s.bg(redc(0.26)).text_color(white())) })
            .aria_label(label.clone())
            .child(label)
            .on_click(cx.listener(|this, _, window, cx| this.commit(window, cx)))
            .into_any_element()
    }

    /// The question before a heavy one that wasn't held with the pointer.
    fn sure(&self, cx: &mut Context<Self>) -> AnyElement {
        let yes = round()
            .id("kb-yes")
            .bg(redc(0.16))
            .border_1()
            .border_color(redc(0.7))
            .text_color(rgb(0xffd0d0))
            .hover(|s| s.bg(redc(0.26)).text_color(white()))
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
        round()
            .id("hold")
            .track_focus(&self.go)
            .min_w(rem(17.0))
            .bg(redc(0.16))
            .border_1()
            .border_color(redc(0.7))
            .text_color(if p > 0.0 { white() } else { rgb(0xffd0d0).into() })
            .hover(|s| s.bg(redc(0.26)))
            .aria_label(label.clone())
            .child(div().absolute().left_0().top_0().bottom_0().w(relative(p)).bg(rgb(0xc8322d)))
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
