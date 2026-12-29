//! The leaderboard's left pane: the podium for the first three, the rows, and the page without a ranking (loading, offline,
//! nobody yet). cloud.js `rankHTML`, `boardChampHTML`, `boardRowHTML`, `emptyBoardHTML`.

use crate::common::{self as cm, ease, r, rank_color, u, upper};
use crate::leaderboard::{ai_color, ai_name, since, since_monday, week_days, Item, Leaderboard, Row, Shown, ROW};
use crate::{badges, flame};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::glow::glow;
use orbiterm_ui::notice::light;
use orbiterm_ui::motion::{ms, toward};
use orbiterm_ui::pages;
use orbiterm_ui::shape::{pointer, spaced};
use orbiterm_ui::{c, ca, fmt, hair, icons, one_line, sysmono, tip};
use orbiterm_ui::person::{Mark, admin_mark};
use std::time::Duration;

pub(crate) const GOLD: u32 = 0xf2b93b;
pub(crate) const SILVER: u32 = 0xc7d0d8;
pub(crate) const BRONZE: u32 = 0xc98a55;
pub(crate) const AI_ORDER: [&str; 4] = ["claude", "codex", "antigravity", "cursor"];

const CROWN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 18"><path fill="#000" d="M2 16h20l1.2-11-5.6 4.6L12 1 6.4 9.6.8 5z"/></svg>"##;
const FRIEND: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="5.5" r="2.5"/><path d="M1.5 13.5c.4-2.6 2.2-4 4.5-4s4.1 1.4 4.5 4"/><path d="M10.5 3.4a2.3 2.3 0 0 1 0 4.4M12.2 9.9c1.3.6 2.1 1.8 2.3 3.6"/></svg>"##;
const CHEVRON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 14" fill="none" stroke="#000" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="m1.5 1.5 5 5.5-5 5.5"/></svg>"##;
const OFFLINE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#000" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M7 18a4 4 0 0 1-.6-7.95A5.5 5.5 0 0 1 17 9.2 4.4 4.4 0 0 1 17.5 18M3 3l18 18"/></svg>"##;
/// The ring an ember goes round on, over the empty first place.
const ORBIT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 84 84"><circle cx="42" cy="42" r="36" fill="none" stroke="#000" stroke-dasharray="3 3"/></svg>"##;
const EMBER: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 84 84"><circle cx="42" cy="6" r="5" fill="#000"/></svg>"##;

pub(crate) fn hsla(hex: u32) -> Hsla {
    rgb(hex).into()
}

/// The pages' raised surface.
pub(crate) fn raise() -> Hsla {
    rgba(0xfff4e609).into()
}

/// Its edge (`--bd-hair`) and the light on its upper one (`--bd-edge`).
pub(crate) fn raised() -> Vec<BoxShadow> {
    vec![cm::inner(1.0, 0.0, ca("accent", 0.14)), cm::inner(0.0, 1.0, hsla(0xfff4e6).opacity(0.07))]
}

fn you_pill() -> Div {
    div().flex_none().px(r(0.4375)).py(px(1.0)).rounded_full().bg(c("accent")).text_color(c("ink")).text_size(u(10.0)).line_height(u(14.0)).font_weight(FontWeight::EXTRA_BOLD).child(spaced(&t("leaderboard.you"), 0.06, u(10.0)))
}

fn tag_text(u_: &Row) -> Div {
    div().flex_none().text_color(c("txt3")).font_family(sysmono()).font_weight(FontWeight::MEDIUM).text_size(u(12.0)).child(xp::tag_text(u_.tag))
}

fn friend_mark() -> Stateful<Div> {
    let word = t("leaderboard.friend");
    div().id("friend").flex_none().role(Role::Image).aria_label(word.clone()).tooltip(tip(word)).child(svg().data(FRIEND.as_bytes()).size(u(14.0)).text_color(c("accent-soft")))
}

/// A line that ends in an ellipsis, with parts of it in other colours.
fn line_of(text: String, marks: Vec<(std::ops::Range<usize>, HighlightStyle)>) -> Div {
    div().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(StyledText::new(text).with_highlights(marks))
}

/// A grey shape of something on its way. It breathes without the page being drawn again.
pub(crate) fn skeleton(cx: &App) -> Div {
    let breath = TimedTransformation::new(Duration::from_millis(1400)).from(Transformation::alpha(0.4)).to(Transformation::alpha(1.0)).with_easing(Easing::EaseInOut).alternate().with_max_fps(20.0);
    div().rounded(r(0.5)).bg(ca("accent", 0.14)).when(!cx.reduce_motion(), |d| d.with_timed_background_opacity(breath))
}

impl Leaderboard {
    fn level_and_rank(&self, u: &Row) -> (String, String) {
        (tp("cloud.id.lv", &[("level", &u.level.to_string())]), xp::rank(u.level).name().to_string())
    }

