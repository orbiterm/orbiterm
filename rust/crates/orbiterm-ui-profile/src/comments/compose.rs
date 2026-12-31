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

    /// The button of the emoji box (`.cm-emoji-btn`), lit while that is open.
    fn smile(&self) -> Stateful<Div> {
        let open = self.emoji.is_some();
        let own = hand::own();
        let (rest, bright) = if own { (c("txt2"), hand::on()) } else { (c("dim"), c("hi")) };
        let lit = move |d: StyleRefinement| if own { d.text_color(bright) } else { d.bg(hand::touch(0.16)).text_color(bright) };
        div()
            .id("cm-emoji")
            .group("cm-emoji")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(p(28.0))
            .rounded(p(4.0))
            .text_color(rest)
            .cursor(orbiterm_ui::shape::pointer())
            .role(Role::Button)
            .tab_index(0)
            .aria_label(t("comments.emoji"))
            .aria_expanded(open)
            .tooltip(orbiterm_ui::tip(t("comments.emoji")))
            .when(open, |d| d.when(!own, |d| d.bg(hand::pick(0.16))).text_color(bright))
            .hover(lit)
            .child(icon(SMILE, hand::either(18.0, 16.0) / 12.5, if open { bright } else { rest }).group_hover("cm-emoji", move |s| s.text_color(bright)))
    }

    /// The box to write in.
    pub(super) fn compose(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let text = self.draft.read(cx).value();
        let n = text.chars().count();
        let over = n > MAX;
        let word = t(if self.busy { "comments.posting" } else { "comments.post" });
        let post = if self.busy || over || text.trim().is_empty() { common::round_button_off("cm-post", word) } else { common::round_button("cm-post", None, word, true).on_click(cx.listener(|me, _, window, cx| me.submit(window, cx))) };
        let post = post.h(p(28.0)).px(p(14.0)).text_size(p(12.0));
        // The theme's colours, which may have changed.
        self.draft.update(cx, |s, _| s.set_editor_style(hand::typed(InputEditorStyle { foreground: c("hi"), muted_foreground: c("txt3"), background: black().opacity(0.004), border: black().opacity(0.004), caret: c("accent"), ..InputEditorStyle::default() })));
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
                    .border_color(match self.draft.focus_handle(cx).is_focused(window) {
                        true => if hand::own() { hand::on() } else { c("accent") },
                        false => if hand::own() { orbiterm_ui::line() } else { ca("accent", 0.3) },
                    })
                    .transition(orbiterm_ui::motion::ms(120).calm())
                    .bg(hand::well(0.3))
                    .as_field()
                    .relative()
                    .children(hand::prompt(false).map(|sign| sign.absolute().top(p(10.0)).left(p(4.0)).text_size(p(13.0)).line_height(p(18.0))))
                    .child(div().px(p(12.0)).when(hand::own(), |d| d.pl(p(20.0))).pt(p(10.0)).pb(p(4.0)).min_h(p(52.0)).text_color(c("hi")).text_size(p(13.0)).line_height(p(18.0)).child(Textarea::new(&self.draft)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(p(8.0))
                            .px(p(8.0))
                            .when(hand::own(), |d| d.pl(p(20.0)))
                            .pb(p(8.0))
                            .pt(p(4.0))
                            .child(div().flex_1().min_w_0().text_color(c("red")).text_size(p(12.0)).line_height(p(16.0)).child(self.err.clone()))
                            .child(div().flex_none().text_color(c(if over { "red" } else { "txt3" })).font_family(mono()).text_size(p(11.0)).font_features(common::tabular()).child(tp("comments.counter", &[("n", &i18n::grouped(n as i64)), ("max", &i18n::grouped(MAX as i64))])))
                            .child(div().relative().children(emoji).child(self.smile().on_click(cx.listener(|me, _, window, cx| me.toggle_emoji(window, cx)))))
                            .child(post),
                    ),
            )
    }
}
