//! The top of the window: the tabs and the switcher.
use super::lines::shimmer;
use super::*;
use orbiterm_ui::gradient::{Far, spot};
use orbiterm_ui::menu::ButtonPlace;

impl ChatPage {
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
        let (who, unread, nudged, waiting) = {
            let s = self.store.read(cx);
            (s.who(id, cx), !front && s.friend(id).is_some_and(|f| f.unread_all() > 0), !front && s.nudged.contains(id), s.waits_for(id))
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
        let picture = div().id("pic").relative().flex_none().size(u(28.0)).mr(u(9.0)).when_some(ring, |d, k| d.rounded(u(4.0)).shadow(vec![parts::ring_shadow(k, rem)]))// (Dark behind it on Marcus7z's filled tab.)
            .when(front && hand::blocks(), |d| d.bg(c("ink")))
            .child(pic(&who, 28.0, cx));
        let name = div().id("name").min_w_0().child(one_line(who.short.clone())).text_size(u(12.0)).line_height(u(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(presence_color(&who.presence).opacity(if front { 1.0 } else { 0.85 }));
        // (The two themes say with the tab's own colour what is open and what has news, not with their state's.)
        let news = unread || nudged;
        let inked = if front { if hand::blocks() { c("ink") } else { hand::on() } } else if news { c("warn") } else { c("txt") };
        let name = if hand::own() { name.font_weight(FontWeight::BOLD).text_color(inked) } else { name };
        let page = |d: Stateful<Div>, cx: &mut Context<Self>| {
            let id = id.to_owned();
            d.when(front && !who.gone, |d| {
                d.cursor(pointer()).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.profile(&id, cx);
                }))
            })
        };
        let (picture, name) = (page(picture, cx), page(name, cx).when(front && !hand::own(), |d| d.hover(|s| s.underline())));
        let line = div()
            .flex()
            .items_center()
            .text_size(u(10.0))
            .line_height(u(13.0))
            .text_color(if news { c("accent-soft") } else { c("dim") })
            .when(hand::own(), |d| d.text_color(if front && hand::blocks() { c("ink") } else if news { c("warn") } else { c("txt3") }))
            .when(who.admin, |d| d.child(admin_mark(Mark::Tab)))
            .child(one_line(sub.clone()));
        let words = div().flex().flex_col().flex_1().min_w_0();
        // The shapes of a friend whose name isn't here yet (`.fc-wait`).
        let own = hand::own();
        let shape = |w: f32, h: f32| shimmer(cx).w(u(w)).h(u(h));
        let inside = if waiting && own {
            [log::dashed_face(28.0).mr(u(9.0)).into_any_element(), words.gap(u(12.0)).child(log::dashed_word(u(96.0))).child(log::dashed_word(u(60.0))).into_any_element()]
        } else if waiting { [div().flex_none().mr(u(9.0)).child(shape(28.0, 28.0)).into_any_element(), words.gap(u(4.0)).child(shape(96.0, 11.0)).child(shape(60.0, 8.0)).into_any_element()] } else { [picture.into_any_element(), words.child(name).child(line).into_any_element()] };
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
            .map(|d| match front {
                true if own => d.border_1().border_color(transparent_black()).pl(u(9.0)).pr(u(5.0)).as_chosen(),
                false if own => d.hover(|s| s.bg(hand::touch(0.0))),
                true => d.bg(ca("glass-top", 0.95)),
                false => d.hover(|s| s.bg(ca("glass-top", 0.45))),
            })
            .aria_label(format!("{}, {sub}", who.short))
            // News in a tab at the back: the accent glows from its corner.
            .when(unread && own, |d| d.child(div().absolute().top(u(3.0)).right(u(8.0)).text_size(u(12.0)).line_height(u(12.0)).font_weight(FontWeight::BOLD).text_color(c("warn")).group_hover(group.clone(), |s| s.invisible()).child("*")))
            .when(unread && !own, |d| {
                let light = spot(ca("accent", 0.42), (1.0, 1.0), Far::Parts(100.0 / TAB, 43.0 / 36.0), 0.75);
                let dot = div().absolute().right(u(4.0)).bottom(u(4.0)).size(u(4.0)).rounded_full().bg(c("accent"));
                // The colour under the pointer takes its place.
                d.child(div().absolute().inset_0().group_hover(group.clone(), |s| s.invisible()).child(light).child(dot))
            })
            .children(inside)
            .child(
                cross(front, group)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_tab(&close, cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.show_tab(&show, window, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, _, cx| this.close_tab(&middle, cx)));
        self.about(base, id, true, false, cx)
    }