    /// The picture or the first letter, on the rank's colour; the green dot of someone at work now.
    pub(crate) fn avatar(&self, u_: &Row, side: f32, radius: f32, cx: &mut App) -> Div {
        let anon = u_.id.is_empty();
        let rc = rank_color(u_.level);
        let letter = if anon { "?".to_owned() } else { u_.name.trim().chars().next().map_or("?".to_owned(), |l| l.to_uppercase().to_string()) };
        let picture = u_.avatar.as_deref().filter(|_| !anon).and_then(|url| orbiterm_ui::pictures::picture(url, (side * 3.0) as u32, cx));
        let face = div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .rounded(u(radius))
            .overflow_hidden()
            .text_size(u(match side as i32 { 76 => 28.0, 56 => 22.0, _ => (side * 0.4).round() }))
            .font_weight(FontWeight::EXTRA_BOLD)
            .map(|d| match picture {
                Some(p) => d.child(img(p).size_full().rounded(u(radius)).object_fit(ObjectFit::Cover)),
                None if anon => d.bg(rgba(0xfff4e60d)).border_1().border_color(hair()).text_color(c("txt3")).child(letter),
                None => d.bg(linear_gradient(135.0, linear_color_stop(rc.opacity(0.7), 0.0), linear_color_stop(rc.opacity(0.25), 1.0))).text_color(c("hi")).child(glow(letter, 1.7, black().opacity(0.5)).down(1.0)),
            });
        let now = (self.is_live_week() && u_.working && !anon).then(|| {
            let shine = BoxShadow { spread_radius: px(-2.0), ..light(ca("green", 0.8), 8.0) };
            div().id("now").absolute().right(u(-5.0)).bottom(u(-5.0)).p(u(2.0)).rounded_full().bg(c("panel")).shadow(vec![shine]).tooltip(tip(t("leaderboard.codingNow"))).child(div().size(u(11.0)).rounded_full().bg(c("green")))
        });
        div().relative().flex_none().size(u(side)).child(face).children(now)
    }

    fn badge(&self, u_: &Row, side: f32, cx: &mut App) -> Option<Stateful<Div>> {
        let (id, tier) = u_.badge.as_ref()?;
        Some(badges::mini(id, *tier, side / 12.5, Some(&*u_.id).filter(|_| !u_.me), cx))
    }

    /// Their flame, on this week's XP board only.
    fn fire(&self, u_: &Row) -> i64 {
        if self.is_live_week() && !self.tokens && !u_.id.is_empty() { crate::staging::tier(u_.fire, u_.pos - 1) } else { 0 }
    }

    /// The exact number under a shortened one.
    fn exact(&self, u_: &Row) -> Option<String> {
        self.tokens.then(|| format!("{} {}", xp::num(u_.tokens), self.unit()))
    }

    /// The little bars of a week in a row: one bar a day, a dotted line for the days to come.
    fn spark(&self, ix: usize, u_: &Row) -> AnyElement {
        let place = div().w(r(5.25)).flex_none();
        if self.by_all || u_.id.is_empty() {
            return place.into_any_element();
        }
        let Some(days) = u_.days.as_ref() else {
            return place.id(("no-hours", ix)).text_center().text_color(c("faint")).text_size(u(12.0)).tooltip(tip(t("leaderboard.hoursHidden"))).child("\u{2014}").into_any_element();
        };
        let live = self.is_live_week();
        let vals = week_days(days, u_.days_end.as_deref(), live);
        let today = live.then(|| since_monday(u_.days_end.as_deref()) - 1);
        let top = if self.tokens { vals.iter().flatten().copied().max().unwrap_or(1).max(1) as f32 } else { 28_800.0 };
        place
            .flex()
            .items_end()
            .gap(r(0.125))
            .h(r(1.375))
            .children(vals.iter().enumerate().map(|(i, v)| match v {
                None => div().flex_1().h(px(2.0)).child(dots(ca("accent", 0.3))),
                Some(0) => div().flex_1().h(relative(0.09)).min_h(px(2.0)).rounded(px(1.0)).bg(ca("accent", 0.22)),
                Some(v) => div().flex_1().h(relative((*v as f32 / top).clamp(0.14, 1.0))).rounded(px(1.0)).bg(if Some(i) == today { c("amber") } else { ca("accent", 0.85) }),
            }))
            .into_any_element()
    }

