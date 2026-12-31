//! The bar of icons at the far left: the app's screens, each opened as a tab.

use crate::companion;
use crate::home::Home;
use crate::joins;
use crate::pages;
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, icons};
use crate::workspace::{HOME, Workspace};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::{self, Hand};
use orbiterm_ui_community::welcome::tips;
use orbiterm_ui_community::{inbox, roadmap};
use orbiterm_ui_messages::store::{Messages, MessagesEvent};
use orbiterm_ui_profile::{leaderboard, wrapped};
use std::time::Duration;

pub struct Place {
    /// The page's key: its icon is lit while that tab is in front.
    pub key: &'static str,
    /// An icon of the font (its name) or an svg's text.
    pub icon: &'static str,
    /// The tooltip's text key.
    pub tip: &'static str,
    /// The shortcut the tooltip names, on the Mac and on Windows.
    pub keys: Option<(&'static str, &'static str)>,
    pub open: fn(&mut Window, &mut App),
    /// The number on its corner; 0 shows none.
    pub badge: fn(&mut App) -> usize,
    /// At the bar's foot.
    pub foot: bool,
}

impl Place {
    /// The screen's short name ("dash", "git", "board"…).
    pub fn view(&self) -> &'static str {
        self.tip.rsplit('.').next().unwrap_or(self.tip)
    }
}

/// The icons a tip of the day sits beside.
const TIPS: [&str; 2] = ["notes", "themes"];

fn none(_: &mut App) -> usize {
    0
}

/// The files with changes in all the repos.
fn changed(cx: &mut App) -> usize {
    let text = orbiterm_ui_git::badge(cx);
    // "99+".
    text.parse().unwrap_or(if text.is_empty() { 0 } else { 100 })
}

pub fn places() -> Vec<Place> {
    let place = |key, icon, tip, open, badge| Place { key, icon, tip, keys: None, open, badge, foot: false };
    vec![
        place(HOME, "files", "git.ab.dash", Home::open as fn(&mut Window, &mut App), none as fn(&mut App) -> usize),
        Place { keys: Some(("⌃⇧G", "Ctrl+Shift+G")), ..place(orbiterm_ui_git::KEY, "source-control", "git.ab.git", orbiterm_ui_git::open, changed) },
        place("notes", icons::NOTEPAD, "git.ab.notes", orbiterm_ui_notes::open, none),
        place(roadmap::KEY, "rocket", "git.ab.roadmap", roadmap::open, |cx| roadmap::badge(cx).map_or(0, |(n, _)| n)),
        place("friends", "organization", "git.ab.friends", joins::friends, joins::unread),
        place(leaderboard::KEY, "trophy", "git.ab.board", leaderboard::open, none),
        place("themes", "symbol-color", "git.ab.themes", orbiterm_ui_settings::open_themes, none),
        place(inbox::KEY, "bell", "git.ab.notifications", inbox::open, inbox::unread),
        Place { foot: true, ..place("feedback", "feedback", "git.ab.feedback", joins::feedback, none) },
    ]
}

pub struct Activity {
    /// The year's story, once it was watched.
    story: Entity<wrapped::EntryIcon>,
    /// The friends' requests that waited when it was last drawn, and how often one more came: each time their number jumps.
    asked: usize,
    jumps: usize,
    _again: Vec<Subscription>,
}

impl Activity {
    pub fn new(workspace: &Entity<Workspace>, cx: &mut Context<Self>) -> Self {
        let (store, inbox) = (roadmap::store(cx), inbox::Model::global(cx));
        let git = orbiterm_ui_git::last(cx);
        let story = cx.new(wrapped::EntryIcon::new);
        let mut again = vec![
            cx.observe(&story, |_, _, cx| cx.notify()),
            cx.observe(&git, |_, _, cx| cx.notify()),
            cx.observe(workspace, |_, _, cx| cx.notify()),
            cx.observe(&store, |_, _, cx| cx.notify()),
            cx.subscribe(&inbox, |_, _, _: &inbox::ModelEvent, cx| cx.notify()),
        ];
        if let Some(messages) = Messages::global(cx) {
            again.push(cx.subscribe(&messages, |_, _, event: &MessagesEvent, cx| {
                if matches!(event, MessagesEvent::Friends) {
                    cx.notify();
                }
            }));
        }
        Activity { story, asked: 0, jumps: 0, _again: again }
    }
}

