//! The bar of icons at the far left: the app's screens, each opened as a tab.

use crate::companion;
use crate::home::Home;
use crate::joins;
use crate::pages;
use crate::ui::{self, c, ca, icon, icons};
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
        place(HOME, icons::DASHBOARD, "git.ab.dash", Home::open as fn(&mut Window, &mut App), none as fn(&mut App) -> usize),
        Place { keys: Some(("⌃⇧G", "Ctrl+Shift+G")), ..place(orbiterm_ui_git::KEY, icons::SOURCE_CONTROL, "git.ab.git", orbiterm_ui_git::open, changed) },
        place("notes", icons::NOTES, "git.ab.notes", orbiterm_ui_notes::open, none),
        place(roadmap::KEY, icons::ROCKET, "git.ab.roadmap", roadmap::open, |cx| roadmap::badge(cx).map_or(0, |(n, _)| n)),
        place("friends", icons::PEOPLE, "git.ab.friends", joins::friends, joins::unread),
        place(leaderboard::KEY, icons::TROPHY, "git.ab.board", leaderboard::open, none),
        place("themes", icons::PALETTE, "git.ab.themes", orbiterm_ui_settings::open_themes, none),
        place(inbox::KEY, icons::BELL, "git.ab.notifications", inbox::open, inbox::unread),
        Place { foot: true, ..place("feedback", icons::FEEDBACK, "git.ab.feedback", joins::feedback, none) },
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let front = pages::frame(cx).and_then(|f| f.front_page(cx));
        let place = |p: Place, cx: &mut Context<Self>| {
            let tip = p.keys.map_or_else(|| t(p.tip), |(mac, win)| tp(p.tip, &[("keys", if cfg!(target_os = "macos") { mac } else { win })]));
            let on = front.as_deref().is_some_and(|f| f == p.key || f.strip_prefix(p.key).is_some_and(|r| r.starts_with(':')));
            let badge = (p.badge)(cx);
            let (open, view) = (p.open, p.view());
            div()
                .id(p.key)
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(px(36.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .aria_label(tip.clone())
                .when(on, |d| d.bg(ca("accent", 0.18)))
                .hover(|s| s.bg(ca("accent", 0.1)))
                .tooltip(ui::tip(tip))
                .on_click(move |_, window, cx| {
                    if TIPS.contains(&p.key) {
                        tips::used(p.key, cx);
                    }
                    if p.key == "themes" {
                        orbiterm_web::mascot::theme_chooser_opened(cx);
                    }
                    open(window, cx);
                })
                .when(TIPS.contains(&p.key), |d| d.child(tips::anchor(p.key)))
                .when(!p.foot, |d| d.children(companion::mark(format!("view:{view}"))))
                .child(icon(p.icon, 1.55, c(if on { "accent" } else { "txt3" })))
                .when(badge > 0, |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(18.0))
                            .right(px(1.0))
                            .min_w(px(15.0))
                            .px(px(4.0))
                            .rounded_full()
                            .bg(c("accent"))
                            .text_color(c("ink"))
                            .text_size(px(9.0))
                            .text_center()
                            .font_weight(FontWeight::BOLD)
                            .child(if badge > 99 { "99+".to_owned() } else { badge.to_string() }),
                    )
                })
        };
        let (foot, top): (Vec<Place>, Vec<Place>) = places().into_iter().partition(|p| p.foot);
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.0))
            .py(px(5.0))
            .border_1()
            .border_color(ui::line())
            .bg(c("panel"))
            .children(top.into_iter().map(|p| place(p, cx)).collect::<Vec<_>>())
            .children(wrapped::EntryIcon::shown(cx).then(|| self.story.clone()))
            .child(div().flex_1())
            .children(foot.into_iter().map(|p| place(p, cx)).collect::<Vec<_>>())
    }
}
