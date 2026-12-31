//! The podium of the first three, and the one nobody stands on yet. cloud.js `boardChampHTML`, `emptyBoardHTML`.

use crate::board_rank::{friend_mark, hsla, metal, tag_text, you_pill, GOLD};
use crate::common::{self as cm, r, rank_color, u};
use crate::flame;
use crate::leaderboard::{since, Leaderboard, Row};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::glow::glow;
use orbiterm_ui::hand::{self, either, letters};
use orbiterm_ui::motion::toward;
use orbiterm_ui::notice::light;
use orbiterm_ui::person::{Mark, admin_mark};
use orbiterm_ui::shape::{pointer, spaced};
use orbiterm_ui::{c, ca, line, one_line, sysmono, tip};
use std::time::Duration;

const CROWN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 18"><path fill="#000" d="M2 16h20l1.2-11-5.6 4.6L12 1 6.4 9.6.8 5z"/></svg>"##;
const OFFLINE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M7 18a4 4 0 0 1-.6-7.95A5.5 5.5 0 0 1 17 9.2 4.4 4.4 0 0 1 17.5 18M3 3l18 18"/></svg>"##;
/// The ring an ember goes round on, over the empty first place.
const ORBIT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 84 84"><circle cx="42" cy="42" r="36" fill="none" stroke="#000" stroke-dasharray="3 3"/></svg>"##;
const EMBER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 84 84"><circle cx="42" cy="6" r="5" fill="#000"/></svg>"##;

impl Leaderboard {
    /// What a screen reader hears of one of the first three.
    fn champ_label(&self, u_: &Row, place: usize, name: &str) -> String {
        let (anon, fire) = (u_.id.is_empty(), self.fire(u_));
        let (_, rank) = self.level_and_rank(u_);
        let standing = tp(
            "leaderboard.champAria",
            &[
                ("place", &t(["leaderboard.first", "leaderboard.second", "leaderboard.third"][place - 1])),
                ("name", name),
                ("you", &if u_.me { t("leaderboard.youAria") } else { String::new() }),
                ("level", &u_.level.to_string()),
                ("rank", &rank),
                ("score", &format!("{} {}", self.score_text(u_), self.unit())),
            ],
        );
        [Some(standing), (fire > 0).then(|| flame::words(fire)), (!anon).then(|| t("leaderboard.opens"))].into_iter().flatten().collect::<Vec<_>>().join(". ")
    }

