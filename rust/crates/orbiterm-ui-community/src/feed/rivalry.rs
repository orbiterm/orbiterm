//! Head to head with a friend (community.js `mountRivalry`, profile.css `.pv-h2h`): the weeks you both reached the weekly
//! goal, whoever earned more XP took it. Only the two of you see it; it is not there when the server has nothing to say.

use crate::common::{int, letter, n, read_font, upper};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_cloud::{social, xp};
use orbiterm_ui::hand::{self, Column, Pieces};
use orbiterm_ui::person::rank_color;
use orbiterm_ui::{self as ui, c, ca, em, online};
use serde_json::Value;
use std::collections::HashMap;

/// How long an answer is kept (the profile fetches it too and may hand it over).
const KEEP_MS: f64 = 60_000.0;

/// One of the two.
#[derive(Clone, Default)]
pub struct Person {
    pub id: String,
    /// What it says: the nickname you gave, else the name.
    pub name: String,
    pub level: i64,
    pub avatar: Option<String>,
}

#[derive(Default)]
struct Cache(HashMap<String, (f64, Option<Value>)>);
impl Global for Cache {}

enum Load {
    Loading,
    /// Nothing to show: hidden by the server, or it failed.
    Hidden,
    Ready(Value),
}

pub struct Rivalry {
    friend: Person,
    me: Person,
    state: Load,
    /// On a profile narrower than 640 the two stand under each other.
    pub narrow: bool,
}

/// A rivalry the profile fetched already, so it isn't asked twice (`None`: the server said there is none).
pub fn ingest(friend_id: &str, answer: Option<Value>, cx: &mut App) {
    cx.default_global::<Cache>().0.insert(friend_id.to_owned(), (now_ms(), answer));
}

impl Rivalry {
    pub fn new(friend: Person, me: Person, cx: &mut Context<Self>) -> Self {
        let mut this = Rivalry { friend, me, state: Load::Loading, narrow: false };
        let cached = cx.default_global::<Cache>().0.get(&this.friend.id).filter(|(at, _)| now_ms() - at < KEEP_MS).cloned();
        match cached {
            Some((_, v)) => this.state = Self::of(v),
            None => this.fetch(cx),
        }
        this
    }

    /// Already known (a picture of the screen, a profile that has it).
    pub fn with_data(friend: Person, me: Person, data: Value) -> Self {
        Rivalry { friend, me, state: Self::of(Some(data)), narrow: false }
    }

    fn of(v: Option<Value>) -> Load {
        match v {
            Some(v) if v.get("hidden") != Some(&Value::Bool(true)) && v.get("error").is_none() => Load::Ready(v),
            _ => Load::Hidden,
        }
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let id = self.friend.id.clone();
        let ask = online::ask(cx, move |c| social::rivalry(c, &id));
        cx.spawn(async move |this, cx| {
            let r = ask.await;
            let _ = this.update(cx, |this, cx| {
                // Only an answer is kept: a call that failed is made again the next time.
                if let Ok(v) = &r {
                    ingest(&this.friend.id, Some(v.clone()), cx);
                }
                this.state = Self::of(r.ok());
                cx.notify();
            });
        })
        .detach();
    }
}

/// The rounded square with a picture or the first letter (leaderboard.css `.bd-av`).
fn avatar(p: &Person, name: &str, rc: Hsla, cx: &mut App) -> Div {
    let picture = p.avatar.as_deref().and_then(|u| ui::pictures::picture(u, 96, cx));
    div()
        .relative()
        .flex_none()
        .size(em(3.2))
        .rounded(em(0.64))
        .overflow_hidden()
        .bg(linear_gradient(135.0, linear_color_stop(rc.opacity(0.7), 0.0), linear_color_stop(rc.opacity(0.25), 1.0)))
        .as_face(ui::hair())
        .when(hand::own(), |d| d.bg(rc.opacity(0.22)))
        .child(div().absolute().inset_0().flex().items_center().justify_center().text_color(c("hi")).text_size(em(1.28)).font_weight(FontWeight::BOLD).child(letter(name)))
        .when_some(picture, |d, pic| d.child(img(pic).absolute().inset_0().size_full().rounded(em(0.64)).object_fit(ObjectFit::Cover)))
}

