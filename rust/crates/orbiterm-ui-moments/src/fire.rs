//! The fire buttons, wherever they stand: on a friend's row, on the card and under the line of a rocket (Fire back), and your own
//! shield's clock. While one of them counts, the moments' one-second clock runs (attack.js `button`, `cardButton`, `cardShield`).

use crate::attack::{Button, mmss, price};
use crate::model::Moments;
use crate::{sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::glyphs;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::menu::Item;
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, mono, tip};

const SHIELD: &str = r#"<svg viewBox="0 0 16 16" xmlns="http://www.w3.org/2000/svg"><path d="M8 1.5 13.5 3.5v4c0 3.2-2.3 5.6-5.5 7-3.2-1.4-5.5-3.8-5.5-7v-4z" fill="currentColor" fill-opacity=".16" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/></svg>"#;
const ROCKET: &str = "\u{1F680}";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// The square 🚀 on a friend's row.
    Row,
    /// Fire back with its words and price.
    Back,
    /// Fire back on a row of the card: only the rocket.
    Mini,
}

#[derive(IntoElement)]
struct Fire {
    id: SharedString,
    look: Look,
    /// Their name from the rocket itself, for who isn't a friend any more.
    called: String,
}

/// Lives as long as the element that shows a countdown: the one-second clock runs for it, and what it stands in is drawn again.
struct Counting {
    _watch: [Subscription; 2],
}

fn counting(key: impl Into<ElementId>, window: &mut Window, cx: &mut App) -> Option<Entity<Moments>> {
    let moments = Moments::global(cx)?;
    window.use_keyed_state(key, cx, |_, cx| {
        moments.update(cx, |m, cx| m.watch(true, cx));
        let again = cx.observe(&moments, |_, _, cx| cx.notify());
        let m = moments.clone();
        let gone = cx.on_release(move |_, cx| m.update(cx, |m, cx| m.watch(false, cx)));
        Counting { _watch: [again, gone] }
    });
    Some(moments)
}

/// What the button says while it counts: locking on (a press takes it back), or the time to the hit.
fn busy(state: Button) -> Option<String> {
    match state {
        Button::Locking => Some(format!("{} \u{b7} {}", t("attack.locking"), t("common.cancel"))),
        Button::Flight(left) => Some(format!("{} \u{b7} {}", t("attack.inFlight"), mmss(left))),
        _ => None,
    }
}

impl RenderOnce for Fire {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let Some(moments) = counting(SharedString::from(format!("counting-{id}")), window, cx) else { return div().into_any_element() };
        let row = self.look == Look::Row;
        let state = moments.read(cx).button(&id);
        let words = Words::of(moments.read(cx), &id, &self.called, state, row);
        let press = moments.clone();
        let base = div()
            .id(SharedString::from(format!("fire-{id}")))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .whitespace_nowrap()
            .rounded(u(4.0))
            .border_1()
            .cursor(match words.dim {
                true if row => CursorStyle::OperationNotAllowed,
                true => CursorStyle::Arrow,
                false => pointer(),
            })
            .aria_label(words.aria.clone())
            .tooltip(tip(words.tips.clone()))
            .on_click({
                let id = id.clone();
                move |_, _, cx| {
                    cx.stop_propagation();
                    press.update(cx, |m, cx| if row { m.press(&id, cx) } else { m.fire_back(&id, cx) })
                }
            });
        if row { on_row(base, words, moments, id).into_any_element() } else { on_card(base, words, self.look == Look::Mini).into_any_element() }
    }
}

/// What a fire button says.
struct Words {
    /// While it locks on or flies: that, with its clock.
    busy: Option<String>,
    tips: String,
    aria: String,
    /// The price, or why it can't fire.
    small: Option<String>,
    dim: bool,
    /// Who fired isn't your friend any more.
    stranger: bool,
}

