//! The conversations: opening, closing, loading, filling, and the order of the lines in each.
use super::*;

impl Conv {
    /// Puts the lines in their order and says how each sits with the one before it: the messages as the server ordered them, a
    /// rocket or a nudge before the first message later than it. Gives the lines that look different, and how many they are now.
    fn arrange(&mut self) -> (Range<usize>, usize) {
        let (msgs, mut lines): (Vec<Entry>, Vec<Entry>) = self.entries.drain(..).partition(Entry::is_msg);
        lines.sort_by_key(Entry::at);
        let mut lines = lines.into_iter().peekable();
        for m in msgs {
            while let Some(l) = lines.next_if(|l| l.at() <= m.at()) {
                self.entries.push(l);
            }
            self.entries.push(m);
        }
        self.entries.extend(lines);

        self.meta.clear();
        let mut prev: Option<&Entry> = None;
        for e in &self.entries {
            let mut m = Meta { day: prev.is_none_or(|p| data::day_of(p.at()) != data::day_of(e.at())), ..Default::default() };
            m.new_marker = self.new_from.as_ref().is_some_and(|k| *k == e.key());
            if e.is_msg() {
                let before = prev.filter(|p| p.is_msg());
                m.gap = !m.day && before.is_some_and(|p| messages::needs_time_line(p.at(), e.at()));
                m.head = m.day || m.new_marker || before.is_none_or(|p| !messages::groups_with(p.mine(), p.at(), e.mine(), e.at()));
            }
            self.meta.push(m);
            prev = Some(e);
        }

        let looks: Vec<u64> = self.entries.iter().zip(&self.meta).map(|(e, m)| look(e, m)).collect();
        let old = std::mem::replace(&mut self.looks, looks);
        let new = &self.looks;
        let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
        (head..old.len() - tail, new.len() - tail - head)
    }
}

pub(super) fn look(e: &Entry, m: &Meta) -> u64 {
    let mut h = DefaultHasher::new();
    m.hash(&mut h);
    e.key().hash(&mut h);
    e.at().hash(&mut h);
    if let Entry::Msg(m) = e {
        (&m.body, m.sealed, m.reply.as_ref().map(|q| &q.text)).hash(&mut h);
        match &m.state {
            Sent::Sent => 0.hash(&mut h),
            Sent::Sending => 1.hash(&mut h),
            Sent::Failed(why) => why.hash(&mut h),
        }
    }
    h.finish()
}

pub(super) fn msg_from(m: &Message) -> Msg {
    Msg {
        id: m.id,
        uuid: m.uuid.clone().unwrap_or_else(|| format!("id{}", m.id)),
        mine: m.mine,
        at: data::millis(Some(&Value::String(m.at.clone()))),
        body: m.body.clone(),
        sealed: m.sealed == Some(true) || m.unreadable == Some(true),
        reply: m.reply.clone(),
        state: Sent::Sent,
    }
}

/// A page's lines: its messages, the rockets and the nudges.
pub(super) fn entries_of(chat: &Chat) -> Vec<Entry> {
    let mut v: Vec<Entry> = chat.messages.iter().map(|m| Entry::Msg(msg_from(m))).collect();
    for a in &chat.attacks {
        v.push(Entry::Attack { id: id_text(a), mine: flag(a, "mine"), at: millis(a.get("at")) });
    }
    for n in &chat.nudges {
        v.push(Entry::Nudge { id: Some(id_text(n)), key: id_text(n), mine: flag(n, "mine"), at: millis(n.get("at")) });
    }
    v
}

pub(super) fn id_text(v: &Value) -> String {
    match v.get("id") {
        Some(Value::String(s)) => s.clone(),
        Some(o) => o.to_string(),
        None => String::new(),
    }
}

impl Messages {
    pub(super) fn conv(&mut self, id: &str) -> &mut Conv {
        self.convs.entry(id.to_owned()).or_default()
    }

