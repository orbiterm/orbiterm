//! The body of each kind of notice card: what it says and its buttons. `render` puts the frame and the motion round it.
use super::*;

impl NoticeStack {
    /// A new message: who, the words, and the quick reply.
    pub(super) fn message_card(&mut self, who: &Who, body: &String, at: &i64, light: f32, window: &mut Window, cx: &mut Context<Self>) -> (&'static str, bool, Div) {
        let tag = |key: &str, color: &'static str| Tag::new(tag_words(&t(key)), c(color)).light(light);
        let who = self.who(who, cx).into_any_element();
        let said = self.words(div().line_clamp(3).text_ellipsis().child(body.clone())).cursor(pointer()).tooltip(ui::tip(t("messages.openChat"))).on_click(cx.listener(|this, _, window, cx| this.open(window, cx)));
        let field = self.reply_box(window, cx);
        ("accent", false, div().child(self.head(tag("messages.incoming", "accent"), "accent", who, Some(*at), true, cx)).child(said).child(field))
    }

    /// A friend request with its two buttons.
    pub(super) fn request_card(&mut self, r: &data::Request, light: f32, cx: &mut Context<Self>) -> (&'static str, bool, Div) {
        let tag = |key: &str, color: &'static str| Tag::new(tag_words(&t(key)), c(color)).light(light);
        let request = |id: String, yes: bool| {
            move |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| this.store.update(cx, |m, cx| m.answer(&id, yes, Place::Notice, cx))
        };
        let off = self.store.read(cx).answering.contains(&r.id);
        let who = Who { short: r.who.name.clone(), handle: r.who.handle(), presence: "offline".into(), admin: r.who.admin, xp: Some(r.who.xp_level).filter(|l| *l > 0).or_else(|| self.store.read(cx).friend(&r.who.id).map(|f| f.level).filter(|l| *l > 0)).map(|level| data::WhoXp { level, ..Default::default() }), ..Default::default() };
        let head = self.who(&who, cx).into_any_element();
        let yes = self.button("accept", "messages.accept", true).when(!off, |d| d.on_click(cx.listener(request(r.id.clone(), true))));
        let no = self.button("decline", "messages.decline", false).when(!off, |d| d.on_click(cx.listener(request(r.id.clone(), false))));
        (
            "accent",
            false,
            div().child(self.head(tag("messages.request.tag", "accent"), "accent", head, Some(r.at), false, cx)).child(self.words(rich_as(&t("messages.request.text"), &[("name", &who.handle)], c("accent-soft"), FontWeight::NORMAL))).child(self.actions(yes, no)),
        )
    }

    /// A new friend: "say hi" or later.
    pub(super) fn friend_card(&mut self, who: &Who, light: f32, cx: &mut Context<Self>) -> (&'static str, bool, Div) {
        let tag = |key: &str, color: &'static str| Tag::new(tag_words(&t(key)), c(color)).light(light);
        let head = self.who(who, cx).into_any_element();
        let hi = self.button("say-hi", "messages.friend.sayHi", true).on_click(cx.listener(|this, _, window, cx| this.open(window, cx)));
        let later = self.button("later", "messages.friend.later", false).on_click(cx.listener(|this, _, window, cx| this.close(window, cx)));
        ("accent", false, div().child(self.head(tag("messages.friend.tag", "accent"), "accent", head, None, false, cx)).child(self.words(rich_as(&t("messages.friend.accepted"), &[("name", &who.handle)], c("accent-soft"), FontWeight::NORMAL))).child(self.actions(hi, later)))
    }

    /// The strip of friends who came online.
    pub(super) fn online_card(&mut self, all: &[String], light: f32, cx: &mut Context<Self>) -> (&'static str, bool, Div) {
        // This one has no ×.
        self.on_close = false;
        let more = all.len() - 1;
        let who = self.store.read(cx).who(all.last().map_or("", String::as_str), cx);
        let said = if more > 0 { tp("messages.online.more", &[("count", &more.to_string())]) } else { t("messages.online.one") };
        let who = self.who(&who, cx).child(div().flex_none().text_size(u(10.0)).font_weight(FontWeight::NORMAL).text_color(c("dim")).child(said));
        ("green", true, notice::head(Tag::strip(tag_words(&t("messages.online.tag")), c("green")).light(light), [who.into_any_element()]))
    }

    /// The chat that waits for you; None when none does.
    pub(super) fn wait_card(&mut self, light: f32, cx: &mut Context<Self>) -> Option<(&'static str, bool, Div)> {
        let tag = |key: &str, color: &'static str| Tag::new(tag_words(&t(key)), c(color)).light(light);
        let Some(w) = self.waits.last().cloned() else { return None };
        let more = self.waits.len() - 1;
        let small = |d: Div| d.text_size(u(10.0)).font_weight(FontWeight::NORMAL).text_color(c("dim"));
        // As in `done_card`: the folder gives way before the title does; the count never does.
        let place = small(ui::one_line(w.folder).flex_shrink(3.0));
        let count = (more > 0).then(|| small(div().flex_none().child(format!("· {}", tp("messages.wait.more", &[("count", &more.to_string())])))));
        let who = whose().child(ui::one_line(w.title).flex_shrink(1.0)).child(place).children(count).into_any_element();
        Some(("warn", true, div().child(self.head(tag("messages.wait.tag", "warn"), "warn", who, None, false, cx)).child(self.words(div().line_clamp(3).text_ellipsis().child(w.what)).pb(u(11.0)))))
    }

    /// The chat that finished: which one, where, and how many more did; None when none has. The strip is all of it.
    pub(super) fn done_card(&mut self, light: f32, cx: &mut Context<Self>) -> Option<(&'static str, bool, Div)> {
        let (w, _) = self.dones.last().cloned()?;
        let more = self.dones.len() - 1;
        let tag = Tag::strip(tag_words(&t("messages.done.tag")), c("cyan")).ink(ui::shape::badge_ink()).light(light);
        // The folder gives way before the title does; "finished" and the count never do.
        let place = ui::one_line(w.folder).min_w_0().flex_shrink(3.0).text_size(u(10.0)).font_weight(FontWeight::NORMAL).text_color(c("dim"));
        let who = whose().flex_shrink(1.0).child(ui::one_line(w.title).min_w_0().flex_shrink(1.0)).child(div().flex_none().child(t("messages.done.verb"))).child(place);
        let more = (more > 0).then(|| {
            let said = tp("messages.done.more", &[("count", &more.to_string())]);
            let count = div().id("more").relative().flex_none().px(u(2.0)).font_weight(FontWeight::BOLD).text_color(c("cyan"));
            count.aria_label(said.clone()).tooltip(ui::tip(said)).child(format!("+{more}")).into_any_element()
        });
        let close = self.shut(c("cyan"), cx).into_any_element();
        Some(("cyan", true, notice::head(tag, std::iter::once(who.into_any_element()).chain(more).chain([close])).pr(u(6.0))))
    }
}
