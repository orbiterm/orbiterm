//! The console's page once it knows the person: how they are now, what runs on them, what was done, and the tiles to act.
use super::*;
use orbiterm_ui::person::dot;

/// The small capitals over a number or a group of tiles.
fn caps(label: &str) -> Div {
    if hand::own() {
        return shape::spaced(&upper(label), 0.04).text_color(txt3()).font_family(mono()).text_size(fs(11.0)).line_height(fs(14.0));
    }
    div().text_color(txt3()).font_family(mono()).font_weight(FontWeight::BOLD).text_size(fs(10.0)).line_height(fs(14.0)).child(shape::spaced(&upper(label), 0.16))
}

impl Console {
    pub(super) fn skeleton(&self, cx: &App) -> AnyElement {
        let numbers = self.strip((0..3).map(|_| div().child(skel(rem(3.5), 0.625, cx)).child(div().mt(rem(0.5)).child(skel(rem(5.5), 1.125, cx)))).collect());
        let now = div().child(heading(text("admin.now"))).child(skel(relative(0.62), 0.875, cx));
        let log = div().child(skel(relative(0.88), 0.875, cx)).child(div().mt(rem(0.5)).child(skel(relative(0.7), 0.875, cx)));
        let tile = || skel(rem(14.5), 3.25, cx).into_any_element();
        let act = self.groups(vec![tile()], vec![tile(), tile()]);
        div().flex().flex_col().child(self.top(numbers, now, log)).child(self.doing().child(act)).into_any_element()
    }

    /// The upper half: the numbers and what runs now, and the record beside them (under them where it is narrow).
    fn top(&self, numbers: Div, now: impl IntoElement, log: impl IntoElement) -> Div {
        let narrow = self.tier > 0;
        let half = || div().min_w_0().px(rem(1.25)).pt(rem(1.0)).pb(rem(1.125));
        let left = half().flex().flex_col().gap(rem(1.0)).when(!narrow, |d| d.w(relative(0.6))).child(numbers).child(now);
        let right = half().flex_1().border_color(hair()).map(|d| if narrow { d.border_t_1() } else { d.border_l_1() }).child(heading(text("admin.log"))).child(log);
        div().relative().flex().when(narrow, |d| d.flex_col()).child(left).child(right)
    }

    /// The lower half's frame.
    fn doing(&self) -> Div {
        div().px(rem(1.25)).pt(rem(1.0)).pb(rem(1.125)).border_t_1().border_color(hair()).child(heading(text("admin.act")))
    }

    /// `writing`: the keys go to the reason's field.
    pub(super) fn full(&mut self, writing: bool, cx: &mut Context<Self>) -> AnyElement {
        let off = offline(cx);
        let view = self.view().cloned().unwrap_or(Value::Null);
        let now = div().child(heading(text("admin.now"))).child(self.running(&view, self.sending(cx) || off, cx));
        let logs = view.get("log").and_then(Value::as_array).cloned().unwrap_or_default();
        let log = if logs.is_empty() {
            div().text_color(txt3()).child(text("admin.log.none"))
        } else {
            div().flex().flex_col().children(logs.iter().take(5).enumerate().map(|(i, l)| self.log_item(i, l)))
        };
        let foot = div()
            .flex()
            .items_center()
            .gap(rem(0.5))
            .px(rem(1.25))
            .pt(rem(0.5625))
            .pb(rem(0.625))
            .border_t_1()
            .border_color(hair())
            .text_color(txt3())
            .text_size(fs(12.0))
            .line_height(fs(16.0))
            .when(off, |d| d.child(icon(WARN, 1.12, amber())))
            .child(text(if off { "admin.foot.offline" } else { "admin.foot" }));
        div().flex().flex_col().child(self.top(self.numbers(&view), now, log)).child(self.act(off, writing, cx)).child(foot).into_any_element()
    }

    /// The strip of three, one under the other where it is very narrow.
    fn strip(&self, cells: Vec<Div>) -> Div {
        let tiny = self.tier > 1;
        div().flex().when(tiny, |d| d.flex_col()).rounded(rem(0.5)).when(!hand::own(), |d| d.bg(raise()).shadow(vec![ring(hair())])).children(cells.into_iter().enumerate().map(|(i, cell)| {
            let cell = cell.min_w_0().flex().flex_col().gap(rem(0.125)).px(rem(0.875)).pt(rem(0.5625)).pb(rem(0.625)).border_color(hair());
            cell.when(i == 0 && hand::own(), |d| d.pl_0()).when(!tiny, |d| d.flex_1()).when(i > 0, |d| if tiny { d.border_t_1() } else { d.border_l_1() })
        }))
    }

