//! The page's frame: the bar, the dock of the cards, and the main column.
use super::*;

/// The glass of what floats over the page: the bar's controls and the dock.
pub(crate) fn glass(d: Div) -> Div {
    if hand::own() {
        return d.p_0().gap_0();
    }
    d.rounded_full().bg(ca("glass-top", 0.55)).shadow(glass_lights(0.16, 0.13, 0.35, (6.0, 20.0)))
}

/// A glass's edge, the light along its upper one, and its shadow: how far down that lies and how soft it is.
fn glass_lights(ring: f32, top: f32, dark: f32, (down, soft): (f32, f32)) -> Vec<BoxShadow> {
    vec![BoxShadow { offset: point(px(0.0), px(down)), ..light(black().opacity(dark), soft) }, cm::inner(1.0, 0.0, ca("accent", ring)), cm::inner(0.0, 1.0, Hsla::from(rgb(0xffecd6)).opacity(top))]
}

/// The picked one of a control.
pub(super) fn lit<T: Styled>(d: T) -> T {
    if hand::own() {
        return d.text_color(hand::on()).as_chosen_word();
    }
    d.shadow(vec![cm::inner(1.0, 0.0, ca("accent", 0.5)), cm::inner(0.0, 1.0, Hsla::from(rgb(0xffe2be)).opacity(0.32))]).bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.46), 0.0), linear_color_stop(ca("accent", 0.28), 1.0))).text_color(c("hi"))
}

/// A button inside one of the bar's controls.
pub(crate) fn part(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(r(1.875))
        .rounded_full()
        .whitespace_nowrap()
        .font_weight(either(FontWeight::SEMIBOLD, FontWeight::NORMAL))
        .text_color(c("txt2"))
        .cursor(pointer())
        .role(Role::Button)
        .tab_index(0)
        .hover(move |s| if !hand::own() { s.text_color(c("hi")) } else if on { s } else { s.text_color(hand::on()).bg(hand::touch(0.0)) })
        .focus_visible(|s| s.shadow(vec![cm::around(c("accent-soft"))]))
        .when(on, |d| lit(d).when(hand::own(), |d| d.font_weight(FontWeight::BOLD)))
}

