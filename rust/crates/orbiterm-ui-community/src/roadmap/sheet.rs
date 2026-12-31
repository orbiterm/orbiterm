//! A task in full (the sheet over the page), its updates, and the reward when yours is merged (roadmap.css `.bld-sheet`,
//! `.bld-reward`).

use super::art::*;
use super::model::*;
use super::view::{ago, count, day, full, size};
use super::{MAX, Roadmap, Ups};
use crate::common::upper;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEditorStyle, Textarea};
use orbiterm_base::{t, tp};
use orbiterm_ui::hand::{self, Looks, either};
use orbiterm_ui::line::CssFont;
use orbiterm_ui::{c, ca, icon};
use std::time::Duration;

fn takes(n: i64) -> String {
    if (1..=3).contains(&n) { t(&format!("build.takes.{n}")) } else { String::new() }
}

fn on_name(p_: &str) -> String {
    t(&format!("build.on.{}", if p_ == "mac" || p_ == "windows" { p_ } else { "both" }))
}

fn days_of(size: i64) -> i64 {
    if size == 3 { 14 } else { 7 }
}

fn h4(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    if let Some(own) = hand::section(&upper(&text)) {
        return own.mt(p(20.0)).mb(p(6.0)).text_size(p(12.0));
    }
    div().mt(p(20.0)).mb(p(6.0)).ml(p(12.0)).text_color(c("txt3")).text_size(p(12.0)).font_weight(FontWeight::SEMIBOLD).child(text)
}

/// The sheet's rounded box.
fn card() -> Div {
    div().rounded(p(10.0)).when(!hand::own(), |d| d.bg(ca("accent", 0.035))).shadow(edge(hand::rim(0.13)))
}

/// The line between two rows of a box.
fn parted(row: Div, first: bool) -> Div {
    match hand::parting() {
        _ if first => row,
        Some(line) => row.relative().child(line),
        None => row.border_t_1().border_color(ca("accent", 0.13)),
    }
}

/// A step of "how to hand it in", its number on the left.
fn step(n: usize, body: Div) -> Div {
    let number = if hand::own() {
        div().absolute().left_0().top(p(9.0)).text_color(hand::heading(c("violet"))).child(format!("{n}."))
    } else {
        div().absolute().left_0().top(p(10.0)).size(p(19.0)).rounded_full().flex().items_center().justify_center().bg(ca("accent", 0.14)).text_color(c("txt2")).text_size(p(11.0)).font_weight(FontWeight::BOLD).child(n.to_string())
    };
    let row = div()
        .relative()
        .ml(p(12.0))
        .pl(p(28.0))
        .pr(p(12.0))
        .py(p(9.0))
        .text_color(c("hi"))
        .text_size(p(13.0))
        .line_height(relative(1.5));
    parted(row, n == 1).child(number).child(body)
}

/// The words of a text with its `<code>` at the end in a chip.
fn with_code(text: &str, code: &str) -> Div {
    let words = text.split("<code>").next().unwrap_or(text).trim_end().to_owned();
    div().flex().flex_wrap().items_baseline().gap_x(p(4.0)).child(words).child(div().when(!hand::own(), |d| d.px(p(6.0)).py(p(1.0))).rounded(p(5.0)).bg(hand::well(0.35)).text_color(either(c("txt2"), c("sky"))).css_font(orbiterm_ui::mono(), 12.0).child(code.to_owned()))
}

/// A sheet coming up (`bld-rise`).
fn rise(id: impl Into<ElementId>, ms: u64, sheet: impl IntoElement) -> AnyElement {
    div()
        .child(sheet)
        .max_h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .with_animation(id, Animation::new(Duration::from_millis(ms)).with_easing(|t| orbiterm_ui::ease::bezier(0.22, 1.0, 0.36, 1.0, t)), |d, at| d.opacity(at).relative().top(px(10.0 * (1.0 - at))))
        .into_any_element()
}

/// Rows in one rounded box, a hairline between them.
fn group(rows: Vec<Div>) -> Div {
    card().flex().flex_col().children(rows.into_iter().enumerate().map(|(i, r)| {
        let row = r.ml(p(12.0)).map(|d| if hand::own() { d.mr(p(12.0)) } else { d.pr(p(12.0)) }).py(p(9.0)).min_h(p(40.0)).flex().items_center().text_color(c("hi")).text_size(p(13.0)).line_height(relative(1.45));
        parted(row, i == 0)
    }))
}

fn kv(dt: String, dd: impl IntoElement) -> Div {
    div().justify_between().gap(p(16.0)).child(div().text_color(c("txt2")).child(dt)).child(div().flex().items_center().ml(p(12.0)).child(dd))
}

