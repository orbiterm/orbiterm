//! The lock beside Share: where the note is kept, in a word when that is news and in a card when it is pointed at.

use crate::panel::{NotePanel, svg_icon};
use crate::pop::{self, Hang, popover};
use crate::{c, ca, glyph, pt, state};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::hand;
use orbiterm_ui::shape;
use serde_json::Value;
use std::time::{Duration, Instant};

/// The word beside the lock shows for this long, once.
const SAYS_FOR: Duration = Duration::from_secs(4);
/// The notes whose lock spoke, and what it said: { id: "local" | "shared" }.
const SAID: &str = "notes.trustSaid";

#[derive(Default)]
pub(crate) struct Trust {
    /// The note is another, or was shared or isn't any more: the lock may have a word to say once it is drawn.
    pub due: bool,
    says: Option<Task<()>>,
    open: Option<Open>,
    /// The pointer is on the lock itself.
    on_lock: bool,
    /// Waits to open it, or to close it.
    hover: Option<Task<()>>,
    closed: Option<Instant>,
}

/// The card is there.
struct Open {
    /// Opened with a click: it stays until something else is pressed.
    pinned: bool,
    /// Escape closes it, and so does the window when it goes behind another or gets another size.
    _ends: [Subscription; 3],
}

impl Trust {
    pub fn speaks(&self) -> bool {
        self.says.is_some()
    }

    fn pinned(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.pinned)
    }
}

/// The same text for each platform: `key`.mac or `key`.win.
pub(crate) fn mach(key: &str) -> String {
    t(&format!("{key}.{}", if cfg!(windows) { "win" } else { "mac" }))
}

