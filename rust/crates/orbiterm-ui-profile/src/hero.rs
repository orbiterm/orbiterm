//! The identity card of a profile (profile.js `heroHTML`, profile.css `.pp-hero`): the picture, the name and level, what you can
//! do about them, their place on the board, the badge, the AIs, the links, the theme and the status. Standing on a wide page,
//! lying down as a banner on a narrower one, in one column on a small one.

use crate::common::{self, b, int, opt, round_button, s, sans, u};
use crate::edit;
use orbiterm_ui::gradient::{Far, spot};
use crate::privacy::{self, Part};
use crate::profile::{Person, ProfilePage};
use crate::stats;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, themes, tp};
use orbiterm_cloud::orbs::orb_text;
use orbiterm_cloud::xp;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::online::Online;
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, glyphs, hair, icon, mono, sysmono, tip};
use orbiterm_ui::person::{self, admin_mark, presence_label};
use orbiterm_ui_moments::attack::{Button, Why, mmss};
use orbiterm_ui_moments::words::{Look, Pose, Shade};
use orbiterm_ui_moments::{Moments, World};
use serde_json::Value;

macro_rules! glyph {
    ($w:literal, $body:literal) => {
        concat!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="#000" stroke-width=""##, $w, r##"" stroke-linecap="round" stroke-linejoin="round">"##, $body, "</svg>")
    };
}