/// A person's name in the sheet and what is said of them.
fn two_lines(name: String, sub: String) -> Div {
    // The second line is as high as the sheet's own text asks, not its smaller letters.
    div().min_w_0().child(div().text_color(c("hi")).text_size(p(15.0)).font_weight(FontWeight::SEMIBOLD).child(name)).child(div().text_color(c("txt3")).text_size(p(13.0)).line_height(p(18.9)).child(sub))
}

fn bullet(text: &str) -> Div {
    div().gap(p(10.0)).child(if hand::own() { div().flex_none().text_color(c("accent")).child("-") } else { div().flex_none().size(p(5.0)).rounded_full().bg(c("txt3")) }).child(div().flex_1().min_w_0().child(text.to_owned()))
}

fn note(ic: &'static str, html: &str) -> Div {
    div().flex().items_start().gap(p(9.0)).mb(p(11.0)).child(div().mt(p(2.0)).child(icon(ic, 16.0 / orbiterm_ui::TEXT, c("txt3")))).child(rich(html, &[], &NOTE).flex_1().min_w_0())
}

/// A button as wide as the sheet.
fn big(b: Stateful<Div>) -> Stateful<Div> {
    b.w_full().min_h(p(44.0)).text_size(p(15.0))
}

fn hint(html: &str, values: &[(&str, &str)]) -> Div {
    rich(html, values, &HINT).mt(p(9.0)).text_center()
}

impl Roadmap {
    /// The sheet or the reward, over the page.
    pub(crate) fn layer(&mut self, width: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let board = self.store.read(cx).board.clone().filter(|_| !self.store.read(cx).board_gone)?;
        let reward = if self.reward != 0 { board.find(self.reward) } else { None };
        let body = if let Some((it, _)) = reward {
            let card = self.reward_card(it, &board, cx);
            rise(("reward-in", it.id as usize), 500, card)
        } else if self.sel != 0 {
            let (it, kind) = board.find(self.sel)?;
            // It rises once, as it opens: another task picked in it only changes what it shows.
            rise("sheet-rise", 250, self.sheet(it.clone(), kind, &board, if width <= 900.0 { 18.0 } else { 24.0 }, cx))
        } else {
            return None;
        };
        let reward = reward.is_some();
        Some(
            div()
                .id("scrim")
                .absolute()
                .top(px(19.0))
                .left_0()
                .right_0()
                .bottom_0()
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .p(p(if width <= 900.0 { 12.0 } else { 24.0 }))
                .bg(hand::scrim(rgba(0x08090999).into()))
                .font_family(read_font())
                .text_size(p(14.0))
                .when(!reward, |d| d.on_click(cx.listener(|this, _, window, cx| this.pick(0, window, cx))))
                .child(div().id("sheet-in").max_h_full().min_h_0().max_w_full().flex().flex_col().on_click(|_, _, cx| cx.stop_propagation()).child(body))
                .with_animation("scrim-in", Animation::new(Duration::from_millis(200)).with_easing(orbiterm_ui::ease::ease), |d, at| d.opacity(at))
                .into_any_element(),
        )
    }

