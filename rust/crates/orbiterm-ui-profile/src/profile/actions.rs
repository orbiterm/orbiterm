//! What the page's buttons do: befriend, message, fire, edit, step.
use super::*;

impl ProfilePage {
    pub(crate) fn start_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.me() {
            return;
        }
        if let Some((edit, _)) = &self.edit {
            edit.update(cx, |e, cx| e.close(false, window, cx));
            return;
        }
        let person = self.person(cx);
        let who = Who { tag: common::tag(person.tag), name: person.name, rc: person.rc };
        let account = mine::mine(cx).read(cx).account.clone();
        let edit = cx.new(|cx| Edit::new(who, account, window, cx));
        let sub = cx.subscribe_in(&edit, window, |this, _, ev: &EditEvent, window, cx| match ev {
            EditEvent::Closed => {
                this.edit = None;
                window.focus(&this.edit_button, cx);
                if std::mem::take(&mut this.leaving) {
                    this.go_back(window, cx);
                }
                cx.notify();
            }
            EditEvent::Kept => this.leaving = false,
            EditEvent::Draft => cx.notify(),
            EditEvent::Saved => {
                this.load(cx);
            }
        });
        edit.update(cx, |e, cx| e.begin(window, cx));
        self.edit = Some((edit, sub));
        cx.notify();
    }

    /// Back: closes the tab, after the panel's question when something in it isn't saved.
    pub(super) fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close(window, cx) {
            self.go_back(window, cx);
        }
    }

    /// Closes the tab and shows the page it was opened from, else the dashboard.
    fn go_back(&self, window: &mut Window, cx: &mut App) {
        pages::close(&self.key, window, cx);
        let from = PLACES.iter().find(|(_, name)| self.opts.from.as_deref() == Some(*name));
        if let (Some((key, _)), Some(frame)) = (from, pages::frame(cx)) {
            frame.show_page(key, window, cx);
        }
    }

    /// Asks them to be friends, or says yes to their request.
    pub(crate) fn befriend(&mut self, accept: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let person = self.person(cx);
        let handle = xp::handle(&person.name, person.tag);
        let request = Messages::global(cx).filter(|_| accept).and_then(|m| m.read(cx).incoming.iter().find(|r| r.who.id == self.id).map(|r| r.id.clone()));
        self.busy = true;
        cx.notify();
        let ask = handle.clone();
        let task = online::ask(cx, move |c| match request {
            Some(id) => social::accept(c, &id),
            None => social::request_friend(c, &ask),
        });
        let id = self.id.clone();
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                cx.notify();
                let friends = match &r {
                    Ok(v) => b(v, "friend") || accept,
                    Err(e) if e.code == "already_friends" => true,
                    Err(e) if e.code == "already_requested" => false,
                    Err(e) => return layer::toast_error(error_text(&e.code), cx),
                };
                orbiterm_ui::sound::play("accept");
                layer::toast(tp(if friends { "profile.toast.friends" } else { "profile.toast.requested" }, &[("name", &handle)]), cx);
                if let Some(m) = Messages::global(cx) {
                    m.update(cx, |m, cx| m.load(cx));
                }
                // The page may have gone on to somebody else meanwhile.
                if this.id == id {
                    if let Some(Value::Object(m)) = this.data.as_mut() {
                        m.insert("relation".into(), json!(if friends { "friend" } else { "requested" }));
                    }
                    if friends {
                        this.load(cx);
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn message(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(h) = cx.try_global::<MessageHandler>().map(|h| h.0.clone()) {
            h(&self.id, window, cx);
        }
    }

    pub(crate) fn more_menu(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let person = self.person(cx);
        let mine = mine::mine(cx);
        if mine.read(cx).blocks.is_none() {
            // The menu says "Unblock" once the list is here, the next time it opens.
            mine.update(cx, |m, cx| m.load_blocks(cx));
        }
        let mut items = Vec::new();
        if person.relation == "friend" {
            let (this, nick) = (cx.weak_entity(), person.nick.clone());
            items.push(Item::new(t(if nick.is_some() { "profile.menu.changeNick" } else { "profile.menu.setNick" }), move |window, cx| {
                let _ = this.update(cx, |this, cx| this.ask_nick(at, window, cx));
            }));
            let id = self.id.clone();
            // No question first, as the page's menu has none.
            items.push(Item::danger(t("profile.menu.remove"), move |_, cx| {
                if let Some(m) = Messages::global(cx) {
                    m.update(cx, |m, cx| m.remove(&id, Place::Profile, cx));
                }
            }));
        }
        let blocked = mine.read(cx).is_blocked(&self.id);
        let them = json!({ "id": self.id, "name": person.name, "tag": person.tag, "avatar": person.avatar });
        items.push(Item::danger(tp(if blocked { "comments.unblock" } else { "comments.block" }, &[("name", &person.name)]), move |_, cx| mine.update(cx, |m, cx| m.set_blocked(&them, !blocked, cx))));
        let menu = Menu::open(items, at, window, cx);
        let gone = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, window, cx| {
            this.menu = None;
            window.focus(&this.focus, cx);
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    /// The nickname's field, where the menu was.
    pub(super) fn ask_nick(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let person = self.person(cx);
        let pop = cx.new(|cx| NickPop::new(at, &person.name, person.nick, window, cx));
        let sub = cx.subscribe_in(&pop, window, |this, _, ev: &NickEvent, window, cx| {
            this.nick = None;
            window.focus(&this.focus, cx);
            cx.notify();
            if let (NickEvent::Set(nick), Some(m)) = (ev, Messages::global(cx)) {
                let id = this.id.clone();
                m.update(cx, |m, cx| m.nickname(&id, nick, Place::Friends, cx));
            }
        });
        self.nick = Some((pop, sub));
        cx.notify();
    }

    /// The next or the previous one of the list it was opened from, in the same tab.
    pub(super) fn step(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let own = Messages::global(cx).is_some_and(|m| m.read(cx).me.id == id);
        self.opts.seed = self.opts.list.iter().find(|x| s(x, "id") == id).cloned();
        self.id = if own { "me".into() } else { id };
        (self.data, self.failed, self.loading, self.asked) = (None, false, false, None);
        (self.busy, self.zoom, self.menu, self.nick, self.edit) = (false, false, None, None, None);
        (self.calendar, self.comments, self.rivalry) = (None, None, None);
        (self.admin_view, self.console, self.shield) = (None, None, None);
        (self.showcase, self.inventory) = Self::badge_parts(&self.id, window, cx);
        self.scroll.set_offset(Point::default());
        self.begin(cx);
        cx.notify();
    }

    pub(super) fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.zoom {
            self.zoom = false;
        } else if let Some(edit) = self.edit.as_ref().map(|e| e.0.clone()) {
            edit.update(cx, |e, cx| e.close(false, window, cx));
        } else if self.console.as_ref().is_some_and(|con| Mode::global(cx).read(cx).on && con.update(cx, |con, cx| con.escape(window, cx))) {
        } else {
            return self.leave(window, cx);
        }
        cx.notify();
    }
}