const PEN: &str = glyph!("1.5", r#"<path d="M10.9 2.6a1.6 1.6 0 0 1 2.3 0l.2.2a1.6 1.6 0 0 1 0 2.3L6 12.5l-3.2.7.7-3.2z"/><path d="M9.6 3.9l2.5 2.5"/>"#);
const MESSAGE: &str = glyph!("2", r#"<path d="M2.5 3.5h11a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1H6.5L3.5 14v-2h-1a1 1 0 0 1-1-1V4.5a1 1 0 0 1 1-1z"/>"#);
const ADD: &str = glyph!("2", r#"<path d="M8 3.5v9M3.5 8h9"/>"#);
const CHECK: &str = glyph!("2", r#"<path d="M3.5 8.5l3 3 6-6.5"/>"#);
const MORE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><circle cx="3.5" cy="8" r="1.2"/><circle cx="8" cy="8" r="1.2"/><circle cx="12.5" cy="8" r="1.2"/></svg>"##;
const SHIELD: &str = glyph!("1.4", r##"<path fill="#000" fill-opacity=".16" d="M8 1.5 13.5 3.5v4c0 3.2-2.3 5.6-5.5 7-3.2-1.4-5.5-3.8-5.5-7v-4z"/>"##);

/// How the page is laid out by its content's width.
#[derive(Clone, Copy, PartialEq)]
pub enum Room {
    Wide,
    Banner,
    Small,
}

impl Room {
    pub fn of(width: f32) -> Room {
        match width {
            // Not measured yet.
            w if w <= 0.0 || w > 880.0 => Room::Wide,
            w if w > 640.0 => Room::Banner,
            _ => Room::Small,
        }
    }
}

/// A picture's address in the size it is shown at: GitHub makes any.
pub fn bigger(url: &str) -> String {
    match url.split_once("avatars.githubusercontent.com/") {
        Some((_, path)) => format!("https://avatars.githubusercontent.com/{}?s=480", path.split('?').next().unwrap_or(path)),
        None => url.to_owned(),
    }
}

/// A part of the card under a line.
fn under_line(inner: impl IntoElement) -> Div {
    div().relative().min_w_0().mt(u(20.0)).pt(u(20.0)).when(!hand::own(), |d| d.border_t_1().border_color(hair())).children(hand::parting()).child(inner)
}

fn small_label(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    if hand::own() {
        return stats::label(text);
    }
    orbiterm_ui::shape::spaced(&text, 0.16).text_color(c("txt3")).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(10.0)).line_height(orbiterm_ui::line::normal(&mono(), 10.0))
}

/// One place on the board: `v` is `{ pos, total, score }`, or none where they aren't ranked.
fn tile(label: String, v: Option<&Value>, plus: &str) -> Div {
    let gold = v.is_some_and(|v| int(v, "pos") <= 3);
    let number = div().flex().items_baseline().gap(u(4.0)).font_family(sysmono()).font_features(common::tabular()).font_weight(FontWeight::BOLD).text_size(u(hand::either(20.0, 18.0))).line_height(u(24.0)).text_color(c(if gold { "amber" } else { "hi" }));
    let under = div().min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(c("txt2")).font_features(common::tabular()).text_size(u(hand::either(12.0, 11.5))).line_height(u(18.0));
    tile_box(label, gold).map(|d| match v {
        Some(v) => {
            // Boxes stand on one line by their bottoms, not by their letters: the nudges here and at the #tag put that right.
            let of = div().relative().top(u(2.5)).text_color(c("txt3")).font_family(sans()).font_weight(FontWeight::MEDIUM).font_features(FontFeatures::default()).text_size(u(hand::either(12.0, 11.0))).whitespace_nowrap().child(tp("profile.stand.of", &[("total", &xp::num(int(v, "total")))]));
            d.child(number.child(format!("#{}", int(v, "pos"))).child(of)).child(under.child(format!("{plus}{} XP", xp::num(int(v, "score")))))
        }
        None => d.child(number.child("—")).child(under.child(t("profile.stand.notRanked"))),
    })
}

fn tile_box(label: String, gold: bool) -> Div {
    if hand::own() {
        return div().flex().flex_col().flex_1().min_w_0().gap(u(1.0)).child(small_label(label));
    }
    let amber = |a: f32| ca("amber", a);
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap(u(2.0))
        .px(u(12.0))
        .py(u(10.0))
        .rounded(u(12.0))
        .shadow(vec![common::inner(1.0, 0.0, if gold { amber(0.45) } else { ca("accent", 0.14) }), common::inner(0.0, 1.0, rgba(0xfff4e612).into())])
        .map(|d| if gold { d.bg(linear_gradient(180.0, linear_color_stop(amber(0.12), 0.0), linear_color_stop(amber(0.03), 1.0))) } else { d.bg(rgba(0xfff4e609)) })
        .child(small_label(label))
}

/// The two places side by side, in the two themes with a line between them.
fn side_by_side(first: Div, second: Div) -> Div {
    if hand::own() { div().flex().child(first.pr(u(12.0))).child(second.pl(u(12.0)).border_l_1().border_color(hair())) } else { div().flex().gap(u(8.0)).child(first).child(second) }
}

fn cell(label: String, value: impl IntoElement, same: Option<String>) -> Div {
    div().flex().flex_col().flex_1().min_w_0().gap(u(3.0)).child(small_label(label).line_height(u(14.0))).child(value).children(same.map(|s| div().text_color(c("txt3")).text_size(u(12.0)).line_height(u(16.0)).child(s)))
}

fn cell_text(text: String) -> Div {
    let (weight, size, high) = if hand::own() { (FontWeight::BOLD, 13.0, 18.0) } else { (FontWeight::SEMIBOLD, 15.0, 20.0) };
    div().min_w_0().text_color(c("hi")).font_weight(weight).text_size(u(size)).line_height(u(high)).child(text)
}

/// The price and how often you may fire, for the button's tooltip.
fn fire_tip(name: &str, world: &World) -> String {
    let mut parts = vec![tp("attack.fire.tip", &[("name", name)])];
    if let Some(p) = world.orb.attack_price {
        parts.push(tp("attack.price", &[("price", &orb_text(p, false))]));
    }
    match world.orb.cooldown_min.unwrap_or(2) {
        n if n <= 0 => {}
        1 => parts.push(t("attack.fire.everyMinute")),
        n => parts.push(tp("attack.fire.everyMinutes", &[("n", &n.to_string())])),
    }
    parts.join(" · ")
}

/// "Share" and "Edit profile" in the two themes; `on`: its panel is open.
fn own_act(id: &'static str, glyph: &'static str, label: String, on: bool) -> Stateful<Div> {
    let main = id == "pp-edit" && !on;
    let ink = if main { hand::main_ink() } else if on { hand::on() } else { c("txt2") };
    let over = move || if main { hand::main_ink_over() } else { hand::on() };
    let key = div().id(id).group("own-act").flex().flex_none().items_center().gap(u(6.0)).h(u(32.0)).px(u(12.0)).cursor(pointer()).role(Role::Button).tab_index(0).aria_label(label.clone()).whitespace_nowrap().text_color(ink).font_weight(FontWeight::BOLD).text_size(u(11.5));
    let key = if main { key.as_main_key().hover(|s| s.as_main_key_over()) } else { key.as_key().when(on, |d| d.bg(hand::touch(0.0))).hover(|s| s.as_key_over()) };
    key.child(icon(glyph, 12.0 / 12.5, ink).group_hover("own-act", move |s| s.text_color(over())).flex_none()).child(orbiterm_ui::one_line(label))
}

impl ProfilePage {
    pub(crate) fn hero(&mut self, who: &Person, room: Room, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let gap = if room == Room::Small { 20.0 } else { 32.0 };
        let pic = self.picture(who, match room { Room::Wide => 112.0, Room::Banner => 128.0, Room::Small => 96.0 }, window, cx);
        let acts = self.acts(who, room, window, cx);
        let words = self.words(who, room, cx);
        let status = self.status(who, cx);
        let stand = self.stand(who).map(|d| d.mt(u(20.0)));
        let show = div().min_w_0().mt(u(24.0)).child(self.showcase.clone());
        let ai = (!who.hidden).then(|| {
            let (pill, dim) = if who.me { (privacy::who(Part::Ai, cx), Part::Ai.off(cx)) } else { (None, false) };
            stats::ai_block(self.data.as_ref(), self.failed, who.me, pill, dim, cx)
        });
        let links = self.links(cx).map(under_line);
        let theme = self.theme(who, room, cx).map(under_line);
        // The flames along the lower edge, behind everything.
        let fire = (who.fire > 0 && !cx.reduce_motion()).then(|| div().absolute().left_0().right_0().bottom_0().h(u(64.0)).child(crate::flame::flame("hero-fire", who.fire >= 2, 26.0, 8.0).opacity(0.85).in_cells(hand::own())));
        let card = div()
            .relative()
            .flex()
            .flex_col()
            .p(u(24.0))
            .overflow_hidden()
            .rounded(u(4.0))
            .border_1()
            .border_color(if hand::own() { orbiterm_ui::line() } else { who.rc.opacity(0.3) })
            .bg(if hand::own() { hand::page_box() } else { hand::well(0.28) })
            // The cells burn brighter than the flames: the last line keeps clear of them.
            .when(hand::own() && who.fire > 0, |d| d.pb(u(44.0)))
            .font_family(sans())
            .text_size(u(13.0))
            .line_height(u(18.0))
            .when(!hand::own(), |d| d.child(spot(who.rc.opacity(0.16), (0.0, 0.0), Far::Parts(0.9, 1.6), 0.62)))
            .children(fire);
        let side = match room { Room::Wide => 112.0, Room::Banner => 128.0, Room::Small => 96.0 };
        let hit = orbiterm_ui_moments::strike(&self.id, (24.0, 24.0, side), cx);
        let watch = orbiterm_ui_moments::watching(&self.id, cx);
        let inner = div().relative().flex().flex_col().min_w_0();
        let card = card.child(match room {
            Room::Wide => inner
                .child(div().flex().justify_between().items_start().gap(u(16.0)).child(pic).child(acts.when(!who.me, |d| d.flex_1())))
                .child(words.mt(u(24.0)))
                .children(stand)
                .child(show)
                .children(ai.map(under_line))
                .children(links)
                .children(theme)
                .children(status.map(|d| d.mt(u(20.0)))),
            Room::Banner => inner
                .child(
                    div().flex().items_start().gap(u(gap)).child(pic).child(
                        div().flex().flex_col().flex_1().min_w_0().child(div().flex().items_start().gap(u(gap)).child(words.flex_1()).child(div().flex_1().flex().justify_end().child(acts.when(!who.me, |d| d.flex_1())))).children(status.map(|d| d.mt(u(12.0)))),
                    ),
                )
                .children(stand)
                .child(div().flex().items_start().gap(u(gap)).child(show.flex_grow(1.0).flex_basis(u(160.0))).children(ai.map(|a| div().flex_1().min_w_0().mt(u(24.0)).child(a))))
                .children(links)
                .children(theme),
            Room::Small => inner
                .child(div().flex().items_start().gap(u(gap)).child(pic).child(div().flex().flex_col().flex_1().min_w_0().child(words).children(status.map(|d| d.mt(u(12.0))))))
                .child(acts.mt(u(16.0)))
                .children(stand)
                .child(show)
                .children(ai.map(|a| under_line(a).mt(u(24.0))))
                .children(links)
                .children(theme),
        });
        // A ship you fired is hitting them: the card flashes, shakes and cracks as their row does (not the burning, which is a row's).
        match hit {
            Some(h) => card.left(u(h.shake.0)).top(u(h.shake.1)).children(watch).child(h.over),
            None => card.children(watch),
        }
    }

    /// The picture: what is being edited while the panel is open, else theirs. Its address or its drawing.
    pub(crate) fn picture_now(&self, who: &Person, cx: &App) -> (Option<std::sync::Arc<RenderImage>>, Option<String>) {
        match &self.edit {
            Some((e, _)) => {
                let look = e.read(cx).look();
                (look.picture, look.avatar_url)
            }
            None => (None, who.avatar.clone()),
        }
    }

    fn picture(&mut self, who: &Person, size: f32, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (drawn, url) = self.picture_now(who, cx);
        let shown = drawn.or_else(|| url.as_deref().and_then(|u| orbiterm_ui::pictures::picture(&bigger(u), 480, cx)));
        let ring = |color: Hsla, spread: f32, blur: f32| BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: px(blur), spread_radius: px(spread), inset: false };
        let letter = {
            let text = who.name.trim().chars().next().map_or("?".to_owned(), |l| l.to_uppercase().to_string());
            let k = u(1.0).to_pixels(window.rem_size()).as_f32();
            let size = k * match size { s if s > 120.0 => 56.0, s if s > 100.0 => 50.0, _ => 44.0 };
            let look = || Look { family: sans(), size, weight: FontWeight::BOLD, apart: 0.0, tall: 1.0, shades: if hand::own() { Vec::new() } else { vec![Shade { down: 2.0 * k, blur: 8.0 * k, color: black().opacity(0.45) }] }, blur: 0.0, fine: 1.0 };
            let words = self.letter.words(("letter", 0), &[(text, c("hi"))], look, size, window);
            div().absolute().inset_0().flex().items_center().justify_center().child(words.view(Pose::default()))
        };
        let dot = who.presence.as_ref().map(|p| {
            div().id("pp-dot").absolute().right(u(-8.6)).bottom(u(-8.6)).tooltip(tip(presence_label(p, who.afk))).child(person::ringed_dot(p, 16.2, 3.6, 14.4, c("panel")))
        });
        let mut pic = div()
            .id("pp-pic")
            .relative()
            .flex_none()
            .size(u(size))
            .rounded(u(2.0))
            .bg(c("panel"))
            .when(hand::own(), |d| d.bg(transparent_black()).child(div().absolute().inset(u(-3.0)).border_1().border_color(who.rc)))
            .when(!hand::own(), |d| d.shadow(vec![ring(who.rc.opacity(0.35), 4.0, 24.0), ring(who.rc, 5.0, 0.0), ring(c("panel"), 2.0, 0.0)]));
        pic = match shown {
            Some(p) => pic
                .cursor(pointer())
                .role(Role::Button)
                .aria_label(t("profile.picture"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.zoom = true;
                    cx.notify();
                }))
                .child(img(p).size_full().rounded(u(2.0)).object_fit(ObjectFit::Cover)),
            None if hand::own() => pic.child(div().absolute().inset_0().bg(who.rc.opacity(0.22))).child(letter),
            None => pic.child(div().absolute().inset_0().rounded(u(2.0)).bg(linear_gradient(135.0, linear_color_stop(who.rc.opacity(0.6), 0.0), linear_color_stop(who.rc.opacity(0.2), 1.0)))).child(letter),
        };
        if let Some((edit, _)) = &self.edit {
            let edit = edit.clone();
            pic = pic.child(edit::drop_here(edit, 2.0));
        }
        pic.children(dot).into_any_element()
    }

    fn words(&self, who: &Person, room: Room, cx: &mut Context<Self>) -> Div {
        let (size, high) = if room == Room::Small { (24.0, 30.0) } else if hand::own() { (26.0, 34.0) } else { (30.0, 36.0) };
        let name = div()
            .flex()
            .items_baseline()
            .gap(u(8.0))
            .min_w_0()
            .child(div().id("pp-name").min_w_0().overflow_hidden().text_ellipsis().whitespace_nowrap().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(size)).line_height(u(high)).when(who.name.chars().count() > 14, |d| d.tooltip(tip(who.name.clone()))).child(who.name.clone()))
            .child(div().relative().top(u(-2.0)).flex_none().text_color(c("txt3")).font_family(mono()).text_size(u(15.0)).line_height(u(20.0)).child(common::tag(who.tag)));
        let staff = who.admin.then(|| div().flex().items_center().gap(u(8.0)).text_color(c("txt2")).font_weight(FontWeight::SEMIBOLD).child(admin_mark(person::Mark::Large).mr(u(2.0))).child(t("social.team")));
        let nick = who.nick.as_ref().map(|n| div().mt(u(2.0)).text_color(c("txt3")).font_weight(FontWeight::MEDIUM).line_height(u(16.9)).child(common::rich_in(&tp("profile.nick.callThem", &[("nick", n)]), FontWeight::BOLD, c("txt3"))));
        // JONİN in Turkish, as in the top bar: profile.js writes JONIN here, by JavaScript's own capitals.
        let (wide, size) = hand::either((0.1, 16.0), (0.04, 14.0));
        let rank = stats::dots_apart(vec![orbiterm_ui::shape::spaced(&orbiterm_ui::shape::upper(&xp::rank(who.level).name()), wide), orbiterm_ui::shape::spaced(&tp("profile.levelCaps", &[("level", &who.level.to_string())]), wide)], 24.0, 0.0, who.rc).text_color(who.rc).font_weight(FontWeight::BOLD).text_size(u(size)).line_height(u(20.0));
        let usual = || div().size_full()
            .relative()
            .rounded(u(4.0))
            .border_1()
            .border_color(who.rc.opacity(0.45))
            .bg(black().opacity(0.45))
            .child(div().h_full().w(relative((who.pct / 100.0) as f32)).rounded_l(u(3.0)).when(who.pct >= 99.0, |d| d.rounded(u(3.0))).bg(linear_gradient(90.0, linear_color_stop(who.rc.opacity(0.55), 0.0), linear_color_stop(who.rc, 1.0))))
            .children((1..10).map(|i| div().absolute().top_0().bottom_0().left(relative(i as f32 / 10.0)).w(px(1.0)).bg(black().opacity(0.4)))).into_any_element();
        let bar = hand::bar((who.pct / 100.0) as f32, who.rc, hand::RAIL).unwrap_or_else(usual);
        let bar = div().id("pp-xp").role(Role::ProgressIndicator).aria_label(format!("{} {}%", t("profile.xp.bar"), who.pct.round())).mt(u(8.0)).h(u(8.0)).w_full().child(bar);
        let (left, right) = &who.xp_line;
        let line = div().flex().map(|d| if hand::own() { d.flex_wrap().gap_x(u(12.0)).text_size(u(12.0)).whitespace_nowrap() } else { d.justify_between().gap_x(u(16.0)) }).font_features(common::tabular()).text_color(c("txt3")).child(div().min_w_0().child(left.clone())).child(div().min_w_0().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(right.clone()));
        let fire = (who.fire > 0).then(|| {
            let hot = who.fire >= 2;
            let said = t(if hot { "profile.fire.hottest" } else { "profile.fire.today" });
            if hand::own() {
                let color = c(if hot { "sky" } else { "warn" });
                return div().flex().items_center().gap(u(6.0)).mt(u(12.0)).text_color(color).font_weight(FontWeight::BOLD).text_size(u(12.0)).child(orbiterm_ui::picture(crate::flame::GLYPH).flex_none().size(u(8.0)).text_color(color)).child(div().min_w_0().child(said));
            }
            let (edge, words): (Hsla, Hsla) = if hot { (rgb(0x78b4ff).into(), rgb(0xb9dcff).into()) } else { (rgb(0xff8c1e).into(), rgb(0xffb057).into()) };
            div()
                .flex()
                .items_center()
                .self_start()
                .max_w_full()
                .gap(u(6.0))
                .mt(u(12.0))
                .pl(u(7.0))
                .pr(u(9.0))
                .py(u(2.0))
                .rounded_full()
                .border_1()
                .border_color(edge.opacity(0.5))
                .bg(edge.opacity(0.14))
                .text_color(words)
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(u(12.0))
                .child(svg().data(crate::flame::GLYPH.as_bytes()).flex_none().w(u(12.0)).h(u(14.0)).text_color(words))
                .child(div().min_w_0().child(said))
        });
        let shield = who.me.then(|| Moments::global(cx).map(|m| (m.read(cx).shield_left(), m.read(cx).world.orb.shield_min.unwrap_or(30)))).flatten().filter(|(left, _)| *left > 0).map(|(left, min)| {
            div()
                .id("pp-shield")
                .relative()
                .flex()
                .items_center()
                .self_start()
                .ml(u(8.0))
                .gap(u(5.0))
                .text_color(c("accent-pale"))
                .font_family(sysmono())
                .font_features(common::tabular())
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(u(12.0))
                .line_height(u(16.0))
                .tooltip(tip(tp("attack.shield.tip", &[("min", &min.to_string())])))
                .child(icon(SHIELD, 1.04, c("accent-pale")))
                .child(tp("attack.shielded", &[("time", &mmss(left))]))
                .child(common::tick(1000))
        });
        div().flex().flex_col().gap(u(8.0)).min_w_0().child(name).children(staff).children(nick).child(rank).child(bar).child(line).children(fire).children(shield).children(self.shield.clone().filter(|_| who.me).map(|s| div().mt(u(14.0)).child(s)))
    }

    fn stand(&self, who: &Person) -> Option<Div> {
        let loading = |key: &str| tile_box(t(key), false).child(div().my(u(3.0)).w(u(64.0)).h(u(20.0)).rounded(u(4.0)).bg(hand::bone(0.1))).child(div().w(u(84.0)).h(u(12.0)).rounded(u(4.0)).bg(hand::bone(0.1)));
        let place = |board: &Value, key: &str| board.get(key).filter(|v| v.is_object()).cloned();
        match self.data.as_ref() {
            Some(d) => {
                let board = d.get("board").filter(|b| b.is_object())?;
                Some(side_by_side(tile(t("profile.thisWeek"), place(board, "week").as_ref(), "+"), tile(t("profile.allTime"), place(board, "all").as_ref(), "")))
            }
            None if self.failed && !who.me => None,
            None if self.failed => None,
            None => Some(side_by_side(loading("profile.thisWeek"), loading("profile.allTime"))),
        }
    }

    fn links(&self, cx: &mut Context<Self>) -> Option<Div> {
        let links: Vec<(&'static str, String)> = match &self.edit {
            Some((e, _)) => e.read(cx).look().links,
            None => {
                let mine = crate::mine::mine(cx);
                let from: Option<Value> = if self.me() {
                    mine.read(cx).account.as_ref().filter(|a| a.signed_in).map(|a| Value::Object(a.links.clone()))
                } else {
                    self.data.as_ref().or(self.opts.seed.as_ref()).and_then(|p| p.get("links")).cloned()
                };
                edit::SITES.iter().filter_map(|st| from.as_ref()?.get(st.id)?.as_str().and_then(|u| edit::safe(st.id, u)).map(|u| (st.id, u))).collect()
            }
        };
        if links.is_empty() {
            return None;
        }
        let own = hand::own();
        Some(div().flex().flex_wrap().map(|d| if own { d.gap_x(u(12.0)).gap_y(u(2.0)) } else { d.gap(u(8.0)) }).children(links.into_iter().filter_map(|(id, url)| {
            let site = edit::site(id)?;
            let (text, open) = (edit::short_text(id, &url), url.clone());
            Some(
                div()
                    .id(SharedString::from(format!("pf-link-{id}")))
                    .group("pf-link")
                    .flex()
                    .items_center()
                    .max_w_full()
                    .gap(u(8.0))
                    .h(u(32.0))
                    .pl(u(11.0))
                    .pr(u(14.0))
                    .rounded(u(16.0))
                    .border_1()
                    .border_color(hand::rim(0.3))
                    .cursor(pointer())
                    .role(Role::Link)
                    .tab_index(0)
                    .text_color(c("txt"))
                    .font_weight(FontWeight::MEDIUM)
                    .transition(orbiterm_ui::motion::ms(150))
                    .when(own, |d| d.h(u(24.0)).px(u(2.0)).border_0().text_color(c("sky")).font_weight(FontWeight::NORMAL).text_size(u(12.5)))
                    .hover(move |d| if own { d.text_color(hand::on()) } else { d.border_color(c("accent")).text_color(c("hi")) })
                    .focus_visible(|d| d.border_color(c("accent-soft")).text_color(c("hi")))
                    .aria_label(format!("{}: {text}", site.label))
                    .tooltip(tip(url))
                    .on_click(move |_, _, cx| cx.open_url(&open))
                    .child(div().flex().flex_none().justify_center().w(u(15.0)).child(if own { icon(site.glyph, 12.0 / 12.5, c("txt2")).group_hover("pf-link", |s| s.text_color(hand::on())).into_any_element() } else { crate::edit::mark(site.glyph, 15.0, c("accent-soft")).into_any_element() }))
                    .child(orbiterm_ui::one_line(text)),
            )
        })))
    }

    /// THEME and VIKTORIA side by side; on somebody else's page each says when you use the same.
    fn theme(&self, who: &Person, room: Room, cx: &App) -> Option<Div> {
        let chosen = themes::chosen();
        let theme = if who.me { Some(chosen.spec.id.clone()) } else { self.owner_theme() }.map(|id| themes::all().iter().find(|th| th.spec.id == id).unwrap_or(&themes::all()[0]).clone()).map(|th| {
            let same = (!who.me && th.spec.id == chosen.spec.id).then(|| t("profile.theme.same"));
            cell(t("profile.theme"), cell_text(th.spec.name.clone()), same)
        });
        // Yours is what this app says (Viktoria off or her level), else the server's copy.
        let own = crate::profile::own_mascot(cx);
        let kept = self.data.as_ref().and_then(|p| p.get("mascot")).and_then(Value::as_i64);
        let level = if who.me { own.or(kept) } else { kept }.filter(|l| (-1..=3).contains(l));
        let viktoria = level.map(|lv| {
            let (said, value) = if lv < 0 {
                (t("profile.viktoria.off"), cell_text(t("common.off")).text_color(c("txt2")).font_weight(FontWeight::MEDIUM))
            } else {
                let name = t(&format!("profile.mischief.{lv}"));
                let dots = (0..4).map(|i| {
                    let on = i <= lv;
                    if hand::own() {
                        return div().w(u(6.0)).h(u(10.0)).map(|d| if on { d.bg(c("accent")) } else { d.border_1().border_color(hand::tree()) });
                    }
                    div().size(u(8.0)).rounded_full().map(|d| if on { d.bg(c("accent-soft")).shadow(vec![BoxShadow { color: ca("accent", 0.6), offset: point(px(0.0), px(0.0)), blur_radius: px(6.0), spread_radius: px(0.0), inset: false }]) } else { d.bg(ca("accent", 0.14)).border_1().border_color(hand::rim(0.42)) })
                });
                (tp("profile.viktoria.mischief", &[("name", &name), ("n", &(lv + 1).to_string())]), div().flex().items_center().gap(u(8.0)).min_w_0().child(cell_text(name)).child(div().flex().flex_none().gap(u(hand::either(4.0, 2.0))).children(dots)))
            };
            let same = (!who.me && own == Some(lv)).then(|| t("profile.sameAsYou"));
            cell("VIKTORIA".into(), div().id("pv-viktoria").tooltip(tip(said.clone())).aria_label(said).child(value), same)
        });
        if theme.is_none() && viktoria.is_none() {
            return None;
        }
        let wide = |d: Div| if room == Room::Banner { d.max_w(u(240.0)) } else { d };
        Some(div().flex().items_start().gap(u(if room == Room::Banner { 40.0 } else { 20.0 })).children(theme.map(wide)).children(viktoria.map(wide)))
    }

    fn status(&self, who: &Person, cx: &mut Context<Self>) -> Option<Div> {
        let presence = who.presence.as_ref()?;
        let day = |key: &str| self.data.as_ref().and_then(|p| opt(p, key)).map(|d| common::date_of(&d)).filter(|d| !d.is_empty());
        let joined = day("joined").map(|d| div().flex().gap(u(8.0)).child(div().text_color(c("dim")).child("·")).child(tp("profile.joined", &[("date", &d)])));
        let second = if who.me {
            let mine = crate::mine::mine(cx);
            Some(match mine.read(cx).account.as_ref().filter(|a| a.signed_in) {
                Some(a) => format!("{}{}", t("profile.signedIn"), a.github.as_ref().map(|g| format!(" · GitHub {g}")).unwrap_or_default()),
                None => t("profile.notSignedIn"),
            })
        } else {
            day("friendsSince").map(|d| tp("profile.friendsSince", &[("date", &d)]))
        };
        let line = div().flex().flex_wrap().gap_x(u(8.0)).child(div().flex().items_center().gap(u(3.7)).text_color(c("txt2")).when(!who.me, |d| d.child(person::dot(presence, 9.0, c("panel")))).child(presence_label(presence, who.afk))).children(joined);
        Some(div().flex().flex_col().gap(u(4.0)).text_color(c("txt3")).child(line).children(second.map(|s| div().text_color(c("accent-soft")).child(s))))
    }

    // ---------- what you can do ----------

    fn acts(&mut self, who: &Person, room: Room, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let row = room == Room::Small;
        if who.me {
            return self.own_acts(room, cx);
        }
        let _ = window;
        let narrow = |d: Stateful<Div>| if row { d } else { d.px(u(8.0)) };
        let more = round_button("pv-more", Some(MORE), "", false).w(u(36.0)).px_0().when(!row, |d| d.self_end()).aria_label(t(if who.relation == "friend" { "profile.more.label" } else { "profile.more" })).tooltip(tip(t("profile.more"))).on_click(cx.listener(|this, ev: &ClickEvent, window, cx| this.more_menu(ev.position(), window, cx)));
        let main = match who.relation.as_str() {
            "friend" => narrow(round_button("pv-msg", Some(MESSAGE), t("profile.message"), true)).on_click(cx.listener(|this, _, window, cx| this.message(window, cx))).into_any_element(),
            "requested" => div().flex().items_center().justify_center().h(u(36.0)).px(u(14.0)).rounded_full().border_1().border_color(hand::rim(0.16)).text_color(c("txt2")).font_weight(FontWeight::SEMIBOLD).map(hand::resting).whitespace_nowrap().child(t("profile.requestSent")).into_any_element(),
            asked => {
                let yes = asked == "asked";
                let b = narrow(if yes { round_button("pv-accept", Some(CHECK), t("profile.accept"), true) } else { round_button("pv-add", Some(ADD), t("profile.addFriend"), true) });
                if self.busy { b.opacity(0.55).into_any_element() } else { b.on_click(cx.listener(move |this, _, _, cx| this.befriend(yes, cx))).into_any_element() }
            }
        };
        let attack = (who.relation == "friend").then(|| self.attack(who, row, cx)).flatten();
        div().flex().gap(u(8.0)).map(|d| if row { d.flex_none().flex_wrap().items_center() } else { d.flex_none().flex_col().min_w(u(120.0)) }).child(main).children(attack).child(more)
    }

    fn own_acts(&self, room: Room, cx: &mut Context<Self>) -> Div {
        let framed = |id: &'static str, glyph: &'static str, label: String, on: bool| {
            if hand::own() {
                return own_act(id, glyph, label, on);
            }
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(u(8.0))
                .h(u(32.0))
                .px(u(12.0))
                .rounded(u(6.0))
                .border_1()
                .border_color(if on { c("accent") } else { ca("accent", 0.5) })
                .bg(hand::wash(if on { 0.2 } else { 0.1 }))
                .cursor(pointer())
                .role(Role::Button)
                .tab_index(0)
                .aria_label(label.clone())
                .whitespace_nowrap()
                .text_color(c(if on { "hi" } else { "accent-pale" }))
                .font_weight(FontWeight::SEMIBOLD)
                .transition(orbiterm_ui::motion::ms(140))
                .hover(|s| s.border_color(c("accent")).bg(hand::touch(0.2)).text_color(c("hi")))
                .focus_visible(|s| s.border_color(c("accent-pale")).text_color(c("hi")))
                .child(icon(glyph, 1.12, c("accent-pale")).flex_none())
                .child(orbiterm_ui::one_line(label))
        };
        let share = framed("pp-share", crate::sharecard::SHARE, t("profile.share"), false).on_click(|_, window, cx| crate::sharecard::open(window, cx));
        let editing = self.edit.is_some();
        let edit = framed("pp-edit", PEN, t("profile.edit"), editing).transition(orbiterm_ui::motion::ms(140).calm()).aria_expanded(editing).track_focus(&self.edit_button).on_click(cx.listener(|this, _, window, cx| this.start_edit(window, cx)));
        div().flex().gap(u(8.0)).map(|d| if room == Room::Small { d.flex_none().flex_wrap().items_center() } else { d.flex_none().flex_col() }).child(share).child(edit)
    }

    /// The spaceship: ready with its price, locking on, in flight, or dimmed with why it can't fire.
    fn attack(&self, who: &Person, row: bool, cx: &mut Context<Self>) -> Option<AnyElement> {
        let m = Moments::global(cx)?;
        let m = m.read(cx);
        let name = m.world.friend(&self.id)?.short();
        let (state, block) = (m.button(&self.id), m.block_of(&self.id));
        let fire = tp("attack.fire.aria", &[("name", &name)]);
        let (label, said, tooltip) = match (&state, &block) {
            (Button::Flight(left), _) => {
                let text = format!("{} · {}", t("attack.inFlight"), mmss(*left));
                (text.clone(), format!("{}, {name}", t("attack.inFlight")), text)
            }
            (Button::Locking, _) => (format!("{} · {}", t("attack.locking"), t("common.cancel")), tp("attack.locking.aria", &[("name", &name)]), t("common.cancel")),
            (_, Some(b)) => (t("attack.fire"), format!("{fire}: {}", b.label), b.tip.clone()),
            _ => {
                let price = m.world.orb.attack_price.map(|p| format!(" · {}", tp("attack.price", &[("price", &orb_text(p, false))])));
                (format!("{}{}", t("attack.fire"), price.unwrap_or_default()), fire, fire_tip(&name, &m.world))
            }
        };
        let busy = matches!(state, Button::Flight(_) | Button::Locking);
        let block = block.filter(|_| !busy);
        let counts = busy || block.as_ref().is_some_and(|b| b.until > 0);
        let id = who.id.clone();
        let rocket = || if hand::own() { div().flex().items_center().gap(u(6.0)).child(glyphs::sign("rocket", "🚀", 16.0)).child(label.clone()) } else { div().child(format!("🚀 {label}")) };
        let button = round_button("pv-attack", None, "", false)
            .relative()
            .when(!row, |d| d.px(u(8.0)))
            .aria_label(said)
            .tooltip(tip(tooltip))
            .on_click(move |_, window, cx| crate::profile::fire_at(&id, window, cx))
            .map(|d| match block {
                None => d.when(hand::own(), |d| d.text_color(c("warn")).text_size(u(11.5))).when(busy, |d| d.text_color(c("hi")).text_size(u(12.0))).child(rocket()),
                Some(b) => d
                    .flex_col()
                    .gap(u(1.0))
                    .h_auto()
                    .min_h(u(44.0))
                    .pt(u(6.0))
                    .pb(u(7.0))
                    .rounded(u(18.0))
                    .cursor(CursorStyle::OperationNotAllowed)
                    .map(hand::resting)
                    .child(div().line_height(orbiterm_ui::line::normal(&common::sans(), 13.0)).opacity(hand::either(0.5, 1.0)).text_color(c(hand::either("txt", "txt3"))).child(rocket()))
                    .child(
                        div()
                            .max_w(u(144.0))
                            .whitespace_normal()
                            .text_center()
                            .font_weight(FontWeight(650.0))
                            .text_size(u(11.0))
                            .line_height(u(14.0))
                            .text_color(c(match b.why {
                                Why::Banned => "red-soft",
                                Why::AdminShield | Why::ShieldGiven => "accent-pale",
                                _ => "txt2",
                            }))
                            .child(b.short),
                    ),
            })
            .when(counts, |d| d.child(common::tick(1000)));
        Some(button.into_any_element())
    }

    /// Everything the card and the page say of the person, from the answer, else from the row they were opened from and the
    /// friends' list.
    pub(crate) fn person(&self, cx: &mut Context<Self>) -> Person {
        let (data, seed, me) = (self.data.as_ref(), self.opts.seed.as_ref(), self.me());
        let friend = self.friend(cx);
        let src = data.or(seed);
        let own = Online::global(cx).filter(|_| me).map(|o| {
            let st = &o.read(cx).state;
            (st.hacker_name.clone(), st.tag, st.xp.clone())
        });
        let (own_name, own_tag, own_xp) = own.unwrap_or_default();
        let relation = if me { "self".to_owned() } else { self.relation(cx) };
        let is_friend = relation == "friend";
        let name = own_name.or_else(|| src.and_then(|p| opt(p, "name"))).or_else(|| friend.as_ref().map(|f| f.name.clone())).unwrap_or_else(|| t("profile.defaultName"));
        let number = |key: &str| src.map(|p| int(p, key)).filter(|n| *n > 0);
        let tag = own_tag.or_else(|| number("tag")).or_else(|| friend.as_ref().map(|f| f.tag)).unwrap_or(0);
        let level = own_xp.as_ref().map(|x| x.level).filter(|l| *l > 0).or_else(|| number("level")).or_else(|| friend.as_ref().map(|f| f.level)).unwrap_or(1).max(1);
        let hidden = !me && data.map_or(!is_friend, |p| b(p, "hidden"));
        let their_xp = || data.and_then(|p| p.get("xp")).filter(|x| x.is_object()).and_then(|x| serde_json::from_value::<xp::Xp>(x.clone()).ok());
        let state = own_xp.or_else(their_xp);
        let pct = state.as_ref().map(xp::pct).unwrap_or(0.0);
        let total = data.map(|p| int(p, "totalXp")).filter(|n| *n > 0).or_else(|| seed.map(|p| int(p, "xp")).filter(|n| *n > 0)).or_else(|| state.as_ref().map(|x| x.xp)).unwrap_or(0);
        let xp_line = match state.as_ref().filter(|_| me) {
            Some(x) => match x.to {
                Some(to) => (format!("{} / {} XP", xp::num(x.xp - x.from), xp::num(to - x.from)), tp("profile.xp.toLevel", &[("xp", &xp::num(to - x.xp)), ("level", &(level + 1).to_string())])),
                None => (format!("{} XP", xp::num(x.xp)), t("profile.xp.top")),
            },
            None => (tp("profile.xp.pctOfLevel", &[("pct", &pct.round().to_string()), ("level", &level.to_string())]), tp("profile.xp.inAll", &[("xp", &xp::num(total))])),
        };
        let store = orbiterm_ui_messages::store::Messages::global(cx);
        let presence = if me {
            Some(store.as_ref().map(|m| m.read(cx).me.status.clone()).filter(|p| !p.is_empty()).unwrap_or_else(|| "offline".into()))
        } else if is_friend {
            // Someone else's "invisible" is drawn as offline.
            let p = friend.as_ref().map(|f| f.seen().to_owned()).or_else(|| data.and_then(|p| opt(p, "presence"))).unwrap_or_else(|| "offline".into());
            Some(if p == "invisible" { "offline".into() } else { p })
        } else {
            None
        };
        let mine = crate::mine::mine(cx);
        let avatar = if me { mine.read(cx).picture().or_else(|| data.and_then(|p| opt(p, "avatar"))) } else { src.and_then(|p| opt(p, "avatar")).or_else(|| friend.as_ref().and_then(|f| f.avatar.clone())) };
        let admin = match data {
            Some(p) => b(p, "admin"),
            None if me => store.is_some_and(|m| m.read(cx).me.admin),
            None => seed.is_some_and(|p| b(p, "admin")) || friend.as_ref().is_some_and(|f| f.admin),
        };
        Person {
            id: self.id.clone(),
            me,
            tag,
            level,
            rc: common::rank_color(level),
            hidden,
            fire: if hidden { 0 } else { src.map(|p| int(p, "fire")).unwrap_or(0) },
            nick: is_friend.then(|| friend.as_ref().map_or_else(|| data.and_then(|p| opt(p, "nick")), |f| f.nick.clone())).flatten(),
            afk: is_friend && friend.as_ref().is_some_and(|f| f.afk),
            relation,
            name,
            avatar,
            presence,
            admin,
            pct,
            xp_line,
        }
    }

    /// The theme they use, for their whole page. Never for your own.
    pub(crate) fn owner_theme(&self) -> Option<String> {
        if self.me() {
            return None;
        }
        self.data.as_ref().and_then(|p| opt(p, "theme")).or_else(|| self.opts.seed.as_ref().map(|p| s(p, "theme")).filter(|t| !t.is_empty()))
    }
}
