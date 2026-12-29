//! Writing a comment: the box, sending, emoji and reports.
use super::*;

impl Comments {
    pub(super) fn flag_menu(&mut self, cm: Comment, scope: &'static str, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let mut items = vec![menu::Item::off(t("comments.report.title").into())];
        items.extend(api::REASONS.map(|reason| {
            let (this, cid) = (this.clone(), cm.id);
            menu::Item::new(t(&format!("comments.report.{reason}")), move |_, cx| {
                let _ = this.update(cx, |me, cx| {
                    let id = me.id.clone();
                    let task = online::ask(cx, move |cl| api::report(cl, &id, cid, reason, None));
                    me.removed(cid, "comments.toast.reported", task, cx);
                });
            })
        }));
        let menu = menu::Menu::open(items, at, window, cx);
        let sub = cx.subscribe(&menu, |me, _, _: &DismissEvent, cx| {
            me.flag = None;
            cx.notify();
        });
        self.flag = Some(Flag { scope, menu, _sub: sub });
        cx.notify();
    }

    pub(super) fn flag_in(&self, scope: &str) -> Option<Entity<menu::Menu>> {
        self.flag.as_ref().filter(|f| f.scope == scope).map(|f| f.menu.clone())
    }

    pub(super) fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = self.draft.read(cx).value().to_string();
        if let Some(code) = if text.trim().is_empty() { Some("empty") } else { (text.trim().chars().count() > MAX).then_some("too_long") } {
            self.err = error_msg(&ApiError::new(code));
            return cx.notify();
        }
        self.busy = true;
        self.err.clear();
        let uuid = self.uuid.get_or_insert_with(|| uuid::Uuid::new_v4().to_string()).clone();
        let id = self.id.clone();
        let task = online::ask(cx, move |cl| api::post(cl, &id, &text, &uuid));
        cx.spawn_in(window, async move |this, cx| {
            let r = task.await;
            let _ = this.update_in(cx, |me, window, cx| {
                me.busy = false;
                match r {
                    Ok(v) => {
                        me.uuid = None;
                        if let Some(cm) = v.get("comment").and_then(|c| serde_json::from_value::<Comment>(c.clone()).ok())
                            && me.page == 1
                            && !me.data.comments.iter().any(|x| x.id == cm.id)
                        {
                            me.data.comments.insert(0, cm);
                            me.data.comments.truncate(HEAD);
                        }
                        me.data.total += 1;
                        me.fetch(Some(1), cx);
                        me.draft.update(cx, |d, cx| {
                            d.set_value("", window, cx);
                            d.focus(window, cx);
                        });
                        cx.default_global::<Drafts>().0.remove(&me.id);
                        me.emoji = None;
                    }
                    Err(e) => {
                        // Refused for what it says: the next try is a new one. Not reached at all: the same uuid, so a
                        // resend gives back the first.
                        if e.code != "offline" {
                            me.uuid = None;
                        }
                        if matches!(e.code.as_str(), "comments_off" | "friends_only" | "blocked" | "comments_banned" | "min_hours" | "not_found") {
                            me.fetch(None, cx);
                        }
                        me.err = error_msg(&e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn toggle_emoji(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.emoji = if self.emoji.is_some() {
            None
        } else {
            let picker = cx.new(|cx| Picker::for_comments(window, cx));
            let subs = [
                cx.subscribe_in(&picker, window, |me, _, e: &Picked, window, cx| me.draft.update(cx, |d, cx| d.insert(&e.0, window, cx))),
                cx.subscribe_in(&picker, window, |me, _, _: &Closed, window, cx| me.close_emoji(window, cx)),
            ];
            window.focus(&picker.focus_handle(cx), cx);
            Some((picker, subs))
        };
        cx.notify();
    }

    pub(super) fn close_emoji(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.emoji = None;
        self.draft.update(cx, |d, cx| d.focus(window, cx));
        cx.notify();
    }

    pub(super) fn why_text(&self) -> String {
        let name = [("name", self.name.as_str())];
        match self.data.why.as_deref() {
            Some("self_off") => t("comments.why.selfOff"),
            Some("off") => tp("comments.why.off", &name),
            Some("friends_only") => tp("comments.why.friends", &name),
            Some("comments_banned") => t("comments.why.banned"),
            Some("min_hours") => min_hours(self.data.need_hours, self.data.active_seconds),
            _ => t("comments.why.blocked"),
        }
    }

    /// The box to write in.
    pub(super) fn compose(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let text = self.draft.read(cx).value();
        let n = text.chars().count();
        let over = n > MAX;
        let post = controls::button("cm-post", t(if self.busy { "comments.posting" } else { "comments.post" }), Look::Main).h(p(28.0)).text_size(p(12.0));
        let post = if self.busy || over || text.trim().is_empty() { controls::off(post) } else { post.on_click(cx.listener(|me, _, window, cx| me.submit(window, cx))) };
        // Beside its button, on its left, whole in the window.
        let emoji = self.emoji.as_ref().map(|(picker, _)| {
            let small = window.viewport_size();
            let (w, h) = (p(360.0).to_pixels(window.rem_size()).min(small.width - px(16.0)), p(300.0).to_pixels(window.rem_size()).min(small.height - px(16.0)));
            let popup = anchored().anchor(Anchor::TopRight).snap_to_window_with_margin(px(8.0)).child(div().occlude().w(w).h(h).child(picker.clone()));
            div().absolute().top_0().left(p(-6.0)).child(deferred(popup).with_priority(2))
        });
        div()
            .relative()
            .on_action(cx.listener(|me, _: &gpui_base::input::Escape, window, cx| if me.emoji.is_some() { me.close_emoji(window, cx) } else { window.blur(cx) }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .rounded(p(4.0))
                    .border_1()
                    .border_color(ca("accent", 0.3))
                    .bg(black().opacity(0.3))
                    .child(div().px(p(12.0)).pt(p(10.0)).pb(p(4.0)).min_h(p(52.0)).text_color(c("hi")).text_size(p(13.0)).child(Textarea::new(&self.draft)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(p(8.0))
                            .px(p(8.0))
                            .pb(p(8.0))
                            .pt(p(4.0))
                            .child(div().flex_1().min_w_0().text_color(c("red")).text_size(p(12.0)).child(self.err.clone()))
                            .child(div().flex_none().text_color(c(if over { "red" } else { "txt3" })).font_family(mono()).text_size(p(11.0)).child(tp("comments.counter", &[("n", &i18n::grouped(n as i64)), ("max", &i18n::grouped(MAX as i64))])))
                            .child(div().relative().children(emoji).child(orbiterm_ui::icon_button("cm-emoji", SMILE, t("comments.emoji")).on_click(cx.listener(|me, _, window, cx| me.toggle_emoji(window, cx)))))
                            .child(post),
                    ),
            )
    }
}
