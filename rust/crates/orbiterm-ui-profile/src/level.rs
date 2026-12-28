//! The level chip in the top bar's left corner (cloud.js `renderId`, cloud.css `.id-me`): your picture on your rank's colour,
//! name and tag, "RANK · LV 14" and a thin XP bar. A click opens your profile. It reads `Online`, or a seed (a picture of one
//! screen has no server).

use crate::common::rank_color;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::Link;
use orbiterm_cloud::xp::{self, Xp};
use orbiterm_ui::online::{Online, OnlineEvent};
use orbiterm_ui::controls::avatar;
use orbiterm_ui::{c, ca, em, one_line};

/// The chip's click: the app can also listen to it (the profile opens by itself).
pub struct Clicked;

/// What the chip shows.
#[derive(Clone, Default)]
pub struct Me {
    pub name: String,
    pub tag: Option<i64>,
    pub xp: Option<Xp>,
    /// "online", "idle", "dnd", "invisible", or "" until it is known.
    pub status: String,
    /// Your picture's address (only once signed in with it).
    pub avatar: Option<String>,
    pub reachable: bool,
}

pub struct LevelChip {
    me: Me,
    seeded: bool,
    _sub: Option<Subscription>,
}

impl EventEmitter<Clicked> for LevelChip {}

impl LevelChip {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let online = Online::global(cx);
        let me = online.as_ref().map(|o| Self::from_state(&o.read(cx).state)).unwrap_or_default();
        let sub = online.map(|o| {
            cx.subscribe(&o, |this, o, ev: &OnlineEvent, cx| {
                if matches!(ev, OnlineEvent::State) && !this.seeded {
                    let keep = (std::mem::take(&mut this.me.status), this.me.avatar.take());
                    this.me = Self::from_state(&o.read(cx).state);
                    (this.me.status, this.me.avatar) = keep;
                    cx.notify();
                }
            })
        });
        LevelChip { me, seeded: false, _sub: sub }
    }

    /// A chip with made-up data, for a picture.
    pub fn seed(me: Me) -> Self {
        LevelChip { me, seeded: true, _sub: None }
    }

    fn from_state(s: &orbiterm_cloud::cloud::State) -> Me {
        Me { name: s.hacker_name.clone().unwrap_or_default(), tag: s.tag, xp: s.xp.clone(), status: String::new(), avatar: None, reachable: s.link != Link::Unreachable }
    }

    /// Your status (the friends state's `me.status`) and your picture (the account's): the app tells the chip when they change.
    pub fn set_status(&mut self, status: &str, cx: &mut Context<Self>) {
        self.me.status = status.to_owned();
        cx.notify();
    }

    pub fn set_avatar(&mut self, avatar: Option<String>, cx: &mut Context<Self>) {
        self.me.avatar = avatar;
        cx.notify();
    }
}

/// The four shapes of a status, cut into the picture's corner: online dot, away moon, do-not-disturb bar, invisible ring.
fn status_dot(status: &str) -> Option<Div> {
    let dot = div().absolute().right_0().bottom_0().size(em(0.625)).rounded_full();
    Some(match status {
        "online" => dot.bg(c("green")),
        "idle" => dot.bg(c("amber")).child(div().absolute().top(em(-0.1)).left(em(-0.1)).size(em(0.38)).rounded_full().bg(c("bg"))),
        "dnd" => dot.bg(c("red")).child(div().absolute().top(em(0.25)).left(em(0.125)).w(em(0.375)).h(em(0.125)).bg(c("bg"))),
        // Offline: this app can't reach the server, a broken ring that never reads as a status you picked.
        "invisible" => dot.border(em(0.19)).border_color(c("dim")),
        "offline" => dot.border_2().border_dashed().border_color(c("dim")),
        _ => return None,
    })
}