impl Words {
    fn of(m: &Moments, id: &str, called: &str, state: Button, row: bool) -> Words {
        let friend = m.world.friend(id);
        let name = friend.map(|f| f.short()).unwrap_or(called.to_owned());
        let block = m.block_of(id);
        let price = price(&m.world.orb);
        let text = busy(state);

        let mut tips = match (&text, &block) {
            (Some(_), _) if state == Button::Locking && row => t("common.cancel"),
            (Some(text), _) => text.clone(),
            (_, Some(b)) => b.tip.clone(),
            _ => fire_tip(m, &name, &price),
        };
        let mut aria = match state {
            Button::Locking => tp("attack.locking.aria", &[("name", &name)]),
            Button::Flight(_) => format!("{}, {name}", t("attack.inFlight")),
            _ if row => tp("attack.fire.aria", &[("name", &name)]),
            _ if price.is_empty() => tp("attack.fireBack.aria", &[("name", &name)]),
            _ => tp("attack.fireBack.ariaPrice", &[("name", &name), ("price", &price)]),
        };
        if let (None, Some(b)) = (&text, &block) {
            aria = format!("{aria}: {}", b.label);
        }
        let mut small = match (&text, &block) {
            (Some(_), _) => None,
            (_, Some(b)) => Some(b.label.clone()),
            _ => (!price.is_empty()).then(|| tp("attack.price", &[("price", &price)])),
        };
        // Who fired at you isn't your friend any more.
        let stranger = friend.is_none();
        if stranger {
            tips = tp("messages.fired.notFriend", &[("name", &name)]);
            small = None;
        }
        let dim = state == Button::Dim || stranger;
        Words { busy: text, tips, aria, small, dim, stranger }
    }
}

