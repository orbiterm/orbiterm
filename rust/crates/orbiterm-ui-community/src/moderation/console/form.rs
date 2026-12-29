//! The form of the picked tile: length, reason, what the person will read, and the button that gives it.
use super::*;

pub(super) fn kind_box(k: Kind) -> Div {
    div().flex().flex_none().items_center().justify_center().size(rem(2.0)).rounded(rem(0.375)).bg(k.tint(0.14)).border_1().border_color(k.tint(0.32)).child(icon(k.icon(), 1.28, k.lit(1.0)))
}

impl Console {
    pub(super) fn form_view(&mut self, f: Form, cx: &mut Context<Self>) -> AnyElement {
        let (narrow, tiny) = (self.tier > 0, self.tier > 1);
        let name = self.name.clone();
        let needs = f.act != Kind::Shield;
        let reason = self.reason_text(cx);
        let trimmed = reason.trim().to_owned();
        let ok = !needs || !trimmed.is_empty();
        let hv = heavy(f);
        let running = self.curb(f.act).is_some();
        let kind_text = text(&format!("admin.menu.{}", f.act.id()));
        let dur_text = words::dur_name(f.dur);
        let label = tp(&format!("admin.go.{}", f.act.id()), &[("dur", &dur_text)]);
        let hold_label = tp("admin.hold", &[("what", &label)]);
        let min = f.dur.minutes();
        let dur_short = words::dur_short(min);
        let n = f.cool.to_string();
        let title = tp(&format!("admin.notice.title.{}", f.act.id()), &[("dur", &dur_short)]);
        const MARK: &str = "\u{1}";
        let body_t = tp(&format!("admin.notice.{}", f.act.id()), &[("dur", &dur_short), ("n", &n), ("reason", MARK)]);
        let why = if trimmed.is_empty() { text("admin.notice.noReason") } else { trimmed.clone() };
        let (body_text, mark) = match body_t.find(MARK) {
            Some(at) => (body_t.replacen(MARK, &why, 1), Some(at..at + why.len())),
            None => (body_t, None),
        };
        let mark_color = if trimmed.is_empty() { amber() } else { cream(1.0) };
        let marks = mark.map(|r| vec![(r, HighlightStyle { color: Some(mark_color), ..Default::default() })]).unwrap_or_default();

        // The length, and between two rockets for slow mode.
        let durs: Vec<(Dur, SharedString)> = Dur::ALL.iter().map(|d| (*d, SharedString::from(words::dur_name(*d)))).collect();
        let this = cx.weak_entity();
        let t2 = this.clone();
        let row = |label: String, control: Stateful<Div>| div().flex().map(|d| if tiny { d.flex_col().gap(rem(0.25)) } else { d.items_center().gap(rem(0.75)) }).child(div().flex_none().w(rem(6.75)).text_color(txt2()).font_weight(FontWeight::SEMIBOLD).line_height(rem(1.875)).child(label)).child(control);
        let mut fields = div().flex().flex_col().gap(rem(0.75)).min_w_0().child(row(
            text("admin.duration"),
            choice("dur", text("admin.duration").into(), &f.dur, durs, hv, &self.durs, move |d, _, cx| {
                let d = *d;
                let _ = this.update(cx, |t, cx| {
                    if let Some(f) = t.form.as_mut() {
                        f.dur = d;
                        f.kb = false;
                    }
                    t.touch(cx);
                    cx.notify();
                });
            }),
        ));
        if f.act == Kind::Slow {
            let cools: Vec<(u32, SharedString)> = COOLS.iter().map(|n| (*n, SharedString::from(tp("admin.cool.n", &[("n", &n.to_string())])))).collect();
            fields = fields.child(row(
                text("admin.cooldown"),
                choice("cool", text("admin.cooldown").into(), &f.cool, cools, false, &self.cools, move |n, _, cx| {
                    let n = *n;
                    let _ = t2.update(cx, |t, cx| {
                        if let Some(f) = t.form.as_mut() {
                            f.cool = n;
                            f.kb = false;
                        }
                        t.touch(cx);
                        cx.notify();
                    });
                }),
            ));
        }
        if needs {
            let chips = [("spam", "admin.reason.spam"), ("harass", "admin.reason.harass"), ("cheat", "admin.reason.cheat")];
            let chip_row = div().id("chips").flex().flex_wrap().gap(rem(0.375)).role(Role::Group).aria_label(text("admin.reason.chips")).children(chips.into_iter().enumerate().map(|(i, (_, key))| {
                let label = text(key);
                let l2 = label.clone();
                div()
                    .id(("chip", i))
                    .flex()
                    .items_center()
                    .h(rem(1.5))
                    .px(rem(0.625))
                    .rounded_full()
                    .bg(cream(0.06))
                    .border_1()
                    .border_color(line())
                    .text_color(txt2())
                    .text_size(fs(12.0))
                    .cursor_pointer()
                    .aria_label(label.clone())
                    .hover(|s| s.border_color(cream(0.4)).text_color(cream(1.0)))
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.touch(cx);
                        let v = l2.clone();
                        this.reason.update(cx, |s, cx| {
                            s.set_value(v, window, cx);
                            s.focus(window, cx);
                        });
                        cx.notify();
                    }))
            }));
            let input = div()
                .relative()
                .flex()
                .items_center()
                .h(rem(2.125))
                .pl(rem(0.625))
                .pr(rem(3.25))
                .rounded(rem(0.375))
                .bg(black().opacity(0.45))
                .border_1()
                .border_color(line())
                .text_color(cream(1.0))
                .child(div().flex_1().min_w_0().child(Input::new(&self.reason)))
                .child(div().absolute().right(rem(0.5)).text_color(txt3()).font_family(orbiterm_ui::mono()).text_size(fs(11.0)).child(format!("{}/{REASON_MAX}", reason.chars().count())));
            let hint = div().text_size(fs(12.0)).text_color(if ok { txt3() } else { amber() }).child(tp(if ok { "admin.reason.hint" } else { "admin.reason.need" }, &[("name", &name)]));
            fields = fields.child(
                div()
                    .flex()
                    .map(|d| if tiny { d.flex_col().gap(rem(0.25)) } else { d.items_start().gap(rem(0.75)) })
                    .child(div().flex_none().w(rem(6.75)).text_color(txt2()).font_weight(FontWeight::SEMIBOLD).line_height(rem(1.875)).child(text("admin.reason")))
                    .child(div().flex().flex_col().gap(rem(0.375)).flex_1().min_w_0().child(chip_row).child(input).child(hint)),
            );
        }

        // What the person will read, and the buttons.
        let preview = div()
            .child(div().mb(rem(0.375)).text_color(txt2()).font_weight(FontWeight::SEMIBOLD).child(tp("admin.preview", &[("name", &name)])))
            .child(
                div()
                    .relative()
                    .flex()
                    .gap(rem(0.625))
                    .px(rem(0.625))
                    .py(rem(0.625))
                    .rounded(rem(0.5))
                    .bg(cream(0.05))
                    .border_1()
                    .border_color(hair())
                    .child(div().absolute().left_0().top_0().bottom_0().w(px(2.0)).bg(f.act.lit(0.75)))
                    .child(div().flex().flex_none().items_center().justify_center().size(rem(1.75)).rounded_full().bg(orange().opacity(0.14)).child(icon(BELL, 1.0, orange())))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).child(title))
                            .child(div().mt(px(1.0)).text_color(txt2()).text_size(fs(12.0)).child(StyledText::new(body_text).with_highlights(marks))),
                    ),
            );

        let cancel = small_button("form-cancel", text("admin.cancel"), false).on_click(cx.listener(|this, _, window, cx| {
            if let Some(f) = this.form.take() {
                this.back(f.act, window, cx);
            }
            cx.notify();
        }));
        let asking = ok && hv && f.kb;
        let go_base = || div().relative().flex().flex_none().items_center().justify_center().h(rem(2.25)).px(rem(1.125)).overflow_hidden().rounded_full().font_weight(FontWeight::BOLD).text_size(fs(13.0)).whitespace_nowrap().cursor_pointer();
        let go: AnyElement = if !ok {
            let text_ = if hv { hold_label.clone() } else { label.clone() };
            go_base()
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
                .into_any_element()
        } else if hv {
            if f.kb {
                let yes = go_base()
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
            } else {
                let p = self.progress;
                go_base()
                    .id("hold")
                    .track_focus(&self.go)
                    .min_w(rem(17.0))
                    .bg(redc(0.16))
                    .border_1()
                    .border_color(redc(0.7))
                    .text_color(if p > 0.0 { white() } else { rgb(0xffd0d0).into() })
                    .hover(|s| s.bg(redc(0.26)))
                    .aria_label(hold_label.clone())
                    .child(div().absolute().left_0().top_0().bottom_0().w(relative(p)).bg(rgb(0xc8322d)))
                    .child(div().relative().child(hold_label.clone()))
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
        } else {
            let ok_look = f.act == Kind::Shield;
            go_base()
                .id("go")
                .track_focus(&self.go)
                .map(|d| if ok_look { d.bg(orange()).text_color(ink()).hover(|s| s.bg(rgb(0xffad4d))) } else { d.bg(redc(0.16)).border_1().border_color(redc(0.7)).text_color(rgb(0xffd0d0)).hover(|s| s.bg(redc(0.26)).text_color(white())) })
                .aria_label(label.clone())
                .child(label.clone())
                .on_click(cx.listener(|this, _, window, cx| this.commit(window, cx)))
                .into_any_element()
        };
        let hint = (ok && hv && !asking).then(|| div().w_full().text_right().text_color(txt3()).text_size(fs(12.0)).child(text("admin.hold.hint")));
        let end = div().flex().flex_wrap().items_center().justify_end().gap(rem(0.5)).mt_auto().when_some(hint, |d, h| d.child(h)).when(!asking, |d| d.child(cancel)).child(go);
        let side = div().flex().flex_col().gap(rem(0.75)).min_w_0().child(preview).child(end);

        div()
            .id("form")
            .mt(rem(0.75))
            .flex()
            .gap_x(rem(1.5))
            .gap_y(rem(0.875))
            .when(narrow, |d| d.flex_col())
            .px(rem(1.0))
            .pt(rem(0.875))
            .pb(rem(1.0))
            .rounded(rem(0.625))
            .bg(black().opacity(0.36))
            .border_1()
            .border_color(f.act.lit(0.38))
            .role(Role::Form)
            .aria_label(kind_text.clone())
            .flex_wrap()
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_baseline()
                    .gap(rem(0.5))
                    .text_color(txt2())
                    .child(div().flex_none().text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).child(kind_text))
                    .child(format!("{}{}", tp(&format!("admin.what.{}", f.act.id()), &[("name", &name)]), if running { format!(" {}", text("admin.replaces")) } else { String::new() })),
            )
            .child(div().flex_1().min_w(rem(18.0)).map(|mut d| { d.style().flex_grow = Some(1.12); d }).child(fields))
            .child(div().flex_1().min_w(rem(18.0)).child(side))
            .into_any_element()
    }
}