    /// The second line: your distance to the next one, the level, the rank in its colour, and the hours or the AI.
    fn under(&self, u_: &Row, level: &str, rank: &str) -> (String, Vec<(std::ops::Range<usize>, HighlightStyle)>) {
        let (anon, live) = (u_.id.is_empty(), self.is_live_week());
        let gap = if u_.me { self.behind(u_).or_else(|| self.ahead(u_)) } else { None };
        let what = if anon {
            Some(t("leaderboard.anonNote"))
        } else if self.tokens {
            u_.top.as_ref().map(|(tool, model)| tp("leaderboard.mostly", &[("tool", ai_name(tool)), ("model", model)]))
        } else if self.by_all {
            u_.active.map(|a| tp("leaderboard.hoursInAll", &[("n", &xp::num((a as f64 / 3600.0).round() as i64))]))
        } else {
            u_.days.as_ref().map(|days| {
                let sum: i64 = week_days(days, u_.days_end.as_deref(), live).iter().flatten().sum();
                tp(if live { "leaderboard.durThisWeek" } else { "leaderboard.durThatWeek" }, &[("dur", &xp::dur(sum))])
            })
        };
        let mut under = String::new();
        let mut marks = Vec::new();
        if let Some(gap) = &gap {
            marks.push((0..gap.len(), HighlightStyle { color: Some(c("accent-soft")), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() }));
            under = format!("{gap} · ");
        }
        under += &format!("{level} · ");
        if !anon {
            marks.push((under.len()..under.len() + rank.len(), HighlightStyle { color: Some(rank_color(u_.level)), ..Default::default() }));
        }
        under += rank;
        if let Some(what) = what {
            under += &format!(" · {what}");
        }
        (under, marks)
    }

    /// Its place, and how far you have come or gone since the week before.
    fn row_place(&self, u_: &Row, tight: bool) -> Div {
        let (anon, live) = (u_.id.is_empty(), self.is_live_week());
        let moved = (u_.me && live && u_.pos > 3 && !self.week_just_began()).then(|| u_.prev.map_or(0, |p| p - u_.pos)).filter(|d| *d != 0).map(|d| {
            let hint = tp(if d > 0 { "leaderboard.moveUp" } else { "leaderboard.moveDown" }, &[("count", &d.abs().to_string())]);
            let text = format!("{} {}", if d > 0 { "▲" } else { "▼" }, d.abs());
            div().id("moved").text_color(c(if d > 0 { "green" } else { "txt3" })).font_family(cm::sans()).mt(px(1.0)).text_size(u(10.0)).line_height(u(12.0)).font_weight(FontWeight::BOLD).tooltip(tip(hint)).child(text)
        });
        let place_ink = c(if u_.me { "hi" } else if u_.pos <= 10 && !anon { "txt2" } else { "txt3" });
        div()
            .relative()
            .flex()
            .flex_col()
            .items_end()
            .flex_none()
            .w(r(if tight { 2.25 } else { 2.75 }))
            .child(div().text_color(place_ink).font_family(sysmono()).font_weight(FontWeight::BOLD).text_size(u(15.0)).line_height(u(18.0)).child(u_.pos.to_string()))
            .children(moved)
    }

    /// The first line: the name and its marks.
    fn row_names(&self, u_: &Row, cx: &mut Context<Self>) -> Div {
        let (anon, fire) = (u_.id.is_empty(), self.fire(u_));
        let name = one_line(if anon { t("leaderboard.anon") } else { u_.name.clone() }).text_size(u(15.0)).line_height(u(19.5));
        div()
            .flex()
            .items_center()
            .gap(r(0.375))
            .min_w_0()
            .map(|d| if anon { d.child(name.italic().font_weight(FontWeight::MEDIUM).text_color(c("txt3"))) } else { d.child(name.font_weight(FontWeight::SEMIBOLD).text_color(c(if u_.me { "hi" } else { "txt" })).group_hover("person", |s| s.text_color(c("hi")))).child(tag_text(u_)) })
            .when(u_.admin && !anon, |d| d.child(admin_mark(Mark::Row)))
            .when(u_.me, |d| d.child(you_pill()))
            .when(u_.friend, |d| d.child(friend_mark()))
            .children(self.badge(u_, 22.0, cx))
            .when(fire > 0, |d| d.child(flame::mark(fire, cx)))
            .when(u_.me && u_.anon, |d| d.child(div().id("hidden").flex_none().px(r(0.375)).rounded(u(4.0)).border_1().border_color(hair()).text_color(c("txt3")).text_size(u(11.0)).line_height(u(15.0)).tooltip(tip(t("leaderboard.hiddenTip"))).child(t("leaderboard.hidden"))))
    }

    /// What a screen reader hears of a row.
    fn row_label(&self, u_: &Row, rank: &str, score: &str) -> String {
        let who = if u_.me { t("leaderboard.youAria") } else if u_.friend { t("leaderboard.friendAria") } else { String::new() };
        let mut label = tp("leaderboard.rowAria", &[("pos", &u_.pos.to_string()), ("name", &u_.name), ("who", &who), ("level", &u_.level.to_string()), ("rank", rank), ("score", score)]);
        if self.is_live_week() && u_.working {
            label += &format!(", {}", t("leaderboard.codingNowAria"));
        }
        let fire = self.fire(u_);
        if fire > 0 {
            label += &format!(". {}", flame::words(fire));
        }
        label
    }

