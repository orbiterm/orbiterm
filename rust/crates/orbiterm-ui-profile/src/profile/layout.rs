//! The page drawn: top bar, the two columns, the lock and the admin parts.
use super::*;
use orbiterm_ui::hand::{self, Looks};

impl ProfilePage {
    /// What the page's frame says at its right: whose page it is to you.
    pub(super) fn meta(&self, person: &Person) -> String {
        if self.unavailable() {
            return String::new();
        }
        let pos = self.data.as_ref().and_then(|p| p.pointer("/board/week")).map(|w| int(w, "pos")).filter(|p| *p > 0);
        if person.me {
            t("profile.meta.you")
        } else {
            let what = t(if person.relation == "friend" { "profile.meta.friend" } else { "profile.meta.notFriend" });
            pos.map_or(what.clone(), |p| format!("{what} · {}", tp("profile.meta.pos", &[("pos", &p.to_string())])))
        }
    }

    pub(super) fn top_bar(&mut self, person: &Person, room: Room, cx: &mut Context<Self>) -> Div {
        let from = self.opts.from.as_deref().filter(|f| PLACES.iter().any(|(_, name)| name == f)).unwrap_or("dash");
        let back = round_button("pv-back", Some(PREV), t(&format!("profile.back.{from}")), false).tooltip(tip(t("profile.backEsc"))).on_click(cx.listener(|this, _, window, cx| this.leave(window, cx)));
        let unavailable = self.unavailable();
        let mode = (!person.me && self.admin(cx)).then(|| Mode::global(cx));
        let right = div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(u(8.0))
            .when(!unavailable, |d| d.children(self.stepper(room, cx)).children(mode.map(|m| mode_switch(&m, cx))).children(if person.me { privacy::bar(cx) } else { None }));
        div().flex().items_center().justify_between().gap(u(12.0)).h(u(36.0)).mb(u(20.0)).child(back.flex_none()).child(right)
    }

    /// The list it came from, one by one.
    pub(super) fn stepper(&self, room: Room, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let list = &self.opts.list;
        if list.is_empty() {
            return None;
        }
        let real = self.data.as_ref().and_then(|p| opt(p, "id")).unwrap_or_else(|| self.id.clone());
        let at = list.iter().position(|x| s(x, "id") == real);
        let can = |x: &&Value| !b(x, "anon") && !s(x, "id").is_empty();
        let to = |x: &Value| s(x, "id");
        let previous = at.and_then(|i| list[..i].iter().rev().find(can)).map(to);
        let next = list[at.map_or(0, |i| i + 1)..].iter().find(can).map(to);
        let arrow = |id: &'static str, glyph: &'static str, to: Option<String>, label: String| {
            let b = div().id(id).flex().items_center().justify_center().size(u(30.0)).rounded_full().role(Role::Button).aria_label(label.clone()).tooltip(tip(label)).child(icon(glyph, 1.0, c("txt2")));
            match to {
                Some(to) => b.cursor(pointer()).tab_index(0).hover(|s| s.bg(hand::touch(0.18))).focus_visible(|s| s.bg(hand::touch(0.3))).on_click(cx.listener(move |this, _, window, cx| this.step(to.clone(), window, cx))),
                None => b.opacity(hand::either(0.35, 0.5)),
            }
        };
        let place = at.map(|i| div().flex().items_baseline().gap(u(5.0)).mr(u(4.0)).child(div().text_color(c("hi")).font_family(orbiterm_ui::sysmono()).child(format!("#{}", i + 1))).when(room != Room::Small, |d| d.child(tp("profile.step.of", &[("total", &xp::num(list.len() as i64))]))));
        Some(
            div()
                .id("pv-stepper")
                .aria_label(t("profile.step.label"))
                .flex()
                .flex_none()
                .items_center()
                .gap(u(2.0))
                .h(u(36.0))
                .pl(u(14.0))
                .pr(u(4.0))
                .rounded_full()
                .border_1()
                .border_color(hand::rim(0.16))
                .bg(ca("glass-top", 0.55))
                .text_color(c("txt2"))
                .as_key()
                .font_weight(FontWeight::SEMIBOLD)
                .whitespace_nowrap()
                .children(place)
                .child(arrow("pv-prev", icons::CHEVRON_UP, previous, t("profile.step.prev")))
                .child(arrow("pv-next", icons::CHEVRON_DOWN, next, t("profile.step.next"))),
        )
    }