/// The square on a friend's row.
fn on_row(base: Stateful<Div>, words: Words, moments: Entity<Moments>, id: SharedString) -> Stateful<Div> {
    let Words { busy: text, dim, .. } = words;
    base.h(u(28.0))
        .map(|d| if text.is_some() { d.px(u(10.0)).text_size(u(12.0)) } else { d.w(u(35.0)).text_size(u(13.0)) })
        .border_color(hand::rim(0.35))
        .bg(black().opacity(0.4))
        .text_color(c("hi"))
        .when(hand::own(), |d| d.border_color(transparent_black()).text_color(c("warn")).as_key())
        .when(dim, |d| d.opacity(0.45))
        .hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(c("accent")).shadow(vec![orbiterm_ui::notice::light(ca("accent", 0.35), 10.0)]) })
        .gap(u(6.0))
        .child(rocket())
        .children(text)
        .child(
            canvas(
                move |b, window, cx| {
                    if window.content_mask().bounds.intersects(&b) {
                        moments.update(cx, |m, _| m.in_sight(&id));
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
}

/// The rocket, as large as the words beside it.
pub(crate) fn rocket() -> Div {
    glyphs::sign("rocket", ROCKET, 16.0)
}

/// Fire back, with its words and price or only the rocket.
fn on_card(base: Stateful<Div>, words: Words, mini: bool) -> Stateful<Div> {
    let Words { busy: text, small, dim, stranger, .. } = words;
    let (hot, amber) = (crate::hex(0xff6a1a), if hand::own() { c("amber") } else { crate::hex(0xffb020) });
    base.h(u(28.0))
        .map(|d| if mini { d.w(u(28.0)) } else { d.px(u(12.0)) })
        .gap(u(6.0))
        .font_family(sans())
        .font_weight(FontWeight::BOLD)
        .text_size(u(12.0))
        .map(|d| {
            if hand::own() {
                let d = d.border_color(transparent_black()).font_family(mono()).text_color(c(if dim { "txt3" } else { "warn" })).as_key();
                return d.when(!dim, |d| d.hover(|s| s.as_key_over()));
            }
            if dim {
                d.border_color(crate::hex(0xffb057).opacity(0.35)).text_color(c("txt3")).when(mini, |d| d.opacity(0.6))
            } else {
                d.border_color(hot)
                    .bg(linear_gradient(180.0, linear_color_stop(crate::hex(0xff8c28).opacity(0.3), 0.0), linear_color_stop(crate::hex(0xff5a14).opacity(0.14), 1.0)))
                    .text_color(crate::hex(0xfff1de))
                    .hover(|s| s.border_color(amber).shadow(vec![orbiterm_ui::notice::light(hot.opacity(0.55), 12.0)]))
            }
        })
        .map(|d| {
            if mini {
                return d.child(rocket());
            }
            let said = match text {
                Some(text) => text,
                None if stranger => orbiterm_ui::tagged::plain(&t("messages.fired.fireBack"), &[]).trim().to_owned(),
                None => t("attack.fireBack"),
            };
            d.child(rocket()).child(said).children(small.map(|s| div().text_size(u(11.0)).font_weight(FontWeight::SEMIBOLD).text_color(if dim { c("txt3") } else { amber }).child(format!("\u{b7} {s}"))))
        })
}

/// "Fire a little spaceship at kerem · 0.5 ORB · once every 2 minutes".
fn fire_tip(m: &Moments, name: &str, price: &str) -> String {
    let mut said = tp("attack.fire.tip", &[("name", name)]);
    if !price.is_empty() {
        said += &format!(" \u{b7} {}", tp("attack.price", &[("price", price)]));
    }
    match m.world.orb.cooldown_min.unwrap_or(2) {
        n if n <= 0 => {}
        1 => said += &format!(" \u{b7} {}", t("attack.fire.everyMinute")),
        n => said += &format!(" \u{b7} {}", tp("attack.fire.everyMinutes", &[("n", &n.to_string())])),
    }
    said
}

/// Your own shield's clock; nothing without one.
#[derive(IntoElement)]
struct Shield;

impl RenderOnce for Shield {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Some(moments) = counting("counting-shield", window, cx) else { return div().into_any_element() };
        let m = moments.read(cx);
        let left = m.shield_left();
        if left <= 0 {
            return div().into_any_element();
        }
        let min = m.world.orb.shield_min.filter(|n| *n > 0).unwrap_or(30);
        let color = c(hand::either("accent-pale", "green"));
        div()
            .id("shield")
            .flex()
            .flex_none()
            .items_center()
            .gap(u(5.0))
            .whitespace_nowrap()
            .font_family(mono())
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(u(12.0))
            .text_color(color)
            .tooltip(tip(tp("attack.shield.tip", &[("min", &min.to_string())])))
            .child(orbiterm_ui::icon(SHIELD, hand::either(13.0, 16.0) / orbiterm_ui::TEXT, color))
            .child(tp("attack.shielded", &[("time", &mmss(left))]))
            .into_any_element()
    }
}

/// The 🚀 on a friend's row in all its states; a press is `press`.
pub fn button(id: &str, _: &mut App) -> AnyElement {
    Fire { id: id.to_owned().into(), look: Look::Row, called: String::new() }.into_any_element()
}

/// Fire back at whoever fired at you, on a card.
pub(crate) fn fire_back(id: &str, called: &str, mini: bool) -> AnyElement {
    Fire { id: id.to_owned().into(), look: if mini { Look::Mini } else { Look::Back }, called: called.to_owned() }.into_any_element()
}

/// The clock of your own shield, None when you have none now.
pub fn shield_chip(cx: &mut App) -> Option<AnyElement> {
    let m = Moments::global(cx)?;
    (m.read(cx).shield_left() > 0).then(|| Shield.into_any_element())
}

/// Under the newest rocket of a chat, while your shield holds: how long it does, and Fire back.
pub fn fire_back_row(id: &str, cx: &mut App) -> Option<AnyElement> {
    let m = Moments::global(cx)?;
    let m = m.read(cx);
    (m.shield_left() > 0 && m.world.friend(id).is_some())
        .then(|| div().flex().flex_wrap().items_center().gap_x(u(14.0)).gap_y(u(8.0)).child(Shield).child(fire_back(id, "", false)).into_any_element())
}

/// The line in a friend's menu; one that can't be fired at still says why when it is chosen.
pub fn item(id: &str, cx: &mut App) -> Option<Item> {
    let m = Moments::global(cx)?;
    let m = m.read(cx);
    let name = m.world.friend(id)?.short();
    let price = price(&m.world.orb);
    let state = m.button(id);
    let label = match (busy(state), m.block_of(id)) {
        (Some(text), _) => format!("{ROCKET} {text}"),
        (_, Some(b)) => format!("{} \u{b7} {}", tp("attack.menuFire", &[("name", &name)]), b.label),
        _ if price.is_empty() => tp("attack.menuFire", &[("name", &name)]),
        _ => format!("{} \u{b7} {}", tp("attack.menuFire", &[("name", &name)]), tp("attack.price", &[("price", &price)])),
    };
    if state == Button::Dim {
        return Some(Item::off(label.into()));
    }
    let id = id.to_owned();
    Some(Item::new(label, move |_, cx| crate::attack::press(&id, cx)))
}
