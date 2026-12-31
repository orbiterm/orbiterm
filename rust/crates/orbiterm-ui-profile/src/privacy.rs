//! Who sees your profile (web-privacy.js): the pill on each part of your page, the bar with its address, the one-time note, and
//! Settings > Privacy's groups for the profile, its comments and the friends' board. The switches themselves are in `mine`.

use crate::common::{self, int, round_button, s, sans, u};
use orbiterm_ui::gradient::{Far, radial};
use crate::mine::{self, Mine, mine};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_base::{t, tp};
use orbiterm_ui::online::Online;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, icon, layer, mono, tip};
use orbiterm_ui_settings::kit::{self, Look};
use serde_json::{Value, json};
use std::rc::Rc;

macro_rules! drawn {
    ($box:literal, $w:literal, $body:literal) => {
        concat!(r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 "##, $box, " ", $box, r##"" fill="none" stroke="#000" stroke-width=""##, $w, r##"" stroke-linecap="round" stroke-linejoin="round">"##, $body, "</svg>")
    };
}

const GLOBE: &str = drawn!("16", "1.6", r#"<circle cx="8" cy="8" r="6.3"/><path d="M1.7 8h12.6M8 1.7c1.7 1.8 2.5 3.9 2.5 6.3S9.7 12.5 8 14.3C6.3 12.5 5.5 10.4 5.5 8S6.3 3.5 8 1.7z"/>"#);
const EYE: &str = drawn!("16", "1.7", r#"<path d="M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"/><circle cx="8" cy="8" r="2"/>"#);
const EYE_OFF: &str = drawn!("16", "1.7", r#"<path d="M6.2 3.8A6.8 6.8 0 0 1 8 3.5C12 3.5 14.5 8 14.5 8a12 12 0 0 1-1.8 2.4M4 5.3C2.4 6.5 1.5 8 1.5 8S4 12.5 8 12.5c1 0 1.9-.3 2.7-.7"/><path d="M6.6 6.6a2 2 0 0 0 2.8 2.8M2 2l12 12"/>"#);
pub const LOCK: &str = drawn!("24", "2", r#"<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/>"#);
const FRIENDS: &str = drawn!("16", "1.7", r#"<circle cx="5.8" cy="5.3" r="2.4"/><path d="M1.5 13.3c.5-2.5 2.2-3.9 4.3-3.9s3.8 1.4 4.3 3.9"/><circle cx="11.4" cy="5.8" r="1.9"/><path d="M11.3 9.4c1.7.1 2.9 1.4 3.2 3.4"/>"#);
const COPY: &str = drawn!("16", "1.7", r#"<rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M10.5 3.5v-.3A1.2 1.2 0 0 0 9.3 2H3.2A1.2 1.2 0 0 0 2 3.2v6.1a1.2 1.2 0 0 0 1.2 1.2h.3"/>"#);

// ---------- the parts of your page ----------

#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Hours,
    /// MOST USED AI.
    Ai,
    Tokens,
    Badges,
}

impl Part {
    fn on(self, cx: &mut App) -> bool {
        let me = mine(cx);
        match self {
            Part::Hours => mine::hours_shown(cx),
            Part::Badges => me.read(cx).badges_shown(),
            Part::Ai | Part::Tokens => me.read(cx).tokens_detail() && mine::hours_shown(cx),
        }
    }

    /// Only you see it: it is drawn dimmed.
    pub fn off(self, cx: &mut App) -> bool {
        mine(cx).read(cx).has_page() && !self.on(cx)
    }

    /// Your AIs show only with your hours: switching them on switches on what they need.
    fn flip(self, cx: &mut App) {
        let me = mine(cx);
        let on = self.on(cx);
        match self {
            Part::Hours => mine::set_hours_shown(!on, cx),
            Part::Badges => me.update(cx, |m, cx| m.set_badges_shown(!on, cx)),
            Part::Ai | Part::Tokens => {
                if !me.read(cx).tokens_detail() {
                    me.update(cx, |m, cx| m.set_tokens_detail(true, true, cx));
                } else if !mine::hours_shown(cx) {
                    mine::set_hours_shown(true, cx);
                } else {
                    me.update(cx, |m, cx| m.set_tokens_detail(false, true, cx));
                }
            }
        }
    }
}

/// Who sees a part of your page and the click that changes it, for the end of its heading's line. None without a page.
pub fn who(part: Part, cx: &mut App) -> Option<AnyElement> {
    let me = mine(cx);
    if !me.read(cx).has_page() {
        return None;
    }
    let (on, friends) = (part.on(cx), !me.read(cx).public());
    let (kind, short, what) = match part {
        Part::Hours => ("hours", "", "hours"),
        Part::Ai => ("ai", "Short", "tools"),
        Part::Tokens => ("tok", "", "tools"),
        Part::Badges => ("badges", "", "badges"),
    };
    let sees = match (on, friends) {
        (false, _) => "you",
        (true, true) => "friends",
        (true, false) => "everyone",
    };
    let words = t(&format!("settings.wp.who.{sees}"));
    let act = if on { "hide" } else { "show" };
    let lower = orbiterm_base::i18n::lower(&words);
    let label = tp("settings.wp.who.label", &[("name", &t(&format!("settings.wp.part.{what}.name"))), ("words", &lower), ("action", &t(&format!("settings.wp.part.{what}.{act}")))]);
    let color = if on { c("txt3") } else { c("amber") };
    let picture = match sees {
        "you" => LOCK,
        "friends" => FRIENDS,
        _ => EYE,
    };
    let said = if short.is_empty() { words } else { t(&format!("settings.wp.who.{sees}{short}")) };
    if hand::own() {
        return Some(who_in_frame(part, on, kind, picture, said, t(&format!("settings.wp.{act}")), label, t(&format!("settings.wp.part.{what}.title.{act}"))));
    }
    let verb = div()
        .h(u(18.0))
        .flex()
        .items_center()
        .px(u(8.0))
        .rounded_full()
        .font_weight(FontWeight::SEMIBOLD)
        .map(|d| if on { d.bg(orbiterm_ui::hand::pick(0.16)).text_color(c("accent-pale")).group_hover("who", |s| s.bg(orbiterm_ui::hand::touch(0.3)).text_color(c("hi"))) } else { d.bg(linear_gradient(180.0, linear_color_stop(rgb(0xffe48a), 0.0), linear_color_stop(c("amber"), 1.0))).text_color(c("ink")) })
        .child(t(&format!("settings.wp.{act}")));
    Some(
        div()
            .id(SharedString::from(format!("who-{kind}")))
            .group("who")
            .flex()
            .flex_none()
            .items_center()
            .gap(u(7.0))
            .h(u(26.0))
            .pl(u(10.0))
            .pr(u(5.0))
            .rounded_full()
            .border_1()
            .cursor(pointer())
            .role(Role::Button)
            .tab_index(0)
            .aria_label(label)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .tooltip(tip(t(&format!("settings.wp.part.{what}.title.{act}"))))
            .font_family(sans())
            .font_weight(FontWeight::MEDIUM)
            .text_size(u(12.0))
            .line_height(u(16.0))
            .whitespace_nowrap()
            .text_color(color)
            .map(|d| if on { d.border_color(orbiterm_ui::hand::rim(0.2)).bg(orbiterm_ui::hand::touch(0.07)).hover(|s| s.border_color(orbiterm_ui::hand::rim(0.5)).text_color(c("txt2"))) } else { d.border_color(ca("amber", 0.5)).bg(ca("amber", 0.08)) })
            .focus_visible(|s| s.border_color(c("accent-pale")))
            .on_click(move |_, _, cx| part.flip(cx))
            .child(icon(picture, 1.04, color).flex_none())
            .child(said)
            .child(verb)
            .into_any_element(),
    )
}

/// The same in the two themes: plain words, and the verb as a key.
#[allow(clippy::too_many_arguments)]
fn who_in_frame(part: Part, on: bool, kind: &str, picture: &'static str, said: String, verb: String, label: String, about: String) -> AnyElement {
    let color = c(if on { "txt3" } else { "amber" });
    div()
        .id(SharedString::from(format!("who-{kind}")))
        .group("who")
        .flex()
        .flex_none()
        .items_center()
        .gap(u(6.0))
        .h(u(20.0))
        .cursor(pointer())
        .role(Role::Button)
        .tab_index(0)
        .aria_label(label)
        .aria_toggled(if on { Toggled::True } else { Toggled::False })
        .tooltip(tip(about))
        .font_weight(FontWeight::NORMAL)
        .text_size(u(12.0))
        .line_height(u(16.0))
        .whitespace_nowrap()
        .text_color(color)
        .on_click(move |_, _, cx| part.flip(cx))
        .child(icon(picture, 12.0 / 12.5, color).flex_none())
        .child(said)
        .child(div().flex().items_center().h(u(20.0)).px(u(7.0)).font_weight(FontWeight::BOLD).text_color(if on { c("accent") } else { color }).as_key().group_hover("who", |s| s.as_key_over()).child(verb))
        .into_any_element()
}

fn copy_link(cx: &mut App) {
    if let Some(url) = mine(cx).read(cx).web.as_ref().filter(|w| !w.path.is_empty()).map(mine::Web::url) {
        cx.write_to_clipboard(ClipboardItem::new_string(url));
        layer::toast(t("settings.wp.copied"), cx);
    }
}

/// Whether your page is for everyone, its address, and the button that hides or shows it: the top right of your profile.
pub fn bar(cx: &mut App) -> Option<AnyElement> {
    let me = mine(cx);
    let web = me.read(cx).web.clone().filter(|w| !w.path.is_empty())?;
    let public = web.profile;
    let flip = if public { round_button("vis-hide", Some(EYE_OFF), t("settings.wp.bar.hideMine"), false) } else { round_button("vis-show", Some(EYE), t("settings.wp.bar.showMine"), true) };
    let flip = flip.on_click(move |_, _, cx| me.update(cx, |m, cx| m.set_public(!public, false, cx)));
    if hand::own() {
        return Some(div().flex().items_center().min_w_0().gap(u(14.0)).font_family(sans()).child(bar_in_frame(&web)).child(flip).into_any_element());
    }
    let state = div()
        .flex()
        .items_center()
        .min_w_0()
        .gap(u(8.0))
        .h(u(36.0))
        .pl(u(14.0))
        .pr(u(if public { 6.0 } else { 14.0 }))
        .rounded_full()
        .bg(ca("glass-top", 0.55))
        .shadow(vec![
            BoxShadow { color: black().opacity(0.35), offset: point(px(0.0), orbiterm_ui::scope::cpx(6.0)), blur_radius: orbiterm_ui::scope::cpx(20.0), spread_radius: px(0.0), inset: false },
            BoxShadow { color: if public { ca("accent", 0.16) } else { ca("amber", 0.45) }, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(1.0), inset: true },
            BoxShadow { color: hsla(0.07, 1.0, 0.92, 0.13), offset: point(px(0.0), px(1.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: true },
        ])
        .font_weight(FontWeight::MEDIUM)
        .text_size(u(13.0))
        .line_height(u(18.0))
        .whitespace_nowrap()
        .text_color(c("txt2"))
        .child(icon(if public { GLOBE } else { LOCK }, 1.2, c(if public { "accent-soft" } else { "amber" })).flex_none())
        .child(common::rich(&t(if public { "settings.wp.bar.public" } else { "settings.wp.bar.hidden" }), FontWeight::SEMIBOLD))
        .when(public, |d| {
            let url = web.url();
            d.child(
                div()
                    .id("vis-url")
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .font_family(mono())
                    .text_size(u(12.0))
                    .text_color(c("accent-soft"))
                    .cursor(pointer())
                    .role(Role::Link)
                    .aria_label(web.short_url())
                    .tab_index(0)
                    .hover(|s| s.underline())
                    .focus_visible(|s| s.underline().text_color(c("hi")))
                    .tooltip(tip(t("settings.wp.bar.viewWeb")))
                    .on_click(move |_, _, cx| cx.open_url(&url))
                    .child(web.short_url()),
            )
            .child(
                div()
                    .id("vis-copy")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(5.0))
                    .h(u(26.0))
                    .px(u(10.0))
                    .rounded_full()
                    .bg(orbiterm_ui::hand::wash(0.14))
                    .text_color(c("accent-pale"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(u(12.0))
                    .cursor(pointer())
                    .role(Role::Button)
                    .tab_index(0)
                    .aria_label(t("settings.wp.bar.copyTip"))
                    .tooltip(tip(t("settings.wp.bar.copyTip")))
                    .hover(|s| s.bg(orbiterm_ui::hand::touch(0.26)).text_color(c("hi")))
                    .focus_visible(|s| s.bg(orbiterm_ui::hand::touch(0.26)).text_color(c("hi")))
                    .on_click(|_, _, cx| copy_link(cx))
                    .child(icon(COPY, 0.96, c("accent-pale")))
                    .child(t("settings.page.copy")),
            )
        });
    Some(div().flex().items_center().min_w_0().gap(u(8.0)).font_family(sans()).child(state.backdrop(20.0, 1.6, px(999.0))).child(flip).into_any_element())
}

/// Who sees your page and its address, in the two themes: a line of plain words with a key at its end.
fn bar_in_frame(web: &mine::Web) -> Div {
    let public = web.profile;
    let color = c(if public { "txt3" } else { "amber" });
    let words = common::rich_in(&t(if public { "settings.wp.bar.public" } else { "settings.wp.bar.hidden" }), FontWeight::BOLD, if public { c("hi") } else { color });
    let line = div().flex().items_center().min_w_0().gap(u(8.0)).whitespace_nowrap().text_size(u(12.0)).line_height(u(16.0)).text_color(color).child(icon(if public { GLOBE } else { LOCK }, 1.28, color).flex_none()).child(div().flex_none().child(words));
    if !public {
        return line;
    }
    let url = web.url();
    let address = orbiterm_ui::one_line(web.short_url()).id("vis-url").text_color(c("sky")).cursor(pointer()).role(Role::Link).aria_label(web.short_url()).tab_index(0).hover(|s| s.text_color(hand::on())).tooltip(tip(t("settings.wp.bar.viewWeb"))).on_click(move |_, _, cx| cx.open_url(&url));
    let copy = div()
        .id("vis-copy")
        .group("vis-copy")
        .flex()
        .flex_none()
        .items_center()
        .gap(u(6.0))
        .h(u(24.0))
        .px(u(10.0))
        .font_weight(FontWeight::BOLD)
        .text_color(c("txt2"))
        .as_key()
        .cursor(pointer())
        .role(Role::Button)
        .tab_index(0)
        .aria_label(t("settings.wp.bar.copyTip"))
        .tooltip(tip(t("settings.wp.bar.copyTip")))
        .hover(|s| s.as_key_over())
        .on_click(|_, _, cx| copy_link(cx))
        .child(icon(COPY, 8.0 / 12.5, c("txt2")).group_hover("vis-copy", |s| s.text_color(hand::on())))
        .child(t("settings.page.copy"));
    line.child(address).child(copy)
}

/// The one-time note that your profile is on the web, until it is answered. `narrow`: its buttons go under the text.
pub fn notice(narrow: bool, cx: &mut App) -> Option<AnyElement> {
    let me = mine(cx);
    let web = me.read(cx).web.clone().filter(|w| !w.path.is_empty() && !w.notice_seen)?;
    let (title, body, other, keep) = if web.profile {
        (t("settings.wp.note.pubTitle"), tp("settings.wp.note.pubBody", &[("url", &web.short_url())]), ("makePrivate", EYE_OFF), "keepPublic")
    } else {
        (t("settings.wp.note.privTitle"), t("settings.wp.note.privBody"), ("showAll", GLOBE), "keepPrivate")
    };
    let (change, stay, public) = (me.clone(), me, web.profile);
    let buttons = div()
        .flex()
        .flex_none()
        .gap(u(8.0))
        .child(round_button("note-change", Some(other.1), t(&format!("settings.wp.note.{}", other.0)), false).on_click(move |_, _, cx| change.update(cx, |m, cx| m.set_public(!public, true, cx))))
        .child(round_button("note-keep", None, t(&format!("settings.wp.note.{keep}")), true).on_click(move |_, _, cx| stay.update(cx, |m, cx| m.notice_answered(cx))));
    let words = div()
        .flex_1()
        .min_w_0()
        .text_size(u(14.0))
        .line_height(relative(1.45))
        .text_color(c("txt2"))
        .child(div().mb(u(4.0)).text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).text_size(u(hand::either(16.0, 14.0))).line_height(relative(1.3)).child(title))
        .child(common::rich(&body, FontWeight::SEMIBOLD));
    let globe = div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(48.0))
        .rounded_full()
        .relative()
        .shadow(vec![BoxShadow { color: ca("accent", 0.5), offset: point(px(0.0), px(0.0)), blur_radius: px(20.0), spread_radius: px(0.0), inset: false }])
        .child(radial((0.35, 0.3), Far::Corner, vec![(0.0, rgb(0xffd27a).into()), (0.6, c("accent")), (1.0, rgb(0x8a3d06).into())], 24.0))
        .child(div().relative().child(icon(GLOBE, 1.92, c("ink"))));
    if hand::own() {
        let row = div().id("pv-new").role(Role::Region).aria_label(t("settings.wp.note.aria")).flex().items_center().gap(u(16.0)).when(narrow, |d| d.flex_wrap()).mb(u(20.0)).px(u(20.0)).py(u(16.0));
        let globe = div().flex_none().child(icon(GLOBE, 24.0 / 12.5, c("accent")));
        return Some(row.border_1().border_color(c("accent")).font_family(sans()).child(globe).child(words.text_size(u(13.0))).child(buttons).into_any_element());
    }
    Some(
        div()
            .id("pv-new")
            .role(Role::Region)
            .aria_label(t("settings.wp.note.aria"))
            .flex()
            .items_center()
            .gap(u(16.0))
            .when(narrow, |d| d.flex_wrap())
            .mb(u(20.0))
            .px(u(20.0))
            .py(u(16.0))
            .rounded(u(4.0))
            .border_1()
            .border_color(orbiterm_ui::hand::rim(0.45))
            .relative()
            .bg(ca("panel", 0.9))
            .shadow(vec![BoxShadow { color: black().opacity(0.35), offset: point(px(0.0), px(12.0)), blur_radius: px(32.0), spread_radius: px(0.0), inset: false }])
            .font_family(sans())
            .child(radial((0.0, 0.0), Far::Parts(0.7, 1.4), vec![(0.0, ca("accent", 0.2)), (0.7, ca("accent", 0.0))], 3.0))
            .child(globe)
            .child(words)
            .child(buttons)
            .into_any_element(),
    )
}

// ---------- Settings > Privacy ----------

/// A row with a switch, its words under `settings.<key>`, `.hint` and `.tip`; `sub`: one that belongs to the row over it.
fn switched(key: &'static str, sub: bool, on: bool, able: bool, change: impl Fn(bool, &mut App) + 'static) -> AnyElement {
    let words = |of: &str| t(&format!("settings.{key}{of}"));
    let switch = kit::switch(key, on, able, words(".tip"), move |on, _, cx| change(on, cx));
    if sub { kit::sub(words(""), words(".hint"), switch) } else { kit::line(words(""), words(".hint"), switch) }.into_any_element()
}

fn button(id: impl Into<ElementId>, label: String, act: impl Fn(&mut App) + 'static) -> Stateful<Div> {
    kit::button(id, label, Look::Plain, true, move |_, _, cx| act(cx))
}

#[derive(Clone, Copy)]
enum Group {
    Page,
    Comments,
    Board,
}

struct Privacy {
    what: Group,
    mine: Entity<Mine>,
    _subs: Vec<Subscription>,
}

/// Puts the three groups at the top of Settings > Privacy.
pub fn init(cx: &mut App) {
    for (order, what) in [(10, Group::Page), (20, Group::Comments), (orbiterm_ui_settings::FRIENDS_BOARD, Group::Board)] {
        orbiterm_ui_settings::register_group("privacy", order, move |_, cx| cx.new(|cx| Privacy::new(what, cx)).into(), cx);
    }
}

impl Privacy {
    fn new(what: Group, cx: &mut Context<Self>) -> Self {
        let mine = mine(cx);
        mine.update(cx, |m, cx| {
            m.load(true, cx);
            if matches!(what, Group::Comments) {
                m.load_blocks(cx);
            }
        });
        let mut subs = vec![cx.observe(&mine, |_, _, cx| cx.notify())];
        // The hours' and the board's switches live with your XP.
        subs.extend(Online::global(cx).map(|o| {
            let mut was = (mine::hours_shown(cx), mine::listed(cx));
            cx.subscribe(&o, move |_, _, _, cx| {
                let now = (mine::hours_shown(cx), mine::listed(cx));
                if std::mem::replace(&mut was, now) != now {
                    cx.notify();
                }
            })
        }));
        Privacy { what, mine, _subs: subs }
    }

    fn page(&self, cx: &mut Context<Self>) -> Div {
        let xp = has_xp(cx);
        let (hours, m) = (mine::hours_shown(cx), self.mine.read(cx));
        let (ok, public) = (m.has_page(), m.public());
        let to = |f: fn(&mut Mine, bool, &mut Context<Mine>)| {
            let me = self.mine.clone();
            move |on: bool, cx: &mut App| me.update(cx, |m, cx| f(m, on, cx))
        };
        let about = if !ok { "settings.wp.hint.signIn" } else if public { "settings.pub.hint" } else { "settings.wp.hint.private" };
        let web = m.web.clone().filter(|_| ok).unwrap_or_default();
        // Without a page of your own "open" stays and shows the site.
        let url = if ok { web.url() } else { mine::SITE.to_owned() };
        let links = div()
            .flex()
            .gap(u(8.0))
            .when(ok, |d| d.child(button("wp-copy", t("settings.page.copy"), copy_link)))
            .child(button("wp-open", t("settings.page.open"), move |cx| cx.open_url(&url)).role(Role::Link));
        let set_public = to(|m, on, cx| m.set_public(on, false, cx));
        let show = kit::switch("pub", public, ok, t("settings.pub.tip"), move |on, _, cx| set_public(on, cx));
        let address = kit::hint(if ok { web.short_url() } else { t("settings.wp.noPage") }).font_family(mono()).font_weight(FontWeight::MEDIUM);
        let rows = vec![
            kit::line_of(kit::label(t("settings.pub"), "").child(kit::hint(t(about)).when(!public, |d| d.mt(u(2.0)))), show).into_any_element(),
            kit::line_of(kit::label(t("settings.page"), "").child(address), links).into_any_element(),
            switched("act", true, hours, xp, mine::set_hours_shown),
            switched("whn", true, m.when_shown(), ok, to(|m, on, cx| m.set_when_shown(on, cx))),
            switched("tkd", true, m.tokens_detail(), xp, to(|m, on, cx| m.set_tokens_detail(on, false, cx))),
            switched("bdg", true, m.badges_shown(), ok, to(|m, on, cx| m.set_badges_shown(on, cx))),
        ];
        let more = t(if public { "settings.wp.settingsNotePub" } else { "settings.wp.settingsNotePriv" });
        kit::group(t("settings.g.yourProfile"), rows).child(kit::note(format!("{} {more}", t("settings.wp.settingsNote"))))
    }

    fn comments(&self, cx: &mut Context<Self>) -> Div {
        let m = self.mine.read(cx);
        let (visible, who, blocks, failed) = (m.comments_visible(), m.who().to_owned(), m.blocks.clone(), m.blocks_failed);
        let to = |key: &'static str| {
            let me = self.mine.clone();
            move |on: bool, cx: &mut App| me.update(cx, |m, cx| m.set_comments(key, json!(on), cx))
        };
        let mut rows = vec![switched("cmv", false, visible, true, to("profile.commentsVisible"))];
        // Nobody else can write what nobody else sees.
        if visible {
            let me = self.mine.clone();
            let all: Vec<(&str, SharedString)> = ["everyone", "friends", "off"].map(|v| (v, t(&format!("settings.cmt.{v}")).into())).into();
            let now = all.iter().map(|(v, _)| *v).find(|v| *v == who).unwrap_or("everyone");
            let pick = kit::segments("cmt-who", Some(&now), &all, true, move |v, _, cx| me.update(cx, |m, cx| m.set_comments("profile.comments", json!(v), cx)));
            rows.push(kit::sub(t("settings.cmt"), t("settings.cmt.hint"), div().id("cmt").aria_label(t("settings.cmt.tip")).child(pick)).into_any_element());
        }
        rows.push(switched("cmtn", false, m.comments_notify(), true, to("notify.profileComments")));
        rows.push(switched("cmf", false, m.filter(), true, to("content.filterProfanity")));
        let say = |key: &str| vec![kit::note(t(key)).mt(u(4.0)).mx(u(14.0)).mb(u(10.0))];
        let list = match blocks {
            None => say(if failed { "comments.blocks.failed" } else { "comments.blocks.loading" }),
            Some(b) if b.is_empty() => say("comments.blocks.empty"),
            Some(b) => b.iter().map(|b| self.blocked(b, cx)).collect(),
        };
        let head = div().flex().flex_none().items_center().min_h(u(51.0)).py(u(10.0)).child(kit::label(t("settings.cmb"), t("settings.cmb.hint")));
        rows.push(div().flex().flex_col().child(head).child(div().flex().flex_col().pb(u(4.0)).children(list)).into_any_element());
        kit::group(t("settings.g.comments"), rows)
    }

    fn blocked(&self, person: &Value, cx: &mut App) -> Div {
        let (me, who, name) = (self.mine.clone(), person.clone(), s(person, "name"));
        div()
            .flex()
            .items_center()
            .gap(u(10.0))
            .px(u(14.0))
            .py(u(6.0))
            .font_family(sans())
            .text_size(u(14.0))
            .child(common::face(common::opt(person, "avatar").as_deref(), &name, 28.0, 2.0, c("accent"), cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_baseline()
                    .gap(u(4.0))
                    .child(orbiterm_ui::one_line(name.clone()).text_color(c("hi")).font_weight(FontWeight::BOLD))
                    .child(div().flex_none().text_color(c("txt3")).font_family(mono()).pb(u(3.5)).text_size(u(11.0)).line_height(relative(1.0)).child(common::tag(int(person, "tag")))),
            )
            .child(button(SharedString::from(format!("unblock-{}", s(person, "id"))), t("comments.blocks.unblock"), move |cx| me.update(cx, |m, cx| m.set_blocked(&who, false, cx))))
    }

    fn board(&self, cx: &mut Context<Self>) -> Div {
        let xp = has_xp(cx);
        let (listed, m) = (mine::listed(cx), self.mine.read(cx));
        let to = |f: fn(&mut Mine, bool, &mut Context<Mine>)| {
            let me = self.mine.clone();
            move |on: bool, cx: &mut App| me.update(cx, |m, cx| f(m, on, cx))
        };
        let set_attacks = to(|m, on, cx| m.set_attacks(on, cx));
        let attacks = kit::switch("atk", m.attacks(), true, t("attack.setting.aria"), move |on, _, cx| set_attacks(on, cx));
        let rows = vec![
            switched("brd", false, listed, xp, mine::set_listed),
            orbiterm_ui_settings::share_tokens_row(cx),
            switched("tkn", false, m.tokens_name(), xp, to(|m, on, cx| m.set_tokens_name(on, cx))),
            kit::line(t("attack.setting.title"), t("attack.setting.hint"), attacks).into_any_element(),
            switched("ndg", false, m.nudges(), m.loaded, to(|m, on, cx| m.set_nudges(on, cx))),
        ];
        kit::group(t("settings.g.friendsBoard"), rows).child(kit::note(t("settings.ndg.note")))
    }
}

fn has_xp(cx: &App) -> bool {
    Online::global(cx).is_some_and(|o| o.read(cx).state.xp.is_some())
}

impl Render for Privacy {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.what {
            Group::Page => self.page(cx),
            Group::Comments => self.comments(cx),
            Group::Board => self.board(cx),
        }
    }
}

/// `who` and `Part::off` for a part that is an entity of its own.
pub fn head(part: Part) -> Rc<dyn Fn(f32, &mut Window, &mut App) -> Option<AnyElement>> {
    Rc::new(move |_, _, cx| who(part, cx))
}