impl NotePanel {
    fn trust_kind(&self) -> &'static str {
        if self.shared().is_some() { "shared" } else { "local" }
    }

    /// The lock says its word once: the first time the note is seen, and when it was shared or isn't any more.
    pub(crate) fn first_word(&mut self, cx: &mut Context<Self>) {
        self.trust = Trust::default();
        let Some(id) = self.id.clone() else { return };
        let kind = self.trust_kind();
        let mut said = prefs::get(SAID).and_then(|v| v.as_object().cloned()).unwrap_or_default();
        if said.get(&id).and_then(Value::as_str) == Some(kind) {
            return;
        }
        if said.len() >= 500
            && let Some(old) = said.keys().next().cloned()
        {
            said.remove(&old);
        }
        said.insert(id, kind.into());
        prefs::set(SAID, said);
        self.trust.says = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAYS_FOR).await;
            let _ = this.update(cx, |p, cx| {
                p.trust.says = None;
                cx.notify();
            });
        }));
    }

    /// Opens the card, or closes it (`pinned`: None).
    fn set_trust(&mut self, pinned: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        self.trust.hover = None;
        match (pinned, &mut self.trust.open) {
            (Some(pinned), Some(open)) => open.pinned = pinned,
            (Some(pinned), None) => {
                let (me, own) = (cx.weak_entity(), window.window_handle().window_id());
                let ends = [
                    cx.intercept_keystrokes(move |ev, window, cx| {
                        if ev.keystroke.key == "escape" && window.window_handle().window_id() == own {
                            let _ = me.update(cx, |p, cx| p.set_trust(None, window, cx));
                            cx.stop_propagation();
                        }
                    }),
                    cx.observe_window_activation(window, |p, window, cx| {
                        if !window.is_window_active() {
                            p.set_trust(None, window, cx);
                        }
                    }),
                    cx.observe_window_bounds(window, |p, window, cx| p.set_trust(None, window, cx)),
                ];
                self.trust.open = Some(Open { pinned, _ends: ends });
            }
            (None, open) => {
                if open.take().is_some() {
                    self.trust.closed = Some(Instant::now());
                }
            }
        }
        cx.notify();
    }

    /// The pointer is over the lock or its card, or left it.
    fn over_trust(&mut self, over: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.trust.pinned() || self.trust.open.is_some() == over {
            self.trust.hover = None;
            return;
        }
        // Right after it closed (the pointer passing between marks) it opens at once.
        let soon = self.trust.closed.is_some_and(|c| c.elapsed() < Duration::from_millis(300));
        let wait = match (over, soon) {
            (true, true) => 0,
            (true, false) => 350,
            _ => 150,
        };
        self.trust.hover = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(wait)).await;
            let _ = this.update_in(cx, |p, window, cx| p.set_trust(over.then_some(false), window, cx));
        }));
    }

    pub(crate) fn lock(&self, cx: &mut Context<Self>) -> AnyElement {
        const GROUP: &str = "note-lock";
        let own = self.window_note;
        let word = t("notes.trust.word");
        let (open, says) = (self.trust.open.is_some(), self.trust.speaks());
        let size = if own { 12.0 } else { 11.0 };
        let plain = !hand::own();
        let lit = if open { hand::on() } else { c(if plain { "accent-soft" } else { "green" }) };
        let sign = lock_icon(self.shared().is_some(), if own || !plain { 16.0 } else { 14.0 }, lit).transition(orbiterm_ui::motion::ms(120)).group_hover(GROUP, |s| s.text_color(hand::on()));
        div()
            .id("note-lock")
            .group(GROUP)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(5.0))
            .h(pt(if own { 22.0 } else { 17.0 }))
            .pl(pt(if own { 6.0 } else { 3.0 }))
            .pr(pt(if says { 8.0 } else if own { 6.0 } else { 3.0 }))
            .when(!own, |d| d.mr(pt(-4.0)))
            .rounded_full()
            .font_family(shape::sans())
            .text_size(pt(size))
            .line_height(pt(size))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(if plain { c("accent-pale") } else { lit })
            .when((open || says) && plain, |d| d.bg(ca("accent", 0.16)))
            .transition(orbiterm_ui::motion::ms(120))
            .hover(move |s| if plain { s.bg(ca("accent", 0.16)) } else { s.text_color(hand::on()) })
            .role(Role::Button)
            .aria_label(tp("notes.trust.aria", &[("word", &word), ("where", &mach(&format!("notes.trust.{}.where", self.trust_kind())))]))
            .aria_expanded(open)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(|this, over: &bool, window, cx| {
                this.trust.on_lock = *over;
                this.over_trust(*over, window, cx);
            }))
            .on_click(cx.listener(|this, _, window, cx| {
                let on = !this.trust.pinned();
                this.set_trust(on.then_some(true), window, cx);
            }))
            .child(sign)
            .when(says || self.wide() >= 704.0, |d| d.child(word))
            .when(open, |d| {
                let how = Hang { width: 312.0, past: 26.0, over: true, rim: ca("accent-soft", 0.4), behind: false };
                d.child(deferred(pop::hang(self.trust_card(cx), how)).with_priority(2))
            })
            .into_any_element()
    }

    /// A map of the copies: a private note is only on this computer, a shared one is on Orbiterm's server too.
    fn trust_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let shared = self.shared().is_some();
        let (map, rows) = if shared { self.kept_shared(cx) } else { kept_here() };
        let title = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(pt(6.0))
            .mb(pt(10.0))
            .text_size(pt(13.0))
            .line_height(pt(16.9))
            .font_weight(FontWeight(650.0))
            .text_color(hand::heading(c("hi")))
            .child(lock_icon(shared, hand::either(15.0, 16.0), hand::either(c("accent-soft"), hand::heading(c("hi")))))
            .child(t("notes.trust.word"))
            .child(div().text_color(c("txt2")).font_weight(FontWeight::MEDIUM).child(mach(if shared { "notes.trust.shared.where" } else { "notes.trust.local.where" })));
        let row = |(svg, text): (&'static str, String)| div().flex().items_start().gap(pt(9.0)).child(svg_icon(svg, hand::either(14.0, 16.0), c(hand::either("accent-soft", "sky"))).mt(pt(hand::either(3.0, 1.0)))).child(div().flex_1().min_w_0().child(text));
        popover(0.12)
            .id("note-trust")
            .flex()
            .flex_col()
            .w_full()
            .max_h(relative(1.0))
            .px(pt(14.0))
            .pt(pt(12.0))
            .pb(pt(13.0))
            .rounded(pt(12.0))
            .line_height(pt(17.4))
            .role(Role::Tooltip)
            .on_hover(cx.listener(|this, over: &bool, window, cx| this.over_trust(*over, window, cx)))
            // (A press on the lock is the lock's.)
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                if this.trust.pinned() && !this.trust.on_lock {
                    this.set_trust(None, window, cx);
                }
            }))
            .child(
                // In a short window its text scrolls.
                div()
                    .id("note-trust-text")
                    .min_h_0()
                    .overflow_y_scroll()
                    .contain_scroll()
                    .scroll_bar(orbiterm_ui::scroll::slim())
                    .child(title)
                    .child(map.flex().items_stretch().mb(pt(11.0)))
                    .child(div().flex().flex_col().gap(pt(7.0)).children(rows.into_iter().map(row))),
            )
            .with_animation("note-trust-in", Animation::new(Duration::from_millis(150)).with_easing(pop::out), |d, k| d.opacity(k))
            .backdrop(18.0, 1.5, pt(12.0))
            .into_any_element()
    }

    /// Here, on the server, and on the friends' computers.
    fn kept_shared(&self, cx: &App) -> (Div, Vec<(&'static str, String)>) {
        let friends = self.others_shared(state::me(cx).as_deref());
        // (Nobody joined yet: their place holds nothing.)
        let them = if friends > 0 {
            place(glyph::FRIENDS, tp("notes.trust.shared.friends", &[("count", &friends.to_string())]), t("notes.trust.enc"), false)
        } else {
            place(glyph::FRIENDS, t("notes.trust.shared.friendsNone"), t("notes.trust.shared.noOneYet"), true)
        };
        let joined = |off: bool| div().flex_none().self_center().w(pt(16.0)).border_t_1().when(off, |d| d.border_dashed()).border_color(joint(off));
        let map = div().child(this_computer()).child(joined(false)).child(place(glyph::CLOUD_LOCK, t("notes.trust.server"), t("notes.trust.enc"), false)).child(joined(friends == 0)).child(them);
        (map, vec![(glyph::SWAP, t("notes.trust.shared.https")), (glyph::FRIENDS, t("notes.trust.shared.invited")), (glyph::BIN, t("notes.trust.shared.delete"))])
    }
}

