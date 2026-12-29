//! The bar of icons at the far left: the app's screens, each opened as a tab.

use crate::companion;
use crate::home::Home;
use crate::joins;
use crate::pages;
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, icons};
use std::time::Duration;
use crate::workspace::{HOME, Workspace};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui_community::welcome::tips;
use orbiterm_ui_community::{inbox, roadmap};
use orbiterm_ui_messages::store::{Messages, MessagesEvent};
use orbiterm_ui_profile::{leaderboard, wrapped};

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
        Activity { story, _again: again }
    }
}

impl Render for Activity {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // `.np-icon`: 26 px.
        let svg_em = ui::scope::css_em(window, 26.0);
        let front = pages::frame(cx).and_then(|f| f.front_page(cx));
        let place = |p: Place, cx: &mut Context<Self>| {
            let tip = p.keys.map_or_else(|| t(p.tip), |(mac, win)| tp(p.tip, &[("keys", if cfg!(target_os = "macos") { mac } else { win })]));
            let on = front.as_deref().is_some_and(|f| f == p.key || f.strip_prefix(p.key).is_some_and(|r| r.starts_with(':')));
            let badge = (p.badge)(cx);
            let (open, view) = (p.open, p.view());
            let (name, side) = (p.icon, if p.foot { 20.0 } else { 24.0 });
            let drawn = move |color: Hsla| {
                if name.starts_with("<svg") {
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
                        .child(orbiterm_ui_git::codicon::glyph(name).to_string())
                        .into_any_element()
                }
            };
            let base = if p.foot { c("accent") } else if on { c("accent") } else { c("dim") };
            div()
                .id(p.key)
                .group("ab")
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(cpx(36.0))
                .cursor_pointer()
                .aria_label(tip.clone())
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
                .when(on && !p.foot, |d| d.child(div().absolute().inset(cpx(2.0)).rounded(cpx(6.0)).bg(ca("accent", 0.18))))
                .child(div().relative().group_hover("ab", |s| s.opacity(0.0)).child(drawn(base)))
                .child(div().absolute().invisible().group_hover("ab", |s| s.visible()).child(drawn(if p.foot { c("ink") } else if on { c("accent") } else { c("accent-soft") })))
                .when(badge > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(cpx(18.0))
                            .right(cpx(3.0))
                            .min_w(cpx(16.0))
                            .h(cpx(16.0))
                            .px(cpx(4.0))
                            .rounded_full()
                            .bg(c("accent"))
                            .text_color(c("ink"))
                            .text_size(cpx(9.0))
                            .line_height(cpx(16.0))
                            .text_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if badge > 99 { "99+".to_owned() } else { badge.to_string() }),
                    )
                })
        };
        let (foot, top): (Vec<Place>, Vec<Place>) = places().into_iter().partition(|p| p.foot);
        let feedback: Vec<AnyElement> = foot.into_iter().map(|p| {
            // The ring and its beacon, the name under it.
            let ring = div()
                .id("ring")
                .relative()
                .flex_none()
                .size(cpx(40.0))
                .rounded_full()
                .border_1()
                .border_color(ca("accent", 0.6))
                .bg(ca("accent", 0.14))
                .shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.35)).blur_radius(cpx(12.0))])
                .hover(|s| s.bg(c("accent")).shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.75)).blur_radius(cpx(22.0))]))
                .child(ui::motion::looping(Duration::from_secs(3), |k| {
                    div().absolute().inset(px(-1.0)).rounded_full().shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.6 * (1.0 - (2.0 * k - 1.0).abs()))).blur_radius(cpx(20.0))]).into_any_element()
                }))
                .child(div().absolute().inset(px(-1.0)).flex().items_center().justify_center().child(place(p, cx)))
                .child(
                    div()
                        .absolute()
                        .top(cpx(40.0 + 4.0))
                        .left_0()
                        .w_full()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .whitespace_nowrap()
                                .text_size(cpx(8.0))
                                .line_height(relative(1.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(c("accent-soft"))
                                .child(t("git.ab.feedbackLabel")),
                        ),
                );
            ring.into_any_element()
        }).collect();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .items_center()
            .gap(cpx(8.0))
            .pt(cpx(3.0))
            .border_1()
            .border_color(ui::line())
            .bg(ca("panel", 0.8))
            .children(top.into_iter().map(|p| place(p, cx)).collect::<Vec<_>>())
            .children(wrapped::EntryIcon::shown(cx).then(|| self.story.clone()))
            .child(div().flex_1())
            .children(feedback)
            .child(div().flex_none().h(cpx(20.0) - cpx(8.0)))
            .children(ui::shape::corner_marks())
    }
}