    /// Whether the person is there, and the rockets of the last seven days.
    fn numbers(&self, view: &Value) -> Div {
        let rockets = |k: &str| view.pointer(&format!("/rockets7d/{k}")).and_then(Value::as_f64).unwrap_or(0.0) as i64;
        let pres = view.get("presence").and_then(Value::as_str).or_else(|| self.prof.as_ref().and_then(|p| p.get("presence")).and_then(Value::as_str)).unwrap_or("offline").to_owned();
        let pres_label = {
            let key = format!("social.presence.{pres}");
            let found = orbiterm_base::t(&key);
            if found == key { pres.clone() } else { found }
        };
        let value = || div().flex().items_baseline().gap(rem(0.375)).min_w_0().text_color(cream(1.0)).font_weight(FontWeight(650.0)).text_size(fs(17.0)).line_height(fs(22.0)).font_features(shape::tabular()).whitespace_nowrap();
        let count = |k: &str, word: &str| {
            let word = orbiterm_ui::one_line(text(word)).text_color(txt2()).font_weight(FontWeight::MEDIUM).text_size(fs(13.0)).line_height(fs(18.0)).relative().top(cpx(-1.0));
            div().child(caps(&text("admin.last7"))).child(value().child(rockets(k).to_string()).child(word))
        };
        let status = div()
            .child(caps(&text("admin.status")))
            .child(value().items_center().child(dot(&pres, 9.0, bg())).child(pres_label))
            .when(pres == "invisible", |d| d.child(div().text_color(txt3()).text_size(fs(12.0)).line_height(fs(16.0)).child(text("admin.invisible.note"))));
        self.strip(vec![status, count("fired", "admin.fired"), count("taken", "admin.taken")])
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
            return self.their_shield(sub).into_any_element();
        }
        let active: Vec<Kind> = [Kind::Ban, Kind::Slow, Kind::Shield].into_iter().filter(|k| self.curb(*k).is_some()).collect();
        if active.is_empty() {
            return nothing();
        }
        let rows: Vec<AnyElement> = active.into_iter().map(|k| self.curb_row(k, view, wait, cx)).collect();
        div().flex().flex_col().gap(rem(0.5)).children(rows).into_any_element()
    }

    /// The button for one thing that can be given. `busy`: not now.
    fn tile(&self, kind: Kind, busy: bool, cx: &mut Context<Self>) -> Stateful<Div> {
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
            .role(Role::Button)
            .aria_label(format!("{title}. {sub}"))
            .transition(ms(120).only(&[Fading::Background, Fading::Shadow]).calm())
            .map(|d| if hand::own() {
                let key = d.text_color(txt2()).as_key();
                if open { key.bg(hand::pick(0.0)) } else { key }
            } else if open { d.bg(kind.tint(0.12)).shadow(vec![ring(kind.lit(0.7))]) } else { d.bg(raise()).shadow(vec![ring(line()), lip(cream(0.06))]) })
            .child(kind_box(kind, txt3()))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(div().text_color(if hand::own() { if busy { txt3() } else { kind.lit(1.0) } } else if kind == Kind::Ban { red_text() } else { cream(1.0) }).font_weight(FontWeight(650.0)).child(title))
                    .child(orbiterm_ui::one_line(sub).text_color(txt3()).text_size(fs(12.0)).line_height(fs(16.0))),
            );
        let b = if self.tier > 0 { b.flex_1().min_w(rem(12.0)) } else { b.w(rem(14.5)) };
        if busy {
            b.map(|d| if hand::own() { hand::resting(d) } else { d.opacity(0.4) }).cursor_default()
        } else {
            b.cursor(shape::pointer())
                .hover(move |s| if open { s } else if hand::own() { s.bg(hand::touch(0.0)) } else { s.bg(cream(0.08)).shadow(vec![ring(kind.lit(0.5)), lip(cream(0.08))]) })
                .on_click(cx.listener(move |this, _, window, cx| this.open_form(kind, window, cx)))
        }
    }

    /// What helps, and apart from it what curbs.
    fn groups(&self, protect: Vec<AnyElement>, curb: Vec<AnyElement>) -> Div {
        let narrow = self.tier > 0;
        let group = |label: &str, tiles: Vec<AnyElement>| {
            let tiles = div().flex().when(narrow, |d| d.flex_wrap()).gap(rem(0.5)).children(tiles);
            div().flex().flex_col().gap(rem(0.375)).min_w_0().border_color(line()).child(caps(&text(label))).child(tiles)
        };
        let curb = group("admin.group.curb", curb).map(|d| if narrow { d.pt(rem(0.875)).border_t_1() } else { d.flex_1().pl(rem(1.5)).border_l_1() });
        let both = div().flex().map(|d| if narrow { d.flex_col().gap(rem(0.875)) } else { d.items_end().gap(rem(1.5)) });
        both.child(group("admin.group.protect", protect)).child(curb)
    }

    /// The tiles, and the form of the picked one.
    fn act(&mut self, off: bool, writing: bool, cx: &mut Context<Self>) -> Div {
        let other = self.other_admin();
        let busy = self.sending(cx) || other || off;
        let [shield, slow, ban] = [Kind::Shield, Kind::Slow, Kind::Ban].map(|k| self.tile(k, busy, cx).into_any_element());
        let act = self.doing().child(self.groups(vec![shield], vec![slow, ban]));
        if other {
            act.child(div().mt(rem(0.75)).text_color(txt2()).child(tp("admin.isAdmin", &[("name", &self.name)])))
        } else if let Some(f) = self.form {
            act.child(drop_in(("form-in", f.act as usize), 6.0, div().child(self.form_view(f, writing, cx))))
        } else {
            act
        }
    }
}
