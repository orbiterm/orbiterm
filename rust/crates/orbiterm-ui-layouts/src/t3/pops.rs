//! What opens over the window from a button or a card: the choice of folders, a card's menu, the times to sleep until, the
//! details of the terminal in front, and the app's other screens.

use super::T3;
use crate::host::{self, Ask, Part};
use crate::look::{self, Words, ic, ink, u};
use crate::lucide;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_model::inbox::{self, Card, Kind};

#[derive(Clone, PartialEq)]
pub(crate) enum Pop {
    /// Which folders the list shows.
    Filter(Point<Pixels>),
    /// A card's menu, by the card's id.
    Card(String, Point<Pixels>),
    Snooze(String, Point<Pixels>),
    Details(Point<Pixels>),
    Places(Point<Pixels>),
    /// Go to, or (true) what a new tab can be.
    Pick(bool),
}

impl T3 {
    /// Closes what is open. The keys a field of it had go back to the tab in front.
    pub(crate) fn close_pop(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.pop.take(), Some(Pop::Pick(_))) {
            host::ask(Ask::Keys, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn toggle_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let at = point(window.viewport_size().width - u(12.0), u(40.0));
        self.pop = if matches!(self.pop, Some(Pop::Details(_))) { None } else { Some(Pop::Details(at)) };
        cx.notify();
    }

    fn filter_pop(&self, cx: &mut Context<Self>) -> Div {
        let rows = self.all_spaces(cx).into_iter().map(|(key, name)| {
            let on = self.spaces.contains(&key);
            let check = on.then(|| div().flex().flex_none().items_center().justify_center().size(u(16.0)).rounded(u(4.0)).bg(ink("accent")).child(ic(lucide::CHECK, 12.0, ink("accent_foreground"))));
            look::menu_row(SharedString::from(format!("t3-f:{key}")), None, name.clone()).h(u(32.0)).child(look::space_mark(&name, 16.0)).children(check).on_click(cx.listener(move |this, _, _, cx| {
                match this.spaces.iter().position(|s| *s == key) {
                    Some(at) => _ = this.spaces.remove(at),
                    None => this.spaces.push(key.clone()),
                }
                cx.notify();
            }))
        });
        look::menu_panel().w(u(288.0)).max_h(u(360.0)).child(div().px(u(8.0)).py(u(4.0)).words(12.0, 16.0).text_color(ink("dim")).child(t("t3.filter"))).children(rows)
    }

    fn card_pop(&self, card: &Card, at: Point<Pixels>, cx: &mut Context<Self>) -> Div {
        let id = card.id.clone();
        let act = |name: &'static str, icon: &'static str, label: String, cx: &mut Context<Self>, run: fn(&mut T3, &str, &mut Window, &mut Context<T3>)| {
            let id = id.clone();
            look::menu_row(name, Some(icon), label).on_click(cx.listener(move |this, _, window, cx| {
                this.pop = None;
                run(this, &id, window, cx);
                cx.notify();
            }))
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        if card.kind != Kind::Saved {
            let settled = self.kept.settled.contains_key(&card.id);
            rows.push(if settled { act("unsettle", lucide::UNDO, t("t3.unsettle"), cx, |this, id, _, cx| this.put(t("t3.unsettled"), cx, |k| k.unsettle(id))) } else { act("settle", lucide::CHECK, t("t3.settle"), cx, |this, id, window, cx| this.settle(id, window, cx)) }.into_any_element());
            let snoozed = id.clone();
            rows.push(
                look::menu_row("snooze", Some(lucide::CLOCK), t("t3.snooze"))
                    .child(ic(lucide::CHEVRON_RIGHT, 14.0, ink("dim")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.pop = Some(Pop::Snooze(snoozed.clone(), at));
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            let pinned = self.kept.pinned(&card.id);
            rows.push(if pinned { act("unpin", lucide::PIN_OFF, t("t3.unpin"), cx, |this, id, _, cx| this.put(t("t3.unpinned"), cx, |k| k.pin(id, false))) } else { act("pin", lucide::PIN, t("t3.pin"), cx, |this, id, _, cx| this.put(t("t3.pinned"), cx, |k| k.pin(id, true))) }.into_any_element());
            rows.push(act("unread", lucide::EYE, t("t3.unread"), cx, |this, id, _, cx| this.put(t("t3.unread.done"), cx, |k| k.mark_unread(id))).into_any_element());
            rows.push(look::menu_rule().into_any_element());
        }
        let (label, ask): (String, fn(String) -> Ask) = match card.kind {
            Kind::Agent => (t("t3.end"), Ask::EndChat),
            Kind::Shell => (t("t3.end.terminal"), Ask::EndTerminal),
            Kind::Saved => (t("t3.delete"), Ask::DeleteChat),
        };
        let ended = id.clone();
        rows.push(
            look::menu_row("end", Some(lucide::TRASH_2), label)
                .text_color(ink("error"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.pop = None;
                    host::ask(ask(ended.clone()), window, cx);
                    cx.notify();
                }))
                .into_any_element(),
        );
        look::menu_panel().w(u(220.0)).children(rows)
    }

    fn snooze_pop(&self, id: &str, cx: &mut Context<Self>) -> Div {
        let rows = inbox::presets(now_ms()).into_iter().map(|(key, until)| {
            let id = id.to_owned();
            look::menu_row(key, Some(lucide::ALARM_CLOCK), t(&format!("t3.snooze.{key}"))).on_click(cx.listener(move |this, _, window, cx| {
                this.pop = None;
                this.snooze(&id, until, window, cx);
            }))
        });
        look::menu_panel().w(u(220.0)).child(div().px(u(8.0)).py(u(4.0)).words(12.0, 16.0).text_color(ink("dim")).child(t("t3.snooze.until"))).children(rows)
    }

    /// The facts of the terminal in front, and how much each AI has left.
    fn details_pop(&self, cx: &mut Context<Self>) -> Div {
        let fact = |icon: &'static str, text: String| {
            div().flex().flex_none().items_center().h(u(32.0)).px(u(10.0)).gap(u(10.0)).rounded(u(8.0)).words(13.0, 18.0).font_weight(FontWeight::MEDIUM).child(ic(icon, 16.0, ink("muted"))).child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(text))
        };
        let card = self.viewed(cx).and_then(|id| self.cards(cx).into_iter().find(|c| c.id == id));
        let mut rows: Vec<Div> = Vec::new();
        match &card {
            Some(card) => {
                rows.push(fact(lucide::FOLDER, orbiterm_base::folders::tildify(&self.folder(&card.space, cx).to_string_lossy())));
                if !card.branch.is_empty() {
                    rows.push(fact(if card.worktree { lucide::FOLDER_GIT_2 } else { lucide::GIT_BRANCH }, card.branch.clone()));
                }
                if card.kind == Kind::Agent {
                    rows.push(fact(lucide::TERMINAL, orbiterm_model::chats_view::ai_full(&card.program).to_owned()));
                }
                if card.agents > 0 {
                    rows.push(fact(lucide::LAYERS, tp("t3.helpers", &[("count", &card.agents.to_string())])));
                }
            }
            None => rows.push(div().px(u(10.0)).py(u(8.0)).words(12.0, 16.0).text_color(ink("dim")).child(t("t3.details.none"))),
        }
        let hub = self.hub.read(cx);
        let now = now_ms();
        let left = |w: &serde_json::Value| {
            let pct = w["pct"].as_f64()?;
            let over = w["resetsAt"].as_f64().is_some_and(|at| at <= now);
            Some(format!("{}%", if over { 100 } else { (100.0 - pct).clamp(0.0, 100.0).round() as i64 }))
        };
        let limits: Vec<Div> = hub
            .state
            .iter()
            .flat_map(|s| s.limits_by_ai.iter())
            .filter_map(|ai| {
                let (five, week) = (left(&ai["fiveHour"]), left(&ai["week"]));
                if five.is_none() && week.is_none() {
                    return None;
                }
                let part = |key: &str, left: Option<String>| left.map(|left| div().flex().flex_none().gap(u(4.0)).child(div().text_color(ink("dim")).child(t(key))).child(left));
                let name = ai["tool"].as_str().map(orbiterm_model::chats_view::ai_full).unwrap_or_default().to_owned();
                Some(div().flex().flex_none().items_center().h(u(28.0)).px(u(10.0)).gap(u(10.0)).words(12.0, 16.0).child(div().flex_1().min_w_0().font_weight(FontWeight::MEDIUM).child(name)).children(part("t3.limit.five", five)).children(part("t3.limit.week", week)))
            })
            .collect();
        let head = |text: String| div().px(u(10.0)).pt(u(8.0)).pb(u(4.0)).words(12.0, 16.0).text_color(ink("dim")).child(text);
        look::menu_panel().w(u(280.0)).p(u(6.0)).rounded(u(16.0)).child(head(t("t3.details"))).children(rows).when(!limits.is_empty(), |d| d.child(look::menu_rule().mx(u(-6.0))).child(head(t("t3.limits"))).children(limits))
    }

    fn places_pop(&self, cx: &mut Context<Self>) -> Div {
        let places = host::host(cx).map(|h| h.places(cx)).unwrap_or_default();
        let rows = places.into_iter().map(|place| {
            let (key, map) = (place.key, place.part == Part::Dashboard);
            let badge = (place.badge > 0).then(|| div().flex_none().px(u(6.0)).rounded_full().bg(look::thin(ink("accent"), 0x26)).text_color(ink("accent")).words(11.0, 16.0).child(place.badge.to_string()));
            look::menu_row_with(key, Some(look::place_icon(place.icon, 16.0, ink("muted"))), place.name).children(badge).on_click(cx.listener(move |this, _, window, cx| {
                this.pop = None;
                this.map = map;
                host::ask(Ask::Place(key), window, cx);
                cx.notify();
            }))
        });
        look::menu_panel().w(u(220.0)).children(rows)
    }

    /// What is open over the window, with the ground that closes it.
    pub(crate) fn pop_layer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pop = self.pop.clone()?;
        let (panel, at) = match &pop {
            Pop::Pick(new) => return Some(self.pick_layer(*new, window, cx)),
            Pop::Filter(at) => (self.filter_pop(cx), *at),
            Pop::Card(id, at) => match self.cards(cx).into_iter().find(|c| c.id == *id) {
                Some(card) => (self.card_pop(&card, *at, cx), *at),
                None => return None,
            },
            Pop::Snooze(id, at) => (self.snooze_pop(id, cx), *at),
            Pop::Details(at) => (self.details_pop(cx), *at),
            Pop::Places(at) => (self.places_pop(cx), *at),
        };
        let corner = match pop {
            Pop::Details(_) => Anchor::TopRight,
            // From the foot it opens upwards.
            Pop::Places(_) => Anchor::BottomLeft,
            _ => Anchor::TopLeft,
        };
        let panel = panel.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation()).on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        Some(
            div()
                .id("t3-pop")
                .absolute()
                .inset_0()
                .occlude()
                .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| this.close_pop(window, cx)))
                .on_mouse_down(MouseButton::Right, cx.listener(|this, _, window, cx| this.close_pop(window, cx)))
                .child(deferred(anchored().anchor(corner).position(at).snap_to_window_with_margin(px(8.0)).child(panel)).with_priority(2))
                .into_any_element(),
        )
    }
}
