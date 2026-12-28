//! What the app knows of the roadmap and the Build board, apart from the page: the page and the activity bar's rocket read it.

use super::model::{Board, Poll};
use gpui::*;
use orbiterm_base::prefs;
use orbiterm_cloud::client::ApiError;
use orbiterm_cloud::roadmap as api;
use orbiterm_ui::online::{self, Online, OnlineEvent};
use serde_json::Value;

pub enum StoreEvent {
    /// The poll, or whether it can be had, changed.
    Poll,
    /// The Build board changed.
    Board,
}

#[derive(Default)]
pub struct Store {
    pub poll: Option<Poll>,
    pub failed: bool,
    /// A server without the roadmap: no rocket at all.
    pub missing: bool,
    pub board: Option<Board>,
    pub board_failed: bool,
    /// A server without Build: the poll alone.
    pub board_gone: bool,
    loading_poll: bool,
    loading_board: bool,
    /// Asked for again while an answer was on its way: that one may be from before the change.
    again_poll: bool,
    again_board: bool,
    _live: Option<Subscription>,
}

impl EventEmitter<StoreEvent> for Store {}

struct Current(Entity<Store>);
impl Global for Current {}

/// The one store of the app, made the first time it is asked for. It follows the live line (a new round, a task moved).
pub fn store(cx: &mut App) -> Entity<Store> {
    if let Some(c) = cx.try_global::<Current>() {
        return c.0.clone();
    }
    let store = cx.new(|_| Store::default());
    if let Some(online) = Online::global(cx) {
        let this = store.clone();
        let sub = cx.subscribe(&online, move |_, event: &OnlineEvent, cx| {
            if let OnlineEvent::Live(ev) = event {
                let kind = ev.get("type").and_then(Value::as_str).unwrap_or_default();
                if kind == "roadmap" || kind == "hello" {
                    this.update(cx, |s, cx| s.load(cx));
                }
                if kind == "build" || kind == "hello" {
                    this.update(cx, |s, cx| s.load_board(cx));
                }
            }
        });
        store.update(cx, |s, _| s._live = Some(sub));
    }
    cx.set_global(Current(store.clone()));
    store
}

/// The rocket's badge: how many votes are not cast yet, and whether this round has not been looked at (a beacon). None while
/// the server has no roadmap, or nothing is known yet.
pub fn badge(cx: &mut App) -> Option<(usize, bool)> {
    let s = store(cx);
    let s = s.read(cx);
    if s.missing {
        return None;
    }
    let poll = s.poll.as_ref()?;
    let n = poll.left() as usize;
    Some((n, n > 0 && prefs::string("roadmap.seen").as_deref() != Some(&poll.round.n.to_string())))
}

fn is_missing(e: &ApiError) -> bool {
    e.code == "Not Found" || e.status == 404
}

impl Store {
    /// Asks for the poll again. An answer that changes nothing tells nobody.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        // A program that only draws has no server to ask.
        if Online::global(cx).is_none() {
            return;
        }
        if self.loading_poll {
            self.again_poll = true;
            return;
        }
        self.loading_poll = true;
        let ask = online::ask(cx, api::list);
        cx.spawn(async move |this, cx| {
            let r = ask.await;
            let _ = this.update(cx, |s, cx| {
                s.loading_poll = false;
                let was = (s.failed, s.missing, s.poll.clone());
                match r.and_then(orbiterm_cloud::client::decode::<Poll>) {
                    Ok(p) => {
                        s.failed = false;
                        s.missing = false;
                        s.poll = Some(p);
                    }
                    Err(e) => {
                        s.failed = true;
                        s.missing = is_missing(&e);
                    }
                }
                if was != (s.failed, s.missing, s.poll.clone()) {
                    cx.emit(StoreEvent::Poll);
                    cx.notify();
                }
                if std::mem::take(&mut s.again_poll) {
                    s.load(cx);
                }
            });
        })
        .detach();
    }

    pub fn load_board(&mut self, cx: &mut Context<Self>) {
        if Online::global(cx).is_none() {
            return;
        }
        if self.loading_board {
            self.again_board = true;
            return;
        }
        self.loading_board = true;
        let ask = online::ask(cx, api::build);
        cx.spawn(async move |this, cx| {
            let r = ask.await;
            let _ = this.update(cx, |s, cx| {
                s.loading_board = false;
                let was = (s.board_failed, s.board_gone, s.board.clone());
                match r.and_then(orbiterm_cloud::client::decode::<Board>) {
                    Ok(b) => {
                        s.board_failed = false;
                        s.board_gone = false;
                        s.board = Some(b);
                    }
                    Err(e) => {
                        s.board_failed = true;
                        s.board_gone = is_missing(&e);
                    }
                }
                if was != (s.board_failed, s.board_gone, s.board.clone()) {
                    cx.emit(StoreEvent::Board);
                    cx.notify();
                }
                if std::mem::take(&mut s.again_board) {
                    s.load_board(cx);
                }
            });
        })
        .detach();
    }

    /// A vote's change as it shows before the answer.
    pub fn set_mine(&mut self, id: i64, on: bool, cx: &mut Context<Self>) {
        if let Some(it) = self.poll.as_mut().and_then(|p| p.ballot.iter_mut().find(|i| i.id == id)) {
            it.mine = on;
            cx.emit(StoreEvent::Poll);
            cx.notify();
        }
    }

    /// The server's answer to a vote: the poll as it is now.
    pub fn take_poll(&mut self, poll: Poll, cx: &mut Context<Self>) {
        self.failed = false;
        self.poll = Some(poll);
        cx.emit(StoreEvent::Poll);
        cx.notify();
    }

    /// A task of the board changed here (an update posted): put in the board before the server's next answer.
    pub fn edit_task(&mut self, id: i64, edit: impl FnOnce(&mut super::model::Job), cx: &mut Context<Self>) {
        let Some(b) = self.board.as_mut() else { return };
        for list in [&mut b.open, &mut b.building, &mut b.review, &mut b.shipped] {
            if let Some(t) = list.iter_mut().find(|t| t.id == id) {
                edit(t);
                cx.emit(StoreEvent::Board);
                cx.notify();
                return;
            }
        }
    }
}
