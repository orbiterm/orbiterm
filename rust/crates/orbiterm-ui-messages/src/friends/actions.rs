//! What is typed and pressed: the search, adding a friend, the keys, the menu of a card.
use super::*;

/// Where to scroll to for a card to be in the view, no further than needed.
fn into_view(offset: Pixels, card: std::ops::Range<Pixels>, view: std::ops::Range<Pixels>) -> Pixels {
    let (from, to) = (view.start + px(12.0) - card.start, view.end - px(12.0) - card.end);
    (offset + if from > px(0.0) { from } else { to.min(px(0.0)) }).min(px(0.0))
}

impl FriendsPage {
    pub(super) fn typed(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_owned()
    }

    /// A search with no friend in it hands its name to "Add a friend" with # after it, ready for their tag.
    pub(super) fn searched(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.typed(cx);
        let query = fold(&typed);
        let none = !typed.is_empty() && !self.store.read(cx).list.iter().any(|f| found(f, &query));
        let now = self.add.read(cx).value().to_string();
        let put = if none {
            let free = now.is_empty() || self.filled.as_ref() == Some(&now);
            if self.filled_for.as_ref() == Some(&typed) || !free {
                None
            } else {
                self.filled_for = Some(typed.clone());
                let name = if HAS_TAG.is_match(&typed) { typed } else { format!("{}#", typed.split('#').next().unwrap_or("")) };
                Some(cut(&name, HANDLE_MAX))
            }
        } else {
            self.filled_for = None;
            self.filled.take().filter(|f| *f == now).map(|_| String::new())
        };
        if let Some(name) = put {
            self.filled = Some(name.clone()).filter(|n| !n.is_empty());
            self.said = None;
            self.add.update(cx, |i, cx| i.set_value(name, window, cx));
        }
        cx.notify();
    }

    pub(super) fn clear_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |i, cx| i.set_value("", window, cx));
        self.searched(window, cx);
    }

    pub(super) fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let handle = self.add.read(cx).value().trim().to_owned();
        if self.sending || !HANDLE.is_match(&handle) {
            return;
        }
        self.sending = true;
        cx.notify();
        let (page, window) = (cx.weak_entity(), window.window_handle());
        self.store.update(cx, |m, cx| {
            let done = move |_: &mut Messages, r: Result<Option<String>, ApiError>, cx: &mut Context<Messages>| {
                // The store is still being changed: the page looks at it when it is done.
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        page.update(cx, |p, cx| {
                            p.sending = false;
                            if r.is_ok() {
                                p.filled = None;
                                p.add.update(cx, |i, cx| i.set_value("", window, cx));
                            }
                            p.said = Some(match r {
                                Ok(Some(friend)) => Said::Friends(friend),
                                Ok(None) => Said::Asked(handle),
                                Err(e) => Said::Error(error_text(&e)),
                            });
                            cx.notify();
                        })
                    });
                });
            };
            m.request(self.add.read(cx).value().trim(), done, cx);
        });
    }

    pub(super) fn open_menu(&mut self, id: &str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = parts::person_menu(&self.store, id, Place::Friends, at, window, cx);
        menu.update(cx, |m, _| m.friends_look());
        let sub = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, sub));
        cx.notify();
    }

    pub(super) fn chat(&self, id: &str, cx: &mut Context<Self>) {
        self.store.update(cx, |m, cx| _ = m.open(Some(id), cx));
    }

    pub(super) fn profile(&self, id: &str, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.store.update(cx, |_, cx| cx.emit(MessagesEvent::ProfileFrom(id, "friends")));
    }

    pub(super) fn answer(&self, id: &str, yes: bool, cx: &mut Context<Self>) {
        self.store.update(cx, |m, cx| m.answer(id, yes, Place::Friends, cx));
    }

    pub(super) fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let (key, m) = (ev.keystroke.key.as_str(), ev.keystroke.modifiers);
        if m.secondary(cx) && !m.shift && !m.alt && key == "f" {
            if self.find(window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        if !self.focus.is_focused(window) || m.alt {
            return;
        }
        match (key, self.at.clone()) {
            ("enter", Some(Card::Friend(id))) => self.chat(&id, cx),
            ("enter", Some(Card::In(id))) => self.answer(&id, true, cx),
            ("backspace", Some(Card::In(id) | Card::Out(id))) if m.secondary(cx) => self.answer(&id, false, cx),
            ("left" | "right" | "up" | "down", _) if !m.secondary(cx) && !m.control => self.step(key, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// To the nearest card that way, the line this one is on counting most.
    pub(super) fn step(&mut self, key: &str, cx: &mut Context<Self>) {
        let places = self.places.borrow();
        let from = self.at.as_ref().and_then(|a| places.iter().find(|p| p.0 == *a));
        let next = match from {
            None => places.first(),
            Some((_, from)) => {
                let (from, flat, sign) = (from.center(), matches!(key, "left" | "right"), if matches!(key, "left" | "up") { -1.0 } else { 1.0 });
                places
                    .iter()
                    .filter_map(|p| {
                        let to = p.1.center() - from;
                        let (x, y) = (f32::from(to.x), f32::from(to.y));
                        let (along, score) = if flat { (x, x.abs() + y.abs() * 4.0) } else { (y, y.abs() * 4.0 + x.abs()) };
                        (along * sign >= 4.0).then_some((p, score))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|b| b.0)
            }
        };
        let Some((card, bounds)) = next.cloned() else { return };
        drop(places);
        self.at = Some(card);
        let (view, mut offset) = (self.scroll.bounds(), self.scroll.offset());
        offset.y = into_view(offset.y, bounds.top()..bounds.bottom(), view.top()..view.bottom());
        self.scroll.set_offset(offset);
        if !matches!(self.at, Some(Card::Friend(_))) {
            let (view, mut offset) = (self.shelf.bounds(), self.shelf.offset());
            offset.x = into_view(offset.x, bounds.left()..bounds.right(), view.left()..view.right());
            self.shelf.set_offset(offset);
        }
        cx.notify();
    }

    /// Keeps where a card is drawn, and rings it while the keys are on it.
    pub(super) fn placed(&self, card: Card, d: Stateful<Div>, window: &Window) -> Stateful<Div> {
        let (places, on) = (self.places.clone(), self.at.as_ref() == Some(&card) && self.focus.is_focused(window));
        d.child(canvas(move |b, _, _| places.borrow_mut().push((card, b)), |_, _, _, _| {}).absolute().inset_0().size_full())
            .when(on, |d| d.child(div().absolute().inset(u(-3.0)).rounded(u(12.0)).border_2().border_color(c("accent"))))
    }
}