    fn row(&mut self, item: usize, ix: usize, tight: bool, cx: &mut Context<Self>) -> AnyElement {
        let u_ = self.all[ix].clone();
        let anon = u_.id.is_empty();
        let (level, rank) = self.level_and_rank(&u_);
        let score_words = format!("{} {}", self.score_text(&u_), self.unit());
        let fire = self.fire(&u_);
        let (under, marks) = self.under(&u_, &level, &rank);
        let score = div()
            .id(("score", ix))
            .relative()
            .flex()
            .flex_none()
            .justify_end()
            .items_baseline()
            .gap(r(0.25))
            .w(r(if tight { 6.5 } else { 7.0 }))
            .whitespace_nowrap()
            .child(div().text_color(c("hi")).font_family(sysmono()).font_weight(FontWeight::BOLD).text_size(u(16.0)).child(spaced(&self.score_text(&u_), -0.01, u(16.0))))
            .child(self.unit_small())
            .when_some(self.exact(&u_), |d, n| d.tooltip(tip(n)));

        // Coming in one after another, and sliding from the place it had a minute ago.
        let still = cx.reduce_motion();
        let into = if still { 1.0 } else { ease((since(self.entered) - 0.024 * item.min(10) as f32) / 0.26) };
        let slid = match &self.slide {
            Some((at, by)) if !still => by.get(&u_.id).map_or(0.0, |rows| rows * ROW * (1.0 - ease(since(Some(*at)) / 0.32))),
            _ => 0.0,
        };
        let row = div()
            .id(("row", ix))
            .group("person")
            .relative()
            .top(r(0.5 * (1.0 - into) + slid))
            .opacity(into)
            .flex()
            .items_center()
            .gap(r(0.75))
            .w_full()
            .h(r(3.5))
            .mt(r(0.125))
            .px(r(0.75))
            .rounded(r(0.875))
            .overflow_hidden()
            // the row's corners (0.875rem) cut the flame, as its overflow does in css
            .when(fire > 0, |d| d.child(div().absolute().left_0().right_0().bottom_0().h(r(1.625)).child(flame::flame(("row-fire", u_.pos as usize), fire >= 2, 13.0, 7.0).opacity(0.9).rounded(14.0))))
            .child(self.row_place(&u_, tight))
            .child(self.avatar(&u_, 40.0, 8.0, cx))
            .child(div().relative().flex_1().min_w_0().child(self.row_names(&u_, cx)).child(line_of(under, marks).mt(px(1.0)).text_color(c("txt3")).line_height(u(18.2))))
            .when(!tight, |d| d.child(div().relative().child(self.spark(ix, &u_))))
            .child(score)
            .child(div().relative().flex_none().w(r(1.0)).when(!anon, |d| d.child(svg().data(CHEVRON.as_bytes()).w(u(8.0)).h(u(14.0)).text_color(transparent_black()).transition(ms(120).calm()).group_hover("person", |s| s.text_color(c("txt3"))))));
        if anon {
            return row.aria_label(tp("leaderboard.anonRowAria", &[("pos", &u_.pos.to_string()), ("level", &u_.level.to_string()), ("score", &score_words)])).into_any_element();
        }
        let label = self.row_label(&u_, &rank, &score_words);
        let id = u_.id.clone();
        let ring = |ring: Option<Hsla>| ring.map(|c| cm::inner(1.0, 0.0, c)).into_iter().chain([cm::inner(0.0, 1.0, hsla(0xfff4e6).opacity(0.08))]).collect::<Vec<_>>();
        row.map(|d| if u_.me { d.shadow(ring(Some(ca("accent", 0.4)))).bg(linear_gradient(180.0, linear_color_stop(ca("accent", 0.22), 0.0), linear_color_stop(ca("accent", 0.11), 1.0))) } else { d.transition(ms(120).only(&[Fading::Background]).calm()).hover(|s| s.bg(ca("accent", 0.07))) })
            .cursor(pointer())
            .role(Role::Button)
            .aria_label(format!("{label}. {}", t("leaderboard.opens")))
            .track_focus(&self.focus_of(&u_.id, cx).tab_stop(true).tab_index(0))
            .focus_visible(|s| s.shadow(vec![cm::inner(2.0, 0.0, c("accent-soft"))]))
            .on_click(cx.listener(move |this, _, window, cx| this.open_person(&id, window, cx)))
            .into_any_element()
    }