impl Render for Activity {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // `.np-icon`: 26 px.
        let svg_em = ui::scope::css_em(window, 26.0);
        let front = pages::frame(cx).and_then(|f| f.front_page(cx));
        let asked = joins::waiting(cx).0;
        if std::mem::replace(&mut self.asked, asked) < asked && !cx.reduce_motion() {
            self.jumps += 1;
        }
        let jumps = self.jumps;
        let place = |p: Place, cx: &mut Context<Self>| place(p, front.as_deref(), svg_em, jumps, cx);
        // A server without a roadmap has no rocket.
        let gone = roadmap::store(cx).read(cx).missing;
        let (foot, top): (Vec<Place>, Vec<Place>) = places().into_iter().filter(|p| !(gone && p.key == roadmap::KEY)).partition(|p| p.foot);
        let feedback: Vec<_> = foot.into_iter().map(|p| ring(place(p, cx))).collect();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .gap(cpx(8.0))
            .pt(cpx(3.0))
            .border_1()
            .map(|d| match hand::own() {
                true => d.border_color(transparent_black()).child(hand::strip_frame(ui::line())),
                false => d.border_color(ui::line()),
            })
            .bg(ui::glass())
            .children(top.into_iter().map(|p| place(p, cx)).collect::<Vec<_>>())
            .children(wrapped::EntryIcon::shown(cx).then(|| self.story.clone()))
            .children(feedback)
            .children(shape::brackets())
    }
}

/// What a screen reader hears for the friends' icon: whether its number counts requests or messages.
fn friends_label(cx: &App) -> String {
    match joins::waiting(cx) {
        (0, 0) => t("git.ab.friends"),
        (0, unread) => tp("cloud.friends.abUnread", &[("count", &unread.to_string())]),
        (requests, _) => tp("cloud.friends.abRequests", &[("count", &requests.to_string())]),
    }
}

/// `.vs-badge`, `grown` times its size round its middle.
fn count(n: usize, grown: f32) -> Div {
    let of = |css: f32| cpx(css * grown);
    if hand::own() {
        let text = if n > 99 { "99+".to_owned() } else { n.to_string() };
        return div().absolute().top(cpx(1.0)).right_0().text_color(c("warn")).font_weight(FontWeight::BOLD).text_size(of(9.0)).line_height(of(12.0)).child(text);
    }
    div()
        .absolute()
        .top(cpx(18.0) - (of(16.0) - cpx(16.0)) / 2.0)
        .right(cpx(3.0) - (of(16.0) - cpx(16.0)) / 2.0)
        .min_w(of(16.0))
        .h(of(16.0))
        .px(of(4.0))
        .rounded_full()
        .bg(c("accent"))
        .text_color(c("ink"))
        // `--ui`: the system's own font, whatever the app's text is in.
        .font_family(if cfg!(windows) { "Segoe UI" } else { ".SystemUIFont" })
        .text_size(of(9.0))
        .line_height(of(16.0))
        .text_center()
        .font_weight(FontWeight::SEMIBOLD)
        .child(if n > 99 { "99+".to_owned() } else { n.to_string() })
}

