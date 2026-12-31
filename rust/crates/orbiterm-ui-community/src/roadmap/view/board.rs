//! The Build board: its head, the people building, your own task, the columns and their cards.
use super::*;

/// A card's quiet line: when it was last updated, or the word if it is slower than planned or stuck.
pub(super) fn up_line(u: &LastUpdate) -> Div {
    let k = health(&u.status);
    let warn = k != "on_track";
    let tone = either(c("accent-soft"), health_color(k));
    let text = if warn { format!("{} · {}", t(&format!("build.hp.{k}")), ago(&u.at)) } else { format!("{} {}", t("build.card.updated"), ago(&u.at)) };
    div()
        .flex()
        .items_center()
        .gap(p(5.0))
        .text_color(if warn { tone } else { c("txt3") })
        .css_font(orbiterm_ui::mono(), 11.5)
        .line_height(holding(&text, &orbiterm_ui::mono(), 11.5))
        .when(warn, |d| d.child(health_icon(k, 12.0, tone)))
        .child(div().min_w_0().child(text))
}

/// A column with nothing in it.
pub(super) fn empty(title: String, sub: Option<String>) -> Div {
    div()
        .px(p(12.0))
        .py(p(20.0))
        .rounded(p(11.0))
        .border(px(either(1.5, 1.0)))
        .border_dashed()
        .border_color(hand::rim(0.13))
        .text_color(c("txt2"))
        .text_size(p(13.0))
        .line_height(relative(1.5))
        .text_center()
        .child(title)
        .children(sub.map(|s| div().text_color(c("txt3")).text_size(p(12.0)).child(s)))
}

/// "Atalay picked you", as it comes up (`bld-pop`).
fn arrive_yours(id: i64, line: Div) -> impl IntoElement {
    line.with_animation(("yours", id as usize), Animation::new(Duration::from_millis(400)).with_easing(|t| orbiterm_ui::ease::bezier(0.22, 1.0, 0.36, 1.0, t)), |d, at| d.opacity(at).relative().top(px(4.0 * (1.0 - at))))
}

impl Roadmap {
    pub(super) fn board_page(&mut self, poll: Option<&Poll>, failed: bool, b: &Board, width: f32, cx: &mut Context<Self>) -> Div {
        let task = b.me.task.as_ref();
        let mine_item = task.and_then(|t| b.building.iter().find(|i| i.id == t.id));
        let open_line: AnyElement = if let (Some(t_), true) = (task, b.me.merges == 0) {
            div().text_color(c("txt2")).child(tp("build.limit.after", &[("id", &t_.id.to_string())])).into_any_element()
        } else if let Some(r) = b.me.request {
            div().text_color(c("txt2")).child(tp("build.limit.request", &[("id", &r.to_string())])).into_any_element()
        } else {
            div().child(t("build.open.line")).into_any_element()
        };
        let mut building = b.building.clone();
        building.sort_by_key(|i| (!i.mine, i.team));
        let wide = width > WIDE;
        let vote = self.vote_col(poll, failed, if wide { Row::Column } else { Row::Across }, width, cx);
        let open = self.column("open", open_line, &b.open, b.open.len() as i64, Some(self.open_empty(cx).into_any_element()), None, cx);
        let build = self.column("build", div().child(t("build.col.build")).into_any_element(), &building, b.building.len() as i64, Some(empty(t("build.build.empty"), None).into_any_element()), None, cx);
        let review = self.column("review", div().child(t("build.col.review")).into_any_element(), &b.review, b.review.len() as i64, None, None, cx);
        let total = b.shipped_count();
        let more = (total > b.shipped.len() as i64).then(|| {
            bld_btn("shipped-all", count("build.showAll", total), Btn::Plain).w_full().mt(p(4.0)).on_click(|_, _, cx| crate::common::open_url(&format!("{REPO}/pulls?q=is%3Apr+is%3Amerged"), cx)).into_any_element()
        });
        let shipped = self.column("shipped", div().child(t("build.col.shipped")).into_any_element(), &b.shipped, total, None, more, cx);
        let board = if wide {
            div().flex().items_start().gap(p(either(8.0, 6.0))).child(div().flex_grow(1.08).flex_shrink(1.0).flex_basis(relative(0.0)).min_w_0().child(vote)).children([open, build, review, shipped].map(|c| div().flex_grow(1.0).flex_shrink(1.0).flex_basis(relative(0.0)).min_w_0().child(c)))
        } else if width > NARROW {
            div()
                .flex()
                .flex_col()
                .gap(p(8.0))
                .child(vote)
                .child(div().flex().items_start().gap(p(8.0)).children([open, build].map(|c| div().flex_1().min_w_0().child(c))))
                .child(div().flex().items_start().gap(p(8.0)).children([review, shipped].map(|c| div().flex_1().min_w_0().child(c))))
        } else {
            div().flex().flex_col().gap(p(8.0)).child(vote).child(open).child(build).child(review).child(shipped)
        };
        let made = poll.filter(|po| !po.moved.is_empty()).map(|po| self.made(po));
        div()
            .w_full()
            .max_w(p(1600.0))
            .mx_auto()
            .child(self.head(b, width, cx))
            .children(mine_item.map(|it| self.mine_strip(it, b, width, cx)))
            .child(board)
            .children(made.map(|m| div().max_w(p(820.0)).mt(p(28.0)).child(m.mt(px(0.0)))))
    }

