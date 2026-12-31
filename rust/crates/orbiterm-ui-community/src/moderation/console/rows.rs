//! The rows of the console: what is in effect now and the record.
use super::*;

fn curb_sub() -> Div {
    div().mt(rem(0.125)).text_color(txt3()).text_size(fs(12.0)).line_height(fs(16.0)).line_clamp(2).text_ellipsis()
}

/// The row with how much of the time is left along its foot.
fn time_left(row: Div, kind: Kind, share: f32) -> Div {
    match hand::bar(share, kind.lit(1.0), hand::RAIL) {
        Some(own) => row.child(div().absolute().left_0().right_0().bottom(cpx(4.0)).h(cpx(6.0)).child(own)),
        None => row.child(filling(8.0, Some(2.0), 1.0, kind.tint(0.14))).child(filling(8.0, Some(2.0), share, kind.lit(0.7))),
    }
}

impl Console {
    /// Their own admin shield: it can't be lifted from here.
    pub(super) fn their_shield(&self, sub: String) -> Div {
        let said = div().min_w_0().child(self.curb_title().child(text("admin.shield.theirs"))).child(curb_sub().child(sub));
        time_left(self.curb_frame(Kind::Shield).child(said), Kind::Shield, 0.5)
    }

    fn curb_frame(&self, kind: Kind) -> Div {
        let row = div().relative().flex().items_start().gap(rem(0.75)).px(rem(0.625)).pt(rem(0.5625)).pb(rem(0.6875)).rounded(rem(0.5));
        if hand::own() {
            return row.px_0().pb(rem(1.0)).child(kind_box(kind, kind.lit(1.0)));
        }
        row.bg(raise()).shadow(vec![ring(hair())]).child(kind_box(kind, kind.lit(1.0)))
    }

    fn curb_title(&self) -> Div {
        div().flex().flex_wrap().items_baseline().gap_x(rem(0.5)).text_color(cream(1.0)).font_weight(FontWeight(650.0))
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
        let quoted = reason.as_ref().map(|r| (0..r.len(), HighlightStyle { color: Some(txt2()), ..Default::default() }));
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
        let row = self
            .curb_frame(k)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        self.curb_title()
                            .child(what.clone())
                            .when_some(cool, |d, n| d.child(div().text_color(txt2()).font_weight(FontWeight::MEDIUM).child(tp("admin.every", &[("n", &n.to_string())]))))
                            .child(div().id(("until", k as usize)).ml_auto().whitespace_nowrap().font_weight(FontWeight::SEMIBOLD).font_features(shape::tabular()).tooltip(tip(until)).child(left)),
                    )
                    .child(curb_sub().child(StyledText::new(sub.join(" · ")).with_highlights(quoted)))
                    .when(tiny, |d| d.child(div().flex().mt(rem(0.375)).child(lift(cx)))),
            )
            .when(!tiny, |d| d.child(div().flex_none().self_center().child(lift(cx))));
        let row = time_left(row, k, pct);
        if !fresh {
            return row.into_any_element();
        }
        row.with_animation(("curb-new", k as usize), Animation::new(Duration::from_millis(1200)).with_easing(ease::ease_out), move |d, t| d.bg(mix(k.tint(0.26), raise(), t))).into_any_element()
    }

    pub(super) fn log_item(&self, i: usize, l: &Value) -> Stateful<Div> {
        let (line_text, mark) = words::log_line(l);
        let at = l.get("at").and_then(words::ms_of);
        let note = l.get("note").and_then(Value::as_str).filter(|n| !n.is_empty()).map(|n| format!("“{n}”"));
        let fresh = self.fresh == Fresh::Log && l.get("fresh").and_then(Value::as_bool) == Some(true);
        let marks = mark.map(|r| vec![(r, HighlightStyle { color: Some(cream(1.0)), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() })]).unwrap_or_default();
        let said = div().flex_1().min_w_0().text_color(txt2()).child(StyledText::new(line_text).with_highlights(marks));
        let said = said.when_some(note, |d, n| d.child(orbiterm_ui::one_line(n).text_color(txt3()).text_size(fs(12.0)).line_height(fs(16.0))));
        div()
            .id(("log", i))
            .flex()
            .gap(rem(0.75))
            .py(rem(0.4375))
            .when(i > 0, |d| if hand::own() { d.relative().children(hand::parting()) } else { d.border_t_1().border_color(hair()) })
            .child(div().id("at").flex_none().min_w(rem(4.75)).text_color(txt3()).font_family(sysmono()).font_weight(FontWeight::MEDIUM).text_size(fs(12.0)).whitespace_nowrap().when_some(at, |d, at| d.tooltip(tip(words::full(at))).child(words::log_time(at))))
            .child(if fresh {
                let new = Animation::new(Duration::from_millis(1600)).with_easing(ease::ease_out);
                said.with_animation(("log-new", i), new, |d, k| d.text_color(mix(orange(), txt2(), k))).into_any_element()
            } else {
                said.into_any_element()
            })
    }
}