    /// Puts a line that came live in its place, unless it is there (the echo of one sent here).
    pub(super) fn put(&mut self, who: &str, e: Entry, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(who).filter(|c| c.loaded) else { return };
        let had = match &e {
            Entry::Msg(new) => c.entries.iter_mut().rev().find(|x| x.msg().is_some_and(|m| m.uuid == new.uuid || (m.id == new.id && new.id > 0))),
            Entry::Attack { id: new, .. } => c.entries.iter_mut().find(|x| matches!(x, Entry::Attack { id, .. } if id == new)),
            Entry::Nudge { id: new, mine, .. } => {
                let there = c.entries.iter().any(|x| matches!(x, Entry::Nudge { id, .. } if id == new));
                // Yours on its way takes the id its echo brings.
                c.entries.iter_mut().find(|x| matches!(x, Entry::Nudge { id, .. } if if there { id == new } else { *mine && id.is_none() }))
            }
        };
        let mut fresh = None;
        match (had, e) {
            (Some(Entry::Nudge { id, at, .. }), Entry::Nudge { id: new, at: when, .. }) => (*id, *at) = (new, when),
            (Some(old), e) => *old = e,
            (None, e) => {
                fresh = Some(e.key());
                c.entries.push(e);
            }
        }
        self.settle(who, fresh, cx);
    }

    /// After any change of the lines: their order, how each sits with the one before it, and what the list has to draw again.
    pub(super) fn settle(&mut self, who: &str, fresh: Option<String>, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(who) else { return };
        let (old, now) = c.arrange();
        if old.is_empty() && now == 0 {
            return;
        }
        cx.emit(MessagesEvent::Conv(who.to_owned(), Change::Lines { at: old, now, fresh }));
        cx.notify();
    }

    /// Opens a chat as a tab and brings it to the front. Without an id: the one that was, else the first friend with something
    /// unread, else the first friend. False when that is nobody's.
    pub fn open(&mut self, id: Option<&str>, cx: &mut Context<Self>) -> bool {
        let pick = || self.list.iter().find(|f| f.unread_all() > 0).or(self.list.first()).map(|f| f.id.clone());
        let Some(id) = id.map(str::to_owned).or_else(|| self.front.clone()).or_else(pick) else { return false };
        if self.loaded && self.friend(&id).is_none() && !self.tabs.contains(&id) {
            return false;
        }
        self.show(&id, cx);
        cx.emit(MessagesEvent::Open(id));
        true
    }

    /// A chat to the front, as a tab: its unread lines get the "new messages" line above them, and count as read once they are
    /// here.
    pub fn show(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.tabs.iter().any(|t| t == id) {
            self.tabs.push(id.to_owned());
        }
        if self.front.as_deref() != Some(id) {
            self.unmark(cx);
            self.front = Some(id.to_owned());
        }
        self.nudged.remove(id);
        let unread = self.unread_of(id);
        if unread > 0 {
            self.conv(id).unread = unread;
        }
        if self.convs.get(id).is_some_and(|c| c.loaded) {
            self.look_at(id, cx);
        } else {
            self.load_chat(id, cx);
        }
        self.apply(Value::Null);
        self.announce(false, cx);
        self.changed(cx);
    }

    /// The lines of the chat in front are here.
    pub(super) fn look_at(&mut self, id: &str, cx: &mut Context<Self>) {
        let c = self.conv(id);
        let n = std::mem::take(&mut c.unread);
        if n > 0 {
            c.new_from = c.entries.iter().rev().filter(|e| !e.mine()).nth(n as usize - 1).map(Entry::key);
            self.settle(id, None, cx);
        }
        if self.unread_of(id) > 0 {
            self.read(id, cx);
        }
    }

    /// The "new messages" line of the chat in front has done its job.
    pub(super) fn unmark(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.front.clone()
            && self.convs.get_mut(&id).is_some_and(|c| c.new_from.take().is_some())
        {
            self.settle(&id, None, cx);
        }
    }

    /// Closes a tab; the last one closes the window.
    pub fn close(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(at) = self.tabs.iter().position(|t| t == id) else { return };
        if self.tabs.len() == 1 {
            return self.close_all(cx);
        }
        if self.front.as_deref() == Some(id) {
            self.unmark(cx);
            self.front = None;
        }
        self.tabs.remove(at);
        self.nudged.remove(id);
        if self.front.is_none() {
            let next = self.tabs[at.min(self.tabs.len() - 1)].clone();
            return self.show(&next, cx);
        }
        self.announce(false, cx);
        self.changed(cx);
    }