/// The line between two places, and the one round a place.
fn joint(off: bool) -> Hsla {
    hand::either(ca("accent-soft", if off { 0.3 } else { 0.6 }), if off { crate::hair() } else { crate::line() })
}

/// Only here.
fn kept_here() -> (Div, Vec<(&'static str, String)>) {
    let between = div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .justify_center()
        .w(pt(76.0))
        .text_size(pt(11.0))
        .line_height(pt(13.2))
        .text_center()
        .text_color(c("txt3"))
        .child(svg_icon(glyph::NO_SEND, hand::either(20.0, 16.0), c("txt3")).when(!hand::own(), |i| i.w(pt(26.0))))
        .child(t("notes.trust.local.noSend"));
    let map = div().child(this_computer()).child(between).child(place(glyph::CLOUD, t("notes.trust.server"), t("notes.trust.local.noCopy"), true));
    (map, vec![(glyph::KEY, mach("notes.trust.local.key")), (glyph::LOOK, t("notes.trust.local.ai"))])
}

fn this_computer() -> Div {
    place(glyph::LAPTOP_LOCK, mach("notes.trust.local.here"), t("notes.trust.enc"), false)
}

/// One place a copy is at; `off`: there is none.
fn place(svg: &'static str, title: String, under: String, off: bool) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .gap(pt(2.0))
        .px(pt(5.0))
        .pt(pt(8.0))
        .pb(pt(7.0))
        .rounded(pt(8.0))
        .map(|d| if off { d.child(div().absolute().inset_0().rounded(pt(8.0)).border_1().border_dashed().border_color(joint(true))) } else if hand::own() { d.border_1().border_color(joint(false)) } else { d.bg(ca("accent", 0.1)).shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.3)).spread_radius(px(1.0)).inset()]) })
        .relative()
        .text_size(pt(11.0))
        .line_height(pt(13.75))
        .text_center()
        .child(svg_icon(svg, hand::either(20.0, 24.0), c(if off { "txt3" } else { hand::either("accent-soft", "accent") })).mb(pt(2.0)))
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c(if off { "txt3" } else { "txt" })).child(title))
        .child(div().mt_auto().pt(pt(1.0)).text_color(c("txt3")).child(under))
}

/// A padlock, with a small cloud on it when the server keeps a copy too.
fn lock_icon(shared: bool, side: f32, color: Hsla) -> Svg {
    if let Some(own) = orbiterm_ui::glyphs::named(if shared { "lock-people" } else { "lock" }) {
        return svg().data(own.as_bytes()).cells(orbiterm_ui::glyphs::cells()).flex_none().size(pt(side)).text_color(color);
    }
    let icon = svg_icon(if shared { glyph::LOCK_SHARED } else { glyph::LOCK }, side, color);
    if shared { icon.w(pt(side * 19.5 / 16.0)) } else { icon }
}
