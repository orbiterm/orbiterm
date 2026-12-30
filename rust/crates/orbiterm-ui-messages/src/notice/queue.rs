//! Which card shows and for how long: what comes, waits, goes and answers.
use super::*;

impl NoticeStack {
    pub(super) fn showing(&self) -> Option<&Card> {
        self.now.as_ref().filter(|_| !self.leaving)
    }

    /// A card is up, maybe on its way out.
    pub fn up(&self) -> bool {
        self.now.is_some()
    }

    /// A card is up that isn't on its way out.
    pub fn stands(&self) -> bool {
        self.showing().is_some()
    }

    /// A reply is being written: the notice stays, and what else comes waits behind it.
    pub(super) fn replying(&self, window: &Window, cx: &App) -> bool {
        let r = self.reply.read(cx);
        matches!(self.showing(), Some(Card::Message { .. })) && (!r.value().trim().is_empty() || (window.is_window_active() && r.focus_handle(cx).is_focused(window)))
    }

    pub fn push(&mut self, n: Notice, window: &mut Window, cx: &mut Context<Self>) {
        let card = match n.kind {
            NoticeKind::Message { friend, who, body } => {
                // The friend you are answering wrote again: their newest words show above your reply.
                if self.replying(window, cx)
                    && let Some(Card::Message { friend: f, body: b, at, .. }) = &mut self.now
                    && *f == friend
                {
                    (*b, *at) = (body, n.at);
                    return cx.notify();
                }
                Card::Message { friend, who, body, at: n.at }
            }
            NoticeKind::Request(r) => Card::Request(r),
            NoticeKind::Friend { friend, who } => Card::Friend { friend, who },
            // Not over a message or a request; several at once share the strip.
            NoticeKind::Online { friend } => {
                let mut all = match self.showing() {
                    Some(Card::Online(all)) => all.clone(),
                    Some(_) => return,
                    None if self.covered => return,
                    None => Vec::new(),
                };
                sfx("online");
                all.retain(|f| *f != friend);
                all.push(friend);
                Card::Online(all)
            }
        };
        self.show(card, window, cx);
    }

    pub(super) fn show(&mut self, card: Card, window: &mut Window, cx: &mut Context<Self>) {
        // A chat that needs you stays on top: the others wait behind it.
        let held = matches!(self.showing(), Some(Card::Wait)) && !matches!(card, Card::Wait);
        if held || self.replying(window, cx) {
            return self.queue.push_back(card);
        }
        if self.now.is_none() {
            self.since = Instant::now();
            // The card before may have gone from under the pointer, and nothing told that the pointer left it.
            self.on_close = false;
            self.over = false;
        } else if self.leaving {
            self.since = Instant::now() - IN;
        }
        self.leaving = false;
        self.coming.forget();
        self.reply.update(cx, |r, cx| r.set_value("", window, cx));
        let stays = match card {
            Card::Wait => None,
            Card::Online(_) => Some(STRIP),
            _ => Some(PEEK),
        };
        self.now = Some(card);
        // It goes once its time is up, unless a reply is being written in it.
        self.timer = stays.map(|first| {
            cx.spawn_in(window, async move |this, cx| {
                let mut wait = first;
                loop {
                    cx.background_executor().timer(wait).await;
                    let on = this.update_in(cx, |n, window, cx| {
                        let on = n.replying(window, cx);
                        if !on {
                            // The finished chats' card said all of them.
                            n.close(window, cx);
                        }
                        on
                    });
                    if !matches!(on, Ok(true)) {
                        break;
                    }
                    wait = AGAIN;
                }
            })
        });
        cx.notify();
    }