    pub(super) fn open_empty(&self, cx: &mut Context<Self>) -> Div {
        empty(t("build.open.empty.title"), Some(t("build.open.empty.sub"))).child(
            div().mt(p(12.0)).flex().justify_center().child(bld_btn("open-empty", t("build.open.empty.btn"), Btn::Framed).on_click(cx.listener(|this, _, _, cx| this.jump("vote", cx)))),
        )
    }

    /// The page's head: what this place is, and the people on it right now.
    pub(super) fn head(&mut self, b: &Board, width: f32, cx: &mut Context<Self>) -> Div {
        let people = self.people_box(b, cx).map(|b| if width <= 900.0 { b.ml(p(-2.0)) } else { b });
        let side = div().flex().flex_none().flex_col().items_start().gap(p(8.0)).children(people).child(
            div()
                .id("code-on-github")
                .flex()
                .items_center()
                .gap(p(6.0))
                .when(hand::own(), |d| d.min_h(p(24.0)))
                .group("code")
                .when(width > 900.0, |d| d.ml(p(12.0)))
                .text_color(either(c("txt3"), c("sky")))
                .text_size(p(12.0))
                .cursor_pointer()
                .aria_label(t("build.codeOnGithub"))
                .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.text_color(c("hi")).text_decoration_1().text_decoration_color(c("txt3")) })
                .child(icon(GITHUB, either(14.0, 16.0) / orbiterm_ui::TEXT, either(c("txt3"), c("sky"))).group_hover("code", |s| s.text_color(either(c("hi"), hand::on()))))
                .child(t("build.codeOnGithub"))
                .on_click(|_, _, cx| crate::common::open_url(REPO, cx)),
        );
        let left = div().min_w_0().flex_shrink(1.0).child(headline(t("build.head.title"))).child(div().mt(p(6.0)).text_color(c("txt2")).text_size(p(15.0)).line_height(relative(1.5)).child(t("build.head.sub")));
        div().mt(p(if width <= 900.0 { 16.0 } else { 20.0 })).mb(p(16.0)).w_full().min_w_0().flex().map(|d| if width <= 900.0 { d.flex_col().items_start().gap(p(16.0)) } else { d.items_center().justify_between().gap(p(32.0)) }).child(left).child(side)
    }

    /// The people on it: who builds now, or who shipped.
    pub(super) fn people_box(&mut self, b: &Board, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        struct P {
            name: String,
            me: bool,
            pic: Option<String>,
        }
        fn builders(items: &[&Job], you: bool) -> Vec<P> {
            let mut seen: Vec<String> = Vec::new();
            let mut out = Vec::new();
            for it in items {
                let me = you && it.mine;
                let n = it.who_name();
                let k = if me {
                    "me:".to_owned()
                } else if it.team {
                    "team:".to_owned()
                } else if let Some(id) = it.by.as_ref().map(|b| b.id.clone()).filter(|i| !i.is_empty()) {
                    format!("id:{id}")
                } else {
                    format!("name:{n}#{}", it.by.as_ref().map(|b| b.tag).unwrap_or(0))
                };
                if !seen.contains(&k) {
                    seen.push(k);
                    out.push(P { name: n, me, pic: it.picture().map(str::to_owned) });
                }
            }
            out
        }
        let mut building: Vec<&Job> = b.building.iter().chain(b.review.iter()).collect();
        building.sort_by_key(|i| !i.mine);
        let a = builders(&building, true);
        let few = a.len() < 2;
        let shipped: Vec<&Job> = b.shipped.iter().collect();
        let done = builders(&shipped, false);
        let who = if few { &done } else { &a };
        if who.is_empty() {
            return None;
        }
        let names = |l: &[P]| {
            let n: Vec<String> = l.iter().map(|x| if x.me { t("build.you") } else { x.name.clone() }).collect();
            if n.len() > 4 {
                tp("build.people.more", &[("names", &n[..3].join(", ")), ("count", &(n.len() - 3).to_string())])
            } else {
                people(&n)
            }
        };
        let line = if few { count("build.people.few", b.shipped_count()) } else { count("build.people.many", a.len() as i64) };
        let sub = if few { tp("build.people.latest", &[("names", &names(&done))]) } else { names(&a) };
        // One over the edge of the other, on the page's own ground.
        let over = either(-7.0, -1.0);
        let ground = |me: bool| if hand::own() { c("bg") } else if me { c("accent") } else { c("panel").blend(ca("accent", 0.18)) };
        let ring = || div().absolute().top(px(-2.0)).left(px(-2.0)).size(p(38.0)).rounded_full().border(px(2.0)).border_color(c("panel"));
        let stack = div()
            .flex()
            .flex_none()
            .children(who.iter().take(5).enumerate().map(|(i, x)| {
                let face = person_av(&x.name, 34.0, x.pic.as_deref(), x.me, cx).bg(ground(x.me));
                div().relative().flex_none().ml(p(if i == 0 { 0.0 } else { over })).size(p(34.0)).child(face).when(!hand::own(), |d| d.child(ring()))
            }))
            .when(who.len() > 5, |d| {
                let more = div().ml(p(over)).size(p(34.0)).flex().items_center().justify_center().rounded_full().bg(ground(false)).as_face(orbiterm_ui::line());
                d.child(more.text_color(c("txt2")).css_font(orbiterm_ui::mono(), 11.0).font_weight(FontWeight::BOLD).child(format!("+{}", who.len() - 5)))
            });
        let go = if few { "shipped" } else { "build" };
        Some(
            div()
                .id("people")
                .flex()
                .flex_none()
                .items_center()
                .gap(p(12.0))
                .pl(p(11.0))
                .pr(p(12.0))
                .py(p(9.0))
                .rounded(p(14.0))
                .map(|d| if hand::own() { d.text_color(c("txt2")).as_key() } else { d.bg(ca("accent", 0.035)).shadow(edge(ca("accent", 0.2))) })
                .group("people")
                .cursor_pointer()
                .aria_label(t(if few { "build.people.seeBuilt" } else { "build.people.seeBuilding" }))
                .tooltip(orbiterm_ui::tip(t(if few { "build.people.seeBuilt" } else { "build.people.seeBuilding" })))
                .transition(ms(150).only(&[Fading::Background]))
                .hover(|s| if hand::own() { s.as_key_over() } else { s.bg(ca("accent", 0.07)).shadow(edge(ca("accent", 0.45))) })
                .child(stack)
                .child(div().flex().flex_col().child(div().text_color(c("hi")).text_size(p(15.0)).font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).when(hand::own(), |d| d.group_hover("people", |s| s.text_color(hand::on()))).child(line)).child(div().mt(p(2.0)).text_color(c("txt2")).text_size(p(13.0)).child(sub)))
                .child(div().ml(p(4.0)).child(if hand::own() { icon(GO, 8.0 / orbiterm_ui::TEXT, c("txt3")) } else { icon(GO, 12.0 / orbiterm_ui::TEXT, c("txt3")).w(p(7.0)).h(p(12.0)) }))
                .on_click(cx.listener(move |this, _, _, cx| this.jump(go, cx))),
        )
    }

    /// Your task, above the board: the code to paste in your pull request's title, and where the code is.
    pub(super) fn mine_strip(&mut self, it: &Job, b: &Board, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let Some(t_) = b.me.task.as_ref() else { return div().id("mine-strip") };
        let left = (t_.days - t_.day).max(0);
        let late = left <= 2;
        let id = it.id;
        let date = t_.due_at.as_deref().map(day).unwrap_or_default();
        let days = left.to_string();
        let when = rich(&t(if left == 1 { "build.mine.when_one" } else { "build.mine.when_other" }), &[("date", &date), ("count", &days)], &WHEN);
        let acts = div()
            .flex()
            .when(width <= 900.0, |d| d.flex_wrap().w_full())
            .gap(p(8.0))
            .child(bld_btn("mine-post", t("build.mine.post"), Btn::Framed).on_click(cx.listener(move |this, _, window, cx| {
                this.focus_compose = true;
                this.pick(id, window, cx);
            })))
            .child(
                bld_icon("mine-copy", COPY, t("common.copy"), false)
                    .child(div().css_font(orbiterm_ui::mono(), 12.0).font_weight(FontWeight::SEMIBOLD).child(format!("TASK-{id}")))
                    .tooltip(orbiterm_ui::tip(t("build.mine.copyTitle")))
                    .on_click(cx.listener(move |this, _, _, cx| this.copy(format!("TASK-{id}"), cx))),
            )
            .child(bld_icon("mine-code", GITHUB, t("build.openCode"), !late).on_click(|_, _, cx| crate::common::open_url(REPO, cx)));
        let nudge = late.then(|| {
            let more = if t_.extended { String::new() } else { format!(" {}", t("build.nudge.more")) };
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(p(16.0))
                .gap_y(p(8.0))
                .pl(p(16.0))
                .pr(p(12.0))
                .py(p(10.0))
                .rounded(p(10.0))
                .relative()
                .when(!hand::own(), |d| d.bg(ca("accent", 0.08)))
                .children(hand::parting())
                .when(hand::own(), |d| d.child(div().flex_none().mr(p(-8.0)).text_color(c("warn")).font_weight(FontWeight::BOLD).child("!")))
                .child(rich(&format!("{}{more}", t(if left == 1 { "build.nudge.left_one" } else { "build.nudge.left_other" })), &[("count", &days)], &NUDGE).flex_1().min_w(p(224.0)))
                .child(
                    div()
                        .flex()
                        .gap(p(6.0))
                        .when(!t_.extended, |d| d.child(bld_btn("mine-extend", t("build.nudge.extend"), Btn::Filled).on_click(cx.listener(|this, _, _, cx| this.extend_task(cx)))))
                        .child(bld_btn("mine-back", t(if self.sure_back { "build.sureBack" } else { "build.giveBack" }), Btn::Plain).on_click(cx.listener(|this, ev, _, cx| this.give_back(ev, cx)))),
                )
        });
        div()
            .id("mine-strip")
            .aria_label(t("build.mine.aria"))
            .mb(p(24.0))
            .px(p(20.0))
            .py(p(16.0))
            .rounded(p(12.0))
            .bg(if hand::blocks() { ca("accent", 0.08) } else { hand::wash(0.1) })
            .shadow(edge(c("accent")))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(p(24.0))
            .gap_y(p(16.0))
            .when(t_.day <= 1, |d| d.child(arrive_yours(id, div().w_full().mb(p(-4.0)).flex().items_center().gap(p(6.0)).text_color(c("hi")).text_size(p(14.0)).font_weight(FontWeight::SEMIBOLD).child(icon(CHECK_SMALL, 16.0 / orbiterm_ui::TEXT, c("accent"))).child(t("build.mine.yes")))))
            .child(
                div()
                    .child(label(&tp("build.mine.label", &[("id", &id.to_string())])))
                    .child(div().id("mine-title").mt(p(2.0)).text_color(c("hi")).text_size(p(17.0)).font_weight(FontWeight::BOLD).cursor_pointer().aria_label(it.title.clone()).hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.text_decoration_1().text_decoration_color(c("txt3")) }).child(it.title.clone()).on_click(cx.listener(move |this, _, window, cx| this.pick(id, window, cx))))
                    .when(!late, |d| d.child(div().mt(p(4.0)).child(when))),
            )
            .child(acts)
            .children(nudge)
    }

    pub(super) fn column_frame(&self, kind: &'static str, line: AnyElement, count_: Option<i64>, body: Div) -> Div {
        let color = status_color(kind);
        let title = if kind == "vote" { t("roadmap.vote") } else { t(&format!("build.st.{kind}")) };
        if hand::own() {
            return self.own_column(kind, &title, color, line, count_, body);
        }
        div()
            .relative()
            .w_full()
            .px(p(8.0))
            .pt(p(11.0))
            .pb(p(8.0))
            .rounded(p(14.0))
            .shadow(edge(orbiterm_ui::hand::rim(0.13)))
            .bg(orbiterm_ui::hand::wash(0.02))
            .child(self.spot(kind))
            .when(matches!(kind, "build" | "review" | "shipped"), |d| d.child(div().absolute().top(p(-1.0)).left(p(16.0)).right(p(16.0)).h(p(2.0)).rounded_b(p(2.0)).bg(color.opacity(0.55))))
            .child(
                div()
                    .px(p(4.0))
                    .pb(p(9.0))
                    .child(div().flex().items_center().gap(p(7.0)).text_color(c("hi")).text_size(p(15.0)).font_weight(FontWeight::BOLD).child(status_icon(kind, 15.0, color)).child(title).children(count_.map(|n| div().text_color(c("txt3")).css_font(orbiterm_ui::mono(), 13.0).font_weight(FontWeight::SEMIBOLD).child(n.to_string()))))
                    .child(div().mt(p(3.0)).text_color(c("txt3")).text_size(p(12.0)).line_height(relative(1.4)).child(line)),
            )
            .child(body)
            .children(self.flash.filter(|(k, at)| *k == kind && at.elapsed() < Duration::from_millis(1400)).map(|(_, at)| {
                // Lit for a moment, then it fades (`vb-flash`).
                div()
                    .absolute()
                    .inset_0()
                    .rounded(p(14.0))
                    .border(px(1.5))
                    .border_color(c("accent"))
                    .shadow(vec![BoxShadow { color: ca("accent", 0.35), offset: point(px(0.0), px(0.0)), blur_radius: px(18.0), spread_radius: px(0.0), inset: false }])
                    .with_animation(SharedString::from(format!("vb-flash-{at:?}")), Animation::new(Duration::from_millis(1400)), |d, at| d.opacity(((1.0 - at) / 0.6).min(1.0)))
            }))
    }

    /// The column in the two themes that have their own frame for it.
    fn own_column(&self, kind: &'static str, title: &str, color: Hsla, line: AnyElement, count_: Option<i64>, body: Div) -> Div {
        let flash = self.flash.filter(|(k, at)| *k == kind && at.elapsed() < Duration::from_millis(1400));
        let color = if kind == "review" { c("hi").blend(color.opacity(0.86)) } else { color };
        let edge = if flash.is_some() { c("amber") } else if hand::blocks() { color } else { color.opacity(0.55) };
        let frame = hand::Column { line: edge, ..hand::Column::new(color, 12.0) };
        let icon = hand::characters().then(|| status_icon(kind, 16.0, color));
        let count_ = count_.map(|n| div().text_color(c("txt2")).font_weight(FontWeight::NORMAL).child(n.to_string()).into_any_element());
        let (side, above) = if hand::blocks() { (0.0, 11.0) } else { (8.0, 0.0) };
        div()
            .relative()
            .w_full()
            .px(p(side))
            .pt(p(above))
            .pb(p(8.0))
            .child(self.spot(kind))
            .child(frame.frame())
            .child(
                div()
                    .px(p(4.0))
                    .pb(p(9.0))
                    .child(frame.head(icon, title, count_).text_size(p(13.0)))
                    .child(div().mt(p(if hand::blocks() { 3.0 } else { 6.0 })).text_color(c("txt3")).text_size(p(12.0)).line_height(relative(1.4)).child(line)),
            )
            .child(body)
    }

    pub(super) fn column(&mut self, kind: &'static str, line: AnyElement, items: &[Job], count_: i64, empty: Option<AnyElement>, after: Option<AnyElement>, cx: &mut Context<Self>) -> Div {
        let cards = items.iter().map(|it| self.card(it, kind, cx)).collect::<Vec<_>>();
        let body = div().flex().flex_col().child(div().flex().flex_col().gap(p(if hand::characters() { 0.0 } else { 6.0 })).children(cards).when(items.is_empty(), |d| d.children(empty))).children(after);
        self.column_frame(kind, line, Some(count_), body)
    }

    /// One card: the title, a line of facts, and the person slot every card has.
    pub(super) fn card(&mut self, it: &Job, kind: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let id = it.id;
        let you = it.mine;
        let sub = |s: String| div().text_color(c("txt3")).css_font(orbiterm_ui::mono(), 11.5).line_height(holding(&s, &orbiterm_ui::mono(), 11.5)).child(s);
        let (m, who): (String, Div) = match kind {
            "open" => {
                let m = tp(if it.votes == 1 { "build.card.open_one" } else { "build.card.open_other" }, &[("size", &size(it.size)), ("count", &it.votes.to_string())]);
                let others = (it.asks - 1).max(0);
                let who = if it.locked {
                    div().flex().items_center().gap(p(7.0)).child(icon(LOCK, either(14.0, 16.0) / orbiterm_ui::TEXT, c("txt3"))).child(t("build.card.locked"))
                } else if it.asked {
                    let tail = format!("{}{}", if others > 0 { format!("· {} · ", count("build.card.others", others)) } else { "· ".into() }, t("build.card.waiting"));
                    div().flex().flex_wrap().items_center().gap_x(p(7.0)).gap_y(p(4.0)).child(person_av("", 22.0, None, true, cx)).child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(t("build.card.asked"))).child(tail)
                } else {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_x(p(7.0))
                        .gap_y(p(4.0))
                        .map(|d| {
                            let words = format!("{}{}", t("build.card.nobody"), if it.asks > 0 { format!(" · {}", count("build.card.askedN", it.asks)) } else { String::new() });
                            // The two themes' letters are wider: the words break beside the circle, not under it.
                            if orbiterm_ui::hand::own() {
                                return d.child(div().w_full().flex().items_center().gap(p(7.0)).child(nobody(22.0)).child(div().flex_1().min_w_0().child(words)));
                            }
                            d.child(nobody(22.0)).child(words)
                        })
                        .when(it.first, |d| d.child(div().px(p(7.0)).py(p(2.0)).rounded(p(6.0)).bg(orbiterm_ui::hand::wash(0.08)).text_color(c("txt2")).text_size(p(11.0)).font_weight(FontWeight::SEMIBOLD).as_state(c("green")).whitespace_nowrap().child(t("build.card.firstTask"))))
                };
                (m, who)
            }
            "build" => {
                let m = if it.team { t("build.card.team") } else if it.day > 0 { tp("build.card.day", &[("day", &it.day.to_string()), ("days", &it.days.to_string())]) } else { t("build.card.pickedToday") };
                (m, self.builder(it, you, cx))
            }
            "review" => {
                let m = match it.pr {
                    Some(n) => tp("build.card.pr", &[("pr", &n.to_string())]),
                    None => t("build.card.reviewNoPr"),
                };
                (m, self.builder(it, you, cx))
            }
            _ => {
                let m = match it.version.as_deref().filter(|v| !v.is_empty()) {
                    Some(v) => tp("build.card.shippedIn", &[("version", v)]),
                    None => t("build.card.merged"),
                };
                (m, self.builder(it, false, cx))
            }
        };
        let bold = either(FontWeight::SEMIBOLD, FontWeight::BOLD);
        let up = (kind == "build" || kind == "review").then(|| it.last_update.as_ref().map(up_line)).flatten();
        div()
            .id(("card", id as usize))
            .flex()
            .flex_col()
            .gap(p(4.0))
            .w_full()
            .px(p(if hand::characters() { 6.0 } else { 10.0 }))
            .pt(p(either(10.0, 9.0)))
            .pb(p(either(9.0, 10.0)))
            .rounded(p(12.0))
            .relative()
            .group("card")
            .map(|d| match hand::own() {
                true if you => d.bg(hand::wash(0.035)).as_your_row(),
                true => d.bg(hand::wash(0.035)),
                false => d.shadow(edge(if you { c("accent") } else { ca("accent", 0.2) })).bg(ca("accent", 0.035)),
            })
            .children(if you { None } else { hand::over_row() })
            .cursor_pointer()
            .aria_label(it.title.clone())
            .transition(ms(150).only(&[Fading::Background]))
            .hover(move |s| if hand::own() { if you { s } else { s.bg(hand::tile_over()) } } else if you { s.bg(ca("accent", 0.07)) } else { s.bg(ca("accent", 0.07)).shadow(edge(ca("accent", 0.45))) })
            .child(
                div()
                    .text_color(if kind == "open" && it.locked { c("txt2") } else if you { hand::picked_ink() } else { c("hi") })
                    .text_size(p(either(13.5, 13.0)))
                    .font_weight(bold)
                    .line_height(relative(1.35))
                    .when(hand::own() && !you, |d| d.group_hover("card", |s| s.text_color(hand::on())))
                    .child(it.title.clone()),
            )
            .child(sub(m))
            .children(up)
            .child(div().mt(p(4.0)).text_color(c("txt2")).text_size(p(12.0)).child(who))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(id, window, cx)))
            .into_any_element()
    }

    /// The builder on a card: their picture and name, a click on them opens their profile.
    pub(super) fn builder(&mut self, it: &Job, you: bool, cx: &mut Context<Self>) -> Div {
        let name = it.who_name();
        let inner = div().flex().items_center().gap(p(7.0)).child(if you { person_av("", 22.0, it.picture(), true, cx) } else { person_av(&name, 22.0, it.picture(), false, cx) }).child(div().text_color(c("hi")).font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).group_hover("pp", |s| s.underline()).child(if you { t("build.you") } else { name.clone() }));
        match it.by.as_ref().filter(|b| !it.team && !b.id.is_empty()) {
            Some(by) => {
                let pid = by.id.clone();
                let tip = tp("build.person.profile", &[("name", &by.handle())]);
                div().child(
                    inner
                        .id(("pp", it.id as usize))
                        .group("pp")
                        .cursor_pointer()
                        .aria_label(tip.clone())
                        .tooltip(orbiterm_ui::tip(tip))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_profile(&pid, window, cx);
                        })),
                )
            }
            None => div().child(inner),
        }
    }
}