    /// One of the first three on the podium.
    fn champ(&mut self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let u_ = self.all[place - 1].clone();
        let anon = u_.id.is_empty();
        let first = place == 1;
        let (level, rank) = self.level_and_rank(&u_);
        let metal = metal(place);
        let fire = self.fire(&u_);
        let side = if first { 80.0 } else { 60.0 };
        let radius = if first { 19.0 } else { 15.0 };
        let badge = self.badge(&u_, if first { 38.0 } else { 30.0 }, cx);
        let name = if anon { t("leaderboard.anon") } else { u_.name.clone() };
        let face = div()
            .relative()
            .size(u(side))
            .p(u(2.0))
            .rounded(u(radius))
            .map(|d| if hand::own() { d.border_1().border_color(metal) } else { d.bg(linear_gradient(155.0, linear_color_stop(metal, 0.0), linear_color_stop(metal.opacity(0.3), 1.0)))
            .shadow(vec![BoxShadow { offset: point(px(0.0), px(8.0)), ..light(black().opacity(0.4), 16.0) }, light(metal.opacity(0.32), 20.0)]) })
            .child(self.avatar(&u_, side - 4.0, radius - 2.0, cx))
            .children(badge.map(|b| div().absolute().right(u(if first { -11.0 } else { -9.0 })).bottom(u(-8.0)).child(b)));
        let number = self.score_text(&u_);
        let score = div()
            .id(("champ-score", place))
            .flex()
            .items_baseline()
            .gap(r(0.25))
            .mt(r(0.3125))
            .whitespace_nowrap()
            .font_family(sysmono())
            .font_weight(either(FontWeight::EXTRA_BOLD, FontWeight::BOLD))
            .child(if hand::own() {
                let number = div().text_color(c(if first { "amber" } else { "hi" })).text_size(u(if first { 26.0 } else { 18.0 })).line_height(relative(1.2)).child(number.clone());
                if let Some(own) = hand::digits(if first { 30.0 } else { 18.0 }) { own(number) } else { number }
            } else if first { cm::molten(number.clone(), 26.0, (1.2, -0.035), (3.0, 14.0, 0.4)) } else { div().text_color(c("hi")).text_size(u(18.0)).line_height(relative(1.2)).child(spaced(&number, -0.02)) })
            .child(self.unit_small())
            .when_some(self.exact(&u_), |d, n| d.tooltip(tip(n)));
        let label = self.champ_label(&u_, place, &name);
        let landed = if cx.reduce_motion() { 1.0 } else { ((since(self.entered) - [0.0, 0.06, 0.12][place - 1]) / 0.54).clamp(0.0, 1.0) };
        // A little too far, then back.
        let pop = 1.0 + 1.95 * (landed - 1.0).powi(3) + 0.95 * (landed - 1.0).powi(2);
        let top = div()
            .relative()
            .opacity((landed * 2.0).min(1.0))
            .flex()
            .flex_col()
            .items_center()
            .w_full()
            .min_w_0()
            .px(r(0.5))
            .pt(r(0.5))
            .pb(r(0.625))
            .when(first, |d| d.child(if hand::own() { div().child(orbiterm_ui::picture(CROWN).size(u(24.0)).text_color(metal)) } else { div().child(cm::shining(CROWN, (24.0, 18.0), GOLD, 6.0, GOLD, 0.7, cx)) }.mb(r(0.25))))
            .child(face)
            .child(champ_names(&u_, name, first, fire, cx))
            .child(div().flex().items_center().gap(r(0.375)).mt(px(1.0)).text_color(letters(rank_color(u_.level))).text_size(u(12.0)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(format!("{level} · {rank}")).when(u_.me, |d| d.child(you_pill())))
            .child(score);
        // It comes a little towards the pointer.
        let lift = if self.over == Some(place) && !anon && !hand::own() { 0.1875 } else { 0.0 };
        let top = toward(("champ-lift", place), lift, Duration::from_millis(200), move |lift| top.top(r(0.75 * (1.0 - pop) - lift)).into_any_element()).curve(orbiterm_ui::ease::rest).calm();
        let id = u_.id.clone();
        div()
            .id(("champ", place))
            .group("champ")
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over || this.over == Some(place) {
                    this.over = over.then_some(place);
                    cx.notify();
                }
            }))
            .flex_1()
            .when(first, |d| d.flex_grow(1.12))
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .rounded_t(r(1.0))
            .role(Role::Button)
            .aria_label(label)
            .when(!anon, |d| {
                d.cursor(pointer())
                    .track_focus(&self.focus_of(&u_.id, cx).tab_stop(true).tab_index(0))
                    .focus_visible(|s| s.shadow(vec![cm::around(c("accent-soft"))]))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_person(&id, window, cx)))
            })
            .child(top)
            .child(podium(place, metal, fire))
            .into_any_element()
    }

    /// The first three on a lit stage.
    pub(crate) fn stage(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        // `radial-gradient(60% 78% at 50% 100%, …)`: gold going over into the accent.
        let lit = orbiterm_ui::gradient::radial((0.5, 1.0), orbiterm_ui::gradient::Far::Parts(0.6, 0.78), vec![(0.0, hsla(GOLD).opacity(0.2)), (0.55, ca("accent", 0.07)), (0.72, ca("accent", 0.0))], 0.0);
        let behind = div().absolute().top(relative(0.12)).bottom_0().left(relative(-0.06)).right(relative(-0.06)).child(lit);
        let edge = |from: f32, to: f32| div().w(relative(0.22)).h(px(1.0)).bg(linear_gradient(90.0, linear_color_stop(ca("accent-soft", from), 0.0), linear_color_stop(ca("accent-soft", to), 1.0)));
        div()
            .id("lb-stage")
            .role(Role::Group)
            .aria_label(t("leaderboard.firstThree"))
            .relative()
            .max_w(r(44.0))
            .mx_auto()
            .mb(r(1.25))
            .px(r(0.75))
            .pt(r(0.25))
            .when(!hand::own(), |d| d.child(behind))
            .child(div().relative().flex().items_end().gap(r(either(0.375, 0.0))).child(self.champ(2, cx)).child(self.champ(1, cx)).child(self.champ(3, cx)))
            .child(if hand::own() { div().absolute().left_0().right_0().bottom_0().h(px(1.0)).bg(line()) } else { div().absolute().left_0().right_0().bottom_0().flex().shadow(vec![light(ca("accent", 0.5), 12.0)]).child(edge(0.0, 0.55)).child(div().flex_1().h(px(1.0)).bg(ca("accent-soft", 0.55))).child(edge(0.55, 0.0)) })
    }

    /// The podium nobody stands on: an ember goes round over the first place; `off`: a struck-out cloud.
    pub(crate) fn ghost(&self, off: bool, cx: &App) -> Div {
        let step = |n: &'static str, high: f32, place: usize| {
            let m = metal(place);
            if hand::own() {
                let m = if off { hsla(0xb0a8c8) } else { m };
                let edge = m.opacity(0.7);
                let step = div().relative().flex().items_center().justify_center().w(r(5.5)).h(r(high)).border_1().border_b_0().border_dashed().border_color(edge).when(place == 2, |d| d.border_r_0()).when(place == 3, |d| d.border_l_0());
                return step.text_color(m).font_family(sysmono()).font_weight(FontWeight::BOLD).text_size(u(20.0)).child(hand::shading(m.opacity(0.16))).child(div().relative().child(n));
            }
            div()
                .flex()
                .items_center()
                .justify_center()
                .w(r(5.5))
                .h(r(high))
                .rounded_t(r(0.75))
                .border_1()
                .border_b_0()
                .border_color(m.opacity(0.22))
                .bg(linear_gradient(180.0, linear_color_stop(m.opacity(0.2), 0.0), linear_color_stop(m.opacity(0.03), 1.0)))
                .text_color(m.opacity(0.7))
                .font_family(sysmono())
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_size(u(20.0))
                .child(n)
        };
        let over = |side: f32| div().absolute().top(u(2.0)).left_0().right_0().flex().justify_center().child(div().relative().flex().items_center().justify_center().size(u(side)));
        let above = if hand::own() {
            let sign = if off {
                div().child(orbiterm_ui::picture(OFFLINE).size(u(24.0)).text_color(c("txt3")))
            } else {
                div().flex().items_center().justify_center().size(u(48.0)).border_1().border_dashed().border_color(line()).text_color(c("amber")).font_weight(FontWeight::BOLD).text_size(u(20.0)).child("?")
            };
            div().absolute().top(u(20.0)).left_0().right_0().flex().justify_center().child(sign)
        } else if off {
            over(84.0).child(svg().absolute().top(u(16.0)).data(OFFLINE.as_bytes()).size(u(36.0)).text_color(c("txt3")))
        } else {
            let round = TimedTransformation::rotation(Duration::from_secs(9), Transformation::default()).with_max_fps(30.0);
            let part = |data: &str, color: Hsla| svg().absolute().top_0().data(data.as_bytes()).size(u(84.0)).text_color(color).when(!cx.reduce_motion(), |s| s.with_timed_transformation(round));
            over(84.0).child(part(ORBIT, ca("accent", 0.35))).child(part(EMBER, hsla(0xff9a1f)))
        };
        let edge = |from: f32, to: f32| div().flex_1().h(px(1.0)).bg(linear_gradient(90.0, linear_color_stop(ca("accent-soft", from), 0.0), linear_color_stop(ca("accent-soft", to), 1.0)));
        div()
            .relative()
            .h(r(9.5))
            .flex()
            .items_end()
            .gap(r(0.375))
            .child(div().flex().items_end().gap(r(either(0.375, 0.0))).when(off && !hand::own(), |d| d.opacity(0.5)).child(step("2", 3.25, 2)).child(step("1", 4.75, 1)).child(step("3", 2.25, 3)))
            .child(div().absolute().left(r(-2.0)).right(r(-2.0)).bottom_0().map(|d| if hand::own() { d.h(px(1.0)).bg(line()) } else { d.flex().child(edge(0.0, 0.5)).child(edge(0.5, 0.0)) }))
            .child(above)
    }
}

