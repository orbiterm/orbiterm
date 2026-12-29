//! The console's page once it knows the person: how they are now, what runs on them, what was done, and the tiles to act.
use super::*;
use crate::common::arrive;

/// The small capitals over a number or a group of tiles.
fn caps(label: &str) -> Div {
    div().text_color(txt3()).font_family(mono()).font_weight(FontWeight::BOLD).text_size(fs(10.0)).line_height(fs(14.0)).child(shape::spaced(&upper(label), 0.16, fs(10.0)))
}

impl Console {
    pub(super) fn skeleton(&self, narrow: bool) -> AnyElement {
        let strip = div().flex().rounded(rem(0.5)).bg(raise()).border_1().border_color(hair()).children((0..3).map(|i| {
            div().flex_1().flex().flex_col().gap(px(4.0)).px(rem(0.875)).py(rem(0.6)).when(i > 0, |d| d.border_l_1().border_color(hair())).child(skel(rem(3.5).to_pixels(px(16.0)), px(10.0))).child(skel(rem(5.5).to_pixels(px(16.0)), px(18.0)))
        }));
        let left = div().flex().flex_col().gap(rem(1.0)).flex_1().min_w_0().p(rem(1.0)).px(rem(1.25)).child(strip).child(div().child(heading(text("admin.now"))).child(skel(px(200.0), px(14.0))));
        let right = div()
            .flex_1()
            .min_w_0()
            .p(rem(1.0))
            .px(rem(1.25))
            .border_l_1()
            .border_color(hair())
            .child(heading(text("admin.log")))
            .child(div().flex().flex_col().gap(px(8.0)).child(skel(px(240.0), px(14.0))).child(skel(px(190.0), px(14.0))));
        let act = div()
            .p(rem(1.0))
            .px(rem(1.25))
            .border_t_1()
            .border_color(hair())
            .child(heading(text("admin.act")))
            .child(div().flex().gap(rem(1.5)).child(skel(px(232.0), px(52.0))).child(div().flex().gap(rem(0.5)).child(skel(px(232.0), px(52.0))).child(skel(px(232.0), px(52.0)))));
        div().flex().flex_col().child(div().flex().when(narrow, |d| d.flex_col()).child(left).child(right)).child(act).into_any_element()
    }

    pub(super) fn full(&mut self, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let off = offline(cx);
        let view = self.view().cloned().unwrap_or(Value::Null);
        let now = self.running(&view, self.sending(cx) || off, cx);
        let left = div().flex().flex_col().gap(rem(1.0)).min_w_0().px(rem(1.25)).pt(rem(1.0)).pb(rem(1.125)).when(!narrow, |d| d.w(relative(0.6))).child(self.numbers(&view)).child(div().child(heading(text("admin.now"))).child(now));
        let logs = view.get("log").and_then(Value::as_array).cloned().unwrap_or_default();
        let log_el: AnyElement = if logs.is_empty() {
            div().text_color(txt3()).child(text("admin.log.none")).into_any_element()
        } else {
            div()
                .flex()
                .flex_col()
                .children(logs.iter().take(5).enumerate().map(|(i, l)| self.log_item(i, l)))
                .into_any_element()
        };
        let right = div()
            .flex_1()
            .min_w_0()
            .px(rem(1.25))
            .pt(rem(1.0))
            .pb(rem(1.125))
            .map(|d| if narrow { d.border_t_1().border_color(hair()) } else { d.border_l_1().border_color(hair()) })
            .child(heading(text("admin.log")))
            .child(log_el);
        let top = div().flex().when(narrow, |d| d.flex_col()).child(left).child(right);
        let foot = div()
            .flex()
            .items_center()
            .gap(rem(0.5))
            .px(rem(1.25))
            .pt(rem(0.56))
            .pb(rem(0.625))
            .border_t_1()
            .border_color(hair())
            .text_color(txt3())
            .text_size(fs(12.0))
            .when(off, |d| d.child(icon(WARN, 0.95, amber())))
            .child(if off { text("admin.foot.offline") } else { text("admin.foot") });
        div().flex().flex_col().child(top).child(self.act(narrow, off, cx)).child(foot).into_any_element()
    }

