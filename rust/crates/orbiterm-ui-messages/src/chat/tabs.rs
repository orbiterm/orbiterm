//! The top of the window: the tabs, the switcher, and the card of a person under the pointer.
use super::*;

/// The card of the person under the mouse, beside what it is about.
pub(super) struct Card {
    pub(super) who: String,
    pub(super) by: Bounds<Pixels>,
    pub(super) under: bool,
}

impl ChatPage {
    pub(super) fn hovered(&mut self, who: &str, by: Bounds<Pixels>, under: bool, inside: bool, cx: &mut Context<Self>) {
        if !inside {
            return self.hide_card(cx);
        }
        let who = who.to_owned();
        self.wait_card = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let _ = this.update(cx, |p, cx| {
                if p.menu.is_none() && !p.store.read(cx).who(&who, cx).gone {
                    p.card = Some(Card { who, by, under });
                    cx.notify();
                }
            });
        }));
    }

    pub(super) fn hide_card(&mut self, cx: &mut Context<Self>) {
        self.wait_card = None;
        if self.card.take().is_some() {
            cx.notify();
        }
    }

    /// Ties an element to somebody: their card on hover, their page on a click, their menu on a right click.
    pub(super) fn about(&self, el: Stateful<Div>, who: &str, under: bool, click: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let by = Rc::new(Cell::new(Bounds::default()));
        let (seen, id, menu_id, page_id) = (by.clone(), who.to_owned(), who.to_owned(), who.to_owned());
        el.child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().inset_0())
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| this.hovered(&id, by.get(), under, *inside, cx)))
            .when(click, |d| {
                d.cursor(pointer()).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.profile(&page_id, cx);
                }))
            })
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let menu = parts::person_menu(&this.store, &menu_id, Place::Chat, ev.position, window, cx);
                this.show_menu(menu, cx);
            }))
    }

    pub(super) fn profile(&mut self, who: &str, cx: &mut Context<Self>) {
        self.hide_card(cx);
        if !self.store.read(cx).who(who, cx).gone {
            let who = who.to_owned();
            self.store.update(cx, |_, cx| cx.emit(MessagesEvent::Profile(who)));
        }
    }

    pub(super) fn tab(&self, id: &str, front: bool, rem: Pixels, cx: &mut Context<Self>) -> Stateful<Div> {
        let (who, unread, nudged) = {
            let s = self.store.read(cx);
            (s.who(id, cx), !front && s.friend(id).is_some_and(|f| f.unread_all() > 0), !front && s.nudged.contains(id))
        };
        let state = person::presence_label(&who.presence, who.afk);
        let sub = match &who.xp {
            _ if who.gone => t("messages.tab.gone"),
            _ if nudged => t("messages.tab.nudged"),
            Some(x) if !who.admin => format!("{state}{}", tp("messages.tab.lv", &[("level", &x.level.to_string())])),
            _ => state,
        };
        let still = native::reduce_motion();
        let shake = self.jolts.get(id).filter(|_| !still).and_then(|at| jolt_css(at.elapsed())).unwrap_or_default();
        // Reduce Motion: the picture takes a soft ring and square corners (4 px) instead of the shake.
        let ring = self.jolts.get(id).filter(|_| still).and_then(|at| parts::ring(at.elapsed()));
        let group = SharedString::from(format!("tab-{id}"));
        let (show, close, middle) = (id.to_owned(), id.to_owned(), id.to_owned());
        let picture = div().id("pic").relative().flex_none().size(u(28.0)).mr(u(9.0)).when_some(ring, |d, k| d.rounded(u(4.0)).shadow(vec![parts::ring_shadow(k, rem)])).child(pic(&who, 28.0, cx));
        let name = div().id("name").min_w_0().child(one_line(who.short.clone())).text_size(u(12.0)).line_height(u(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(presence_color(&who.presence).opacity(if front { 1.0 } else { 0.85 }));
        let page = |d: Stateful<Div>, cx: &mut Context<Self>| {
            let id = id.to_owned();
            d.when(front && !who.gone, |d| {
                d.cursor(pointer()).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.profile(&id, cx);
                }))
            })
        };
        let (picture, name) = (page(picture, cx), page(name, cx).when(front, |d| d.hover(|s| s.underline())));
        let base = div()
            .id(group.clone())
            .group(group.clone())
            .relative()
            .left(u(shake.0 * 0.4))
            .top(u(shake.1 * 0.4))
            .flex()
            .flex_none()
            .items_center()
            .w(u(TAB))
            .h(u(36.0))
            .pl(u(10.0))
            .pr(u(6.0))
            .rounded_t(u(3.0))
            .overflow_hidden()
            .map(|d| if front { d.bg(ca("glass-top", 0.95)) } else { d.hover(|s| s.bg(ca("glass-top", 0.45))) })
            .aria_label(format!("{}, {sub}", who.short))
            // News in a tab at the back: the accent glows from its corner.
            .when(unread, |d| {
                d.child(div().absolute().right_0().bottom_0().w(u(110.0)).h_full().bg(linear_gradient(115.0, linear_color_stop(ca("accent", 0.0), 0.35), linear_color_stop(ca("accent", 0.42), 1.0))))
                    .child(div().absolute().right(u(4.0)).bottom(u(4.0)).size(u(4.0)).rounded_full().bg(c("accent")))
            })
            .child(picture)
            .child(
                div().flex().flex_col().flex_1().min_w_0().child(name).child(
                    div()
                        .flex()
                        .items_center()
                        .text_size(u(10.0))
                        .line_height(u(13.0))
                        .text_color(if unread || nudged { c("accent-soft") } else { c("dim") })
                        .when(who.admin, |d| d.child(admin_mark(Mark::Tab).ml_0().mr(u(5.0))))
                        .child(one_line(sub)),
                ),
            )
            .child(
                div()
                    .id("x")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(u(24.0))
                    .ml(u(2.0))
                    .rounded(u(3.0))
                    .text_color(c("dim"))
                    .cursor(pointer())
                    .hover(|s| s.bg(ca("accent", 0.18)).text_color(c("hi")))
                    .when(!front, |d| d.invisible().group_hover(group, |s| s.visible()))
                    .aria_label(t("messages.tab.close"))
                    .tooltip(ui::tip(t("messages.tab.closeTitle")))
                    .child(ui::icon(icons::CLOSE, 1.0, c("dim")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_tab(&close, cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.show_tab(&show, window, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, _, cx| this.close_tab(&middle, cx)));
        self.about(base, id, true, false, cx)
    }

    pub(super) fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (tabs, front) = {
            let s = self.store.read(cx);
            (s.tabs.clone(), s.front.clone())
        };
        // As many as fit, the open one always among them; the rest behind ▾.
        let room = self.width.get() / rem(cx) * ui::TEXT - 6.0 - 38.0 - 28.0;
        let mut shown = tabs.clone();
        if tabs.len() as f32 * TAB > room {
            shown.truncate((((room - MORE) / TAB) as usize).max(1));
            if let Some(f) = front.as_ref().filter(|f| !shown.contains(f)) {
                shown.pop();
                shown.push(f.clone());
            }
        }
        let hidden: Vec<String> = tabs.into_iter().filter(|t| !shown.contains(t)).collect();
        let news = hidden.iter().any(|id| self.store.read(cx).friend(id).is_some_and(|f| f.unread_all() > 0));
        let more = (!hidden.is_empty()).then(|| {
            div()
                .id("more")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(u(MORE))
                .h(u(36.0))
                .rounded_t(u(3.0))
                .cursor(pointer())
                .hover(|s| s.bg(ca("glass-top", 0.45)).text_color(c("hi")))
                .aria_label(t("messages.chat.moreTitle"))
                .tooltip(ui::tip(t("messages.chat.moreTitle")))
                .font_family(sans())
                .text_size(u(14.0))
                .line_height(u(14.0))
                .text_color(c(if news { "accent" } else { "dim" }))
                .child("\u{25be}")
                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    let items = hidden
                        .iter()
                        .map(|id| {
                            let (page, id) = (cx.entity(), id.clone());
                            let s = this.store.read(cx);
                            let n = s.friend(&id).map_or(0, Friend::unread_all);
                            let name = s.name_of(&id);
                            Item::new(if n > 0 { format!("{name}  ·  {n}") } else { name }, move |window, cx| page.update(cx, |p, cx| p.show_tab(&id, window, cx)))
                        })
                        .collect();
                    let menu = Menu::open(items, ev.position(), window, cx);
                    this.show_menu(menu, cx);
                }))
        });
        let tabs: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(i, id)| {
                // A thin line between two that aren't open.
                let edge = i > 0 && front.as_ref() != Some(id) && front.as_ref() != shown.get(i - 1);
                div().relative().flex_none().child(self.tab(id, front.as_ref() == Some(id), window.rem_size(), cx)).when(edge, |d| d.child(div().absolute().left_0().top(u(8.0)).bottom(u(8.0)).w(px(1.0)).bg(ca("dim2", 0.9)))).into_any_element()
            })
            .collect();
        let width = self.width.clone();
        let page = cx.weak_entity();
        let bar = div()
            .relative()
            .flex()
            .flex_none()
            .items_end()
            .h(u(40.0))
            .pt(u(4.0))
            .pl(u(6.0))
            .bg(ca("deep", 0.55))
            .child(
                canvas(
                    move |b, _, cx| {
                        if width.replace(b.size.width) != b.size.width {
                            cx.defer(move |cx| _ = page.update(cx, |_, cx| cx.notify()));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(div().flex().flex_none().items_end().children(tabs))
            .children(more)
            // The window's top: it is dragged by it.
            .child(div().id("top").flex_1().h_full().when(self.own, |d| d.window_control_area(WindowControlArea::Drag).on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())))
            .child(
                div()
                    .id("close-all")
                    .flex()
                    .flex_none()
                    .self_center()
                    .items_center()
                    .justify_center()
                    .size(u(28.0))
                    .ml(u(4.0))
                    .mr(u(6.0))
                    .rounded(u(4.0))
                    .cursor(pointer())
                    .hover(|s| s.bg(ca("red", 0.3)).text_color(c("hi")))
                    .aria_label(t("messages.chat.closeWindow"))
                    .tooltip(ui::tip(t("messages.chat.closeAllTitle")))
                    .font_family(sans())
                    .text_size(u(18.0))
                    .line_height(u(18.0))
                    .text_color(c("dim"))
                    .child("\u{d7}")
                    .on_click(cx.listener(|this, _, _, cx| this.store.update(cx, |m, cx| m.close_all(cx)))),
            )
            // Windows: the window's own buttons at the top right (it can't be minimised, it is the chat's).
            .children(self.own.then(|| ui::caption::buttons(ui::caption::Controls { minimize: false, maximize: true }, window, cx)).flatten().map(|b| b.self_start().mt(px(-4.0))));
        div().flex().flex_col().flex_none().child(bar).child(div().h(u(4.0)).bg(ca("glass-top", 0.95))).children(self.switcher(cx))
    }

    /// Other friends' unread messages, one click away.
    pub(super) fn switcher(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let s = self.store.read(cx);
        let others: Vec<(String, String, String, i64)> = s.list.iter().filter(|f| f.unread_all() > 0 && !s.tabs.contains(&f.id)).map(|f| (f.id.clone(), f.short(), f.presence.clone(), f.unread_all())).collect();
        if others.is_empty() {
            return None;
        }
        let ground = c("bg");
        Some(
            div().id("switch").flex().flex_none().items_center().gap(u(6.0)).pt(u(6.0)).pb(u(2.0)).pl(u(14.0)).pr(u(10.0)).overflow_x_scroll().text_size(u(11.0)).child(div().flex_none().text_color(c("dim")).child(t("messages.switch.label"))).children(others.into_iter().map(|(id, name, presence, n)| {
                div()
                    .id(SharedString::from(format!("to-{id}")))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(5.0))
                    .h(u(22.0))
                    .px(u(8.0))
                    .rounded(u(11.0))
                    .border_1()
                    .border_color(ca("accent", 0.3))
                    .bg(ca("deep", 0.35))
                    .cursor(pointer())
                    .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
                    .aria_label(name.clone())
                    .child(dot(&presence, 7.0, ground))
                    .child(name)
                    .child(count_chip(n).h(u(15.0)))
                    .on_click(cx.listener(move |this, _, window, cx| this.show_tab(&id, window, cx)))
            })),
        )
    }

    /// The small card of somebody: their picture, name and state, their time, their badge and level.
    pub(super) fn card(&self, card: &Card, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        const W: f32 = 328.0;
        let who = self.store.read(cx).who(&card.who, cx);
        if who.gone {
            return None;
        }
        let (k, view) = (rem(cx) / ui::TEXT, window.viewport_size());
        let (w, gap, edge) = (k * W, k * 11.0, k * 8.0);
        let high = k * 276.0;
        let by = card.by;
        let clamp = |v: Pixels, room: Pixels| v.min(room - edge).max(edge);
        // Under a tab; else at the right of the picture or the name, or at its left when there is no room.
        let (left, top) = if card.under {
            (clamp(by.left(), view.width - w), by.bottom() + gap)
        } else {
            let mut left = by.right() + gap;
            if left + w > view.width - edge {
                left = by.left() - gap - w;
            }
            (if left < edge { clamp(by.left(), view.width - w) } else { left }, clamp(by.top() - k * 18.0, view.height - high))
        };
        let level = who.xp.as_ref().map_or(1, |x| x.level);
        let ring = rank_color(level);
        let state = presence_color(&who.presence);
        let acts: Option<Vec<(String, String)>> = match &who.xp {
            Some(x) if who.me => Some(vec![(t("messages.card.today"), xp::dur(x.today)), (t("messages.card.total"), xp::hours(x.total.unwrap_or(0)))]),
            None if who.me => Some(Vec::new()),
            Some(WhoXp { last24, week, total: Some(total), .. }) => {
                Some(vec![(t("messages.card.last24"), last24.map_or("—".into(), xp::dur)), (t("messages.card.week"), tp("messages.card.days", &[("n", &week.to_string())])), (t("messages.card.total"), xp::hours(*total))])
            }
            _ => None,
        };
        let tag = if who.nick || who.me { who.handle.clone() } else { data::tag4(who.tag) };
        let hooks = hooks(cx);
        let badge = who.badge.as_ref().filter(|b| b.1 > 0).and_then(|(id, tier)| {
            let art = hooks.badge.as_ref()?(id, *tier, 34.0 / ui::TEXT, cx);
            let name = hooks.badge_name.as_ref().map(|f| f(id, cx)).unwrap_or_default();
            let tier = hooks.tier_name.as_ref().map(|f| f(id, *tier, cx)).filter(|n| !n.is_empty()).unwrap_or_else(|| t("messages.card.displayed"));
            Some((art, name, tier))
        });
        let small = |s: String| div().text_size(u(12.0)).text_color(c("dim")).child(s);
        let face = pic(&who, 90.0, cx);
        let body = div()
            .w(u(W))
            .rounded(u(4.0))
            .overflow_hidden()
            .border_1()
            .border_color(ring.opacity(0.28))
            .bg(linear_gradient(155.0, linear_color_stop(c("glass-top"), 0.0), linear_color_stop(c("panel"), 0.75)))
            .shadow_lg()
            .font_family(sans())
            .child(
                div().flex().items_center().gap(u(14.0)).pt(u(16.0)).px(u(16.0)).pb(u(18.0)).child(face).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(u(3.0))
                        .min_w_0()
                        .child(one_line(who.short.clone()).text_size(u(20.0)).line_height(u(24.0)).font_weight(FontWeight::LIGHT).text_color(state))
                        .child(one_line(tag).text_size(u(12.0)).text_color(c("dim")))
                        .child(div().text_size(u(14.0)).text_color(state).child(person::presence_label(&who.presence, who.afk))),
                ),
            )
            .child(div().flex().items_center().gap(u(20.0)).min_h(u(64.0)).px(u(16.0)).py(u(10.0)).bg(ca("deep", 0.85)).map(|d| match acts {
                None => d.child(small(t("messages.card.private")).italic()),
                Some(a) => d.children(a.into_iter().map(|(k, v)| {
                    div().flex().flex_col().gap(u(3.0)).child(div().text_size(u(10.0)).text_color(c("dim")).child(k)).child(div().font_family(mono()).font_weight(FontWeight::SEMIBOLD).text_size(u(13.0)).text_color(c("hi")).child(v))
                })),
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(10.0))
                    .pt(u(12.0))
                    .px(u(16.0))
                    .pb(u(6.0))
                    .map(|d| match badge {
                        Some((art, name, tier)) => d.child(div().flex_none().size(u(34.0)).child(art)).child(div().flex().flex_col().flex_1().min_w_0().child(one_line(name).text_size(u(13.0)).font_weight(FontWeight::SEMIBOLD)).child(small(tier))),
                        None => d.child(div().flex_1()),
                    })
                    .child(div().flex_none().text_size(u(11.0)).text_color(ring).child(xp::rank(level).name()))
                    .child(div().id("card-level").tooltip(ui::tip(tp("messages.card.level", &[("level", &level.to_string())]))).flex().flex_none().items_center().justify_center().size(u(30.0)).rounded_full().border_2().border_color(ring).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(12.0)).line_height(relative(1.0)).text_color(c("hi")).child(level.to_string())),
            )
            .child(div().px(u(16.0)).pt(u(2.0)).pb(u(10.0)).text_size(u(11.0)).text_color(c("dim")).child(t(if who.me { "messages.card.hint.me" } else { "messages.card.hint.them" })));
        Some(deferred(anchored().position(point(left, top)).snap_to_window_with_margin(edge).child(body)).with_priority(3).into_any_element())
    }
}
