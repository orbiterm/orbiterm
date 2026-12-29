//! Drafts, sending, sending again, replying.
use super::*;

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
        let uuid = uuid::Uuid::new_v4().to_string();
        let m = Msg { id: 0, uuid: uuid.clone(), mine: true, at: self.now(), body, sealed: false, reply, state: Sent::Sending };
        let c = self.conv(id);
        // Answered: the "new messages" line has done its job.
        c.new_from = None;
        c.entries.push(Entry::Msg(m));
        sfx("send");
        self.settle(id, Some(uuid.clone()), cx);
        self.transmit(id, &uuid, cx);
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
        let Some(m) = self.line(who, uuid) else { return };
        match r {
            Ok(new) => *m = msg_from(&new),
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

    /// The line is back: what failed for want of it goes again.
    pub(super) fn retry_offline(&mut self, cx: &mut Context<Self>) {
        let failed = |e: &Entry| e.msg().filter(|m| m.state == Sent::Failed("offline".into())).map(|m| (m.at, m.uuid.clone()));
        let mut again: Vec<(i64, String, String)> = self.convs.iter().flat_map(|(id, c)| c.entries.iter().filter_map(failed).map(|(at, u)| (at, id.clone(), u))).collect();
        // The oldest goes first, across the chats too.
        again.sort_by_key(|(at, ..)| *at);
        for (_, id, uuid) in again {
            self.retry(&id, &uuid, cx);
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
                let _ = this.update(cx, |_, cx| layer::toast_error(t(if e.is_offline() { "messages.notSent.offline" } else { "messages.notSent.notFriends" }), cx));
            }
        })
        .detach();
    }
}