    /// ▾: the tabs that don't fit, in a menu.
    fn more(&self, hidden: Vec<String>, cx: &mut Context<Self>) -> Stateful<Div> {
        let news = hidden.iter().any(|id| self.store.read(cx).friend(id).is_some_and(|f| f.unread_all() > 0));
        let place = ButtonPlace::default();
        let arrow = "\u{25be}";
        div()
            .id("more")
            .relative()
            .child(place.mark())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(u(MORE))
            .h(u(36.0))
            .rounded_t(u(3.0))
            .cursor(pointer())
            .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.bg(ca("glass-top", 0.45)).text_color(c("hi")) })
            .aria_label(t("messages.chat.moreTitle"))
            .tooltip(ui::tip(t("messages.chat.moreTitle")))
            .font_family(sans())
            .text_size(u(14.0))
            .line_height(u(14.0))
            .text_color(c(if hand::own() { if news { "warn" } else { "txt2" } } else if news { "accent" } else { "dim" }))
            .map(|d| if news { d.child(ui::glow::glow(arrow, 8.0, ca("accent", 0.9))) } else { d.child(arrow) })
            .on_click(cx.listener(move |this, _, window, cx| {
                let items = hidden
                    .iter()
                    .map(|id| {
                        let (page, id) = (cx.entity(), id.clone());
                        let s = this.store.read(cx);
                        let (n, who) = (s.friend(&id).map_or(0, Friend::unread_all), s.who(&id, cx));
                        Item::new(who.short, move |window, cx| page.update(cx, |p, cx| p.show_tab(&id, window, cx))).person(who.presence, n)
                    })
                    .collect();
                let menu = Menu::open(items, place.below(u(2.0).to_pixels(window.rem_size())), window, cx);
                this.show_menu(menu, cx);
            }))
    }

    pub(super) fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (tabs, front) = {
            let s = self.store.read(cx);
            (s.tabs.clone(), s.front.clone())
        };
        // As many as fit, the open one always among them; the rest behind ▾.
        let room = self.area.get().size.width.as_f32() - 6.0 - 28.0 - 28.0;
        let mut shown = tabs.clone();
        if tabs.len() as f32 * TAB > room {
            shown.truncate((((room - MORE) / TAB) as usize).max(1));
            if let Some(f) = front.as_ref().filter(|f| !shown.contains(f)) {
                shown.pop();
                shown.push(f.clone());
            }
        }
        let hidden: Vec<String> = tabs.into_iter().filter(|t| !shown.contains(t)).collect();
        let more = (!hidden.is_empty()).then(|| self.more(hidden, cx));
        let own = hand::own();
        let tabs: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(i, id)| {
                // A thin line between two that aren't open.
                let edge = i > 0 && front.as_ref() != Some(id) && front.as_ref() != shown.get(i - 1);
                div().relative().flex_none().child(self.tab(id, front.as_ref() == Some(id), window.rem_size(), cx)).when(edge, |d| d.child(div().absolute().left_0().top(u(8.0)).bottom(u(8.0)).w(px(1.0)).bg(if own { orbiterm_ui::line() } else { ca("dim2", 0.9) }))).into_any_element()
            })
            .collect();
        let bar = div()
            .relative()
            .flex()
            .flex_none()
            .items_end()
            .h(u(40.0))
            .pt(u(4.0))
            .pl(u(6.0))
            .map(|d| if own { d.border_b_1().border_color(orbiterm_ui::line()) } else { d.rounded_t(px(10.0)).bg(ca("deep", 0.55)) })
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
                    .hover(|s| if hand::own() { s.text_color(c("red")) } else { s.bg(ca("red", 0.3)).text_color(c("hi")) })
                    .aria_label(t("messages.chat.closeWindow"))
                    .tooltip(ui::tip(t("messages.chat.closeAllTitle")))
                    .font_family(sans())
                    .text_size(u(18.0))
                    .line_height(u(18.0))
                    .text_color(c(hand::either("dim", "txt2")))
                    .child("\u{d7}")
                    .on_click(cx.listener(|this, _, _, cx| this.store.update(cx, |m, cx| m.close_all(cx)))),
            );
        // The open tab goes on in a strip under them all.
        let strip = (!own).then(|| div().h(u(4.0)).bg(ca("glass-top", 0.95)));
        div().flex().flex_col().flex_none().child(bar).children(strip).children(self.switcher(cx))
    }

    /// Other friends' unread messages, one click away.
    pub(super) fn switcher(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let s = self.store.read(cx);
        let others: Vec<(String, String, String, i64)> = s.list.iter().filter(|f| f.unread_all() > 0 && !s.tabs.contains(&f.id)).map(|f| (f.id.clone(), f.short(), f.presence.clone(), f.unread_all())).collect();
        if others.is_empty() {
            return None;
        }
        Some(
            div().id("switch").flex().flex_none().items_center().gap(u(6.0)).pt(u(6.0)).pb(u(2.0)).pl(u(14.0)).pr(u(10.0)).overflow_x_scroll().scroll_bar(orbiterm_ui::scroll::NONE).text_size(u(11.0)).line_height(u(18.0)).when(hand::own(), |d| d.gap(u(4.0)).pt(u(4.0))).child(div().flex_none().text_color(c(hand::either("dim", "txt3"))).child(t("messages.switch.label"))).children(others.into_iter().map(|(id, name, presence, n)| {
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
                    .border_color(orbiterm_ui::hand::rim(0.3))
                    .bg(ca("deep", 0.35))
                    .when(hand::own(), |d| d.h(u(24.0)).text_color(c("txt")).as_key())
                    .cursor(pointer())
                    .hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(c("accent")).text_color(c("hi")) })
                    .aria_label(name.clone())
                    .child(dot(&presence, 9.0, c("panel")))
                    .child(name)
                    .child(person::unread(n, 11.0))
                    .on_click(cx.listener(move |this, _, window, cx| this.show_tab(&id, window, cx)))
            })),
        )
    }
}

/// The × of a tab; of one at the back only under the pointer.
fn cross(front: bool, group: SharedString) -> Stateful<Div> {
    div()
        .id("x")
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(24.0))
        .ml(u(2.0))
        .rounded(u(3.0))
        .text_size(u(15.0))
        .line_height(relative(1.0))
        .text_color(if !hand::own() { c("dim") } else if front && hand::blocks() { c("ink") } else { c("txt2") })
        .cursor(pointer())
        .hover(move |s| match hand::own() {
            true if front && hand::blocks() => s.text_color(c("ink")),
            true => s.text_color(hand::on()),
            false => s.bg(ca("accent", 0.18)).text_color(c("hi")),
        })
        .when(!front, |d| d.invisible().group_hover(group, |s| s.visible()))
        .aria_label(t("messages.tab.close"))
        .tooltip(ui::tip(t("messages.tab.closeTitle")))
        .child("\u{d7}")
}
