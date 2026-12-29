//! What comes over the main window by itself: the welcome of a computer without an account, a restriction, the tip of the day.

use crate::ui::online::{Online, OnlineEvent};
use crate::window::quietly;
use gpui::prelude::*;
use gpui::*;
use orbiterm_cloud::cloud::Link;
use orbiterm_model::shortcuts::{Platform, Shortcuts};
use orbiterm_ui_community::feedback::restrictions;
use orbiterm_ui_community::notes::Keys;
use orbiterm_ui_community::welcome::{self, tips::TipOfDay, welcome::Done, welcome::Welcome};
use std::time::Duration;

struct Start {
    welcome: Option<Entity<Welcome>>,
    tips: Entity<TipOfDay>,
    /// The restrictions were asked for since the line is there.
    asked: bool,
}
impl Global for Start {}

/// The shortcuts the tips name, as they are set now.
pub fn keys(_: &App) -> Keys {
    let set = Shortcuts::new(Platform::current());
    let labels = ["shortcutsWheel", "copyReply", "undoClose"].map(|id| (id.to_owned(), set.label(&set.combo(id)))).to_vec();
    Keys { labels, fingers: Some(Shortcuts::ring_fingers() as u8) }
}

/// Once the line to the server is there.
pub fn init(window: &mut Window, cx: &mut App) {
    let tips = cx.new(|cx| TipOfDay::new(keys, window, cx));
    cx.set_global(Start { welcome: None, tips, asked: false });
    let Some(line) = Online::global(cx) else { return };
    follow(cx);
    cx.subscribe(&line, |_, event: &OnlineEvent, cx| {
        if matches!(event, OnlineEvent::State) {
            follow(cx);
        }
    })
    .detach();
    let model = restrictions::model(cx);
    cx.subscribe(&model, |_, _: &restrictions::Changed, cx| quietly(cx, restrictions::open_if_suspended)).detach();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(15 * 60)).await;
            cx.update(|cx| {
                if known(cx) {
                    restrictions::refresh(cx);
                }
            });
        }
    })
    .detach();
}

/// There is an account to ask about: a suspended one says so too.
fn known(cx: &App) -> bool {
    Online::global(cx).is_some_and(|o| {
        let s = &o.read(cx).state;
        s.registered == Some(true) || s.link == Link::Suspended
    })
}

fn follow(cx: &mut App) {
    let Some(line) = Online::global(cx) else { return };
    // The installed app beside this one shows its own welcome.
    let needed = { let s = &line.read(cx).state; welcome::needed(s) && !s.beside };
    if needed && cx.global::<Start>().welcome.is_none() {
        quietly(cx, |window, cx| {
            if cx.global::<Start>().welcome.is_some() {
                return;
            }
            let view = welcome::welcome::new(window, cx);
            cx.subscribe(&view, |_, _: &Done, cx| {
                cx.global_mut::<Start>().welcome = None;
                cx.refresh_windows();
            })
            .detach();
            cx.global_mut::<Start>().welcome = Some(view);
            cx.refresh_windows();
        });
    }
    if !known(cx) || std::mem::replace(&mut cx.global_mut::<Start>().asked, true) {
        return;
    }
    restrictions::refresh(cx);
}

/// The welcome is on the screen.
pub fn welcoming(cx: &App) -> bool {
    cx.try_global::<Start>().is_some_and(|s| s.welcome.is_some())
}

/// The welcome, over everything of the main window.
pub fn welcome(cx: &App) -> Option<AnyElement> {
    let view = cx.try_global::<Start>()?.welcome.clone()?;
    Some(div().absolute().inset_0().occlude().child(view).into_any_element())
}

pub fn tip(cx: &App) -> Option<Entity<TipOfDay>> {
    Some(cx.try_global::<Start>()?.tips.clone())
}
