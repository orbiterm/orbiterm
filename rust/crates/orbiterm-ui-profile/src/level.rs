//! You in the top bar's left corner (cloud.js `renderId`, cloud.css `.id-me`): your picture with your status cut into its
//! corner, name and tag over "RANK · LV 14" and a thin XP bar, then the badge you display. A click on you is the app's
//! (`Clicked`: the account menu); one on the badge, or on the logo that stands here before there is a name, opens your profile.

use crate::account;
use crate::common::{self, rank_color, sans, u, upper};
use crate::{badge_art, badges, mine, profile};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::cloud::Link;
use orbiterm_cloud::xp::{self, Xp};
use orbiterm_ui::ease::{bezier, frames};
use orbiterm_ui::glow::glow as lit;
use orbiterm_ui::gradient::{Far, radial};
use orbiterm_ui::notice::light;
use orbiterm_ui::online::{Online, OnlineEvent};
use orbiterm_ui::hand;
use orbiterm_ui::shape::{self, pointer};
use orbiterm_ui::{c, ca, tip};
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
                .children(me.name.trim().chars().next().map(|l| lit(l.to_uppercase().to_string(), 2.0, black().opacity(0.5)).down(1.0)))
                .into_any_element(),
        };
        // The bar where the picture's lower edge is, and nothing of it beside the picture.
        let bar = shape::top_tone(0.75);
        let hole = (!me.status.is_empty()).then(|| {
            let cut = div().absolute().right(u(-3.0)).bottom(u(-3.0)).size(u(16.0)).rounded_full().bg(bar).transition(orbiterm_ui::motion::ms_out(120).calm()).group_hover("id-me", move |s| s.bg(bar.blend(ca("accent", 0.09))));
            div().absolute().inset_0().child(div().absolute().inset_0().overflow_hidden().child(cut)).child(dot(&me.status, bar).absolute().right_0().bottom_0().transition(orbiterm_ui::motion::ms_out(150).only(&[Fading::Background]).calm()))
        });
        // The rank's ring, and a dark one inside it.
        let ring = div().absolute().inset_0().rounded(u(7.0)).border(u(1.5)).border_color(color.opacity(0.95));
        let dark = div().absolute().inset(u(1.5)).rounded(u(5.5)).border(u(1.0)).border_color(black().opacity(0.35));
        if hand::own() {
            let line = div().absolute().inset(u(-2.0)).border_1().border_color(color);
            return div().relative().flex_none().size(u(32.0)).child(inside).child(line).children(hole);
        }
        div().relative().flex_none().size(u(32.0)).child(inside).child(dark).child(ring).children(hole)
    }

    /// Before there is a name: the app's logo and name.
    fn brand(&self) -> Stateful<Div> {
        // `.id-logo`: 1.375rem tall, as wide as the picture is (404 x 320), with a 4 px glow.
        let logo = orbiterm_ui::pictures::logo_glowing(22.0, 4.0, 0.45, u);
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
                div().mr(u(17.0 * 0.2)).child(lit(l.to_string(), 14.0, ca("accent", 0.55)))
            })))
    }

    /// The badge you display, over a still light in its own metal. Put on display just now, it pops into its place (`bdg-pop`:
    /// 0.3 s after the click, as it lands on the profile).
    fn badge(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        const WAIT: f32 = 0.3;
        const POP: f32 = 0.55;
        let (id, tier) = self.look.badge.clone()?;
        let landing = badges::store(cx).read(cx).landing(&id);
        let q = badge_art::glow(&id, tier);
        let light = radial((0.5, 0.5), Far::Parts(0.5, 0.5), vec![(0.0, q.opacity(0.34)), (0.62, q.opacity(0.08)), (1.0, q.opacity(0.0))], 21.0);
        let slot = div().relative().flex_none().size(u(28.0)).when(!hand::own(), |d| d.child(div().absolute().inset(u(-7.0)).child(light)));
        let art = badges::mini(&id, tier, 28.0 / 12.5, None, cx).cursor(pointer()).on_click(|_, window, cx| profile::open("me", window, cx));
        let popping = landing.filter(|_| !cx.reduce_motion()).and_then(|at| Some((at, badge_art::art(&id, tier, 112, false, cx).0?)));
        let Some((at, picture)) = popping else { return Some(slot.child(art).into_any_element()) };
        let inside = div().size_full().child(art).with_animation(ElementId::Name(format!("pop-{at:?}").into()), Animation::new(Duration::from_secs_f32(WAIT + POP)), move |d, k| {
            if k >= 1.0 {
                return d;
            }
            let [seen, big] = frames(&[(0.0, [0.0, 2.2]), (0.6, [1.0, 0.9]), (1.0, [1.0, 1.0])], |t| bezier(0.2, 0.9, 0.3, 1.5, t), (k * (WAIT + POP) - WAIT).max(0.0) / POP);
            div().size_full().flex().items_center().justify_center().child(img(picture.clone()).flex_none().size(u(28.0 * big)).opacity(seen.clamp(0.0, 1.0)))
        });
        Some(slot.child(inside).into_any_element())
    }
}