/// The name of one of the first three with its marks.
fn champ_names(u_: &Row, name: String, first: bool, fire: i64, cx: &mut App) -> Div {
    let anon = u_.id.is_empty();
    div()
        .flex()
        .map(|d| if hand::own() { d.items_center() } else { d.items_baseline() })
        .justify_center()
        .gap(r(0.3125))
        .max_w_full()
        .mt(r(0.625))
        .child(one_line(name).text_color(c("hi")).group_hover("champ", |s| s.text_color(either(c("hi"), hand::on()))).font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).text_size(u(if first { 17.0 } else { 15.0 })).line_height(relative(1.3)))
        .when(!anon, |d| d.child(tag_text(u_)))
        .when(u_.admin && !anon, |d| d.child(admin_mark(Mark::Small)))
        // They stand on the line a little higher than the letters.
        .when(u_.friend, |d| d.child(friend_mark().relative().top(u(either(-4.25, 0.0)))))
        .when(fire > 0, |d| d.child(flame::mark(fire, cx).relative().top(u(either(-4.25, 0.0)))))
}

/// The step one of the first three stands on, with its place on it.
fn podium(place: usize, metal: Hsla, fire: i64) -> Div {
    let step = [56.0, 40.0, 28.0][place - 1];
    let number = place.to_string();
    let burns = |d: Div| {
        let reach = ([40.0f32, 30.0, 22.0][place - 1] / if fire >= 2 { 1.45 } else { 1.0 }).round();
        d.child(flame::flame(("podium-fire", place), fire >= 2, reach, if reach > 15.0 { 8.0 } else { 7.0 }).opacity(0.85).fade_top(0.45))
    };
    if hand::own() {
        let (ground, ink) = if hand::blocks() { (metal, c("ink")) } else { (c("bg"), metal) };
        let size = [26.0, 20.0, 17.0][place - 1];
        let figure = div().relative().px(u(size * 0.4)).bg(ground).text_color(ink).font_family(sysmono()).font_weight(FontWeight::BOLD).text_size(u(size)).line_height(relative(1.2)).child(number);
        return div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .w_full()
            .h(u(step))
            .overflow_hidden()
            .map(|d| if hand::blocks() { d.border_t_2().border_color(metal) } else { d.border_1().border_b_0().border_color(metal.opacity(0.75)).when(place == 2, |d| d.border_r_0()).when(place == 3, |d| d.border_l_0()) })
            .child(hand::shading(metal.opacity(if hand::blocks() { 0.42 } else { 0.3 })))
            .when(fire > 0, burns)
            .child(figure);
    }
    let figure = div().relative().font_family(sysmono()).font_weight(FontWeight::EXTRA_BOLD).text_size(u([26.0, 20.0, 17.0][place - 1])).line_height(relative(1.2)).map(|d| {
        if fire > 0 {
            let dark = hsla(0x280c00);
            let near = div().absolute().inset_0().child(glow(number.clone(), 1.5, dark));
            d.text_color(white()).child(glow(number, 3.4, dark.opacity(0.85)).down(1.0)).child(near)
        } else {
            d.text_color(metal).child(glow(number, 10.0, metal.opacity(0.55)))
        }
    });
    div()
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .w_full()
        .h(u(step))
        .rounded_t(r(0.75))
        .overflow_hidden()
        .shadow(vec![cm::inner(1.0, 0.0, metal.opacity(0.3)), cm::inner(0.0, 1.0, white().opacity(0.24))])
        .bg(linear_gradient(180.0, linear_color_stop(c("panel").blend(metal.opacity(0.3)), 0.0), linear_color_stop(c("panel").blend(metal.opacity(0.05)), 1.0)))
        .when(fire > 0, burns)
        .child(figure)
}