    /// Fades out; then what comes next shows: a chat that needs you first, then what waited.
    pub(super) fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.now.is_none() || self.leaving {
            return;
        }
        (self.leaving, self.since) = (true, Instant::now());
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(OUT).await;
            let _ = this.update_in(cx, |n, window, cx| {
                if !n.leaving {
                    return;
                }
                (n.now, n.leaving, n.timer) = (None, false, None);
                if !n.waits.is_empty() {
                    n.show(Card::Wait, window, cx);
                } else if let Some(card) = n.queue.pop_front() {
                    n.show(card, window, cx);
                } else {
                    cx.emit(NoticeEvent::Empty);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn drop_all(&mut self, of: impl Fn(&Card) -> bool, window: &mut Window, cx: &mut Context<Self>) {
        self.queue.retain(|c| !of(c));
        if self.showing().is_some_and(of) {
            self.hide(window, cx);
        }
    }

    /// A chat needs you: it goes over whatever shows (that comes back after it); a second one of the same chat takes the
    /// first's place. Do not disturb doesn't hold it back.
    pub fn wait(&mut self, w: Wait, window: &mut Window, cx: &mut Context<Self>) {
        if w.sid.is_empty() {
            return;
        }
        self.waits.retain(|x| x.sid != w.sid);
        if !w.quiet {
            sfx("wait");
        }
        self.waits.push(w);
        // A reply being written stays; this comes right after it.
        if self.replying(window, cx) {
            return;
        }
        // The finished chats' card comes back from its own list.
        if let Some(card) = self.showing().filter(|c| !matches!(c, Card::Wait | Card::Done)).cloned() {
            self.queue.push_front(card);
        }
        self.show(Card::Wait, window, cx);
    }

    /// The chat moved on: the next one shows, or what was held back.
    pub fn wait_over(&mut self, sid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.waits.len();
        self.waits.retain(|w| w.sid != sid);
        if self.waits.len() < before && matches!(self.showing(), Some(Card::Wait)) {
            if self.waits.is_empty() { self.hide(window, cx) } else { cx.notify() }
        }
    }

    /// A chat finished while you looked elsewhere: good news, no alarm. Its card has no sound of its own, waits behind whatever else is
    /// up, leaves by itself with all that finished, and do not disturb drops it.
    pub fn done(&mut self, w: Wait, window: &mut Window, cx: &mut Context<Self>) {
        if w.sid.is_empty() || self.store.read(cx).dnd() {
            return;
        }
        self.dones.retain(|(x, _)| x.sid != w.sid);
        self.dones.push((w, Instant::now()));
        if matches!(self.showing(), Some(Card::Done)) {
            self.show(Card::Done, window, cx);
        } else {
            self.next_done(window, cx);
        }
    }

    /// It started again, ended, or you look at it now.
    pub fn done_over(&mut self, sid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let before = self.dones.len();
        self.dones.retain(|(w, _)| w.sid != sid);
        if self.dones.len() < before && matches!(self.showing(), Some(Card::Done)) {
            if self.dones.is_empty() { self.hide(window, cx) } else { self.show(Card::Done, window, cx) }
        }
    }

    /// Whether another card of the corner is up or comes next that a finished chat's stays behind. Without one it comes now.
    pub fn set_behind(&mut self, behind: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.behind = behind;
        self.next_done(window, cx);
    }

    fn next_done(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.now.is_some() || self.behind || !self.waits.is_empty() || !self.queue.is_empty() {
            return;
        }
        self.dones.retain(|(_, at)| at.elapsed() < STALE);
        if !self.dones.is_empty() {
            self.show(Card::Done, window, cx);
        }
    }

    /// The finished chats' card makes room at once for what needs you more, and comes back after it.
    pub fn step_back(&mut self, cx: &mut Context<Self>) {
        if matches!(self.showing(), Some(Card::Done)) {
            (self.now, self.timer) = (None, None);
            cx.notify();
        }
    }

    /// The pointer is on a card that is one button.
    pub fn pointed_at(&self) -> bool {
        self.over && matches!(self.showing(), Some(Card::Wait | Card::Done | Card::Online(_)))
    }

    /// Put away, with its × or Esc: the chats it tells of now don't come up again.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.showing() {
            Some(Card::Wait) => self.waits.clear(),
            Some(Card::Done) => self.dones.clear(),
            _ => {}
        }
        self.hide(window, cx);
    }

    /// A click on it: the chat it is about.
    pub(super) fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.showing() {
            Some(Card::Wait) => {
                if let Some(w) = self.waits.pop() {
                    cx.emit(NoticeEvent::Chat(w.sid));
                }
            }
            Some(Card::Done) => {
                if let Some((w, _)) = self.dones.pop() {
                    cx.emit(NoticeEvent::Chat(w.sid));
                }
            }
            Some(c) => {
                if let Some(id) = c.friend() {
                    cx.emit(NoticeEvent::Open(id.to_owned()));
                }
            }
            None => return,
        }
        self.hide(window, cx);
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.reply.read(cx).value().trim().to_owned();
        let Some(friend) = self.showing().and_then(Card::friend).map(str::to_owned).filter(|_| !text.is_empty()) else { return };
        self.store.update(cx, |m, cx| m.reply(&friend, text, cx));
        self.hide(window, cx);
    }
}