/// Four shapes, not four colours: online a dot, away a moon, do not disturb a dot with a bar, invisible a ring; a broken ring
/// when the server can't be reached, so that it never reads as a status you picked.
fn dot(status: &str, bar: Hsla) -> Div {
    let dot = div().overflow_hidden().size(u(10.0)).rounded_full();
    match status {
        "online" => dot.bg(c("green")),
        "idle" => dot.bg(c("amber")).child(div().absolute().top(u(-4.0)).left(u(-4.0)).size(u(10.0)).rounded_full().bg(bar)),
        "dnd" => dot.bg(c("red")).child(div().absolute().top(u(4.0)).left(u(2.0)).w(u(6.0)).h(u(2.0)).bg(bar)),
        "offline" => dot.border(u(2.0)).border_dashed().border_color(c("dim")),
        _ => dot.border(u(3.0)).border_color(c("dim")),
    }
}

impl LevelChip {
    fn level(&self) -> i64 {
        self.look.xp.as_ref().map_or(1, |x| x.level)
    }

    /// What the tooltip says, and what a screen reader does.
    fn said(&self) -> (String, String) {
        let me = &self.look;
        let rank = xp::rank(self.level());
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
        (title, format!("{said} {menu}"))
    }

    /// Your name and tag over your rank and how far the next level is.
    fn words(&self, color: Hsla, window: &Window) -> Div {
        // Narrow: the rank's name is in the tooltip only.
        let wide = window.viewport_size().width > u(1250.0).to_pixels(window.rem_size());
        let me = &self.look;
        let line = me.xp.as_ref().map(|x| {
            let level = tp("cloud.id.lv", &[("level", &x.level.to_string())]);
            let text = upper(&if wide { format!("{} · {level}", xp::rank(x.level).name()) } else { level });
            let far = orbiterm_ui::motion::toward("id-xp", (xp::pct(x) / 100.0) as f32, Duration::from_millis(600), move |k| {
                if let Some(bar) = hand::bar(k, color, hand::Rail(4.0, 6.0)) {
                    return bar;
                }
                div().h_full().w(relative(k)).rounded_full().bg(color).shadow(vec![light(color.opacity(0.7), 6.0)]).into_any_element()
            });
            div()
                .flex()
                .items_center()
                .gap(u(7.0))
                .text_color(color)
                .font_weight(FontWeight::BOLD)
                .text_size(u(11.0))
                .child(shape::spaced(&text, 0.09))
                .child(match shape::hand() {
                    shape::Hand::Usual => div().flex_none().w(u(44.0)).h(u(3.0)).rounded_full().overflow_hidden().bg(rgba(0xfff4e61f)).child(far.curve(orbiterm_ui::ease::rest).calm()),
                    look => div().flex_none().w(u(44.0)).h(u(if look == shape::Hand::Characters { 6.0 } else { 7.0 })).child(far.curve(orbiterm_ui::ease::rest).calm()),
                })
        });
        let name = div()
            .flex()
            .items_baseline()
            .min_w_0()
            .gap(u(5.0))
            .child(shape::spaced_line(&me.name, -0.005).max_w(u(152.0)).text_color(c("hi")).font_weight(FontWeight(650.0)).text_size(u(15.0)).line_height(relative(1.15)))
            // The rows end where their boxes do; its letters stand 1.5 px lower in a smaller one.
            .child(shape::spaced(&xp::tag_text(me.tag), 0.02).relative().top(u(-1.5)).text_color(c("txt3")).font_weight(FontWeight::MEDIUM).font_features(common::tabular()).text_size(u(12.0)));
        div().flex().flex_col().min_w_0().gap(u(4.0)).child(name).children(line)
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
        let color = rank_color(self.level());
        let (title, said) = self.said();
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
            .font_family(sans())
            .line_height(relative(1.0))
            .cursor(pointer())
            .role(Role::Button)
            .tab_index(0)
            .aria_label(said)
            .aria_expanded(account::menu_open(cx))
            .transition(orbiterm_ui::motion::ms_out(120).calm())
            .hover(|s| s.bg(hand::touch(0.09)))
            .active(|s| s.bg(hand::touch(0.15)))
            .focus_visible(|s| s.shadow(common::outline(1.0, c("accent-soft"), c("panel")).to_vec()))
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
            .child(self.words(color, window));
        // `.brand.id`: a group named "You" for screen readers.
        div().id("you").role(Role::Group).aria_label(t("app.you")).flex().flex_none().items_center().gap(u(12.0)).whitespace_nowrap().child(card).children(self.badge(cx)).into_any_element()
    }
}
