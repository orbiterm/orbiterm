//! What the buttons of the sheets do.

use super::hooks;
use super::page::InboxPage;
use gpui::*;
use orbiterm_cloud::{badges, social};
use orbiterm_ui::online::{self, Online};
use std::time::Duration;

#[derive(Clone)]
pub(super) enum Act {
    Back,
    Update,
    Roadmap,
    Board,
    Inventory,
    Comments,
    Feedback,
    Chat(String),
    Feature(String),
    Replay(String, i64),
    NoteAccept(String),
    NoteDecline(String),
    NoteSignIn(String),
    EnvOpen(String),
    EnvDecline(String),
    EnvSignIn(String),
}

impl Act {
    /// What keeps the button from being pressed twice.
    pub(super) fn key(&self) -> Option<String> {
        Some(match self {
            Act::Update => "update".into(),
            Act::Feature(id) => format!("feature:{id}"),
            Act::NoteAccept(id) | Act::NoteDecline(id) => format!("note:{id}"),
            Act::EnvOpen(id) | Act::EnvDecline(id) => format!("env:{id}"),
            _ => return None,
        })
    }
}

impl InboxPage {
    pub(super) fn act(&mut self, a: Act, window: &mut Window, cx: &mut Context<Self>) {
        let h = hooks::get(cx);
        let go = |f: &Option<std::rc::Rc<dyn Fn(&mut Window, &mut App)>>, window: &mut Window, cx: &mut App| {
            if let Some(f) = f {
                f(window, cx)
            }
        };
        let k = a.key().unwrap_or_default();
        if !k.is_empty() {
            if !self.busy.insert(k.clone()) {
                return;
            }
            cx.notify();
        }
        match a.clone() {
            Act::Back => {
                self.reading = false;
                cx.notify();
            }
            Act::Roadmap => go(&h.open_roadmap, window, cx),
            Act::Board => go(&h.open_board, window, cx),
            Act::Inventory => go(&h.open_inventory, window, cx),
            Act::Comments => go(&h.open_comments, window, cx),
            Act::Feedback => go(&h.open_feedback, window, cx),
            Act::Update => {
                if let Some(online) = Online::global(cx) {
                    let cloud = online.read(cx).cloud.clone();
                    let done = cx.background_spawn(async move { cloud.install_update() });
                    self.release(k, done, cx);
                }
            }
            Act::Chat(id) => {
                if let Some(f) = h.open_chat.clone() {
                    f(&id, window, cx);
                }
            }
            Act::Feature(id) => {
                let task = online::ask(cx, {
                    let id = id.clone();
                    move |c| badges::feature(c, Some(&id))
                });
                cx.spawn(async move |this, cx| {
                    let r = task.await;
                    let _ = this.update(cx, |this, cx| {
                        this.busy.remove(&k);
                        if r.is_ok() {
                            this.model.update(cx, |m, cx| {
                                m.set_featured(&id);
                                cx.notify();
                            });
                        }
                        this.rebuild(cx);
                    });
                })
                .detach();
            }
            Act::Replay(id, tier) => {
                if let Some(f) = h.replay_badge.clone() {
                    f(&id, tier, window, cx);
                }
            }
            Act::NoteSignIn(id) | Act::EnvSignIn(id) => {
                let note = matches!(a, Act::NoteSignIn(_));
                // The sign-in starts here, in place of the buttons; once it is done the invite is answered (accepted, or opened).
                if let Some(card) = h.sign_in_card.clone() {
                    let (this, at) = (cx.weak_entity(), window.window_handle());
                    let after = id.clone();
                    let done: std::rc::Rc<dyn Fn(&mut App)> = std::rc::Rc::new(move |cx| {
                        let (this, after) = (this.clone(), after.clone());
                        let _ = at.update(cx, |_, window, cx| {
                            let _ = this.update(cx, |p, cx| {
                                p.signing = None;
                                p.act(if note { Act::NoteAccept(after) } else { Act::EnvOpen(after) }, window, cx);
                            });
                        });
                    });
                    self.signing = Some((id, card(done, cx)));
                    cx.notify();
                } else if let Some(f) = if note { h.note_sign_in.clone() } else { h.env_sign_in.clone() } {
                    f(&id, window, cx);
                }
            }
            Act::EnvOpen(id) | Act::EnvDecline(id) => {
                // The app answers the API and, for Open, shows where the files go.
                let open = matches!(a, Act::EnvOpen(_));
                if let Some(f) = h.env_invite.clone() {
                    f(&id, open, window, cx);
                }
                // An answer takes the invite from the list; a folder question that was cancelled leaves it here to answer again.
                let wait = cx.background_executor().timer(Duration::from_secs(3));
                self.release(k, wait, cx);
            }
            Act::NoteAccept(id) | Act::NoteDecline(id) => {
                let accept = matches!(a, Act::NoteAccept(_));
                let me = self.model.read(cx).me_id.clone();
                let task = online::ask(cx, {
                    let id = id.clone();
                    move |c| {
                        if accept {
                            return social::accept_note(c, &id).map(drop);
                        }
                        // The friends list, which says who you are, may not have come yet.
                        let me = if me.is_empty() { social::snapshot(c)?["me"]["id"].as_str().unwrap_or_default().to_owned() } else { me };
                        if me.is_empty() {
                            return Err(orbiterm_cloud::client::ApiError::new("offline"));
                        }
                        social::leave_note(c, &id, &me).map(drop)
                    }
                });
                let window_handle = window.window_handle();
                cx.spawn(async move |this, cx| {
                    let r = task.await;
                    let _ = this.update(cx, |this, cx| {
                        this.busy.remove(&k);
                        if r.is_ok() {
                            this.model.update(cx, |m, cx| m.drop_invite(&id, cx));
                            if accept && let Some(f) = hooks::get(cx).open_note.clone() {
                                let id = id.clone();
                                let _ = window_handle.update(cx, |_, window, cx| f(&id, window, cx));
                            }
                            this.sel = None;
                            this.reading = false;
                            this.rebuild(cx);
                        }
                        cx.notify();
                    });
                })
                .detach();
            }
        }
    }

    /// Lets a button be pressed again once `done` is.
    fn release<T: 'static>(&self, key: String, done: impl Future<Output = T> + 'static, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            done.await;
            let _ = this.update(cx, |this, cx| {
                this.busy.remove(&key);
                cx.notify();
            });
        })
        .detach();
    }
}
