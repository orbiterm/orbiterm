//! The form of the picked tile: length, reason, what the person will read, and the button that gives it.
use super::*;

pub(super) fn kind_box(k: Kind, tint: Hsla) -> Div {
    let box_ = div().flex().flex_none().items_center().justify_center().size(rem(2.0)).rounded(rem(0.375));
    box_.when(!hand::own(), |d| d.bg(k.tint(0.14)).shadow(vec![ring(k.tint(0.32))])).child(icon(k.icon(), 1.28, tint))
}

/// One line of the form: what it is about, and the control.
fn line_of(tiny: bool, label: String, control: impl IntoElement) -> Div {
    div()
        .flex()
        .map(|d| if tiny { d.flex_col().items_start().gap(rem(0.25)) } else { d.gap(rem(0.75)) })
        .child(div().flex_none().w(rem(6.75)).text_color(txt2()).font_weight(FontWeight::SEMIBOLD).line_height(rem(if tiny { 1.125 } else { 1.875 })).child(label))
        .child(control)
}

impl Console {
    pub(super) fn form_view(&mut self, f: Form, focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let (narrow, tiny) = (self.tier > 0, self.tier > 1);
        let name = self.name.clone();
        let needs = f.act != Kind::Shield;
        let reason = self.reason_text(cx);
        let ok = !needs || !reason.trim().is_empty();
        let running = self.curb(f.act).is_some();
        let kind_text = text(&format!("admin.menu.{}", f.act.id()));
        let fields = self.choices(f, tiny, cx).children(needs.then(|| self.reason_field(focused, ok, &reason, cx)));
        let side = div().flex_1().flex().flex_col().gap(rem(0.75)).min_w_0().child(self.preview(f, reason.trim())).child(self.end(f, ok, cx));

        let what = format!("{}{}", tp(&format!("admin.what.{}", f.act.id()), &[("name", &name)]), if running { format!(" {}", text("admin.replaces")) } else { String::new() });
        let strong = (0..kind_text.len(), HighlightStyle { color: Some(cream(1.0)), font_weight: Some(FontWeight(650.0)), ..Default::default() });
        div()
            .id("form")
            .mt(rem(0.75))
            .flex()
            .flex_col()
            .gap(rem(0.875))
            .px(rem(1.0))
            .pt(rem(0.875))
            .pb(rem(1.0))
            .rounded(rem(0.625))
            .bg(hand::well(0.36))
            .shadow(vec![ring(f.act.lit(hand::either(0.38, 0.7)))])
            .role(Role::Form)
            .aria_label(kind_text.clone())
            .child(div().text_color(txt2()).child(StyledText::new(format!("{kind_text}  {what}")).with_highlights([strong])))
            .map(|d| {
                if narrow {
                    return d.child(fields).child(side);
                }
                // Two columns, 1.12 to 1.
                let mut fields = fields.flex_1();
                fields.style().flex_grow = Some(1.12);
                d.child(div().flex().gap(rem(1.5)).child(fields).child(side))
            })
            .into_any_element()
    }

