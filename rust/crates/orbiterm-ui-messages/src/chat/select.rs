//! Selecting and copying text of the lines, and the menu of a line.
use super::*;

/// The text selected in one message. `from` is what the first click took: a place, a word or a line.
pub(super) struct Selected {
    pub(super) key: String,
    pub(super) from: (Spot, Spot),
    pub(super) to: (Spot, Spot),
    pub(super) clicks: usize,
    pub(super) dragging: bool,
}

/// What a click takes: a place, a double one the word, a triple one the line.
pub(super) fn taken(parts: &[Part], at: Spot, clicks: usize) -> (Spot, Spot) {
    if clicks < 2 { (at, at) } else { body::around(parts, at, clicks > 2) }
}

pub(super) fn copy_text(body: &str, page: &Entity<ChatPage>, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(body.to_owned()));
    page.update(cx, |p, cx| p.say(t("common.copied"), cx));
}

pub(super) fn copy_code(code: &str, page: &Entity<ChatPage>, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(code.to_owned()));
    page.update(cx, |p, cx| p.say(t("messages.codeCopied"), cx));
}

impl ChatPage {
    pub(super) fn pressed(&mut self, key: &str, parts: &[Part], ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = body::spot(parts, ev.position) else { return };
        let took = taken(parts, at, ev.click_count);
        match &mut self.selected {
            Some(s) if ev.modifiers.shift && s.key == key => (s.to, s.dragging) = (took, true),
            s => *s = Some(Selected { key: key.to_owned(), from: took, to: took, clicks: ev.click_count, dragging: true }),
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn dragged(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(s) = self.selected.as_mut().filter(|s| s.dragging) else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            s.dragging = false;
            return;
        }
        let parts = self.parts.borrow();
        let Some(at) = body::spot(&parts, ev.position) else { return };
        let to = taken(&parts, at, s.clicks);
        if s.to != to {
            s.to = to;
            cx.notify();
        }
    }

    pub(super) fn copy(&self, cx: &mut App) {
        if let Some(s) = self.selected.as_ref().filter(|s| !s.is_empty()) {
            cx.write_to_clipboard(ClipboardItem::new_string(body::selected_text(&self.parts.borrow(), s.range())));
        }
    }

    pub(super) fn select_all(&mut self, cx: &mut Context<Self>) {
        let parts = self.parts.borrow();
        if let (Some(s), Some(last)) = (self.selected.as_mut(), parts.last()) {
            s.from = Default::default();
            s.to = (Spot::default(), Spot { part: parts.len() - 1, at: last.text.len() });
            cx.notify();
        }
    }

    pub(super) fn jump_to(&mut self, uuid: String, tries: u8, cx: &mut Context<Self>) {
        let Some(id) = self.shown.clone() else { return };
        let conv = self.store.read(cx).convs.get(&id);
        let at = conv.and_then(|c| c.entries.iter().position(|e| e.msg().is_some_and(|m| m.uuid == uuid)));
        if let Some(at) = at {
            let ix = at + 1;
            self.list.glide_to(ListOffset { item_ix: ix, offset_in_item: -self.list.viewport_bounds().size.height / 2.0 }, cx);
            self.flash = Some((uuid, Instant::now()));
            self.found = Rc::new(Cell::new(false));
            cx.notify();
        } else if tries < 6 && conv.is_some_and(|c| c.more) {
            self.jump = Some((uuid, tries));
            self.store.update(cx, |m, cx| m.load_older(&id, cx));
        } else {
            self.say(t("messages.jump.far"), cx);
        }
    }

    /// Lies in the message a quote led to, and brings its middle into the list's: how high it is shows only when it is drawn.
    pub(super) fn to_middle(&self, ix: usize) -> impl IntoElement + use<> {
        let (list, found) = (self.list.clone(), self.found.clone());
        let aim = move |room: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            window.defer(cx, move |_, cx| {
                let Some(to) = list.middle_of(ix, room.size.height) else { return };
                let first = !found.replace(true);
                // It is there already if nothing moves here, or if it came in a single step.
                if !list.aim_at(to) && first {
                    list.glide_to(to, cx);
                }
            });
        };
        canvas(aim, |_, _, _, _| {}).absolute().inset_0()
    }

    pub(super) fn show_menu(&mut self, menu: Entity<Menu>, cx: &mut Context<Self>) {
        self.hide_card(cx);
        menu.update(cx, |m, _| m.chat_look(sans()));
        let sub = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, sub));
        cx.notify();
    }

    pub(super) fn message_menu(&mut self, m: &Msg, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut items = Vec::new();
        if m.can_reply() {
            let (this, m) = (cx.entity(), m.clone());
            items.push(Item::new(t("messages.menu.reply"), move |window, cx| this.update(cx, |p, cx| p.start_reply(&m, window, cx))));
        }
        if !m.sealed && !m.body.is_empty() {
            let (body, page) = (m.body.clone(), cx.entity());
            items.push(Item::new(t("messages.menu.copyText"), { let page = page.clone(); move |_, cx| copy_text(&body, &page, cx) }));
            if let Some(code) = body::code_of(&m.body) {
                items.push(Item::new(t("messages.menu.copyCode"), move |_, cx| copy_code(&code, &page, cx)));
            }
        }
        if !items.is_empty() {
            let menu = Menu::open(items, at, window, cx);
            self.show_menu(menu, cx);
        }
    }
}
