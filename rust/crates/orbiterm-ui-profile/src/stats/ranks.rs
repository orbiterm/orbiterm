//! "How XP and ranks work", at the foot of your own profile.

use super::*;
use orbiterm_ui::hand::Pieces;
use orbiterm_ui::shape::pointer;
use std::time::Duration;

/// A rank you have, and with `HOLLOW` one you will have.
const GEM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 13 13"><rect x="2" y="2" width="9" height="9" rx="2" transform="rotate(45 6.5 6.5)" fill="#000"/></svg>"##;
const HOLLOW: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 13 13"><rect x="2.75" y="2.75" width="7.5" height="7.5" rx="1.25" transform="rotate(45 6.5 6.5)" fill="none" stroke="#000" stroke-width="1.5"/></svg>"##;
/// The mark before its title, as it stands folded.
const TURN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 6 6"><path d="M0.9 1.8 5.1 3.9 0.9 6z" fill="#000"/></svg>"##;

/// The title that folds it out: `open` once somebody has pressed it.
fn how_title(open: Option<bool>, cx: &App) -> Stateful<Div> {
    let out = open == Some(true);
    let turned = move |mark: Svg, k: f32| mark.with_transformation(Transformation::rotate(percentage(0.25 * if out { k } else { 1.0 - k })));
    if hand::own() {
        let row = div().id("how-xp").self_start().flex().items_center().gap(u(8.0)).min_h(u(28.0)).cursor(pointer()).text_color(c("txt2")).hover(|s| s.text_color(hand::on())).role(Role::Button).tab_index(0);
        return row.focus_visible(|s| s.text_color(hand::on())).aria_label(t("profile.how.title")).aria_expanded(out).child(hand::fold_sign(out)).child(t("profile.how.title"));
    }
    let mark = svg().data(TURN.as_bytes()).size(u(6.0)).text_color(c("accent"));
    let mark = if open.is_none() || cx.reduce_motion() {
        turned(mark, 1.0).into_any_element()
    } else {
        mark.with_animation(("how-turn", out as usize), Animation::new(Duration::from_millis(140)).with_easing(orbiterm_ui::ease::ease), turned).into_any_element()
    };
    div()
        .id("how-xp")
        .self_start()
        .flex()
        .items_center()
        .gap(u(8.0))
        .min_h(u(28.0))
        .rounded(u(2.0))
        .line_height(u(18.0))
        .cursor(pointer())
        .text_color(c("txt2"))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.text_color(c("hi")))
        .role(Role::Button)
        .tab_index(0)
        .focus_visible(|s| s.shadow(vec![common::around(c("accent"))]))
        .aria_label(t("profile.how.title"))
        .aria_expanded(out)
        .child(div().size(u(6.0)).flex_none().child(mark))
        .child(t("profile.how.title"))
}

/// One rank of the list: behind you, yours, or still to come.
fn rank_row(k: &xp::Rank, level: i64, cx: &mut App) -> Div {
    let (behind, yours) = (level > k.to, (k.from..=k.to).contains(&level));
    let (raw, seen) = (((k.color.0 as u32) << 16) | ((k.color.1 as u32) << 8) | k.color.2 as u32, if behind || yours { 1.0 } else { 0.55 });
    let color: Hsla = rgb(raw).into();
    let gem = if behind || yours { common::shining(GEM, (13.0, 13.0), raw, 3.4, raw, 0.7, cx).into_any_element() } else { svg().data(HOLLOW.as_bytes()).size(u(13.0)).text_color(color.opacity(0.6 * seen)).into_any_element() };
    let end = if behind { "✓".to_owned() } else if yours { t("profile.how.you") } else { String::new() };
    let quiet = c("dim").opacity(seen);
    let levels = tp("profile.how.levels", &[("from", &k.from.to_string()), ("to", &k.to.to_string())]);
    if hand::own() {
        let ink = if yours { hand::on() } else if behind { c("txt") } else { c("txt3") };
        let square = div().flex_none().size(u(8.0)).border_1().border_color(color).when(behind || yours, |d| d.bg(color));
        let row = div().flex().items_center().gap(u(10.0)).h(u(28.0)).px(u(8.0)).line_height(u(18.0)).when(yours, |d| d.as_your_row()).child(square);
        return row
            .child(div().flex_1().min_w_0().text_color(ink).font_weight(if yours { FontWeight::BOLD } else { FontWeight::NORMAL }).child(k.name()))
            .child(div().flex_none().text_size(u(12.0)).text_color(if yours { c("hi") } else { c("txt3") }).child(levels))
            .child(div().min_w(u(34.0)).flex_none().text_right().whitespace_nowrap().text_color(if yours { hand::on() } else { c("green") }).font_weight(FontWeight::BOLD).child(end));
    }
    div()
        .flex()
        .items_center()
        .gap(u(10.0))
        .h(u(28.0))
        .px(u(8.0))
        .rounded(u(5.0))
        .line_height(u(18.0))
        .when(yours, |d| d.bg(color.opacity(0.12)))
        .child(div().w(u(12.0)).flex_none().child(div().ml(u(-2.0)).size(u(13.0)).child(gem)))
        .child(div().flex_1().min_w_0().text_color(if yours { color } else if behind { c("txt") } else { quiet }).font_weight(FontWeight::BOLD).child(k.name()))
        .child(div().flex_none().text_size(u(11.7)).text_color(if yours { c("hi") } else { quiet }).child(levels))
        .child(div().w(u(34.0)).flex_none().text_right().whitespace_nowrap().text_color(color).font_weight(FontWeight::BOLD).child(end))
}

/// Folded until `open`, which is `None` as long as nobody has touched it.
pub fn how_xp(level: i64, goal: i64, open: Option<bool>, narrow: bool, toggle: impl Fn(&mut Window, &mut App) + 'static, cx: &mut App) -> Div {
    let col = div().flex().flex_col().pt(u(4.0)).font_family(sans()).text_size(u(13.0)).child(how_title(open, cx).on_click(move |_, window, cx| toggle(window, cx)));
    if open != Some(true) {
        return col;
    }
    let ranks = div().flex().flex_col().gap(u(2.0)).children(xp::RANKS.iter().map(|k| rank_row(k, level, cx)).collect::<Vec<_>>());
    let rule = |text: String| div().relative().pl(u(18.0)).line_height(u(20.0)).text_color(c("txt2")).child(div().absolute().left(u(2.5)).top(u(8.0)).size(u(hand::either(5.0, 4.0))).rounded_full().bg(c(hand::either("accent", "txt3")))).child(text);
    let rules = div()
        .flex()
        .flex_col()
        .gap(u(6.0))
        .child(rule(t("profile.how.r1")))
        .child(rule(t("profile.how.r2")))
        .child(rule(t("profile.how.r3")))
        .child(rule(tp("profile.how.r4", &[("goal", &goal.to_string())])))
        .child(rule(t("profile.how.r5")));
    let part = |head: Div, body: Div| div().flex().flex_col().min_w_0().when(!narrow, |d| d.flex_1()).gap(u(11.0)).child(head).child(body);
    col.child(div().flex().mt(u(16.0)).map(|d| if narrow { d.flex_col().gap(u(16.0)) } else { d.gap(u(32.0)) }).child(part(heading(t("profile.how.ranks"), None), ranks)).child(part(heading("XP", None), rules)))
}