    /// Nothing to show of them at all: gone, or out of reach with nothing known. Your own page draws what is on this computer.
    pub(super) fn unavailable(&self) -> bool {
        self.failed && self.data.is_none() && self.opts.seed.is_none() && !self.me()
    }

    /// Where the hours would be when they aren't yours to see.
    pub(super) fn lock(&self, person: &Person) -> Div {
        let name = [("name", person.name.as_str())];
        let (title, body) = if person.relation == "friend" { (tp("profile.lock.friendTitle", &name), t("profile.lock.friendBody")) } else { (t("profile.lock.title"), tp("profile.lock.body", &name)) };
        let rc = person.rc;
        if hand::own() {
            // The bars are only shaded, the lock stands before them without a plate of its own.
            let bars = [40.0, 70.0, 55.0, 90.0, 30.0, 62.0, 48.0].map(|h| div().relative().w(u(12.0)).h(relative(h / 100.0)).child(hand::shading(rc.opacity(0.6))));
            let lock = div().absolute().inset_0().flex().items_center().justify_center().child(div().p(u(4.0)).bg(c(if hand::blocks() { "panel" } else { "bg" })).child(icon(LOCK, 24.0 / 12.5, c("amber"))));
            return stats::boxed(rc)
                .items_center()
                .gap(u(6.0))
                .px(u(24.0))
                .pt(u(36.0))
                .pb(u(40.0))
                .text_center()
                .child(div().relative().flex().items_end().gap(u(5.0)).h(u(60.0)).mb(u(10.0)).children(bars).child(lock))
                .child(div().text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).text_size(u(14.0)).line_height(u(20.0)).child(title))
                .child(div().max_w(u(448.0)).text_color(c("txt2")).text_size(u(13.0)).line_height(u(20.0)).child(body));
        }
        let bars = [40.0, 70.0, 55.0, 90.0, 30.0, 62.0, 48.0].map(|h| div().w(u(12.0)).h(relative(h / 100.0)).rounded_t(u(3.0)).bg(rc.opacity(0.18)));
        let lock = div().absolute().inset_0().flex().items_center().justify_center().child(div().flex().items_center().justify_center().size(u(32.0)).rounded_full().bg(c("panel")).border_1().border_color(rc.opacity(0.45)).child(icon(LOCK, 1.6, c("accent-soft"))));
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(u(6.0))
            .px(u(24.0))
            .pt(u(36.0))
            .pb(u(40.0))
            .rounded(u(4.0))
            .border_1()
            .border_color(rc.opacity(0.2))
            .bg(linear_gradient(180.0, linear_color_stop(rc.opacity(0.1).blend(black().opacity(0.28)), 0.0), linear_color_stop(black().opacity(0.28), 0.7)))
            .text_center()
            .child(div().relative().flex().items_end().gap(u(5.0)).h(u(60.0)).mb(u(10.0)).children(bars).child(lock))
            .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(u(18.0)).line_height(relative(1.3)).child(title))
            .child(div().max_w(u(448.0)).text_color(c("txt2")).text_size(u(14.0)).line_height(relative(1.5)).child(body))
    }

    fn open_console(&self, cx: &mut App) -> Option<AnyElement> {
        self.console.clone().filter(|_| Mode::global(cx).read(cx).on).map(IntoElement::into_any_element)
    }

    /// The right side: hours, head to head, GitHub's calendar, badges, tokens, comments, how XP works.
    pub(super) fn main(&mut self, person: &Person, room: Room, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let me = person.me;
        let mut main = div().flex().flex_col().gap(u(hand::either(20.0, 28.0))).min_w_0().flex_1();
        if room == Room::Wide {
            main = main.children(self.open_console(cx));
        }
        let loading = self.data.is_none() && !self.failed;
        // A stranger's hours, before the answer: their place, until it says who sees them.
        let hours = me || !person.hidden || loading;
        main = main.child(if hours {
            let own = Online::global(cx).filter(|_| me).and_then(|o| o.read(cx).state.xp.clone()).and_then(|x| serde_json::to_value(x).ok());
            let strip = own.as_ref().or_else(|| self.data.as_ref().and_then(|p| p.get("strip")).filter(|x| x.is_object()));
            let (who, dim) = if me { (privacy::who(Part::Hours, cx), Part::Hours.off(cx)) } else { (None, false) };
            stats::Hours { x: strip, data: self.data.as_ref(), failed: self.failed && self.data.is_none(), is_self: me, rc: person.rc, width: &self.hours_width, who, dim }.draw(cx)
        } else {
            self.lock(person)
        });
        if person.relation == "friend" {
            // Its place stands with the room round it before there is anything in it.
            main = main.child(match &self.rivalry {
                Some(rivalry) => {
                    rivalry.update(cx, |r, _| r.narrow = room == Room::Small);
                    rivalry.clone().into_any_element()
                }
                None => div().into_any_element(),
            });
        }
        if let Some(calendar) = self.calendar.clone().filter(|g| g.read(cx).shown()) {
            calendar.update(cx, |g, _| g.rc = person.rc);
            main = main.child(calendar);
        }
        let dim = me && Part::Badges.off(cx);
        self.inventory.update(cx, |i, _| i.dim = dim);
        main = main.child(if hand::own() { div().min_w_0().child(self.inventory.clone()) } else { stats::boxed(person.rc).px(u(20.0)).pt(u(12.0)).pb(u(16.0)).child(self.inventory.clone()) });
        let tokens = (!person.hidden).then(|| {
            let (who, dim) = if me { (privacy::who(Part::Tokens, cx), Part::Tokens.off(cx)) } else { (None, false) };
            stats::tokens_box(self.data.as_ref().and_then(|p| p.get("tokens")), loading, person.rc, room == Room::Small, who, dim, cx)
        });
        // Without them their place stays, as high as nothing, with the room round it.
        main = main.child(div().children(tokens.flatten()));
        main = main.children(self.comments_box(person, window, cx));
        if me {
            let goal = self.data.as_ref().and_then(|p| p.pointer("/strip/goal")).and_then(Value::as_i64).or_else(|| Online::global(cx)?.read(cx).state.xp.as_ref().map(|x| x.goal)).filter(|g| *g > 0).unwrap_or(3);
            let this = cx.weak_entity();
            let turn = move |_: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |p, cx| {
                    p.how_open = Some(p.how_open != Some(true));
                    cx.notify();
                });
            };
            main = main.child(stats::how_xp(person.level, goal, self.how_open, room == Room::Small, turn, cx));
        }
        main
    }

    /// The comments, once the person's real id is known, and the scroll to them.
    pub(super) fn comments_box(&mut self, person: &Person, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.comments.is_none() {
            // Yours has an id too, known from the page's answer or from Messages; "me" is refused here.
            let id = if self.me() || person.me { self.data.as_ref().and_then(|p| opt(p, "id")).or_else(|| Messages::global(cx).map(|m| m.read(cx).me.id.clone())) } else { Some(self.id.clone()) }.filter(|id| !id.is_empty() && id != "me")?;
            let comments = cx.new(|cx| Comments::new(&id, person.me, &person.name, window, cx));
            let open = cx.subscribe_in(&comments, window, |this, _, ev: &CommentsEvent, window, cx| {
                if let CommentsEvent::OpenProfile(id) = ev {
                    open_with(id, Opts { from: this.opts.from.clone(), ..Default::default() }, window, cx);
                }
            });
            let drawn = cx.observe(&comments, |this, _, cx| {
                if this.reveal.is_some() {
                    cx.notify();
                }
            });
            self.comments = Some((comments, [open, drawn]));
        }
        let (comments, _) = self.comments.as_ref()?;
        comments.update(cx, |c, cx| c.set_color(person.rc, cx));
        let shown = comments.read(cx).shown();
        if self.reveal.as_ref().is_some_and(|r| r.ended()) {
            self.reveal = None;
        }
        let way = self.reveal.clone().filter(|_| shown && self.data.is_some()).map(|way| way.down(self.scroll.clone()));
        Some(div().relative().when(!shown, |d| d.hidden()).children(way).child(comments.clone()).into_any_element())
    }

    /// The console over somebody and your own shield, for an admin.
    pub(super) fn admin_parts(&mut self, person: &Person, window: &mut Window, cx: &mut Context<Self>) {
        if !self.admin(cx) {
            (self.console, self.shield) = (None, None);
            return;
        }
        if person.me {
            if self.shield.is_none() {
                let on = Messages::global(cx).is_some_and(|m| b(&m.read(cx).raw()["me"], "adminShield"));
                self.shield = Some(cx.new(|_| OwnShield::new(on)));
            }
            return;
        }
        match (&self.console, self.admin_view.take()) {
            (Some(console), Some(view)) => console.update(cx, |con, cx| con.set_profile(Some(view), cx)),
            (None, view) => {
                let view = view.or_else(|| self.data.clone());
                let console = cx.new(|cx| Console::new(&self.id, &person.name, person.tag, view, window, cx));
                let mode = Mode::global(cx);
                cx.observe(&mode, |_, _, cx| cx.notify()).detach();
                cx.subscribe(&console, |this, _, _: &orbiterm_ui_community::moderation::Changed, cx| this.load(cx)).detach();
                self.console = Some(console);
            }
            _ => {}
        }
    }

    pub(super) fn zoomed(&self, person: &Person, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.zoom {
            return None;
        }
        let (drawn, url) = self.picture_now(person, cx);
        let shown = drawn.or_else(|| orbiterm_ui::pictures::picture(&bigger(&url?), 480, cx))?;
        let veil = div()
            .id("pic-zoom")
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .p(u(40.0))
            .bg(hand::scrim(black().opacity(0.8)))
            .cursor(CursorStyle::PointingHand)
            .role(Role::Dialog)
            .aria_label(t("profile.picture"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.zoom = false;
                cx.notify();
            }))
            .child(div().id("pic").size(u(480.0)).max_w_full().max_h_full().shadow(vec![BoxShadow { color: black().opacity(0.7), offset: point(px(0.0), px(24.0)), blur_radius: px(60.0), spread_radius: px(0.0), inset: false }, BoxShadow { color: person.rc.opacity(0.35), offset: point(px(0.0), px(0.0)), blur_radius: px(36.0), spread_radius: px(0.0), inset: false }]).child(img(shown).size_full().rounded(u(4.0)).object_fit(ObjectFit::Contain)))
            .with_animation("pic-in", Animation::new(std::time::Duration::from_millis(160)).with_easing(orbiterm_ui::ease::ease), |d, k| d.opacity(k));
        Some(deferred(veil).with_priority(5).into_any_element())
    }

    pub(super) fn page(&mut self, person: &Person, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let room = Room::of(self.width.get());
        let bar = self.top_bar(person, room, cx);
        let content = if self.unavailable() {
            div().flex().items_center().justify_center().min_h(u(256.0)).p(u(32.0)).text_color(c("txt2")).text_size(u(15.0)).text_center().child(t("profile.unavailable"))
        } else {
            let notice = if person.me { privacy::notice(room == Room::Small, cx) } else { None };
            let hero = self.hero(person, room, window, cx);
            let main = self.main(person, room, window, cx);
            let columns = if room == Room::Wide {
                div().flex().gap(u(20.0)).child(Sticky { width: u(320.0).into(), child: hero.into_any_element() }).child(main)
            } else {
                // In one column the console stands over the card too, never below the fold of the switch that opened it.
                div().flex().flex_col().gap(u(20.0)).children(self.open_console(cx)).child(hero).child(main)
            };
            div().flex().flex_col().children(notice).child(columns)
        };
        let body = div().id("pv-scroll").flex_1().min_w_0().h_full().overflow_y_scroll().track_scroll(&self.scroll).child(
            div().flex().justify_center().px(u(32.0)).pt(u(12.0)).pb(u(32.0)).child(div().relative().w_full().max_w(u(1374.0)).child(common::measure(&self.width)).child(bar).child(content)),
        );
        let editor = self.edit.as_ref().map(|(e, _)| div().flex_none().h_full().child(e.clone()));
        // The page in its frame (tag at the left, whose page at the right) and the edit panel beside it in its own, 8 apart.
        // The moderation mode's second sign stands beside the frame's own tag.
        let watched = !person.me && !self.unavailable() && self.admin(cx) && Mode::global(cx).read(cx).on;
        let tags = div().flex().h_full().gap(orbiterm_ui::scope::cpx(8.0)).child(orbiterm_ui::shape::tag(t("cloud.view.profile"), Some(1))).when(watched, |d| d.child(moderation_tag()));
        let panel = if hand::own() {
            orbiterm_ui::panel_of(hand::Header::new(t("cloud.view.profile")).meta(orbiterm_ui::one_line(self.meta(person))).tools(watched.then(|| moderation_tag().into_any_element()).into_iter().collect()))
        } else {
            orbiterm_ui::panel_with(tags, self.meta(person), Vec::new())
        };
        let framed = panel.flex_1().min_w_0().h_full().font_family(mono()).child(body.font_family(sans()));
        div()
            .relative()
            .flex()
            .gap(u(8.0))
            .size_full()
            .when(!hand::own(), |d| d.bg(c("bg")))
            .text_color(c("txt"))
            .font_family(sans())
            .text_size(u(13.0))
            .line_height(u(18.0))
            .child(framed)
            .children(editor)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
            .children(self.nick.as_ref().map(|(n, _)| n.clone()))
            .children(self.zoomed(person, cx))
            .into_any_element()
    }
}
