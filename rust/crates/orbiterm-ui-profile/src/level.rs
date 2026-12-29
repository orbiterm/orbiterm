//! You in the top bar's left corner (cloud.js `renderId`, cloud.css `.id-me`): your picture with your status cut into its
//! corner, name and tag over "RANK · LV 14" and a thin XP bar, then the badge you display. A click on you is the app's
//! (`Clicked`: the account menu); one on the badge, or on the logo that stands here before there is a name, opens your profile.

use crate::account;
use crate::common::{rank_color, sans, u, upper};
use crate::{badge_art, badges, mine, profile};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::Link;
use orbiterm_cloud::xp::{self, Xp};
use orbiterm_ui::online::{Online, OnlineEvent};
use orbiterm_ui::shape::{self, pointer};
use orbiterm_ui::{c, ca, one_line, tip};
use orbiterm_ui_messages::store::Messages;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// You were clicked: where the account menu goes, at the left edge and 6 px under the bottom one, in the window's coordinates.
pub struct Clicked {
    pub at: Point<Pixels>,
}

/// What is drawn: the chip is drawn again only when this changed.
#[derive(Clone, Default, PartialEq)]
struct Look {
    name: String,
    tag: Option<i64>,
    xp: Option<Xp>,
    /// online, idle, dnd, invisible; "offline" while the server can't be reached, empty until it is known.
    status: String,
    picture: Option<String>,
    badge: Option<(String, i64)>,
}

pub struct LevelChip {
    look: Look,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// This press closed the account menu: its click doesn't open it again.
    closes: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<Clicked> for LevelChip {}

impl LevelChip {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let (me, badges) = (mine::mine(cx), badges::store(cx));
        let mut subs = vec![cx.observe(&me, |this, _, cx| this.look(cx)), cx.observe(&badges, |this, _, cx| this.look(cx)), account::on_menu(cx)];
        subs.extend(Messages::global(cx).map(|m| cx.observe(&m, |this: &mut Self, _, cx| this.look(cx))));
        subs.extend(Online::global(cx).map(|o| {
            cx.subscribe(&o, |this: &mut Self, _, ev: &OnlineEvent, cx| {
                if matches!(ev, OnlineEvent::State) {
                    this.look(cx);
                }
            })
        }));
        let mut this = LevelChip { look: Look::default(), bounds: Rc::default(), closes: false, _subs: subs };
        this.look(cx);
        this
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        let Some(online) = Online::global(cx) else { return };
        let (me, badges) = (mine::mine(cx), badges::store(cx));
        let known = {
            let s = &online.read(cx).state;
            s.registered == Some(true) && s.link != Link::Unreachable
        };
        if known {
            me.update(cx, |m, cx| m.load_account(false, cx));
            badges.update(cx, |b, cx| b.want_mine(cx));
        }
        let s = &online.read(cx).state;
        let status = if s.link == Link::Unreachable { "offline".to_owned() } else { Messages::global(cx).and_then(|m| m.read(cx).raw()["me"]["status"].as_str().map(str::to_owned)).unwrap_or_default() };
        let now = Look { name: s.hacker_name.clone().unwrap_or_default(), tag: s.tag, xp: s.xp.clone(), status, picture: me.read(cx).picture(), badge: badges.read(cx).displayed() };
        if now != self.look || account::to_ask(cx).is_some() {
            self.look = now;
            cx.notify();
        }
    }

    /// The picture, or the first letter on the rank's colour, ringed in it, with the status in a hole of its corner.
    fn face(&self, color: Hsla, cx: &mut Context<Self>) -> Div {
        let me = &self.look;
        let picture = me.picture.as_deref().and_then(|url| orbiterm_ui::pictures::picture(url, 96, cx));
        let inside = match picture {
            Some(p) => img(p).size_full().rounded(u(7.0)).object_fit(ObjectFit::Cover).into_any_element(),
            None => div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(u(7.0))
                .bg(linear_gradient(135.0, linear_color_stop(color.opacity(0.72), 0.0), linear_color_stop(color.opacity(0.26), 1.0)))
                .text_color(c("hi"))
                .text_size(u(15.0))
                .line_height(relative(1.0))
                .font_weight(FontWeight::BOLD)
                .child(me.name.trim().chars().next().map(|l| l.to_uppercase().to_string()).unwrap_or_default())
                .into_any_element(),
        };
        let bar = c("panel");
        let hole = (!me.status.is_empty()).then(|| {
            div().absolute().right(u(-3.0)).bottom(u(-3.0)).size(u(16.0)).rounded_full().bg(bar).group_hover("id-me", move |s| s.bg(bar.blend(ca("accent", 0.09)))).flex().items_center().justify_center().child(dot(&me.status, bar))
        });
        div().relative().flex_none().size(u(32.0)).child(inside).child(div().absolute().inset_0().rounded(u(7.0)).border(px(1.5)).border_color(color.opacity(0.95))).children(hole)
    }