    /// Closes the chat window with all its tabs. What was being written stays for next time.
    pub fn close_all(&mut self, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        self.unmark(cx);
        self.tabs.clear();
        self.nudged.clear();
        self.front = None;
        self.announce(false, cx);
        self.changed(cx);
    }

    /// The first page of a conversation, unless it is here or on its way.
    pub fn load_chat(&mut self, id: &str, cx: &mut Context<Self>) {
        let c = self.conv(id);
        if c.loaded || c.loading {
            return;
        }
        (c.loading, c.failed) = (true, false);
        // The grey shapes of a conversation that isn't here; one kept from before stays on the screen meanwhile.
        if c.entries.is_empty() {
            cx.emit(MessagesEvent::Conv(id.to_owned(), Change::Reset));
        }
        let who = id.to_owned();
        let task = {
            let who = who.clone();
            online::ask(cx, move |cl| messages::chat(cl, &who, None))
        };
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| match r {
                Ok(chat) => m.fill(&who, chat, cx),
                Err(e) => {
                    let Some(c) = m.convs.get_mut(&who) else { return };
                    (c.loading, c.failed) = (false, true);
                    tracing::debug!("chat: {}", e.code);
                    cx.emit(MessagesEvent::Conv(who.clone(), Change::Older(0)));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A first page, from the server or made up: what is being sent, or failed, stays after it.
    pub fn fill(&mut self, who: &str, chat: Chat, cx: &mut Context<Self>) {
        let c = self.conv(who);
        let first = c.entries.is_empty();
        let mut entries = entries_of(&chat);
        let settled = std::mem::take(&mut c.settled);
        for k in c.entries.drain(..) {
            let keep = match &k {
                Entry::Msg(m) => (m.state != Sent::Sent || settled.contains(&m.uuid)) && !entries.iter().any(|e| e.key() == m.uuid),
                Entry::Nudge { id, .. } => id.is_none(),
                Entry::Attack { .. } => false,
            };
            if keep {
                entries.push(k);
            }
        }
        c.entries = entries;
        c.more = chat.more;
        (c.loaded, c.loading, c.failed) = (true, false, false);
        let front = self.front.as_deref() == Some(who);
        if first {
            self.conv(who).arrange();
            cx.emit(MessagesEvent::Conv(who.to_owned(), Change::Reset));
        } else {
            self.settle(who, None, cx);
        }
        if front {
            self.look_at(who, cx);
        }
        cx.notify();
    }

    /// An older page, above what is there.
    pub fn load_older(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(c) = self.convs.get_mut(id) else { return };
        if !c.more || c.loading || c.older {
            return;
        }
        let Some(first) = c.entries.iter().find_map(|e| e.msg().filter(|m| m.id > 0).map(|m| m.id)) else { return };
        c.older = true;
        let who = id.to_owned();
        let task = {
            let who = who.clone();
            online::ask(cx, move |cl| messages::chat(cl, &who, Some(first)))
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |m, cx| {
                let Some(c) = m.convs.get_mut(&who) else { return };
                c.older = false;
                let had = c.entries.len();
                if let Ok(chat) = r {
                    let mut all = entries_of(&chat);
                    all.retain(|e| !c.entries.iter().any(|x| x.key() == e.key()));
                    all.append(&mut c.entries);
                    c.entries = all;
                    c.more = chat.more;
                    c.arrange();
                }
                let came = c.entries.len() - had;
                cx.emit(MessagesEvent::Conv(who.clone(), Change::Older(came)));
                cx.notify();
            });
        })
        .detach();
    }

    /// Marks a chat read, here and on the server.
    pub fn read(&mut self, id: &str, cx: &mut Context<Self>) {
        self.friends.event(&json!({ "type": "read", "with": id }));
        self.apply(Value::Null);
        let who = id.to_owned();
        online::ask(cx, move |cl| messages::mark_read(cl, &who)).detach();
        self.changed(cx);
    }
}