/// One place in the bar: its picture, how many wait there, what a click opens. `front`: the page in front.
fn place(p: Place, front: Option<&str>, svg_em: f32, jumps: usize, cx: &mut Context<Activity>) -> Stateful<Div> {
    let tip = p.keys.map_or_else(|| t(p.tip), |(mac, win)| tp(p.tip, &[("keys", if cfg!(target_os = "macos") { mac } else { win })]));
    let label = if p.key == "friends" { friends_label(cx) } else { tip.clone() };
    let on = front.is_some_and(|f| f == p.key || f.strip_prefix(p.key).is_some_and(|r| r.starts_with(':')));
    let badge = (p.badge)(cx);
    // `.rm-fresh`: the rocket glows until the new round was looked at.
    let fresh = p.key == roadmap::KEY && roadmap::badge(cx).is_some_and(|(_, fresh)| fresh);
    let (open, view) = (p.open, p.view());
    let (name, side) = (p.icon, if p.foot { 20.0 } else { 24.0 });
    let look = shape::hand();
    let drawn = move |color: Hsla| {
        if look != Hand::Usual && name.starts_with("<svg") {
            ui::picture(name).flex_none().size(cpx(16.0)).text_color(color).into_any_element()
        } else if look != Hand::Usual {
            ui::codicon::at(ui::codicon::glyph(name), color).size(cpx(16.0)).text_size(cpx(16.0)).into_any_element()
        } else if name.starts_with("<svg") {
            ui::icon(name, svg_em, color).into_any_element()
        } else {
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(cpx(side))
                .font_family("codicon")
                .text_size(cpx(side))
                .line_height(relative(1.0))
                .text_color(color)
                .child(ui::codicon::glyph(name).to_string())
                .into_any_element()
        }
    };
    let lit = if look == Hand::Blocks { c("ink") } else { hand::on() };
    let base = if p.foot { c("accent") } else if on { lit } else { c(if hand::own() { "txt2" } else { "dim" }) };
    let over = match (p.foot, on) {
        (true, _) => if hand::own() { hand::on() } else { c("ink") },
        (_, true) => lit,
        _ => if hand::own() { hand::on() } else { c("accent-soft") },
    };
    div()
        .id(p.key)
        .group("ab")
        .relative()
        .flex()
        .items_center()
        .justify_center()
        // In a low window the places give way, down to their pictures.
        .size(cpx(36.0))
        .min_h(cpx(24.0))
        .cursor_pointer()
        .aria_label(label)
        .tooltip(ui::tip(tip))
        .on_click(move |_, window, cx| {
            if TIPS.contains(&p.key) {
                tips::used(p.key, cx);
            }
            if p.key == "themes" {
                orbiterm_mascot::theme_chooser_opened(cx);
            }
            open(window, cx);
        })
        .when(TIPS.contains(&p.key), |d| d.child(tips::anchor(p.key)))
        .when(!p.foot, |d| d.children(companion::mark(format!("view:{view}"))))
        .map(|d| match look {
            _ if p.foot => d,
            Hand::Usual => d.when(on, |d| d.child(div().absolute().inset(cpx(2.0)).rounded(cpx(6.0)).bg(ca("accent", 0.18)))),
            // `›` stands before the place that is open.
            Hand::Characters if on => {
                let mark = div().absolute().left(cpx(2.0)).text_color(lit).font_weight(FontWeight::BOLD).text_size(cpx(14.0)).line_height(relative(1.0)).child("\u{203a}");
                d.bg(hand::pick(0.18)).child(mark)
            }
            Hand::Blocks if on => d.bg(hand::on()),
            _ => d.hover(|s| s.bg(hand::touch(0.1))),
        })
        .child(div().relative().group_hover("ab", |s| s.opacity(0.0)).child(if fresh && !hand::own() {
            let glyph = ui::glow::glow(ui::codicon::glyph("rocket").to_string(), 10.0, ca("accent", 0.9));
            let lit = div().flex().justify_center().size(cpx(24.0)).font_family("codicon").text_size(cpx(24.0)).line_height(relative(1.0)).text_color(c("accent")).child(glyph);
            div().relative().child(drawn(base)).child(ui::motion::breathing(Duration::from_millis(2400), lit)).into_any_element()
        } else {
            drawn(base)
        }))
        .child(div().absolute().invisible().group_hover("ab", |s| s.visible()).child(drawn(over)))
        .when(badge > 0, |d| {
            if p.key != "friends" || jumps == 0 {
                return d.child(count(badge, 1.0));
            }
            // `vs-bump 0.22s`: up to 1.15 and back.
            d.child(div().with_animation(("jump", jumps), Animation::new(Duration::from_millis(220)), move |d, k| {
                let up = if k < 0.5 { ui::ease::ease_out(k * 2.0) } else { 1.0 - ui::ease::ease_out(k * 2.0 - 1.0) };
                d.absolute().inset_0().child(count(badge, 1.0 + 0.15 * up))
            }))
        })
}