impl Render for LevelChip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let me = &self.me;
        if me.name.is_empty() {
            // The welcome comes first: nothing to show until there is a name.
            return div().into_any_element();
        }
        let level = me.xp.as_ref().map_or(1, |x| x.level);
        let rc = rank_color(level);
        let rank = xp::rank(level);
        let status = if !me.reachable { "offline" } else { me.status.as_str() };
        let letter = me.name.trim().chars().next().map(|l| l.to_uppercase().to_string()).unwrap_or_default();
        let (tip, aria) = match &me.xp {
            Some(x) => {
                let xp_tip = if x.to.is_some() {
                    format!("{} / {} XP", xp::num(x.xp - x.from), xp::num(x.to.unwrap_or(x.xp) - x.from))
                } else {
                    format!("{} XP", xp::num(x.xp))
                };
                let say = match x.to {
                    Some(to) => tp("cloud.xp.of", &[("a", &xp::num(x.xp - x.from)), ("b", &xp::num(to - x.from))]),
                    None => tp("cloud.xp.n", &[("n", &xp::num(x.xp))]),
                };
                let word = if status == "offline" { t("cloud.status.offline") } else { status_word(status) };
                let word_tip = if word.is_empty() { String::new() } else { format!(" · {word}") };
                (
                    format!("{}{word_tip} · {}", t("cloud.me.menu"), tp("cloud.me.levelLine", &[("level", &x.level.to_string()), ("rank", &rank.name()), ("xp", &xp_tip), ("today", &xp::dur(x.today))])),
                    format!("{}{}. {} {}", me.name, xp::tag_text(me.tag), tp("cloud.me.levelAria", &[("level", &x.level.to_string()), ("rank", &rank.name()), ("xp", &say)]), t("cloud.me.menu")),
                )
            }
            None => (t("cloud.me.menu"), format!("{}{}. {}", me.name, xp::tag_text(me.tag), t("cloud.me.menu"))),
        };
        let face = div()
            .absolute()
            .inset_0()
            .rounded(em(0.4375))
            .overflow_hidden()
            .bg(linear_gradient(135.0, linear_color_stop(rc.opacity(0.72), 0.0), linear_color_stop(rc.opacity(0.26), 1.0)))
            .border_2()
            .border_color(rc.opacity(0.95))
            .flex()
            .items_center()
            .justify_center()
            .child(div().text_color(c("hi")).text_size(em(0.94)).font_weight(FontWeight::BOLD).child(letter));
        let pic = match me.avatar.as_deref().filter(|_| true) {
            Some(url) => Some(avatar(Some(url), &me.name, 2.0, cx)),
            None => None,
        };
        div()
            .id("level-chip")
            .flex()
            .items_center()
            .gap(em(0.625))
            .min_w_0()
            .py(em(0.25))
            .pl(em(0.3125))
            .pr(em(0.5))
            .rounded(em(0.75))
            .cursor_pointer()
            .hover(|s| s.bg(ca("accent", 0.09)))
            .aria_label(aria)
            .tooltip(orbiterm_ui::tip(tip))
            .on_click(cx.listener(|_, _, window, cx| {
                cx.emit(Clicked);
                crate::profile::open("me", window, cx);
            }))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .size(em(2.0))
                    .child(match pic {
                        Some(p) => div().absolute().inset_0().rounded(em(0.4375)).overflow_hidden().border_2().border_color(rc.opacity(0.95)).child(p).into_any_element(),
                        None => face.into_any_element(),
                    })
                    .children(status_dot(status)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(em(0.25))
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .min_w_0()
                            .child(one_line(me.name.clone()).max_w(em(9.5)).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(em(0.94)))
                            .child(div().flex_none().ml(em(0.31)).text_color(c("txt3")).text_size(em(0.75)).child(xp::tag_text(me.tag))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(em(0.44))
                            .text_color(rc)
                            .text_size(em(0.6875))
                            .font_weight(FontWeight::BOLD)
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .child(if me.xp.is_some() { format!("{} · {}", rank.name().to_uppercase(), tp("cloud.id.lv", &[("level", &level.to_string())]).to_uppercase()) } else { String::new() }),
                            )
                            .when_some(me.xp.as_ref(), |d, x| {
                                d.child(
                                    div()
                                        .flex_none()
                                        .w(em(2.75))
                                        .h(em(0.19))
                                        .rounded_full()
                                        .overflow_hidden()
                                        .bg(white().opacity(0.12))
                                        .child(div().h_full().w(relative((xp::pct(x) / 100.0) as f32)).rounded_full().bg(rc)),
                                )
                            }),
                    ),
            )
            .into_any_element()
    }
}

fn status_word(status: &str) -> String {
    match status {
        "online" | "idle" | "dnd" | "invisible" => t(&format!("social.presence.{status}")),
        _ => String::new(),
    }
}