    /// Before there is a name: the app's logo and name.
    fn brand(&self) -> Stateful<Div> {
        // `.id-logo`: 1.375rem tall, as wide as the picture is (404 x 320), with a 4 px glow.
        let logo = orbiterm_ui::pictures::logo().map(|l| img(l).h(u(22.0)).w(u(22.0 * 404.0 / 320.0)).flex_none());
        div()
            .id("brand")
            .role(Role::Group)
            .aria_label(t("app.you"))
            .flex()
            .flex_none()
            .items_center()
            .gap(u(12.0))
            .cursor(pointer())
            .tooltip(tip(t("cloud.brand.profile")))
            .on_click(|_, window, cx| profile::open("me", window, cx))
            .children(logo)
            // `.id-word`: 700 17px mono, `letter-spacing: 0.2em` after every letter, a 14 px accent glow.
            .child(div().flex().text_color(c("hi")).text_size(u(17.0)).line_height(relative(1.0)).font_family(orbiterm_ui::mono()).font_weight(FontWeight::BOLD).children("ORBITERM".chars().map(|l| {
                div().mr(u(17.0 * 0.2)).child(orbiterm_ui::glow::glow(l.to_string(), 14.0, ca("accent", 0.55)))
            })))
    }

    fn badge(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let (id, tier) = self.look.badge.clone()?;
        let landing = badges::store(cx).read(cx).landing(&id).is_some();
        let glow = BoxShadow { color: badge_art::glow(&id, tier).opacity(0.3), offset: Point::default(), blur_radius: px(22.0), spread_radius: px(-3.0), inset: false };
        let art = badges::mini(&id, tier, 28.0 / 12.5, None, cx).cursor(pointer()).on_click(|_, window, cx| profile::open("me", window, cx));
        let slot = div().relative().flex_none().size(u(28.0)).child(canvas(|_, _, _| (), move |b, _, window, _| window.paint_drop_shadows(b, Corners::all(b.size.height / 2.0), &[glow])).absolute().inset(u(5.0))).child(art);
        // Put on display just now: it drops in.
        Some(slot.with_animation(if landing { "badge-lands" } else { "badge" }, Animation::new(Duration::from_millis(if landing { 550 } else { 1 })).with_easing(ease_out_quint()), move |d, k| if landing { d.top(u(-12.0 * (1.0 - k))).opacity(k) } else { d }))
    }
}

/// Four shapes, not four colours: online a dot, away a moon, do not disturb a dot with a bar, invisible a ring; a broken ring
/// when the server can't be reached, so that it never reads as a status you picked.
fn dot(status: &str, bar: Hsla) -> Div {
    let dot = div().relative().overflow_hidden().size(u(10.0)).rounded_full();
    match status {
        "online" => dot.bg(c("green")),
        "idle" => dot.bg(c("amber")).child(div().absolute().top(u(-4.0)).left(u(-4.0)).size(u(10.0)).rounded_full().bg(bar)),
        "dnd" => dot.bg(c("red")).child(div().absolute().top(u(4.0)).left(u(2.0)).w(u(6.0)).h(u(2.0)).bg(bar)),
        "offline" => dot.border(u(2.0)).border_dashed().border_color(c("dim")),
        _ => dot.border(u(3.0)).border_color(c("dim")),
    }
}