/// The light round the ring that comes and goes every three seconds: `box-shadow: 0 0 20px`, moved by the window.
fn beacon() -> Svg {
    const LIGHT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-50 -50 100 100"><defs><filter id="b" x="-2" y="-2" width="5" height="5"><feGaussianBlur stdDeviation="10"/></filter><mask id="o" maskUnits="userSpaceOnUse" x="-50" y="-50" width="100" height="100"><rect x="-50" y="-50" width="100" height="100" fill="#fff"/><circle r="20"/></mask></defs><g mask="url(#o)"><circle r="20" filter="url(#b)"/></g></svg>"##;
    let breath = TimedTransformation::new(Duration::from_millis(1500)).from(Transformation::alpha(0.0)).to(Transformation::alpha(1.0));
    svg()
        .data(LIGHT.as_bytes())
        .absolute()
        .left(cpx(-30.0))
        .top(cpx(-30.0))
        .size(cpx(100.0))
        .text_color(ca("accent", 0.6))
        .with_timed_transformation(breath.with_alpha_easing(Easing::EaseInOut).alternate().always())
}

/// Feedback at the foot: the ring and its beacon, the name under it.
fn ring(place: Stateful<Div>) -> Stateful<Div> {
    let name = || {
        let (own, words) = (hand::own(), t("git.ab.feedbackLabel"));
        div()
            .absolute()
            .top(relative(1.0))
            .mt(cpx(4.0))
            .left_0()
            .w_full()
            .flex()
            .justify_center()
            .child(
                div()
                    // Their letters are wider: two words stand under each other.
                    .map(|d| if own { d.w_full().text_center() } else { d.whitespace_nowrap() })
                    .text_size(cpx(if own { 6.5 } else { 8.0 }))
                    .line_height(relative(1.0))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c("accent-soft"))
                    .map(|d| if own { d.child(words) } else { d.child(shape::spaced(&words, 0.04)) }),
            )
    };
    if hand::own() {
        let key = div().size_full().flex().items_center().justify_center().text_color(c("accent")).as_key().hover(|s| s.text_color(hand::on()));
        return div().id("ring").text_selectable(false).relative().mt_auto().mb(cpx(20.0)).size(cpx(38.0)).min_h(cpx(22.0)).child(key.child(place)).child(name());
    }
    div()
        .id("ring")
        .text_selectable(false)
        .group("ring")
        .relative()
        .mt_auto()
        .mb(cpx(20.0))
        .size(cpx(40.0))
        .min_h(cpx(22.0))
        .rounded_full()
        .border_1()
        .border_color(hand::rim(0.6))
        .bg(hand::wash(0.14))
        .shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.35)).blur_radius(cpx(12.0))])
        .transition(ui::motion::ms(180))
        .hover(|s| s.bg(c("accent")).shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.75)).blur_radius(cpx(22.0))]))
        .child(div().absolute().inset(px(-1.0)).group_hover("ring", |s| s.invisible()).child(beacon()))
        .child(div().absolute().inset(px(-1.0)).flex().items_center().justify_center().child(place))
        .child(name())
}