impl Leaderboard {
    /// A pill of two choices with the picked one lit; the arrow keys change it too.
    pub(super) fn choice(&self, id: &'static str, label: String, options: [(String, String); 2], second: bool, pick: fn(&mut Self, bool, &mut Context<Self>), cx: &mut Context<Self>) -> Stateful<Div> {
        // The light under the picked one slides over to it (`--bd-spring`).
        let gone = if cx.reduce_motion() { f32::MAX } else { since(self.slid.filter(|s| s.0 == id).map(|s| s.1)) / 0.3 };
        let k = if gone >= 1.0 { 1.0 } else { let x = 8.6 * gone; 1.0 - (1.0 + x) * (-x).exp() };
        let at = if second { k } else { 1.0 - k };
        let thumb = div().absolute().inset(r(0.1875)).child(lit(div().absolute().top_0().bottom_0().w(relative(0.5)).left(relative(0.5 * at)).rounded_full()));
        glass(div().relative().flex_none().grid().grid_cols(2).p(r(0.1875)))
            .when(!hand::own(), |d| d.child(thumb))
            .id(id)
            .role(Role::RadioGroup)
            .aria_label(label)
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                if matches!(ev.keystroke.key.as_str(), "left" | "right") {
                    cx.stop_propagation();
                    pick(this, !second, cx);
                }
            }))
            .children(options.into_iter().enumerate().map(|(i, (text, hint))| {
                let on = (i == 1) == second;
                part((id, i), on && hand::own())
                    .transition(orbiterm_ui::motion::ms(150).only(&[Fading::Text]).calm())
                    .relative()
                    .when(on && !hand::own(), |d| d.text_color(c("hi")))
                    .when(i > 0 && hand::own(), |d| d.border_l_1().border_color(orbiterm_ui::hair()))
                    .min_w(r(4.75))
                    .px(r(0.875))
                    .role(Role::RadioButton)
                    .aria_toggled(if on { Toggled::True } else { Toggled::False })
                    .aria_label(text.clone())
                    .tooltip(tip(hint))
                    .on_click(cx.listener(move |this, _, _, cx| pick(this, i == 1, cx)))
                    .child(text)
            }))
    }

    /// The floating bar: what, when, who. In one column the middle has a line of its own.
    pub(super) fn bar(&self, one: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let (first, cur) = self.bounds();
        let wk = self.active_week();
        let is_week = !self.by_all;
        let (at_first, at_last) = (is_week && wk <= first, self.week.is_none() || wk >= cur);
        let (name, sub) = self.week_name(&wk);
        let what = self.choice("lb-what", t("leaderboard.rankBy"), [("XP".into(), t("leaderboard.tipXp")), (t("leaderboard.tokens"), t("leaderboard.tipTokens"))], self.tokens, Self::set_metric, cx);
        let everyone = t(if self.picked() { "leaderboard.everyonePicked" } else { "leaderboard.everyoneTip" });
        let who = self.choice("lb-who", t("leaderboard.who"), [(t("leaderboard.everyone"), everyone), (t("leaderboard.friends"), t("leaderboard.friendsTip"))], self.friends(), Self::set_friends, cx);
        let step = |id: &'static str, by: i64, glyph: &'static str, off: bool, hint: &str, cx: &mut Context<Self>| {
            let hint = t(hint);
            let b = div().id(id).group(id).flex().items_center().justify_center().size(r(1.875)).rounded_full().role(Role::Button).aria_label(hint.clone()).tooltip(tip(hint));
            let icon = icon(glyph, either(14.0, 8.0) / 12.5, if is_week && hand::blocks() { c("ink") } else { c("txt2") });
            if off {
                b.opacity(0.35).child(icon)
            } else {
                b.cursor(pointer()).tab_index(0).focus_visible(|s| s.shadow(vec![cm::around(c("accent-soft"))])).on_click(cx.listener(move |this, _, _, cx| this.step(by, cx))).child(icon.group_hover(id, |s| s.text_color(either(c("hi"), if is_week && hand::blocks() { white() } else { hand::on() }))))
            }
        };
        let ends = is_week && at_last;
        let week = div()
            .flex()
            .items_center()
            .rounded_full()
            .when(is_week, lit)
            .child(step("lb-prev", -1, PREV, at_first, if at_first { "leaderboard.firstWeek" } else { "leaderboard.prevWeek" }, cx))
            .child(
                part("lb-week", false)
                    .min_w(r(10.5))
                    .px(r(0.375))
                    .gap(r(0.375))
                    .aria_label(format!("{name} {sub}"))
                    .aria_toggled(if is_week { Toggled::True } else { Toggled::False })
                    .when(is_week && !hand::own(), |d| d.text_color(c("hi")))
                    // It lies on the picked part's ground.
                    .when(is_week && hand::own(), |d| d.bg(transparent_black()).text_color(if hand::blocks() { c("ink") } else { hand::on() }).font_weight(FontWeight::BOLD))
                    .on_click(cx.listener(|this, _, _, cx| this.set_all_time(false, cx)))
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| match ev.keystroke.key.as_str() {
                        "left" if !at_first => this.step(-1, cx),
                        "right" if !ends => this.step(1, cx),
                        _ => {}
                    }))
                    .child(name)
                    .when(!sub.is_empty(), |d| d.child(div().text_size(u(12.0)).font_weight(FontWeight::MEDIUM).text_color(if is_week && hand::blocks() { c("ink") } else { c(if is_week { either("accent-pale", "txt2") } else { "txt2" }) }).when(hand::own(), |d| d.font_weight(FontWeight::NORMAL)).child(sub))),
            )
            .child(step("lb-next", 1, NEXT, ends, if ends { "leaderboard.newestWeek" } else { "leaderboard.nextWeek" }, cx));
        let when = glass(div().flex().flex_none().items_center().gap(r(0.125)).p(r(0.1875))).id("lb-when").role(Role::Group).aria_label(t("leaderboard.when")).child(week).child(
            part("lb-all", self.by_all)
                .when(hand::own(), |d| d.border_l_1().border_color(orbiterm_ui::hair()))
                .px(r(0.875))
                .aria_toggled(if self.by_all { Toggled::True } else { Toggled::False })
                .aria_label(t("leaderboard.allTime"))
                .tooltip(tip(t("leaderboard.sinceTip")))
                .on_click(cx.listener(|this, _, _, cx| this.set_all_time(true, cx)))
                .child(t("leaderboard.allTime")),
        );
        let now = (is_week && !at_last).then(|| cm::round_button("lb-now", None, t("leaderboard.backNow"), false).h(r(1.875)).px(r(0.75)).text_size(u(12.0)).on_click(cx.listener(|this, _, _, cx| this.go_week(None, cx))));
        let mid = div().flex().flex_1().items_center().justify_center().gap(r(0.5)).min_w_0().child(when.backdrop(20.0, 1.6, px(999.0))).children(now);
        let bar = div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .flex()
            .gap_x(r(0.75))
            .gap_y(r(0.5))
            .px(r(1.0))
            .pt(r(0.75))
            .pb(r(1.5))
            // The table passing under it is blurred, and comes out of it towards its foot: a blur can't grow faint by itself, so
            // there it is a few stripes, each fainter than the one above.
            .when(!hand::own(), |d| d.child(div().absolute().top_0().left_0().right_0().h(relative(0.62)).backdrop(6.0, 1.0, px(0.0)))
            .children((0..4).map(|i| {
                let stripe = div().size_full().backdrop(6.0, 1.0, px(0.0));
                div().absolute().left_0().right_0().top(relative(0.62 + 0.095 * i as f32)).h(relative(0.095)).opacity(0.875 - 0.25 * i as f32).child(stripe)
            }))
            .child(faded(div().absolute().inset_0().bg(linear_gradient(180.0, linear_color_stop(ca("panel", 0.9), 0.56), linear_color_stop(ca("panel", 0.0), 1.0)))).edge(Edge::Bottom, |long| long * 0.38)));
        if one {
            bar.flex_col().child(div().flex().items_center().justify_between().child(what.backdrop(20.0, 1.6, px(999.0))).child(who.backdrop(20.0, 1.6, px(999.0)))).child(div().flex().child(mid))
        } else {
            bar.items_center().justify_between().child(what.backdrop(20.0, 1.6, px(999.0))).child(mid).child(who.backdrop(20.0, 1.6, px(999.0)))
        }
    }

    /// "#14 You": your row is out of sight, a pill at the foot brings you back to it.
    pub(super) fn dock(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let me = self.me().filter(|_| self.away)?;
        let gap = self.behind(&me).map_or_else(String::new, |g| format!(" · {g}"));
        let face = self.avatar(&me, 32.0, 16.0, cx);
        let pill = glass(div().flex().items_center().gap(r(0.625)).max_w_full().h(r(2.75)).pl(r(0.375)).pr(r(0.875)))
            .id("lb-dock")
            .map(|d| if hand::own() { d.gap(r(0.625)).pl(r(0.375)).pr(r(0.875)).as_sheet(orbiterm_ui::line()).hover(|s| s.border_color(hand::on())) } else { d.bg(c("panel").blend(ca("accent", 0.23))).shadow(glass_lights(0.5, 0.2, 0.5, (8.0, 24.0))) })
            .cursor(pointer())
            .text_color(c("hi"))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .role(Role::Button)
            .tab_index(0)
            .aria_label(format!("#{} {}", me.pos, t("leaderboard.youDock")))
            .focus_visible(|s| s.shadow(vec![cm::around(c("hi"))]))
            .on_click(cx.listener(|this, _, window, cx| this.go_to_me(window, cx)))
            .child(face)
            .child(div().font_family(orbiterm_ui::sysmono()).font_weight(either(FontWeight::EXTRA_BOLD, FontWeight::BOLD)).text_size(u(15.0)).text_color(c(either("hi", "amber"))).child(format!("#{}", me.pos)))
            .child(t("leaderboard.youDock"))
            .child(orbiterm_ui::one_line(format!("{} {}{gap}", self.score_text(&me), self.unit())).text_color(c(either("accent-pale", "txt2"))).font_weight(either(FontWeight::MEDIUM, FontWeight::NORMAL)))
            .child(icon(icons::CHEVRON_UP, either(0.9, 8.0 / orbiterm_ui::TEXT), c(either("hi", "amber"))));
        let rise = Animation::new(Duration::from_millis(300)).with_easing(cm::ease);
        Some(div().absolute().left_0().right_0().bottom(r(0.875)).px(r(1.0)).flex().justify_center().child(pill.backdrop(20.0, 1.6, px(999.0))).with_animation("lb-dock-in", rise, |d, k| d.opacity(k).bottom(r(0.125 + 0.75 * k))))
    }

    /// Both panes: the ranking and the week.
    pub(super) fn main(&mut self, one: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let rem = r(1.0).to_pixels(window.rem_size());
        let week_w = (self.width * 0.34).clamp(rem * 21.0, rem * 28.0);
        let tight = if one { self.width } else { self.width - week_w } < rem * 44.0;
        // Whether your own row is on the screen is known once the list has laid itself out.
        let look = {
            let this = cx.weak_entity();
            canvas(|_, _, _| (), move |_, _, _, cx| {
                let this = this.clone();
                cx.defer(move |cx| {
                    let _ = this.update(cx, |this, cx| {
                        let view = this.list.viewport_bounds();
                        this.head_tall = this.list.bounds_for_item(0).map_or(this.head_tall, |b| b.size.height);
                        let away = this.me_item.is_some_and(|ix| this.list.bounds_for_item(ix).is_none_or(|b| b.bottom() <= view.top() + px(60.0) || b.top() >= view.bottom() - px(8.0)));
                        if away != this.away {
                            this.away = away;
                            cx.notify();
                        }
                    });
                });
            })
            .absolute()
            .size_0()
        };
        let ranking = list(self.list.clone(), cx.processor(move |this, ix: usize, window, cx| this.item(ix, one, tight, window, cx))).scroll_bar(orbiterm_ui::scroll::thin()).size_full();
        // The list by what it holds: who, and for when.
        let when = if self.by_all { t("leaderboard.allTimeLower") } else { self.week_name(&self.active_week()).0 };
        let ranking = div().id("lb-list").role(Role::List).aria_label(format!("{}, {when}", t(if self.friends() { "leaderboard.youAndFriends" } else { "leaderboard.everyoneLabel" }))).size_full().child(ranking);
        let rank = div().relative().flex_1().min_w_0().min_h_0().when(hand::own() && !one, |d| d.pt(r(3.25))).child(ranking).child(look).children(self.dock(cx));
        let week = self.week_pane(one, if one { self.width } else { week_w }, window, cx);
        let pane = div().id("lb-week-pane").flex_none().overflow_y_scroll().scroll_bar(orbiterm_ui::scroll::thin()).track_scroll(&self.week_scroll).child(week);
        if one {
            div().size_full().flex().flex_col().child(pane.w_full().max_h(relative(0.62)).border_b_1().border_color(orbiterm_ui::hair())).child(rank).into_any_element()
        } else {
            // `radial-gradient(120% 46% at 50% 0%, …)`, which stays where it is while the cards pass over it.
            let ground = orbiterm_ui::gradient::spot(ca("accent", 0.1), (0.5, 0.0), orbiterm_ui::gradient::Far::Parts(1.2, 0.46), 0.7);
            let side = div().relative().flex_none().w(week_w).h_full().border_l_1().border_color(orbiterm_ui::hair()).map(|d| if hand::own() { d.pt(r(3.25)).when(hand::blocks(), |d| d.bg(ca("rule", 0.03))) } else { d.child(ground) }).child(pane.relative().size_full());
            div().size_full().flex().child(rank).child(side).into_any_element()
        }
    }
}