impl Render for Rivalry {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Load::Ready(r) = &self.state else { return div().into_any_element() };
        let (you, them) = (int(r, "you"), int(r, "them"));
        let week = r.get("week").cloned().unwrap_or(Value::Null);
        let (xp_you, xp_them) = (n(&week, "you") as i64, n(&week, "them") as i64);
        let (rc, narrow) = (rank_color(self.friend.level), self.narrow);
        let me_name = t("community.you");
        let their = self.friend.name.clone();
        let aria = tp("community.h2h.aria", &[("you", &you.to_string()), ("name", &their), ("them", &them.to_string())]);
        // Your own name, as the saved one when the profile gave none: the picture's letter is its first.
        let mine = if self.me.name.is_empty() { online::Online::global(cx).and_then(|o| o.read(cx).state.hacker_name.clone()).unwrap_or_else(|| me_name.clone()) } else { self.me.name.clone() };
        let (my_av, their_av) = (avatar(&self.me, &mine, rank_color(self.me.level), cx), avatar(&self.friend, &their, rc, cx));
        let side = |name: String, xp: i64| {
            div()
                .flex_1()
                .min_w_0()
                .child(ui::one_line(name).text_color(c("hi")).text_size(em(hand::either(1.2, 1.04))).font_weight(hand::either(FontWeight::SEMIBOLD, FontWeight::BOLD)))
                .child(div().text_color(c("txt2")).text_size(em(hand::either(1.04, 0.96))).child(tp("community.h2h.xp", &[("xp", &xp::num(xp))])))
        };
        let number = |value: i64, lead: bool| match lead {
            true if hand::own() => div().text_color(c("amber")).child(value.to_string()),
            true => div().text_color(c("amber")).child(ui::glow::glow(value.to_string(), 16.0, ca("amber", 0.4))),
            false => div().text_color(c("txt2")).child(value.to_string()),
        };
        let column = Column::of_page(c("violet"));
        let title = tp("community.h2h.title", &[("name", &upper(&their))]);
        let sub = div().min_w_0().text_color(c("txt3")).child(t("community.h2h.sub"));
        let whole = if hand::own() {
            column.boxed().px(ui::scope::cpx(20.0)).pb(ui::scope::cpx(14.0)).child(column.head_with(&title, Some(sub.into_any_element()), None))
        } else {
            let head = div()
                    .flex()
                    .flex_wrap()
                    .gap_x(em(0.64))
                    .child(ui::shape::spaced(&title, 0.16).mt(px(3.0)).text_color(c("accent")).text_size(px(11.0)).line_height(px(14.0)).font_family(ui::mono()).font_weight(FontWeight::BOLD))
                    .child(sub.text_size(px(13.0)).line_height(px(18.0)));
            div().flex().flex_col().px(em(1.6)).py(em(1.12)).border_1().border_color(rc.opacity(0.2)).rounded(px(4.0)).bg(hand::well(0.28)).child(head)
        };
        whole
            .id("h2h")
            .role(Role::Group)
            .aria_label(t("community.h2h.weeksWon"))
            .gap(em(0.96))
            .font_family(read_font())
            .child(
                div()
                    .flex()
                    .map(|d| if narrow { d.flex_col().gap(em(0.96)) } else { d.items_center().gap(em(1.9)) })
                    .child(div().flex().when(!narrow, |d| d.flex_1()).min_w_0().items_center().gap(em(0.96)).child(my_av).child(side(me_name, xp_you)))
                    .child(
                        div()
                            .id("h2h-score")
                            .role(Role::Image)
                            .aria_label(aria)
                            .flex()
                            .flex_col()
                            .flex_none()
                            .items_center()
                            .gap(px(2.0))
                            .child(
                                // Words wider than the numbers push these apart.
                                div()
                                    .flex()
                                    .w_full()
                                    .gap(em(0.8))
                                    .font_family(ui::sysmono())
                                    .text_size(em(hand::either(2.24, 1.92)))
                                    .line_height(em(2.24))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_color(c("txt3"))
                                    .children([number(you, you > them), div().child(":"), number(them, them > you)].map(|d| d.flex().flex_grow(1.0).justify_center())),
                            )
                            .child(ui::shape::spaced(&upper(&t("community.h2h.weeksWon")), 0.1).text_color(c("txt3")).text_size(em(hand::either(0.8, 0.88))).line_height(em(1.0)).font_weight(FontWeight::SEMIBOLD)),
                    )
                    .child(div().flex().map(|d| if narrow { d } else { d.flex_row_reverse().flex_1().text_right() }).min_w_0().items_center().gap(em(0.96)).child(their_av).child(side(their.clone(), xp_them))),
            )
            .into_any_element()
    }
}
