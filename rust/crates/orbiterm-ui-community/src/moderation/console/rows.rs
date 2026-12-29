//! The rows of the console: what is in effect now and the record.
use super::*;

impl Console {
    pub(super) fn curb_row_plain(&self, kind: Kind, title: String, sub: String) -> Div {
        div()
            .flex()
            .gap(rem(0.75))
            .items_center()
            .px(rem(0.625))
            .py(rem(0.6))
            .rounded(rem(0.5))
            .bg(raise())
            .border_1()
            .border_color(hair())
            .child(kind_box(kind))
            .child(div().min_w_0().child(div().text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).child(title)).child(div().text_color(txt3()).text_size(fs(12.0)).child(sub)))
    }

    pub(super) fn curb_row(&self, k: Kind, view: &Value, locked: bool, cx: &mut Context<Self>) -> AnyElement {
        let c = self.curb(k).cloned().unwrap_or(Value::Null);
        let now = now_ms();
        let ends = c.get("endsAt").and_then(words::ms_of).unwrap_or(now);
        let created = c.get("createdAt").and_then(words::ms_of);
        let total = (ends - created.unwrap_or(now)).max(1.0);
        let pct = ((ends - now) / total).clamp(0.0, 1.0) as f32;
        let by = view
            .get("log")
            .and_then(Value::as_array)
            .and_then(|l| l.iter().find(|x| x.get("action").and_then(Value::as_str) == Some(&format!("attack_{}", k.id())) && x.pointer("/by/name").and_then(Value::as_str).is_some_and(|n| !n.is_empty())))
            .and_then(|l| l.pointer("/by/name").and_then(Value::as_str))
            .map(str::to_owned);
        let reason = c.get("reason").and_then(Value::as_str).filter(|r| !r.is_empty()).map(|r| format!("“{r}”"));
        let sub: Vec<String> = [reason, by.map(|n| tp("admin.gaveBy", &[("name", &n)])), created.map(words::when_text)].into_iter().flatten().collect();
        let cool = c.get("cooldownMin").and_then(Value::as_i64).filter(|n| *n > 0);
        let until = tp("admin.until", &[("when", &words::full(ends))]);
        let left = tp("admin.left", &[("time", &words::left_text(ends - now))]);
        let what = words::kind_name(k);
        let fresh = self.fresh == Fresh::Curb(k);
        let lift = |cx: &mut Context<Self>| {
            let b = small_button(("lift", k as usize), text("admin.lift"), locked).aria_label(tp("admin.lift.aria", &[("what", &what)]));
            if locked { b } else { b.on_click(cx.listener(move |this, _, window, cx| {
                this.touch(cx);
                this.form = None;
                this.send(Job::Lift(k), window, cx);
            })) }
        };
        let tiny = self.tier > 1;
        let row = div()
            .relative()
            .flex()
            .items_start()
            .gap(rem(0.75))
            .px(rem(0.625))
            .pt(rem(0.56))
            .pb(rem(0.69))
            .overflow_hidden()
            .rounded(rem(0.5))
            .border_1()
            .border_color(hair())
            .bg(raise())
            .child(kind_box(k))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_baseline()
                            .gap_x(rem(0.5))
                            .text_color(cream(1.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(what.clone())
                            .when_some(cool, |d, n| d.child(div().text_color(txt2()).font_weight(FontWeight::MEDIUM).child(tp("admin.every", &[("n", &n.to_string())]))))
                            .child(div().id(("until", k as usize)).ml_auto().whitespace_nowrap().tooltip(tip(until)).child(left)),
                    )
                    .child(div().text_color(txt3()).text_size(fs(12.0)).line_clamp(2).child(sub.join(" · ")))
                    .when(tiny, |d| d.child(div().flex().mt(rem(0.375)).child(lift(cx)))),
            )
            .when(!tiny, |d| d.child(div().flex_none().self_center().child(lift(cx))))
            .child(div().absolute().left_0().right_0().bottom_0().h(px(2.0)).bg(k.tint(0.14)).child(div().h_full().w(relative(pct)).bg(k.lit(0.7))));
        if !fresh {
            return row.into_any_element();
        }
        row.with_animation(("curb-new", k as usize), Animation::new(Duration::from_millis(1200)).with_easing(ease_out_quint()), move |d, t| d.bg(k.tint(0.045 + 0.215 * (1.0 - t)))).into_any_element()
    }

    pub(super) fn log_item(&self, i: usize, l: &Value) -> Stateful<Div> {
        let (line_text, mark) = words::log_line(l);
        let at = l.get("at").and_then(words::ms_of);
        let note = l.get("note").and_then(Value::as_str).filter(|n| !n.is_empty()).map(|n| format!("“{n}”"));
        let fresh = self.fresh == Fresh::Log && l.get("fresh").and_then(Value::as_bool) == Some(true);
        let marks = mark.map(|r| vec![(r, HighlightStyle { color: Some(cream(1.0)), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() })]).unwrap_or_default();
        div()
            .id(("log", i))
            .flex()
            .gap(rem(0.75))
            .py(rem(0.44))
            .when(i > 0, |d| d.border_t_1().border_color(hair()))
            .child(div().id("at").flex_none().w(rem(4.75)).text_color(txt3()).font_family(orbiterm_ui::sysmono()).text_size(fs(12.0)).when_some(at, |d, at| d.tooltip(tip(words::full(at))).child(words::log_time(at))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(if fresh { orange() } else { txt2() })
                    .child(StyledText::new(line_text).with_highlights(marks))
                    .when_some(note, |d, n| d.child(orbiterm_ui::one_line(n).text_color(txt3()).text_size(fs(12.0)))),
            )
    }
}