impl Render for LevelChip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // A sign-in finished in the browser met another account: this view is always there to ask.
        if account::to_ask(cx).is_some() {
            window.defer(cx, account::ask_pending);
        }
        if self.look.name.is_empty() {
            return self.brand().into_any_element();
        }
        let me = &self.look;
        let level = me.xp.as_ref().map_or(1, |x| x.level);
        let (color, rank) = (rank_color(level), xp::rank(level));
        let handle = format!("{}{}", me.name, xp::tag_text(me.tag));
        let word = match me.status.as_str() {
            "" => String::new(),
            "offline" => t("cloud.status.offline"),
            s => t(&format!("social.presence.{s}")),
        };
        let menu = t("cloud.me.menu");
        let (mut title, mut said) = (menu.clone(), handle);
        if !word.is_empty() {
            title = format!("{title} · {word}");
            said = format!("{said}, {word}");
        }
        said.push('.');
        if let Some(x) = &me.xp {
            let (short, long) = match x.to {
                Some(to) => (format!("{} / {} XP", xp::num(x.xp - x.from), xp::num(to - x.from)), tp("cloud.xp.of", &[("a", &xp::num(x.xp - x.from)), ("b", &xp::num(to - x.from))])),
                None => (format!("{} XP", xp::num(x.xp)), tp("cloud.xp.n", &[("n", &xp::num(x.xp))])),
            };
            let (level, rank) = (x.level.to_string(), rank.name());
            title = format!("{title} · {}", tp("cloud.me.levelLine", &[("level", &level), ("rank", &rank), ("xp", &short), ("today", &xp::dur(x.today))]));
            said = format!("{said} {}", tp("cloud.me.levelAria", &[("level", &level), ("rank", &rank), ("xp", &long)]));
        }
        let said = format!("{said} {menu}");
        // Narrow: the rank's name is in the tooltip only.
        let wide = window.viewport_size().width > u(1250.0).to_pixels(window.rem_size());
        let line = me.xp.as_ref().map(|x| {
            let level = tp("cloud.id.lv", &[("level", &x.level.to_string())]);
            let text = upper(&if wide { format!("{} · {level}", rank.name()) } else { level });
            div()
                .flex()
                .items_center()
                .gap(u(7.0))
                .text_color(color)
                .font_weight(FontWeight::BOLD)
                .text_size(u(11.0))
                .child(shape::spaced(&text, 0.07, u(11.0)))
                .child(div().flex_none().w(u(44.0)).h(u(3.0)).rounded_full().overflow_hidden().bg(rgba(0xfff4e61f)).child(div().h_full().w(relative((xp::pct(x) / 100.0) as f32)).rounded_full().bg(color)))
        });
        let name = div()
            .flex()
            .items_baseline()
            .min_w_0()
            .gap(u(5.0))
            .child(one_line(me.name.clone()).max_w(u(152.0)).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).text_size(u(15.0)).line_height(relative(1.15)))
            .child(div().flex_none().text_color(c("txt3")).text_size(u(12.0)).child(xp::tag_text(me.tag)));
        let (bounds, seen) = (self.bounds.clone(), self.bounds.clone());
        let card = div()
            .id("level-chip")
            .group("id-me")
            .relative()
            .flex()
            .items_center()
            .min_w_0()
            .gap(u(10.0))
            .my(u(-4.0))
            .ml(u(-5.0))
            .mr(u(-2.0))
            .py(u(4.0))
            .pl(u(5.0))
            .pr(u(8.0))
            .rounded(u(12.0))
            .border_1()
            .border_color(transparent_black())
            .font_family(sans())
            .line_height(relative(1.0))
            .cursor(pointer())
            .role(Role::Button)
            .tab_index(0)
            .aria_label(said)
            .aria_expanded(account::menu_open(cx))
            .hover(|s| s.bg(ca("accent", 0.09)))
            .active(|s| s.bg(ca("accent", 0.15)))
            .focus_visible(|s| s.border_color(c("accent-soft")))
            .tooltip(tip(title))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.closes = account::menu_just_shut(cx)))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !std::mem::take(&mut this.closes) {
                    let b = bounds.get();
                    cx.emit(Clicked { at: point(b.left(), b.bottom() + px(6.0)) });
                }
            }))
            .child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().inset_0())
            .child(self.face(color, cx))
            .child(div().flex().flex_col().min_w_0().gap(u(4.0)).child(name).children(line));
        // `.brand.id`: a group named "You" for screen readers.
        div().id("you").role(Role::Group).aria_label(t("app.you")).flex().flex_none().items_center().gap(u(12.0)).whitespace_nowrap().child(card).children(self.badge(cx)).into_any_element()
    }
}