    /// Whether the person is there, and the rockets of the last seven days.
    fn numbers(&self, view: &Value) -> Div {
        let tiny = self.tier > 1;
        let rockets = |k: &str| view.pointer(&format!("/rockets7d/{k}")).and_then(Value::as_f64).unwrap_or(0.0) as i64;
        let pres = view.get("presence").and_then(Value::as_str).or_else(|| self.prof.as_ref().and_then(|p| p.get("presence")).and_then(Value::as_str)).unwrap_or("offline").to_owned();
        let pres_label = {
            let key = format!("social.presence.{pres}");
            let found = orbiterm_base::t(&key);
            if found == key { pres.clone() } else { found }
        };
        let dot = match pres.as_str() {
            "online" => rgb(0x4ade80),
            "idle" => rgb(0xffd23f),
            "dnd" => rgb(0xff4d4d),
            _ => rgb(0x7d7468),
        };
        let cell = |first: bool, label: String, value: AnyElement| {
            div().flex_1().min_w_0().flex().flex_col().gap(px(2.0)).px(rem(0.875)).py(rem(0.58)).when(!first, |d| if tiny { d.border_t_1() } else { d.border_l_1() }.border_color(hair())).child(caps(&label)).child(value)
        };
        let number = |n: i64, word: String| div().flex().gap(rem(0.375)).line_height(rem(1.375)).text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).text_size(fs(17.0)).child(n.to_string()).child(orbiterm_ui::one_line(word).mt(px(1.5)).text_color(txt2()).font_weight(FontWeight::MEDIUM).text_size(fs(13.0))).into_any_element();
        let status = div()
            .flex()
            .flex_col()
            .child(div().flex().items_center().gap(rem(0.375)).text_color(cream(1.0)).font_weight(FontWeight::SEMIBOLD).text_size(fs(17.0)).child(div().size(px(8.0)).rounded_full().bg(dot)).child(pres_label))
            .when(pres == "invisible", |d| d.child(div().text_color(txt3()).text_size(fs(12.0)).child(text("admin.invisible.note"))))
            .into_any_element();
        div()
            .flex()
            .when(tiny, |d| d.flex_col())
            .rounded(rem(0.5))
            .bg(raise())
            .border_1()
            .border_color(hair())
            .child(cell(true, text("admin.status"), status))
            .child(cell(false, text("admin.last7"), number(rockets("fired"), text("admin.fired"))))
            .child(cell(false, text("admin.last7"), number(rockets("taken"), text("admin.taken"))))
    }

    /// What runs on the person now. `wait`: nothing can be lifted at the moment.
    fn running(&self, view: &Value, wait: bool, cx: &mut Context<Self>) -> AnyElement {
        let nothing = || div().text_color(txt3()).child(text("admin.noCurbs")).into_any_element();
        if self.other_admin() {
            if view.get("adminShield").and_then(Value::as_bool) != Some(true) {
                return nothing();
            }
            let when = view
                .get("log")
                .and_then(Value::as_array)
                .and_then(|l| l.iter().find(|x| x.get("action").and_then(Value::as_str) == Some("admin_shield") && x.pointer("/detail/on").and_then(Value::as_bool) == Some(true)))
                .and_then(|l| l.get("at"))
                .and_then(words::ms_of)
                .map(words::when_text);
            let sub = match when {
                Some(w) => format!("{} · {w}", text("admin.shield.self")),
                None => text("admin.shield.self"),
            };
            return self.curb_row_plain(Kind::Shield, text("admin.shield.theirs"), sub).into_any_element();
        }
        let active: Vec<Kind> = [Kind::Ban, Kind::Slow, Kind::Shield].into_iter().filter(|k| self.curb(*k).is_some()).collect();
        if active.is_empty() {
            return nothing();
        }
        let rows: Vec<AnyElement> = active.into_iter().map(|k| self.curb_row(k, view, wait, cx)).collect();
        div().flex().flex_col().gap(rem(0.5)).children(rows).into_any_element()
    }

    /// The button for one thing that can be given. `busy`: not now.
    fn tile(&self, kind: Kind, narrow: bool, busy: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let open = self.form.is_some_and(|f| f.act == kind);
        let sub = if self.curb(kind).is_some() { text("admin.has") } else { text(&format!("admin.menu.{}.sub", kind.id())) };
        let title = text(&format!("admin.menu.{}", kind.id()));
        let b = div()
            .id(("tile", kind as usize))
            .track_focus(&self.tiles[kind as usize])
            .flex()
            .items_center()
            .gap(rem(0.625))
            .min_h(rem(3.25))
            .pl(rem(0.625))
            .pr(rem(0.75))
            .py(rem(0.5))
            .rounded(rem(0.625))
            .border_1()
            .aria_label(format!("{title}. {sub}"))
            .map(|d| if open { d.bg(kind.tint(0.12)).border_color(kind.lit(0.7)) } else { d.bg(raise()).border_color(line()) })
            .child(kind_box(kind))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(div().text_color(if kind == Kind::Ban { red_text() } else { cream(1.0) }).font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(orbiterm_ui::one_line(sub).text_color(txt3()).text_size(fs(12.0))),
            );
        let b = if narrow { b.flex_1().min_w(rem(12.0)) } else { b.w(rem(14.5)) };
        if busy {
            b.opacity(0.4).cursor_default()
        } else {
            b.cursor_pointer()
                .hover(|s| s.bg(cream(0.08)).border_color(kind.lit(0.5)))
                .on_click(cx.listener(move |this, _, window, cx| this.open_form(kind, window, cx)))
        }
    }

    /// The tiles, and the form of the picked one.
    fn act(&mut self, narrow: bool, off: bool, cx: &mut Context<Self>) -> Div {
        let other = self.other_admin();
        let busy = self.sending(cx) || other || off;
        let group = |label: String, tiles: Vec<Stateful<Div>>, first: bool| {
            div()
                .flex()
                .flex_col()
                .gap(rem(0.375))
                .min_w_0()
                .map(|d| if first { d } else if narrow { d.pt(rem(0.875)).border_t_1().border_color(line()) } else { d.flex_1().pl(rem(1.5)).border_l_1().border_color(line()) })
                .child(caps(&label))
                .child(div().flex().flex_wrap().gap(rem(0.5)).children(tiles))
        };
        let protect = vec![self.tile(Kind::Shield, narrow, busy, cx)];
        let curb = vec![self.tile(Kind::Slow, narrow, busy, cx), self.tile(Kind::Ban, narrow, busy, cx)];
        let act = div()
            .px(rem(1.25))
            .pt(rem(1.0))
            .pb(rem(1.125))
            .border_t_1()
            .border_color(hair())
            .child(heading(text("admin.act")))
            .child(div().flex().gap(rem(1.5)).when(narrow, |d| d.flex_col().gap(rem(0.875))).when(!narrow, |d| d.items_end()).child(group(text("admin.group.protect"), protect, true)).child(group(text("admin.group.curb"), curb, false)));
        if other {
            act.child(div().mt(rem(0.75)).text_color(txt2()).child(tp("admin.isAdmin", &[("name", &self.name)])))
        } else if let Some(f) = self.form {
            act.child(arrive(("form-in", f.act as usize), 0, div().child(self.form_view(f, cx))))
        } else {
            act
        }
    }
}