    /// "XP" after a number.
    fn unit_small(&self) -> Div {
        div().text_color(c("txt3")).font_family(cm::sans()).text_size(u(11.0)).font_weight(FontWeight::SEMIBOLD).child(spaced(&self.unit(), 0.04, u(11.0)))
    }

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
        let metal = hsla([GOLD, SILVER, BRONZE][place - 1]);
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
            .bg(linear_gradient(155.0, linear_color_stop(metal, 0.0), linear_color_stop(metal.opacity(0.3), 1.0)))
            .shadow(vec![BoxShadow { offset: point(px(0.0), px(8.0)), ..light(black().opacity(0.4), 16.0) }, light(metal.opacity(0.32), 20.0)])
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
            .font_weight(FontWeight::EXTRA_BOLD)
            .child(if first { cm::molten(number.clone(), 26.0, (1.2, -0.035), (3.0, 14.0, 0.4)) } else { div().text_color(c("hi")).text_size(u(18.0)).line_height(relative(1.2)).child(spaced(&number, -0.02, u(18.0))) })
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
            .when(first, |d| d.child(cm::shining(CROWN, (24.0, 18.0), GOLD, 6.0, GOLD, 0.7, cx).mb(r(0.25))))
            .child(face)
            .child(champ_names(&u_, name, first, fire, cx))
            .child(div().flex().items_center().gap(r(0.375)).mt(px(1.0)).text_color(rank_color(u_.level)).text_size(u(12.0)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(format!("{level} · {rank}")).when(u_.me, |d| d.child(you_pill())))
            .child(score);
        // It comes a little towards the pointer.
        let lift = if self.over == Some(place) && !anon { 0.1875 } else { 0.0 };
        let top = toward(("champ-lift", place), lift, Duration::from_millis(200), move |lift| top.top(r(0.75 * (1.0 - pop) - lift)).into_any_element()).curve(orbiterm_ui::ease::rest).calm();
        let id = u_.id.clone();
        div()
            .id(("champ", place))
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
    fn stage(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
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
            .child(behind)
            .child(div().relative().flex().items_end().gap(r(0.375)).child(self.champ(2, cx)).child(self.champ(1, cx)).child(self.champ(3, cx)))
            .child(div().absolute().left_0().right_0().bottom_0().flex().shadow(vec![light(ca("accent", 0.5), 12.0)]).child(edge(0.0, 0.55)).child(div().flex_1().h(px(1.0)).bg(ca("accent-soft", 0.55))).child(edge(0.55, 0.0)))
    }

    fn columns(&self, tight: bool) -> Div {
        let span = match (self.tokens, self.by_all) {
            (true, true) => t("leaderboard.tokensEver"),
            (true, false) => t("leaderboard.tokens"),
            (false, true) => t("leaderboard.xpEver"),
            (false, false) => "XP".into(),
        };
        let days = if self.by_all { String::new() } else { upper(&t("leaderboard.monSun")) };
        let word = |text: &str| spaced(text, 0.1, u(11.0));
        div()
            .flex()
            .items_center()
            .gap(r(0.75))
            .px(r(0.75))
            .pb(r(0.375))
            // The rows' own space above comes to it.
            .mb(r(0.125))
            .border_b_1()
            .border_color(hair())
            .text_color(c("txt3"))
            .text_size(u(11.0))
            .font_weight(FontWeight::BOLD)
            .whitespace_nowrap()
            .child(div().w(r(if tight { 2.25 } else { 2.75 })).flex_none().flex().justify_end().child(word("#")))
            .child(div().w(r(2.5)).flex_none())
            .child(div().flex_1().child(word(&upper(&t("leaderboard.hacker")))))
            .when(!tight, |d| d.child(div().w(r(5.25)).flex_none().flex().justify_center().child(word(&days))))
            .child(div().w(r(if tight { 6.5 } else { 7.0 })).flex_none().flex().justify_end().child(word(&upper(&span))))
            .child(div().w(r(1.0)).flex_none())
    }

    pub(crate) fn item(&mut self, at: usize, one: bool, tight: bool, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let inner = match self.items.get(at).copied() {
            Some(Item::Head) => {
                let picker = self.tokens.then(|| self.tokens_picker(cx));
                let stage = (self.podium() > 0).then(|| self.stage(cx));
                div().pt(r(if one { 1.0 } else { 4.25 })).children(picker).children(stage).child(self.columns(tight)).into_any_element()
            }
            Some(Item::Gap(n)) => {
                let rule = || div().flex_1().h(px(1.0)).bg(hair());
                div().flex().items_center().gap(r(0.75)).mx(r(0.75)).my(r(0.375)).text_color(c("txt3")).text_size(u(12.0)).child(rule()).child(tp("leaderboard.more", &[("n", &n.to_string())])).child(rule()).into_any_element()
            }
            Some(Item::Row(i)) => self.row(at, i, tight, cx),
            Some(Item::Foot) => self.foot(cx).into_any_element(),
            None => return div().into_any_element(),
        };
        div().w_full().px(r(1.0)).child(div().w_full().max_w(r(52.0)).mx_auto().child(inner)).into_any_element()
    }

    fn foot(&mut self, cx: &mut Context<Self>) -> Div {
        let total = self.total();
        let more = self.far().then(|| {
            let label = if self.whole { t("leaderboard.showTop5") } else if total > 100 { t("leaderboard.showTop100") } else { tp("leaderboard.showAll", &[("n", &xp::num(total))]) };
            div().flex().justify_center().mt(r(1.0)).child(cm::round_button("lb-more", None, label, false).on_click(cx.listener(|this, _, _, cx| this.toggle_whole(cx))))
        });
        let line = |text: String| div().mt(r(1.0)).text_center().text_color(c("txt3")).child(text);
        let foot = div().pb(r(5.0)).children(more);
        if self.friends() && self.all.len() < 2 {
            return foot.child(line(t("leaderboard.addFriends")));
        }
        let absent = self.me().is_none().then(|| {
            line(t(match (self.tokens, self.pick.iter().any(|p| !p.is_empty())) {
                (true, true) => "leaderboard.absentTokensPick",
                (true, false) => "leaderboard.absentTokens",
                _ => "leaderboard.absentXp",
            }))
        });
        let mut note = if self.tokens { format!("{}: {}", t("leaderboard.tokens"), t("leaderboard.noteTokens")) } else { format!("XP: {}", t("leaderboard.noteXp")) };
        if !self.by_all {
            note += &format!(" · {}", t(if self.is_live_week() { "leaderboard.weekResets" } else { "leaderboard.final" }));
        }
        foot.children(absent).child(line(note))
    }

    /// Which AI the tokens board ranks: all, one, and a model or effort once one is picked.
    fn tokens_picker(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let tools = self.board.pointer("/community/tools").cloned().unwrap_or_default();
        let all: f64 = AI_ORDER.iter().map(|k| cm::n(&tools, k)).sum();
        let chips = std::iter::once("").chain(AI_ORDER).map(|id| {
            let on = self.pick[0] == id;
            let used = if id.is_empty() || all <= 0.0 { 0.0 } else { cm::n(&tools, id) };
            let share = (100.0 * used / all.max(1.0)).round();
            let label = if id.is_empty() { t("leaderboard.allAis") } else { ai_name(id).to_owned() };
            div()
                .id(SharedString::from(format!("ai-{id}")))
                .flex()
                .flex_none()
                .items_center()
                .gap(r(0.375))
                .h(r(1.75))
                .px(r(0.75))
                .rounded_full()
                .border_1()
                .text_size(u(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .cursor(pointer())
                .role(Role::RadioButton)
                .tab_index(0)
                .aria_label(label.clone())
                .aria_toggled(if on { Toggled::True } else { Toggled::False })
                .map(|d| if on { d.border_color(ca("accent", 0.55)).bg(ca("accent", 0.16)).text_color(c("hi")) } else { d.border_color(hair()).bg(raise()).text_color(c("txt2")).hover(|s| s.text_color(c("hi"))) })
                .focus_visible(|s| s.border_color(c("accent-soft")))
                .on_click(cx.listener(move |this, _, _, cx| this.set_tool(id, cx)))
                .when(!id.is_empty(), |d| d.child(div().size(r(0.5)).rounded_full().bg(ai_color(id))))
                .child(label)
                .when(used > 0.0, |d| {
                    let pct = if share < 1.0 { "<1".to_owned() } else { format!("{share:.0}") };
                    let shown = if share < 1.0 { format!("<{}", fmt::percent(0.01, 0)) } else { fmt::percent(share / 100.0, 0) };
                    d.tooltip(tip(tp("leaderboard.aiShare", &[("ai", ai_name(id)), ("pct", &pct)]))).child(div().text_color(c(if on { "accent-pale" } else { "txt3" })).child(shown))
                })
        });
        let effort = !self.pick[0].is_empty() && self.picked() && self.efforts;
        div()
            .id("lb-ais")
            .role(Role::Group)
            .aria_label(t("leaderboard.whichAi"))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(r(0.375))
            .mb(r(0.75))
            .children(chips.collect::<Vec<_>>())
            .when(!self.pick[0].is_empty(), |d| d.child(self.menus[0].clone()))
            .when(effort, |d| d.child(self.menus[1].clone()))
            .when(self.picked(), |d| d.child(div().ml(r(0.5)).text_color(c("txt3")).text_size(u(12.0)).child(t("leaderboard.pickNote"))))
    }

    // ---------- without a ranking ----------

    /// The podium nobody stands on: an ember goes round over the first place; `off`: a struck-out cloud.
    fn ghost(&self, off: bool, cx: &App) -> Div {
        let step = |n: &'static str, high: f32, metal: u32| {
            let m = hsla(metal);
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
        let above = if off {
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
            .child(div().flex().items_end().gap(r(0.375)).when(off, |d| d.opacity(0.5)).child(step("2", 3.25, SILVER)).child(step("1", 4.75, GOLD)).child(step("3", 2.25, BRONZE)))
            .child(div().absolute().left(r(-2.0)).right(r(-2.0)).bottom_0().flex().child(edge(0.0, 0.5)).child(edge(0.5, 0.0)))
            .child(above)
    }

    /// Offline, a failure, no friends to race yet, or a week nobody worked in.
    pub(crate) fn message(&mut self, kind: &str, one: bool, cx: &mut Context<Self>) -> AnyElement {
        let (title, text) = match kind {
            "offline" => (t("leaderboard.offline1"), t("leaderboard.offline2")),
            "error" => (t("leaderboard.loadFailed"), if let Shown::Failed(code) = &self.shown { cm::error_text(code) } else { String::new() }),
            "friends" => (t("leaderboard.raceTitle"), t("leaderboard.raceBody")),
            _ => (t("leaderboard.openTitle"), t("leaderboard.openBody")),
        };
        let button = match kind {
            "friends" => Some(cm::round_button("lb-friends", None, t("leaderboard.addFriendsBtn"), true).on_click(|_, window, cx| {
                let store = orbiterm_ui_messages::store::Messages::init(cx);
                pages::show("friends", window, cx, |window, cx| cx.new(|cx| orbiterm_ui_messages::friends::FriendsPage::new(store, window, cx)));
            })),
            "empty" => Some(cm::round_button("lb-new", Some(icons::PLUS), t("leaderboard.newTerminal"), true).on_click(|_, window, cx| {
                if let Some(frame) = pages::frame(cx) {
                    let dir = frame.front_dir(cx);
                    frame.open_terminal(&dir, None, window, cx);
                }
            })),
            _ => None,
        };
        let live = if kind == "offline" { None } else { self.live_card(one, cx) };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .map(|d| if one { d.pt(r(7.5)) } else { d.justify_center().pt(r(5.0)) })
            .gap(r(0.375))
            .px(r(1.5))
            .pb(r(2.0))
            .text_center()
            .children(live.map(|l| div().w_full().max_w(r(26.0)).mb(r(0.25)).text_left().child(l)))
            .when(kind != "error", |d| d.child(self.ghost(kind == "offline", cx)))
            .child(div().mt(r(1.0)).text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(22.0)).line_height(relative(1.3)).child(title))
            .child(div().max_w(r(30.0)).mb(r(0.875)).text_color(c("txt2")).text_size(u(15.0)).line_height(relative(1.5)).child(text))
            .children(button)
            .into_any_element()
    }

    /// The page's own shape while the board is on its way.
    pub(crate) fn skeleton(&mut self, one: bool, cx: &mut Context<Self>) -> AnyElement {
        let shape = |w: f32, h: f32| skeleton(cx).w(r(w)).h(r(h)).max_w_full();
        let pod = |side: f32, radius: f32, step: f32| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .child(div().flex().flex_col().items_center().gap(r(0.375)).pt(r(0.5)).pb(r(0.625)).child(shape(side, side).rounded(r(radius)).mb(r(0.25))).child(shape(6.0, 0.8125)).child(shape(4.25, 0.6875)).child(shape(4.75, 1.0)))
                .child(skeleton(cx).w_full().h(r(step)).rounded_none().rounded_t(r(0.75)))
        };
        let row = |_| {
            div()
                .flex()
                .items_center()
                .gap(r(0.75))
                .h(r(3.5))
                .px(r(0.75))
                .child(div().w(r(2.75)).flex_none().flex().justify_end().child(shape(1.5, 0.75)))
                .child(shape(2.5, 2.5).flex_none())
                .child(div().flex_1().min_w_0().flex().flex_col().gap(r(0.375)).child(skeleton(cx).w(relative(0.48)).h(r(0.875))).child(skeleton(cx).w(relative(0.32)).h(r(0.6875))))
                .when(!self.by_all && !one, |d| d.child(shape(5.25, 1.375).flex_none()))
                .child(div().w(r(7.0)).flex_none().flex().justify_end().child(shape(4.5, 0.75)))
                .child(div().w(r(1.0)).flex_none())
        };
        let bars = |heights: [f32; 7]| div().mt(r(1.0)).flex().items_end().gap(r(0.375)).h(r(4.75)).children(heights.map(|h| div().flex_1().h_full().flex().items_end().justify_center().child(skeleton(cx).w(relative(0.64)).h(relative(h)).rounded_none().rounded_t(r(0.3125)))));
        let card = || crate::board_week::card();
        let rows: Vec<Div> = (0..7).map(row).collect();
        let stage = div().max_w(r(44.0)).mx_auto().mb(r(1.25)).px(r(0.75)).flex().items_end().gap(r(0.375)).child(pod(3.75, 0.9375, 2.5)).child(pod(5.0, 1.1875, 3.5)).child(pod(3.75, 0.9375, 1.75));
        let week = (!one).then(|| {
            div()
                .child(div().flex().justify_between().mx(r(0.25)).mb(r(0.75)).child(shape(7.0, 0.75)).child(shape(5.0, 0.75)))
                .child(card().child(shape(5.5, 0.6875)).child(shape(9.0, 2.25).mt(r(0.5))).child(bars([0.45, 0.72, 0.58, 0.92, 0.66, 0.38, 0.8])))
                .child(card().child(shape(3.0, 0.6875)).child(shape(7.0, 1.625).mt(r(0.5))).child(bars([0.35, 0.62, 0.48, 0.84, 0.52, 0.24, 0.68])))
                .child(card().flex().flex_col().gap(r(0.375)).child(shape(5.5, 0.6875).mb(r(0.375))).children((0..3).map(|_| skeleton(cx).w_full().h(r(1.875)))))
        });
        let columns = self.columns(one);
        let picker = self.tokens.then(|| self.tokens_picker(cx));
        let live = self.live_card(one, cx);
        let ranking = div().flex_1().min_w_0().min_h_0().overflow_hidden().px(r(1.0)).pt(r(if one { 1.0 } else { 4.25 })).child(div().max_w(r(52.0)).mx_auto().children(picker).child(stage).child(columns).children(rows));
        let side = div().flex_none().overflow_hidden().children(live).children(week);
        div()
            .id("lb-loading")
            .size_full()
            .flex()
            .aria_label(t("leaderboard.loading"))
            .map(|d| if one { d.flex_col().child(side.px(r(1.0)).pt(r(6.75)).pb(r(0.75))).child(ranking) } else { d.child(ranking).child(side.w(relative(0.34)).min_w(r(21.0)).max_w(r(28.0)).h_full().px(r(1.25)).pt(r(4.25)).border_l_1().border_color(hair())) })
            .into_any_element()
    }
}

/// The name of one of the first three with its marks.
fn champ_names(u_: &Row, name: String, first: bool, fire: i64, cx: &mut App) -> Div {
    let anon = u_.id.is_empty();
    div()
        .flex()
        .items_baseline()
        .justify_center()
        .gap(r(0.3125))
        .max_w_full()
        .mt(r(0.625))
        .child(one_line(name).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(u(if first { 17.0 } else { 15.0 })).line_height(relative(1.3)))
        .when(!anon, |d| d.child(tag_text(u_)))
        .when(u_.admin && !anon, |d| d.child(admin_mark(Mark::Small)))
        // They stand on the line a little higher than the letters.
        .when(u_.friend, |d| d.child(friend_mark().relative().top(u(-4.25))))
        .when(fire > 0, |d| d.child(flame::mark(fire, cx).relative().top(u(-4.25))))
}

/// The step one of the first three stands on, with its place on it.
fn podium(place: usize, metal: Hsla, fire: i64) -> Div {
    let step = [56.0, 40.0, 28.0][place - 1];
    let number = place.to_string();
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
        .when(fire > 0, |d| d.child({ let reach = ([40.0f32, 30.0, 22.0][place - 1] / if fire >= 2 { 1.45 } else { 1.0 }).round(); flame::flame(("podium-fire", place), fire >= 2, reach, if reach > 15.0 { 8.0 } else { 7.0 }).opacity(0.85).fade_top(0.45) }))
        .child(figure)
}

/// css `border-top: 2px dotted`, which GPUI doesn't have: round dots as far apart as they are wide, or so much more or less
/// that the line ends with one, as WebKit sets them.
fn dots(color: Hsla) -> impl IntoElement {
    const DOT: f32 = 2.0;
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let long = b.size.width.as_f32();
        let gap = |n: f32| (long - n * DOT) / (n - 1.0);
        let few = ((long + DOT) / (2.0 * DOT)).floor().max(2.0);
        let n = if (gap(few) - DOT).abs() < (gap(few + 1.0) - DOT).abs() { few } else { few + 1.0 };
        for i in 0..n as usize {
            let at = b.origin + point(px(i as f32 * (DOT + gap(n))), px(0.0));
            window.paint_quad(fill(Bounds::new(at, size(px(DOT), px(DOT))), color).corner_radii(px(DOT / 2.0)));
        }
    })
    .size_full()
}