    /// The length, and between two rockets for slow mode.
    fn choices(&self, f: Form, tiny: bool, cx: &mut Context<Self>) -> Div {
        let durs: Vec<(Dur, SharedString)> = Dur::ALL.iter().map(|d| (*d, SharedString::from(words::dur_name(*d)))).collect();
        let this = cx.weak_entity();
        let t2 = this.clone();
        let row = |label: String, control: Stateful<Div>| line_of(tiny, label, control).when(!tiny, |d| d.items_center());
        let mut fields = div().flex().flex_col().gap(rem(0.75)).min_w_0().child(row(
            text("admin.duration"),
            choice("dur", text("admin.duration").into(), &f.dur, durs, heavy(f), &self.durs, move |d, _, cx| {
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
        fields
    }

    /// Why: words to pick, the field, and what it is for.
    fn reason_field(&self, focused: bool, ok: bool, reason: &str, cx: &mut Context<Self>) -> Div {
        let tiny = self.tier > 1;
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
                .shadow(vec![ring(line())])
                .text_color(txt2())
                .font_weight(FontWeight::MEDIUM)
                .text_size(fs(12.0))
                .line_height(relative(1.0))
                .cursor(shape::pointer())
                .role(Role::Button)
                .aria_label(label.clone())
                .when(hand::own(), |d| d.shadow(Vec::new()).font_weight(FontWeight::NORMAL).as_key())
                .hover(|s| if hand::own() { s.as_key_over() } else { s.shadow(vec![ring(cream(0.4))]).text_color(cream(1.0)) })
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
            .when(hand::own(), |d| d.border_1().border_color(if focused { hand::on() } else { line() }).as_field())
            .children(hand::prompt(false))
            .shadow(if hand::own() { Vec::new() } else if focused { vec![BoxShadow { spread_radius: rem_px(0.1875), ..light(orange().opacity(0.16), 0.0) }, ring(orange())] } else { vec![ring(line())] })
            .text_color(cream(1.0))
            .child(div().flex_1().min_w_0().child(Input::new(&self.reason)))
            .child(div().absolute().right(rem(0.5)).text_color(txt3()).font_family(sysmono()).font_weight(FontWeight::MEDIUM).text_size(fs(11.0)).line_height(relative(1.0)).child(format!("{}/{REASON_MAX}", reason.chars().count())));
        let hint = div().text_size(fs(12.0)).line_height(fs(16.0)).text_color(if ok { txt3() } else { amber() }).child(tp(if ok { "admin.reason.hint" } else { "admin.reason.need" }, &[("name", &self.name)]));
        let all = div().flex().flex_col().gap(rem(0.375)).flex_1().min_w_0().child(chip_row).child(input).child(hint);
        line_of(tiny, text("admin.reason"), all).when(!tiny, |d| d.items_start())
    }

    /// What the person will read.
    fn preview(&self, f: Form, reason: &str) -> Div {
        let dur_short = words::dur_short(f.dur.minutes());
        let n = f.cool.to_string();
        let title = tp(&format!("admin.notice.title.{}", f.act.id()), &[("dur", &dur_short)]);
        const MARK: &str = "\u{1}";
        let body_t = tp(&format!("admin.notice.{}", f.act.id()), &[("dur", &dur_short), ("n", &n), ("reason", MARK)]);
        let why = if reason.is_empty() { text("admin.notice.noReason") } else { reason.to_owned() };
        let (body_text, mark) = match body_t.find(MARK) {
            Some(at) => (body_t.replacen(MARK, &why, 1), Some(at..at + why.len())),
            None => (body_t, None),
        };
        let mark_color = if reason.is_empty() { amber() } else { cream(1.0) };
        let marks = mark.map(|r| vec![(r, HighlightStyle { color: Some(mark_color), ..Default::default() })]).unwrap_or_default();
        div()
            .child(div().mb(rem(0.375)).text_color(txt2()).font_weight(FontWeight::SEMIBOLD).child(tp("admin.preview", &[("name", &self.name)])))
            .child(
                div()
                    .relative()
                    .flex()
                    .gap(rem(0.625))
                    .pl(rem(0.625))
                    .pr(rem(0.75))
                    .pt(rem(0.625))
                    .pb(rem(0.6875))
                    .rounded(rem(0.5))
                    .bg(cream(0.05))
                    .shadow(vec![BoxShadow { offset: point(cpx(2.0), px(0.0)), inset: true, ..light(f.act.lit(0.75), 0.0) }, ring(hair())])
                    .when(hand::own(), |d| d.bg(transparent_black()).shadow(vec![ring(hair())]))
                    .child(div().flex().flex_none().items_center().justify_center().size(rem(1.75)).rounded_full().when(!hand::own(), |d| d.bg(orange().opacity(0.14))).child(icon(BELL, 1.28, orange())))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_color(cream(1.0)).font_weight(FontWeight(650.0)).child(title))
                            .child(div().mt(rem(0.0625)).text_color(txt2()).text_size(fs(12.0)).line_height(fs(17.0)).child(StyledText::new(body_text).with_highlights(marks))),
                    ),
            )
    }

    /// The buttons under it.
    fn end(&self, f: Form, ok: bool, cx: &mut Context<Self>) -> Div {
        let cancel = small_button("form-cancel", text("admin.cancel"), false).on_click(cx.listener(|this, _, window, cx| {
            if let Some(f) = this.form.take() {
                this.back(f.act, window, cx);
            }
            cx.notify();
        }));
        let label = tp(&format!("admin.go.{}", f.act.id()), &[("dur", &words::dur_name(f.dur))]);
        let go = self.give_button(f, ok, label, cx);
        let asking = ok && heavy(f) && f.kb;
        let hint = (ok && heavy(f) && !asking).then(|| div().w_full().text_right().text_color(txt3()).text_size(fs(12.0)).line_height(fs(16.0)).child(text("admin.hold.hint")));
        div().flex().flex_wrap().items_center().justify_end().gap(rem(0.5)).mt_auto().when_some(hint, |d, h| d.child(h)).when(!asking, |d| d.child(cancel)).child(go)
    }
}