    fn sheet(&mut self, it: Job, kind: Col, board: &Board, side: f32, cx: &mut Context<Self>) -> Div {
        let kname = match kind {
            Col::Open => "open",
            Col::Build => "build",
            Col::Review => "review",
            Col::Shipped => "shipped",
        };
        let ups = matches!(kind, Col::Build | Col::Review);
        let (inner, foot): (Div, Option<Div>) = if it.mine && kind != Col::Shipped {
            if kind == Col::Build { self.mine_sheet(&it, ups, cx) } else { self.other_sheet(&it, kind, ups, cx) }
        } else if kind == Col::Open {
            self.open_sheet(&it, board, cx)
        } else {
            self.other_sheet(&it, kind, ups, cx)
        };
        let id = it.id;
        let top = div()
            .flex()
            .items_center()
            .gap(p(6.0))
            .pl(p(24.0))
            .pr(p(14.0))
            .pt(p(14.0))
            .text_color(c("txt3"))
            .css_font(orbiterm_ui::mono(), 12.0)
            .font_weight(FontWeight::SEMIBOLD)
            .when(kind != Col::Shipped, |d| d.child(div().child(format!("TASK-{id}"))).child("·"))
            .child({
                let color = if hand::own() && kind == Col::Open { c("txt2") } else { status_color(kname) };
                div().flex().items_center().gap(p(6.0)).when(hand::own(), |d| d.text_color(color)).child(status_icon(kname, 14.0, color)).child(t(&format!("build.st.{kname}")))
            })
            .when(it.mine, |d| d.child(format!("· {}", t("build.sheet.yours"))))
            .child(div().flex_1())
            .child(
                div()
                    .id("sheet-x")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(p(28.0))
                    .rounded_full()
                    .when(!hand::own(), |d| d.bg(ca("accent", 0.08)))
                    .text_color(c("txt2"))
                    .cursor_pointer()
                    .group("close")
                    .aria_label(t("common.close"))
                    .child(icon(X, either(13.0, 16.0) / orbiterm_ui::TEXT, c("txt2")).when(hand::own(), |i| i.group_hover("close", |s| s.text_color(hand::on()))))
                    .on_click(cx.listener(|this, _, window, cx| this.pick(0, window, cx))),
            );
        div()
            .w(p(576.0))
            .max_w_full()
            .max_h_full()
            .min_h_0()
            .flex()
            .flex_col()
            .rounded(p(14.0))
            .map(|d| if hand::own() { d.border_1().as_sheet(orbiterm_ui::line()) } else { d.bg(c("panel")).shadow(sheet_shadow(orbiterm_ui::line(), 1.0)) })
            .child(top)
            .child(
                div()
                    .id("sheet-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.sheet_scroll)
                    .px(p(side))
                    .pt(p(6.0))
                    .pb(p(22.0))
                    .child(div().text_color(c("hi")).text_size(p(either(22.0, 20.0))).font_weight(FontWeight::BOLD).line_height(relative(1.25)).child(it.title.clone()))
                    .when(!it.why.is_empty(), |d| d.child(div().mt(p(6.0)).text_color(c("txt2")).text_size(p(15.0)).line_height(relative(1.5)).child(it.why.clone())))
                    .child(inner),
            )
            .children(foot.map(|f| div().flex_none().px(p(side)).pt(p(14.0)).pb(p(18.0)).border_t_1().border_color(orbiterm_ui::hand::rim(0.13)).child(f)))
    }

    fn person(&mut self, it: &Job, name: String, sub: String, cx: &mut Context<Self>) -> Div {
        let inner = div().flex().items_center().gap(p(12.0)).mt(p(18.0)).child(person_av(&it.who_name(), 36.0, it.picture(), false, cx)).child(two_lines(name, sub));
        match it.by.as_ref().filter(|b| !it.team && !b.id.is_empty()) {
            Some(by) => {
                let pid = by.id.clone();
                let tip = tp("build.person.profile", &[("name", &by.handle())]);
                div().child(inner.id("sheet-person").cursor_pointer().aria_label(tip.clone()).tooltip(orbiterm_ui::tip(tip)).on_click(cx.listener(move |this, _, window, cx| this.open_profile(&pid, window, cx))))
            }
            None => div().child(inner),
        }
    }

    fn done_block(&mut self, it: &Job, tick: bool, cx: &mut Context<Self>) -> Div {
        if it.done.is_empty() {
            return div();
        }
        let on = if tick { Self::ticked(it.id) } else { Vec::new() };
        let id = it.id;
        let rows = it.done.iter().enumerate().map(|(k, x)| {
            if !tick {
                return bullet(x);
            }
            let checked = on.contains(&k);
            let tick = match hand::check(checked) {
                Some(sign) => div().w(p(25.0)).flex_none().child(sign),
                None => div()
                    .relative()
                    .flex_none()
                    .mt(p(2.0))
                    .size(p(16.0))
                    .child(div().size_full().rounded(p(5.0)).border(px(1.5)).map(|d| if checked { d.border_color(c("accent")).bg(c("accent")) } else { d.border_color(c("txt3")) }))
                    .when(checked, |d| d.child(icon(TICK, 16.0 / orbiterm_ui::TEXT, c("ink")).absolute().inset_0())),
            };
            div().child(
                div()
                    .id(("tick", k))
                    .flex()
                    .items_start()
                    .gap(p(10.0))
                    .w_full()
                    .cursor_pointer()
                    .aria_label(x.clone())
                    .when(hand::own(), |d| d.hover(|s| s.text_color(hand::on())))
                    .child(tick)
                    .child(div().flex_1().min_w_0().text_color(if checked { c("txt3") } else { c("hi") }).when(checked, |d| d.line_through()).child(x.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| this.tick(id, k, cx))),
            )
        });
        div().child(h4(t("build.sheet.doneWhen"))).child(group(rows.collect()))
    }

    fn start_block(&self, it: &Job) -> Div {
        match it.start.as_deref().filter(|s| !s.is_empty()) {
            Some(s) => div().child(h4(t("build.sheet.start"))).child(
                // Paths keep their lines: a long one scrolls sideways.
                div().id("paths").overflow_x_scroll().whitespace_nowrap().px(p(14.0)).py(p(11.0)).rounded(p(10.0)).map(|d| if hand::own() { d.shadow(edge(hand::rim(0.13))).text_color(c("sky")) } else { d.bg(black().opacity(0.35)).text_color(c("txt2")) }).font_family(orbiterm_ui::mono()).text_size(p(12.0)).line_height(relative(1.7)).children(s.lines().map(|l| div().flex_none().child(l.to_owned()))),
            ),
            None => div(),
        }
    }

    // ----- an open task -----

    fn open_sheet(&mut self, it: &Job, board: &Board, cx: &mut Context<Self>) -> (Div, Option<Div>) {
        let me = &board.me;
        let asks = it.asks;
        let busy = board.limited();
        let small = if it.asked {
            t("build.sheet.asked")
        } else if let (true, Some(t_)) = (busy, me.task.as_ref()) {
            tp("build.sheet.busy", &[("id", &t_.id.to_string())])
        } else if it.locked {
            t("build.sheet.locked")
        } else if asks > 0 {
            count("build.sheet.asks", asks)
        } else {
            t("build.sheet.free")
        };
        let mut rows = vec![
            kv(t("build.sheet.size"), tp("build.sheet.sizeLine", &[("size", &size(it.size)), ("takes", &takes(it.size))])),
            kv(t("build.sheet.works"), on_name(&it.platform)),
            kv(t("build.sheet.time"), count("build.sheet.days", days_of(it.size))),
            kv(t("build.sheet.merged"), t("build.sheet.badge")),
            kv(t("build.sheet.wanted"), count("build.sheet.people", it.votes)),
        ];
        if let Some(i) = &it.idea {
            rows.push(kv(t("build.sheet.idea"), div().flex().items_center().gap(p(6.0)).child(person_av(&i.name, 18.0, None, false, cx)).child(crate::common::handle(&i.name, i.tag))));
        }
        let inner = div()
            .child(div().flex().items_center().gap(p(12.0)).mt(p(18.0)).child(nobody(36.0)).child(two_lines(t("build.sheet.nobody"), small)))
            .child(h4(t("build.sheet.details")))
            .child(group(rows))
            .child(self.done_block(it, false, cx))
            .child(self.start_block(it));
        let foot = if it.asked {
            div().child(note(INFO, &t("build.foot.waiting"))).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(p(8.0))
                    .child({
                        let b = bld_btn("unask", t("build.foot.cancel"), Btn::Plain);
                        if self.working { bld_off(b) } else { b.on_click(cx.listener(|this, _, _, cx| this.unask_task(cx))) }
                    })
                    .child(bld_btn("ok", t("common.ok"), Btn::Framed).on_click(cx.listener(|this, _, window, cx| this.pick(0, window, cx)))),
            )
        } else if let (true, Some(r)) = (busy, me.request) {
            div().child(big(bld_btn("see-request", t("build.foot.seeRequest"), Btn::Framed)).on_click(cx.listener(move |this, _, window, cx| this.pick(r, window, cx)))).child(hint(&t("build.foot.oneRequest"), &[]))
        } else if let (true, Some(t_)) = (busy, me.task.as_ref()) {
            let tid = t_.id;
            div().child(big(bld_btn("go-task", t("build.foot.goTask"), Btn::Framed)).on_click(cx.listener(move |this, _, window, cx| this.pick(tid, window, cx)))).child(hint(&t("build.foot.oneTask"), &[]))
        } else if it.locked {
            div().child(note(LOCK, &t("build.foot.lockedNote"))).child(big(bld_btn("see-others", t("build.foot.seeOthers"), Btn::Framed)).on_click(cx.listener(|this, _, window, cx| this.pick(0, window, cx))))
        } else if it.barred {
            div().child(note(INFO, &t("build.foot.barred"))).child(big(bld_btn("see-others", t("build.foot.seeOthers"), Btn::Framed)).on_click(cx.listener(|this, _, window, cx| this.pick(0, window, cx))))
        } else if !me.github {
            div().child(big(bld_icon("connect", GITHUB, t("build.foot.connect"), true)).on_click(cx.listener(|this, _, window, cx| this.connect_github(window, cx)))).child(hint(&t("build.foot.connectHint"), &[]))
        } else {
            let b = big(bld_btn("ask", t("build.foot.ask"), if self.working { Btn::FilledOff } else { Btn::Filled }));
            let b = if self.working { b } else { b.on_click(cx.listener(|this, _, _, cx| this.ask_task(cx))) };
            div().child(b).child(hint(&t("build.foot.askHint"), &[("count", &days_of(it.size).to_string())]))
        };
        (inner, Some(foot))
    }

