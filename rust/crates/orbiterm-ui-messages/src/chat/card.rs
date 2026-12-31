//! The small card of the person under the mouse, beside what it is about (messages.js `cardHTML`, `showCard`).
use super::*;
use crate::data::Who;
use orbiterm_ui::gradient::{Far, radial};
use orbiterm_ui::hand::either;
use orbiterm_ui::notice::light;
use orbiterm_ui::shape::{spaced, spaced_line};
use orbiterm_ui::sysmono;

const WIDE: f32 = 328.0;

pub(super) struct Card {
    who: String,
    by: Bounds<Pixels>,
    /// Under a tab; else beside a picture or a name.
    under: bool,
}

/// The side of the card its arrow is on, and how far along it.
enum Arrow {
    Up(f32),
    Left(f32),
    Right(f32),
}

impl ChatPage {
    pub(super) fn hovered(&mut self, who: &str, by: Bounds<Pixels>, under: bool, inside: bool, cx: &mut Context<Self>) {
        if !inside {
            return self.hide_card(cx);
        }
        let who = who.to_owned();
        self.wait_card = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let _ = this.update(cx, |p, cx| {
                if p.menu.is_none() && !p.store.read(cx).who(&who, cx).gone {
                    p.card = Some(Card { who, by, under });
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn hide_card(&mut self, cx: &mut Context<Self>) {
        self.wait_card = None;
        if self.card.take().is_some() {
            cx.notify();
        }
    }

    pub(super) fn card(&self, card: &Card, cx: &mut Context<Self>) -> Option<AnyElement> {
        let who = self.store.read(cx).who(&card.who, cx);
        if who.gone {
            return None;
        }
        let hooks = hooks(cx);
        let badge = who.badge.as_ref().filter(|b| b.1 > 0).and_then(|(id, tier)| {
            let art = hooks.badge.as_ref()?(id, *tier, 34.0 / ui::TEXT, cx);
            let name = hooks.badge_name.as_ref().map(|f| f(id, cx)).unwrap_or_default();
            let tier = hooks.tier_name.as_ref().map(|f| f(id, *tier, cx)).filter(|n| !n.is_empty()).unwrap_or_else(|| t("messages.card.displayed"));
            Some((art, name, tier))
        });
        let high = 124.0 + 64.0 + 30.0 + if badge.is_some() { 54.0 } else { 48.0 };
        let (left, top, arrow) = self.stand(card, high);
        let rank = rank_color(who.xp.as_ref().map_or(1, |x| x.level));
        let own = hand::own();
        let inside = div()
            .relative()
            .rounded(u(4.0))
            .overflow_hidden()
            .bg(c("bg"))
            .map(|d| {
                if own {
                    return d.border_1().as_float();
                }
                d.child(radial((0.15, 0.0), Far::Parts(1.3, 1.2), vec![(0.0, c("glass-top")), (0.55, c("panel")), (1.0, c("bg"))], 4.0))
                    // An inset ring: what stands in the card lies over it.
                    .child(div().absolute().inset_0().rounded(u(4.0)).border_1().border_color(rank.opacity(0.28)))
            })
            .child(top_of(&who, cx))
            .child(times(&who))
            .child(foot(&who, badge))
            .child(div().relative().px(u(either(16.0, 14.0))).pt(u(2.0)).pb(u(10.0)).text_size(u(11.0)).text_color(c(either("dim", "txt3"))).child(t(if who.me { "messages.card.hint.me" } else { "messages.card.hint.them" })));
        let whole = div()
            .absolute()
            .left(u(left))
            .w(u(WIDE))
            .font_family(sans())
            .line_height(u(18.0))
            .rounded(u(4.0))
            .shadow(vec![BoxShadow::new(px(0.0), px(10.0), ca("deep", 0.85)).blur_radius(px(48.0))])
            .children(arrow.filter(|_| !own).map(pointing))
            .child(inside);
        if own || native::reduce_motion() {
            return Some(deferred(whole.top(u(top))).with_priority(3).into_any_element());
        }
        let coming = Animation::new(Duration::from_millis(120)).with_easing(ui::ease::ease_out);
        Some(deferred(whole.with_animation(SharedString::from(format!("card-{}", card.who)), coming, move |d, k| d.opacity(k).top(u(top + 3.0 * (1.0 - k))))).with_priority(3).into_any_element())
    }

    /// Where the card stands in the page, in its css px, and its arrow.
    fn stand(&self, card: &Card, high: f32) -> (f32, f32, Option<Arrow>) {
        const GAP: f32 = 11.0;
        let area = self.area.get();
        let (wide, tall) = (area.size.width.as_f32(), area.size.height.as_f32());
        let by = Bounds::new(card.by.origin - area.origin, card.by.size).map(|v| v.as_f32());
        let (from, to, up, down) = (by.left(), by.right(), by.top(), by.bottom());
        let fit = |v: f32| v.min(wide - WIDE - 8.0).max(8.0);
        if card.under {
            let left = fit(from);
            return (left, down + GAP, Some(Arrow::Up((from + 22.0 - left).min(WIDE - 22.0).max(14.0))));
        }
        let top = (up - 18.0).min(tall - high - 8.0).max(8.0);
        let along = ((up + down) / 2.0 - top).min(high - 12.0).max(12.0);
        // On its right, else its left.
        if to + GAP + WIDE <= wide - 8.0 {
            (to + GAP, top, Some(Arrow::Left(along)))
        } else if from - GAP - WIDE >= 8.0 {
            (from - GAP - WIDE, top, Some(Arrow::Right(along)))
        } else {
            (fit(from), top, None)
        }
    }
}

/// The arrow: 8 px high, on the card's edge.
fn pointing(arrow: Arrow) -> impl IntoElement {
    let place = match arrow {
        Arrow::Up(x) => div().left(u(x - 8.0)).top(u(-8.0)).w(u(16.0)).h(u(8.0)),
        Arrow::Left(y) => div().left(u(-8.0)).top(u(y - 8.0)).w(u(8.0)).h(u(16.0)),
        Arrow::Right(y) => div().right(u(-8.0)).top(u(y - 8.0)).w(u(8.0)).h(u(16.0)),
    };
    let draw = move |b: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
        let (tip, one, other) = match arrow {
            Arrow::Up(_) => (point(b.center().x, b.top()), b.bottom_left(), b.bottom_right()),
            Arrow::Left(_) => (point(b.left(), b.center().y), b.top_right(), b.bottom_right()),
            Arrow::Right(_) => (point(b.right(), b.center().y), b.origin, b.bottom_left()),
        };
        let mut path = PathBuilder::fill();
        path.move_to(tip);
        path.line_to(one);
        path.line_to(other);
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, c("glass-top"));
        }
    };
    place.absolute().child(canvas(|_, _, _| {}, draw).size_full())
}

fn small(text: String) -> Div {
    div().text_size(u(12.0)).text_color(c(either("dim", "txt3"))).child(one_line(text))
}

/// The picture, the name, the tag and the state.
fn top_of(who: &Who, cx: &mut App) -> Div {
    let state = presence_color(&who.presence);
    let tag = if who.nick || who.me { who.handle.clone() } else { data::tag4(who.tag) };
    let name = div().text_size(u(20.0)).line_height(u(24.0)).font_weight(FontWeight::LIGHT).text_color(state).child(spaced_line(&who.short, 0.05));
    let name = if hand::own() { div().text_size(u(14.0)).font_weight(FontWeight::BOLD).text_color(hand::heading(c("hi"))).child(one_line(who.short.clone())) } else { name };
    let words = div().flex().flex_col().gap(u(3.0)).min_w_0().child(name).child(small(tag)).child(div().text_size(u(either(14.0, 12.0))).text_color(state).child(person::presence_label(&who.presence, who.afk)));
    let row = div().relative().flex().items_center().gap(u(14.0)).child(pic(who, 90.0, cx)).child(words);
    if hand::own() { row.pt(u(12.0)).px(u(14.0)).pb(u(14.0)) } else { row.pt(u(16.0)).px(u(16.0)).pb(u(18.0)) }
}

/// Their active time unless they keep it to themselves; yours, today and in all.
fn times(who: &Who) -> Div {
    let all: Option<Vec<(String, String)>> = match &who.xp {
        Some(x) if who.me => Some(vec![(t("messages.card.today"), xp::dur(x.today)), (t("messages.card.total"), xp::hours(x.total.unwrap_or(0)))]),
        None if who.me => Some(Vec::new()),
        Some(WhoXp { last24, week, total: Some(total), .. }) => {
            Some(vec![(t("messages.card.last24"), last24.map_or("—".into(), xp::dur)), (t("messages.card.week"), tp("messages.card.days", &[("n", &week.to_string())])), (t("messages.card.total"), xp::hours(*total))])
        }
        _ => None,
    };
    let one = |(what, how): (String, String)| {
        let label = if hand::own() { div().text_size(u(11.0)).text_color(c("sky")).child(what) } else { div().text_size(u(10.0)).text_color(c("dim")).child(spaced(&what, 0.08)) };
        div().flex().flex_col().gap(u(3.0)).child(label).child(div().font_family(sysmono()).font_weight(FontWeight::SEMIBOLD).text_size(u(either(13.0, 12.0))).line_height(relative(1.2)).text_color(c("hi")).child(how))
    };
    let strip = div().relative().flex().items_center().gap(u(20.0));
    let strip = if hand::own() {
        // Between two lines of dashes.
        strip.mx(u(14.0)).py(u(9.0)).children([hand::dashes().absolute().left_0().top_0(), hand::dashes().absolute().left_0().bottom_0()])
    } else {
        strip.min_h(u(64.0)).px(u(16.0)).py(u(10.0)).bg(ca("deep", 0.85))
    };
    match all {
        None => strip.child(small(t("messages.card.private")).when(!hand::own(), |d| d.italic())),
        Some(all) => strip.children(all.into_iter().map(one)),
    }
}

/// The badge they show, their rank and level.
fn foot(who: &Who, badge: Option<(AnyElement, String, String)>) -> Div {
    let level = who.xp.as_ref().map_or(1, |x| x.level);
    let rank = rank_color(level);
    let ring = div()
        .id("card-level")
        .tooltip(ui::tip(tp("messages.card.level", &[("level", &level.to_string())])))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(30.0))
        .rounded_full()
        .border_2()
        .border_color(rank)
        .shadow(vec![light(rank.opacity(0.4), 10.0)])
        .font_family(sysmono())
        .font_weight(FontWeight::BOLD)
        .text_size(u(12.0))
        .line_height(relative(1.0))
        .text_color(c("hi"))
        .when(hand::own(), |d| d.w_auto().h(u(24.0)).px(u(8.0)).border_1().text_color(hand::letters(rank)).as_key())
        .child(level.to_string());
    let words = div().flex().flex_col().flex_1().min_w_0();
    let (art, words) = match badge {
        Some((art, name, tier)) => {
            let name = (!name.is_empty()).then(|| one_line(name).text_size(u(13.0)).font_weight(FontWeight::SEMIBOLD));
            (Some(div().flex_none().size(u(34.0)).child(art)), words.children(name).child(small(tier)))
        }
        None => (None, words),
    };
    let rank = div().flex().flex_none().items_center().gap(u(8.0)).child(div().text_size(u(11.0)).text_color(rank).child(xp::rank(level).name())).child(ring);
    div().relative().flex().items_center().gap(u(10.0)).map(|d| if hand::own() { d.pt(u(10.0)).px(u(14.0)) } else { d.pt(u(12.0)).px(u(16.0)) }).pb(u(6.0)).children(art).child(words).child(rank)
}
