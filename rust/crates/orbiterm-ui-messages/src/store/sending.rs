//! Drafts, sending, sending again, replying.
use super::*;
use crate::text;

impl Messages {
    pub fn draft(&self, id: &str) -> Draft {
        self.drafts.get(id).cloned().unwrap_or_default()
    }

    pub fn set_draft(&mut self, id: &str, d: Draft) {
        if d.text.is_empty() && !d.code {
            self.drafts.remove(id);
        } else {
            self.drafts.insert(id.to_owned(), d);
        }
    }

    /// Sends a text: a line at once, then the server.
    pub fn send(&mut self, id: &str, body: String, reply: Option<Quote>, cx: &mut Context<Self>) {
        let uuid = self.write_line(id, body, reply, cx);
        self.transmit(id, &uuid, cx);
    }

    /// Sends code, always with its language's name on the fence when it can be told, as today's app does. If no line
    /// tells it, it is guessed off the window's thread first.
    pub fn send_code(&mut self, id: &str, code: String, lang: String, reply: Option<Quote>, cx: &mut Context<Self>) {
        let fenced = |lang: &str, code: &str| format!("```{lang}\n{code}\n```");
        if let Some(lang) = Some(lang).filter(|l| !l.is_empty()).or_else(|| text::guess_ready(&code)) {
            return self.send(id, fenced(&lang, &code), reply, cx);
        }
        let (who, uuid) = (id.to_owned(), self.write_line(id, fenced("", &code), reply, cx));
        cx.spawn(async move |this, cx| {
            let body = cx.background_spawn(async move { fenced(&text::guess_store(&code), &code) }).await;
            let _ = this.update(cx, |m, cx| {
                if let Some(line) = m.line(&who, &uuid) {
                    line.body = body;
                    m.transmit(&who, &uuid, cx);
                }
            });
        })
        .detach();
    }

    fn write_line(&mut self, id: &str, body: String, reply: Option<Quote>, cx: &mut Context<Self>) -> String {
        let uuid = uuid::Uuid::new_v4().to_string();
        let m = Msg { id: 0, uuid: uuid.clone(), mine: true, at: self.now(), body, sealed: false, reply, state: Sent::Sending };
        let c = self.conv(id);
        // Answered: the "new messages" line has done its job.
        c.new_from = None;
        c.entries.push(Entry::Msg(m));
        sfx("send");
        self.settle(id, Some(uuid.clone()), cx);
        uuid
    }

    pub(super) fn transmit(&mut self, id: &str, uuid: &str, cx: &mut Context<Self>) {
        let Some(m) = self.line(id, uuid).cloned() else { return };
        let (who, uuid) = (id.to_owned(), uuid.to_owned());
        let task = {
            let (who, uuid) = (who.clone(), uuid.clone());
            online::ask(cx, move |cl| {
                let r = m.reply.as_ref().map(|q| messages::Reply { uuid: q.uuid.as_deref().unwrap_or(""), mine: q.who == "me", text: &q.text });
                messages::send(cl, &who, &uuid, &m.body, r.as_ref())
            })
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |s, cx| s.sent(&who, &uuid, r.map_err(|e: ApiError| e.code), cx));
        })
        .detach();
    }

    pub(super) fn line(&mut self, id: &str, uuid: &str) -> Option<&mut Msg> {
        self.convs.get_mut(id)?.entries.iter_mut().find_map(|e| match e {
            Entry::Msg(m) if m.uuid == uuid => Some(m),
            _ => None,
        })
    }

    pub(super) fn sent(&mut self, who: &str, uuid: &str, r: Result<Message, String>, cx: &mut Context<Self>) {
        self.answered(who, uuid, r, cx);
        if self.inflight.as_deref() == Some(uuid) {
            self.inflight = None;
            self.resend_next(cx);
        }
    }

    fn answered(&mut self, who: &str, uuid: &str, r: Result<Message, String>, cx: &mut Context<Self>) {
        let Some(m) = self.line(who, uuid) else { return };
        match r {
            Ok(new) => {
                *m = msg_from(&new);
                if let Some(c) = self.convs.get_mut(who).filter(|c| c.loading) {
                    c.settled.push(uuid.to_owned());
                }
            }
            // Its live echo may have come although the answer didn't: then it is there.
            Err(code) if m.state == Sent::Sending => m.state = Sent::Failed(code),
            Err(_) => return,
        }
        self.settle(who, None, cx);
    }

    /// Sends a failed message again (with the same uuid, so it can't arrive twice).
    pub fn retry(&mut self, id: &str, uuid: &str, cx: &mut Context<Self>) {
        let Some(m) = self.line(id, uuid).filter(|m| m.can_retry()) else { return };
        m.state = Sent::Sending;
        self.settle(id, None, cx);
        self.transmit(id, uuid, cx);
    }

    /// The line is back: what failed for want of it goes again, the oldest first and one after the other.
    pub(super) fn retry_offline(&mut self, cx: &mut Context<Self>) {
        let failed = |e: &Entry| e.msg().filter(|m| m.state == Sent::Failed("offline".into())).map(|m| (m.at, m.uuid.clone()));
        let mut again: Vec<(i64, String, String)> = self.convs.iter().flat_map(|(id, c)| c.entries.iter().filter_map(failed).map(|(at, u)| (at, id.clone(), u))).collect();
        again.sort_by_key(|(at, ..)| *at);
        for (_, id, uuid) in again {
            let Some(m) = self.line(&id, &uuid) else { continue };
            m.state = Sent::Sending;
            self.settle(&id, None, cx);
            self.resend.push_back((id, uuid));
        }
        if self.inflight.is_none() {
            self.resend_next(cx);
        }
    }

    fn resend_next(&mut self, cx: &mut Context<Self>) {
        while let Some((id, uuid)) = self.resend.pop_front() {
            if self.line(&id, &uuid).is_some_and(|m| m.state == Sent::Sending) {
                self.inflight = Some(uuid.clone());
                return self.transmit(&id, &uuid, cx);
            }
        }
    }

    /// A reply written in a notice: it goes out without its chat being opened. When it can't, a word says so.
    pub fn reply(&mut self, id: &str, body: String, cx: &mut Context<Self>) {
        sfx("send");
        // Answering it means it was read.
        if self.unread_of(id) > 0 {
            self.read(id, cx);
        }
        let who = id.to_owned();
        let uuid = uuid::Uuid::new_v4().to_string();
        let task = online::ask(cx, move |cl| messages::send(cl, &who, &uuid, &body, None));
        cx.spawn(async move |this, cx| {
            if let Err(e) = task.await {
                // The notices window has no toast of its own (its page only logs the word): the card stays as it was.
                let _ = this.update(cx, |_, _| tracing::debug!("reply: {}", t(if e.is_offline() { "messages.notSent.offline" } else { "messages.notSent.notFriends" })));
            }
        })
        .detach();
    }
}