    // ----- your own task -----

    fn mine_sheet(&mut self, it: &Job, ups: bool, cx: &mut Context<Self>) -> (Div, Option<Div>) {
        let id = it.id;
        let text = format!("TASK-{id}: {}", it.title);
        let how = card().child(step(1, with_code(&t("build.how.1"), &format!("task-{id}")))).child(step(2, div().child(t("build.how.2")))).child(step(3, div().child(t("build.how.3"))));
        let how = div().child(h4(t("build.how.title"))).child(how);
        let copy_text = text.clone();
        let copyrow = div()
            .flex()
            .items_center()
            .gap(p(8.0))
            .mt(p(8.0))
            .pl(p(13.0))
            .pr(p(6.0))
            .py(p(6.0))
            .rounded(p(10.0))
            .map(|d| if hand::own() { d.border_1().border_color(orbiterm_ui::line()).as_field() } else { d.bg(black().opacity(0.35)) })
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().text_color(c("txt2")).css_font(orbiterm_ui::mono(), 12.0).child(text))
            .child(bld_icon("copy-row", COPY, t("common.copy"), false).on_click(cx.listener(move |this, _, _, cx| this.copy(copy_text.clone(), cx))));
        let inner = div().child(self.updates_block(it, ups, cx)).child(self.done_block(it, true, cx)).child(self.start_block(it)).child(how).child(copyrow);
        let back = {
            let b = bld_btn("back", t(if self.sure_back { "build.sureBack" } else { "build.giveBack" }), Btn::Plain);
            if self.working { bld_off(b) } else { b.on_click(cx.listener(|this, ev, _, cx| this.give_back(ev, cx))) }
        };
        let foot = div().flex().items_center().justify_between().gap(p(8.0)).child(back).child(bld_icon("code", GITHUB, t("build.openCode"), true).on_click(|_, _, cx| crate::common::open_url(REPO, cx)));
        (inner, Some(foot))
    }

    // ----- somebody else's task, and shipped ones -----

    fn other_sheet(&mut self, it: &Job, kind: Col, ups: bool, cx: &mut Context<Self>) -> (Div, Option<Div>) {
        if it.team {
            let inner = div().flex().items_center().gap(p(12.0)).mt(p(18.0)).child(person_av("Atalay", 36.0, None, false, cx)).child(two_lines("Atalay".into(), t("build.team.sub")));
            return (div().child(inner), Some(self.follow_foot(it, hint(&t("build.hint.ships"), &[]), cx)));
        }
        if kind == Col::Shipped {
            let by = it.by.as_ref().map(|b| b.handle()).unwrap_or_else(|| t("build.someone"));
            let sub = match it.version.as_deref().filter(|v| !v.is_empty()) {
                Some(v) => tp("build.shippedSheet.in", &[("version", v)]),
                None => t("build.shippedSheet.next"),
            };
            let mut rows = vec![kv(t(if it.version.is_some() { "build.sheet.shippedIn" } else { "build.sheet.shipsIn" }), it.version.clone().filter(|v| !v.is_empty()).unwrap_or_else(|| t("build.sheet.nextUpdate")))];
            if let Some(n) = it.pr {
                rows.push(kv(t("build.sheet.pr"), format!("#{n}")));
            }
            let inner = div().child(self.person(it, by, sub, cx)).child(h4(t("build.sheet.details"))).child(group(rows));
            let link = it.pr_link();
            let foot = it.has_pr().then(|| big(bld_icon("see-pr", GITHUB, t("build.seePr"), false)).on_click(move |_, _, cx| crate::common::open_url(&link, cx)));
            return (inner, foot.map(|f| div().child(f)));
        }
        let at = if kind == Col::Build { 1 } else { 2 };
        let notes = [
            it.granted_at.as_deref().map(day).unwrap_or_default(),
            if kind == Col::Build { tp("build.note.prBy", &[("date", &it.due_at.as_deref().map(day).unwrap_or_default())]) } else { it.pr_at.as_deref().or(it.review_at.as_deref()).map(day).unwrap_or_default() },
            it.pr.map(|n| tp("build.note.pr", &[("pr", &n.to_string())])).unwrap_or_default(),
            String::new(),
        ];
        let steps = [t("build.step.picked"), t("build.st.build"), t("build.st.review"), t("build.st.shipped")];
        let rows: Vec<Div> = steps
            .iter()
            .enumerate()
            .map(|(k, w)| {
                let ring = if hand::own() { own_step(k, at) } else { div().flex_none().size(p(18.0)).rounded_full().border(px(1.5)).flex().items_center().justify_center().map(|d| {
                    if k < at {
                        d.border_color(c("txt2")).bg(c("txt2")).child(icon(CHECK, 11.0 / orbiterm_ui::TEXT, c("panel")))
                    } else if k == at {
                        d.border_color(c("accent")).child(div().size(p(7.0)).rounded_full().bg(c("accent")))
                    } else {
                        d.border_color(c("txt3"))
                    }
                }) };
                div().gap(p(10.0)).child(ring).child(div().text_color(if k < at { c("txt2") } else if k == at { either(c("hi"), hand::on()) } else { c("txt3") }).when(k == at, |d| d.font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD))).child(w.clone())).child(div().flex_1()).child(div().text_color(c("txt3")).css_font(orbiterm_ui::mono(), 12.0).font_weight(FontWeight::NORMAL).child(if k <= at { notes[k].clone() } else { String::new() }))
            })
            .collect();
        let merged = it.by.as_ref().map(|b| b.merges).unwrap_or(0);
        let sub = if merged > 0 { count("build.person.merged", merged) } else { t("build.person.first") };
        let by = it.by.as_ref().map(|b| b.handle()).unwrap_or_else(|| t("build.someone"));
        let inner = div()
            .child(self.person(it, by, sub, cx))
            .child(self.updates_block(it, ups, cx))
            .child(h4(t("build.progress")))
            .child(group(rows))
            .child(h4(t("build.sheet.details")))
            .child(group(vec![kv(t("build.sheet.size"), size(it.size)), kv(t("build.sheet.wanted"), count("build.sheet.people", it.votes))]));
        let hint = if kind == Col::Build { hint(&t("build.hint.gives"), &[("name", &it.who_name())]) } else { hint(&t("build.hint.ships"), &[]) };
        (inner, Some(self.follow_foot(it, hint, cx)))
    }

    fn follow_foot(&self, it: &Job, hint: Div, cx: &mut Context<Self>) -> Div {
        let b = big(bld_icon("follow", BELL, t(if it.following { "build.following" } else { "build.follow" }), false));
        div().child(if self.working { bld_off(b) } else { b.on_click(cx.listener(|this, _, _, cx| this.follow_task(cx))) }).child(hint)
    }

    // ----- updates -----

    fn updates_block(&mut self, it: &Job, show: bool, cx: &mut Context<Self>) -> Div {
        if !show {
            return div();
        }
        let mut block = div().child(h4(t("build.ups.title")));
        if it.mine {
            block = block.child(self.composer_box(cx));
        }
        let list: AnyElement = match &self.ups {
            (id, Ups::Ready(list)) if *id == it.id => {
                if list.is_empty() {
                    ups_note(t("build.ups.empty"), None::<Div>).into_any_element()
                } else {
                    let rows = list.iter().map(|u| self.update_item(u, cx)).collect::<Vec<_>>();
                    card().flex().flex_col().children(rows.into_iter().enumerate().map(|(i, r)| parted(r, i == 0)).collect::<Vec<_>>()).into_any_element()
                }
            }
            (id, Ups::Failed) if *id == it.id => {
                let retry = div().id("ups-retry").cursor_pointer().px(p(6.0)).py(p(2.0)).rounded(p(6.0)).text_color(c("txt3")).text_size(p(12.0)).aria_label(t("common.retry")).hover(|s| s.text_color(either(c("hi"), hand::on()))).child(t("common.retry")).on_click(cx.listener(|this, _, _, cx| {
                    let id = this.sel;
                    this.load_updates(id, false, cx)
                }));
                ups_note(t("build.ups.failed"), Some(retry)).into_any_element()
            }
            _ => ups_note(t("build.ups.loading"), None::<Div>).into_any_element(),
        };
        block.child(list)
    }

    fn update_item(&self, u: &Update, cx: &mut Context<Self>) -> Div {
        let k = health(&u.status);
        let uid = u.id;
        let del = u.mine.then(|| {
            let sure = self.sure_del == uid;
            let busy = self.deleting == uid;
            div()
                .id(("del-up", uid as usize))
                .ml_auto()
                .px(p(6.0))
                .py(p(2.0))
                .rounded(p(6.0))
                .text_size(p(12.0))
                .aria_label(t("common.delete"))
                .map(|d| match sure {
                    true if hand::own() => d.text_color(hand::letters(c("red"))).as_key(),
                    true => d.bg(ca("accent", 0.08)).text_color(c("hi")),
                    false => d.text_color(c("txt3")),
                })
                .when(!busy, |d| d.cursor_pointer().hover(|s| s.text_color(either(c("hi"), hand::on()))).on_click(cx.listener(move |this, ev, _, cx| this.delete_update(uid, ev, cx))))
                .child(t(if busy { "build.ups.deleting" } else if sure { "build.ups.sureDelete" } else { "common.delete" }))
        });
        div().ml(p(12.0)).map(|d| if hand::own() { d.mr(p(12.0)) } else { d.pr(p(12.0)) }).pt(p(10.0)).pb(p(11.0)).child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(p(10.0))
                .gap_y(p(4.0))
                .text_color(c("txt3"))
                .text_size(p(12.0))
                .child(div().flex().items_center().gap(p(6.0)).text_color(health_color(k)).font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).child(health_icon(k, 14.0, health_color(k))).child(t(&format!("build.hp.{k}"))))
                .child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(u.by.as_ref().map(|b| b.handle()).unwrap_or_else(|| t("build.someone"))))
                .child(div().id(("up-at", uid as usize)).css_font(orbiterm_ui::mono(), 12.0).tooltip(orbiterm_ui::tip(full(&u.at))).child(ago(&u.at)))
                .children(del),
        ).child(div().mt(p(5.0)).text_color(c("hi")).text_size(p(13.0)).line_height(relative(1.5)).child(u.body.clone()))
    }

    fn composer_box(&mut self, cx: &mut Context<Self>) -> Div {
        self.composer.update(cx, |s, _| s.set_editor_style(orbiterm_ui::hand::typed(InputEditorStyle { foreground: c(if self.posting { "txt2" } else { "hi" }), muted_foreground: c("txt3"), background: black().opacity(0.004), border: black().opacity(0.004), caret: c("hi"), ..InputEditorStyle::default() })));
        let text = self.composer.read(cx).value().to_string();
        let n = text.encode_utf16().count();
        let empty = text.trim().is_empty();
        let phone = self.phone;
        let seg = |k: &'static str, this: &Self, cx: &mut Context<Self>| {
            let on = this.draft_status == k;
            let hc = health_color(k);
            div()
                .id(k)
                .flex_grow(1.0)
                .flex_basis(relative(0.0))
                .min_w_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(p(6.0))
                .min_h(p(32.0))
                .px(p(8.0))
                .rounded(p(7.0))
                .cursor_pointer()
                .text_size(p(if phone { 11.0 } else { 12.0 }))
                .when(phone, |d| d.flex_col().gap(p(3.0)).px(p(4.0)).py(p(5.0)).text_center())
                .font_weight(FontWeight::SEMIBOLD)
                .aria_label(t(&format!("build.hp.{k}")))
                .map(|d| match on {
                    true if hand::own() => d.text_color(hc).font_weight(FontWeight::BOLD).as_chosen_word(),
                    true => d.bg(ca("accent", 0.14)).shadow(edge(hc)).text_color(c("hi")),
                    false => d.group("seg").text_color(c("txt2")).hover(|s| if hand::own() { s.bg(hand::touch(0.0)).text_color(hand::on()) } else { s.text_color(c("hi")) }),
                })
                .when(hand::own() && k != "on_track", |d| d.border_l_1().border_color(orbiterm_ui::hair()))
                .child(health_icon(k, 14.0, if on && hand::blocks() { c("ink") } else if on { hc } else { c("txt2") }))
                .child(t(&format!("build.hp.{k}")))
                .on_click(cx.listener(move |this, _, _, cx| this.set_status(k, cx)))
        };
        // ← → go through the three once one of them was clicked, as radio buttons do.
        let segs = div().id("ups-status").aria_label(t("build.ups.how")).track_focus(&self.segs).on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| window.focus(&this.segs, cx))).on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
            let step = match ev.keystroke.key.as_str() {
                "left" | "up" => 2,
                "right" | "down" => 1,
                _ => return,
            };
            cx.stop_propagation();
            let all = ["on_track", "at_risk", "off_track"];
            let at = all.iter().position(|k| *k == this.draft_status).unwrap_or(0);
            this.set_status(all[(at + step) % 3], cx);
        })).flex().mt(p(10.0)).when(!hand::own(), |d| d.gap(p(2.0)).p(p(2.0))).rounded(p(9.0)).bg(hand::well(0.35)).children(["on_track", "at_risk", "off_track"].map(|k| seg(k, self, cx)));
        let post = {
            let off = self.posting || empty;
            let b = bld_btn("post-update", t(if self.posting { "build.ups.posting" } else { "build.ups.post" }), if off { Btn::FilledOff } else { Btn::Filled });
            if off { b } else { b.on_click(cx.listener(|this, _, window, cx| this.post_update(window, cx))) }
        };
        card()
            .mb(p(8.0))
            .px(p(12.0))
            .pt(p(10.0))
            .pb(p(12.0))
            .child(
                div()
                    .w_full()
                    // Three lines of 19.5 px.
                    .min_h(p(78.5))
                    .px(p(11.0))
                    .py(p(9.0))
                    .rounded(p(8.0))
                    .border_1()
                    .border_color(match self.writing {
                        true => either(c("accent"), hand::on()),
                        false => either(ca("accent", 0.13), orbiterm_ui::line()),
                    })
                    .bg(hand::well(0.35))
                    .as_field()
                    .flex()
                    .children(hand::prompt(false))
                    .text_size(p(13.0))
                    .line_height(relative(1.5))
                    // What is being posted stays as it is.
                    .relative()
                    .id("ups-compose")
                    .aria_label(t("build.ups.aria"))
                    .child(div().flex_1().min_w_0().child(Textarea::new(&self.composer)))
                    .when(self.posting, |d| d.child(div().absolute().inset_0().occlude())),
            )
            .child(segs)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(p(10.0))
                    .mt(p(10.0))
                    .child(div().mr_auto().text_color(if n >= MAX { either(c("accent"), c("warn")) } else { c("txt3") }).css_font(orbiterm_ui::mono(), 12.0).child(if n + 100 >= MAX { format!("{n}/{MAX}") } else { String::new() }))
                    .child(post),
            )
    }

    // ----- the reward -----

    fn reward_card(&mut self, it: &Job, board: &Board, cx: &mut Context<Self>) -> Stateful<Div> {
        let pr = it.has_pr();
        let merges = board.me.merges.max(1);
        let tier = if merges >= 25 { 4 } else if merges >= 10 { 3 } else if merges >= 3 { 2 } else { 1 };
        let metal = ["bronze", "silver", "gold", "diamond"][tier - 1];
        let link = it.pr_link();
        div()
            .id("reward")
            .w(p(416.0))
            .max_w_full()
            .px(p(28.0))
            .pt(p(28.0))
            .pb(p(24.0))
            .rounded(p(18.0))
            .map(|d| if hand::own() { d.border_1().as_sheet(c("accent")) } else { d.bg(c("panel")).shadow(sheet_shadow(c("accent"), 1.5)) })
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .relative()
            .overflow_hidden()
            // The flames at the card's foot (fire.js `burn`, 80 px tall, 2 s).
            // Nothing burns where less motion is asked for.
            .when(!cx.reduce_motion(), |d| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(relative(0.55))
                        .child(orbiterm_flame::flame(("reward-fire", it.id as usize), false, 80.0, 10.0).life(2000.0))
                )
            })
            .aria_label(t(if pr { "build.reward.aria" } else { "build.reward.shippedAria" }))
            .child(label(&tp(if pr { "build.reward.label" } else { "build.reward.shippedLabel" }, &[("id", &it.id.to_string())])))
            .child(div().mt(p(5.0)).text_color(hand::heading(c("hi"))).text_size(p(20.0)).font_weight(FontWeight::BOLD).child(it.title.clone()))
            .when(pr, |d| {
                let shark = crate::inbox::art("shark", tier as i64, 6.0, cx);
                d.child(div().mt(p(16.0)).mb(p(9.0)).text_size(p(16.0)).child(shark))
                    .child(div().text_color(c("txt2")).text_size(p(13.0)).font_weight(FontWeight::SEMIBOLD).child(tp("build.reward.badge", &[("metal", &t(&format!("build.metal.{metal}")))])))
            })
            .child(div().mt(p(12.0)).text_color(c("txt2")).text_size(p(14.0)).line_height(relative(1.5)).child(t(if pr { "build.reward.body" } else { "build.reward.shippedBody" })))
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap(p(8.0))
                    .mt(p(20.0))
                    .when(pr, |d| d.child(bld_btn("reward-gh", t("build.reward.github"), Btn::Framed).on_click(move |_, _, cx| crate::common::open_url(&link, cx))))
                    .child(bld_btn("reward-ok", t("build.reward.nice"), Btn::Filled).on_click(cx.listener(|this, _, _, cx| this.close_reward(cx)))),
            )
    }
}

/// How far a task is, as a sign in the two themes: done, on it now, still to come.
fn own_step(k: usize, at: usize) -> Div {
    let sign = if k == at { Some(div().text_color(hand::on()).font_weight(FontWeight::BOLD).child("[>]")) } else { hand::check(k < at) };
    div().flex_none().w(p(25.0)).flex().when(hand::blocks(), |d| d.justify_center()).children(sign)
}

fn ups_note(text: String, tail: Option<impl IntoElement>) -> Div {
    card().p(p(12.0)).text_color(c("txt3")).text_size(p(13.0)).flex().items_center().gap(p(6.0)).child(text).children(tail)
}
