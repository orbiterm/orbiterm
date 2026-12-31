//! Requests, removing a friend, nicknames, and the recent emoji.
use super::*;

impl Messages {
    /// Accepts or declines a request (or takes back one you sent).
    pub fn answer(&mut self, request: &str, yes: bool, place: Place, cx: &mut Context<Self>) {
        if !self.answering.insert(request.to_owned()) {
            return;
        }
        let id = request.to_owned();
        let task = {
            let id = id.clone();
            online::ask(cx, move |c| if yes { social::accept(c, &id) } else { social::decline_request(c, &id) })
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                m.answering.remove(&id);
                let ok = r.is_ok();
                match r {
                    Ok(v) => {
                        sfx(if yes { "accept" } else { "decline" });
                        let friend = v.get("friend").filter(|f| yes && f.is_object());
                        match friend {
                            Some(f) => {
                                let who = Friend::from(f);
                                m.live(&json!({ "type": "friend", "requestId": id, "friend": f, "accepted": false }), cx);
                                match place {
                                    Place::Friends => m.join(&who.id, cx),
                                    Place::Banner => layer::toast(tp("leaderboard.nowFriends", &[("handle", &who.handle())]), cx),
                                    _ => _ = m.open(Some(&who.id), cx),
                                }
                                // Their picture and level come with the list.
                                m.load(cx);
                            }
                            None => m.live(&json!({ "type": "request_gone", "id": id }), cx),
                        }
                    }
                    Err(e) if place != Place::Notice => layer::toast_error(e.message(), cx),
                    Err(_) => {}
                }
                cx.emit(MessagesEvent::Answered { request: id, ok });
                m.changed(cx);
            });
        })
        .detach();
        self.changed(cx);
    }

    /// The tint a new friend's card comes in with goes after a moment.
    pub(super) fn join(&mut self, id: &str, cx: &mut Context<Self>) {
        self.joined.insert(id.to_owned(), Instant::now());
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1600)).await;
            let _ = this.update(cx, |m, cx| {
                m.joined.retain(|_, at| at.elapsed() < Duration::from_millis(1500));
                m.changed(cx);
            });
        })
        .detach();
    }

    pub fn remove(&mut self, id: &str, place: Place, cx: &mut Context<Self>) {
        let Some(name) = self.friend(id).map(Friend::handle) else { return };
        let id = id.to_owned();
        let task = {
            let id = id.clone();
            online::ask(cx, move |c| social::remove_friend(c, &id))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| match r {
                Ok(_) => {
                    m.live(&json!({ "type": "unfriended", "id": id }), cx);
                    // The profile's menu removes quietly, as the page's does: no sound, no note.
                    if place == Place::Profile {
                        return;
                    }
                    sfx("decline");
                    if place == Place::Chat {
                        m.say(tp("messages.remove.done", &[("name", &name)]), cx);
                    } else {
                        layer::toast(tp("cloud.remove.done", &[("handle", &name)]), cx);
                    }
                }
                Err(e) => m.refused(&e, place, "messages.remove.fail", cx),
            });
        })
        .detach();
    }

    pub(super) fn refused(&mut self, e: &ApiError, place: Place, chat: &str, cx: &mut Context<Self>) {
        match place {
            Place::Chat if e.is_offline() => self.say(t("messages.remove.offline"), cx),
            Place::Chat => self.say(t(chat), cx),
            Place::Profile => layer::toast_error(t("profile.toast.removeFailed"), cx),
            _ => layer::toast_error(e.message(), cx),
        }
    }

    /// A word in the chat window, as `flash` shows it there.
    pub fn say(&mut self, text: String, cx: &mut Context<Self>) {
        cx.emit(MessagesEvent::Say(text));
    }

    /// What you call a friend, on your screens only; empty takes it off.
    pub fn nickname(&mut self, id: &str, nick: &str, place: Place, cx: &mut Context<Self>) {
        let nick = nick.trim().to_owned();
        let Some(f) = self.friend(id).filter(|f| f.nick.as_deref().unwrap_or("") != nick) else { return };
        let (id, name) = (f.id.clone(), f.handle());
        let task = {
            let (id, nick) = (id.clone(), nick.clone());
            online::ask(cx, move |c| social::set_nickname(c, &id, &nick))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| match r {
                Ok(n) => {
                    m.live(&json!({ "type": "nickname", "id": id, "nick": n }), cx);
                    let (group, who) = if place == Place::Chat { ("messages", "name") } else { ("cloud", "handle") };
                    let text = if nick.is_empty() { tp(&format!("{group}.nick.removed"), &[(who, &name)]) } else { tp(&format!("{group}.nick.set"), &[(who, &name), ("nick", &nick)]) };
                    if place == Place::Chat {
                        m.say(text, cx);
                    } else {
                        layer::toast(text, cx);
                    }
                }
                Err(e) => m.refused(&e, place, if nick.is_empty() { "messages.nick.removeFail" } else { "messages.nick.fail" }, cx),
            });
        })
        .detach();
    }

    /// Asks someone to be friends: the handle as name#0427. `done` gets the friend's name#tag when they had asked you already.
    pub fn request(&mut self, handle: &str, done: impl FnOnce(&mut Self, Result<Option<String>, ApiError>, &mut Context<Self>) + 'static, cx: &mut Context<Self>) {
        let task = {
            let h = handle.to_owned();
            online::ask(cx, move |c| social::request_friend(c, &h))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                let out = r.map(|v| {
                    if let Some(r) = v.get("request").filter(|r| r.is_object()) {
                        m.fresh.insert(id_text(r));
                        m.live(&json!({ "type": "outgoing", "request": r }), cx);
                    }
                    v.get("friend").filter(|f| f.is_object()).map(|f| {
                        m.live(&json!({ "type": "friend", "requestId": null, "friend": f, "accepted": false }), cx);
                        Friend::from(f).handle()
                    })
                });
                done(m, out, cx);
            });
        })
        .detach();
    }

    pub fn recent_emoji() -> Vec<String> {
        prefs::string("messages.recentEmoji").unwrap_or_default().split_whitespace().map(str::to_owned).collect()
    }

    pub fn used_emoji(e: &str) {
        let mut all = Self::recent_emoji();
        all.retain(|x| x != e);
        all.insert(0, e.to_owned());
        all.truncate(24);
        prefs::set("messages.recentEmoji", all.join(" "));
    }
}
