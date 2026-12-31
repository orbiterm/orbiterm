//! What happens among the people of Orbiterm, as lines at the top left of the screen (FeedPanel.swift): above every app, never
//! clicked, never focused. Its window is there only while a line is.

use crate::panel::{self, Spot};
use gpui::prelude::*;
use gpui::*;
use orbiterm_ui_community::feed::killfeed::KillFeed;
use orbiterm_ui_messages::store::{Messages, MessagesEvent};

struct Feed {
    lines: Entity<KillFeed>,
    window: Option<AnyWindowHandle>,
}
impl Global for Feed {}

/// Once the line to the server is there.
pub fn init(cx: &mut App) {
    let lines = cx.new(KillFeed::new);
    cx.set_global(Feed { lines: lines.clone(), window: None });
    cx.observe(&lines, |lines, cx| {
        let busy = lines.read(cx).busy();
        let window = cx.global_mut::<Feed>().window.take_if(|_| !busy);
        if let Some(window) = window {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            });
        } else if busy && cx.global::<Feed>().window.is_none() {
            let window = panel::open(Spot::TopLeft, KillFeed::size(), true, cx, move |_, _| lines.into());
            cx.global_mut::<Feed>().window = window;
        }
    })
    .detach();
    let messages = Messages::init(cx);
    follow(&messages, cx);
    cx.subscribe(&messages, |messages, event: &MessagesEvent, cx| {
        if matches!(event, MessagesEvent::Friends) {
            follow(&messages, cx);
        }
    })
    .detach();
}

/// Do not disturb, the feed's own switch, and the names you gave your friends.
fn follow(messages: &Entity<Messages>, cx: &mut App) {
    let (dnd, on, nicks) = messages.read_with(cx, |m, _| {
        let on = m.raw().pointer("/me/prefs/feed").and_then(serde_json::Value::as_bool);
        (m.dnd(), on, m.list.iter().filter_map(|f| Some((f.id.clone(), f.nick.clone()?))).collect())
    });
    let lines = cx.global::<Feed>().lines.clone();
    lines.update(cx, |l, cx| {
        l.set_dnd(dnd, cx);
        l.set_nicks(nicks, cx);
        if let Some(on) = on.filter(|on| *on != l.enabled()) {
            l.set_enabled(on, cx);
        }
    });
}

pub fn set_front(front: bool, cx: &mut App) {
    if let Some(lines) = cx.try_global::<Feed>().map(|f| f.lines.clone()) {
        lines.update(cx, |l, cx| l.set_front(front, cx));
    }
}
