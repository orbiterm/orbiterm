//! The strip's marks: how the line is, who is in the note, and the lock that says where the note is kept.

use crate::panel::{NotePanel, Person, svg_icon};
use crate::{c, ca, glyph, pt, state, window};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{prefs, t, tp};
use orbiterm_ui::backdrop::BackdropExt;
use orbiterm_ui::{icons, shape};
use serde_json::Value;
use std::time::{Duration, Instant};

/// The word beside the lock shows for this long, once.
const SAYS_FOR: Duration = Duration::from_secs(4);
/// The notes whose lock spoke, and what it said: { id: "local" | "shared" }.
const SAID: &str = "notes.trustSaid";
/// A line that is back sooner than this was never away.
const BLINK: Duration = Duration::from_millis(1500);
const OFFLINE_AFTER: Duration = Duration::from_secs(15);

#[derive(Default)]
pub(crate) struct Trust {
    says: Option<Task<()>>,
    pub open: bool,
    /// Opened with a click: it stays until something else is pressed.
    pinned: bool,
    /// Waits to open it, or to close it.
    hover: Option<Task<()>>,
    closed: Option<Instant>,
}

impl Trust {
    pub fn speaks(&self) -> bool {
        self.says.is_some()
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tone {
    Wait,
    Off,
    Big,
}

#[derive(Clone)]
pub(crate) struct Chip {
    pub tone: Tone,
    pub text: String,
    /// "· saved on this Mac"
    pub saved: bool,
    pub tip: String,
}

/// The same text for each platform: `key`.mac or `key`.win.
pub(crate) fn mach(key: &str) -> String {
    t(&format!("{key}.{}", if cfg!(windows) { "win" } else { "mac" }))
}

fn count(n: usize) -> String {
    n.to_string()
}

/// "Ada, Bo and Cem" without the words: names in a row.
fn names<'a>(all: impl IntoIterator<Item = &'a str>) -> String {
    all.into_iter().collect::<Vec<_>>().join(", ")
}

impl NotePanel {
    // ---------- the line's health ----------

    fn down(&self) -> Option<Duration> {
        match &self.line {
            Some(l) => l.down.map(|d| d.elapsed()),
            None => Some(self.opened.elapsed()),
        }
    }

    /// Only when it is not fine.
    pub(crate) fn chip(&self, cx: &App) -> Option<Chip> {
        let shared = self.shared()?;
        let plain = |tone, key: &str, tip: String| Some(Chip { tone, text: t(key), saved: false, tip });
        let mine = shared.get("me").and_then(Value::as_str);
        if let (Some(me), Some(own)) = (state::me(cx), mine)
            && me != own
        {
            return plain(Tone::Off, "notes.chip.otherAccount", t("notes.chip.otherAccountTip"));
        }
        let down = self.down()?;
        let offline = || Some(Chip { tone: Tone::Off, text: t("notes.chip.offline"), saved: true, tip: mach("notes.chip.offlineTip") });
        let Some(line) = &self.line else { return if down < BLINK { None } else { offline() } };
        if line.status == "big" {
            return plain(Tone::Big, "notes.chip.big", t("notes.chip.bigTip"));
        }
        if down < BLINK {
            return None;
        }
        if down >= OFFLINE_AFTER {
            return offline();
        }
        if !line.was_live {
            let waits = self.editor().is_some_and(|e| e.read(cx).locked());
            return plain(Tone::Wait, "notes.chip.connecting", t(if waits { "notes.chip.arrives" } else { "notes.chip.connecting" }));
        }
        plain(Tone::Wait, "notes.chip.reconnecting", mach("notes.chip.reconnectingTip"))
    }

    /// Draws the strip again when the chip's next word is due.
    pub(crate) fn wait_chip(&mut self, cx: &mut Context<Self>) {
        let next = self.down().and_then(|d| [BLINK, OFFLINE_AFTER].into_iter().find(|t| *t > d).map(|t| t - d));
        self.later = next.map(|left| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(left + Duration::from_millis(20)).await;
                let _ = this.update(cx, |p, cx| {
                    p.wait_chip(cx);
                    cx.notify();
                });
            })
        });
    }

    fn chip_view(&self, k: Chip) -> AnyElement {
        let color = match k.tone {
            Tone::Wait => c("amber"),
            Tone::Off => c("txt3"),
            Tone::Big => c("red-soft"),
        };
        let dot = div().size(pt(9.0)).flex_none().rounded_full().map(|d| match k.tone {
            Tone::Big => d.bg(c("red")),
            _ => d.border(px(1.5)).border_color(color),
        });
        div()
            .id("note-stat")
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(5.0))
            .mx(pt(4.0))
            .whitespace_nowrap()
            .font_family(shape::sans())
            .text_size(pt(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            .role(Role::Status)
            .aria_label(k.tip.clone())
            .tooltip(orbiterm_ui::tip(k.tip))
            .child(dot)
            .when(self.wide() >= 336.0, |d| d.child(k.text).when(k.saved && self.wide() >= 416.0, |d| d.child(div().text_color(c("txt3")).font_weight(FontWeight::MEDIUM).child(format!("· {}", mach("notes.chip.saved"))))))
            .into_any_element()
    }

    // ---------- who is here ----------

    fn others_shared(&self, me: Option<&str>) -> usize {
        let members = self.shared().and_then(|s| s.get("members")?.as_array());
        members.map_or(0, |m| m.iter().filter(|m| m.get("invited") != Some(&Value::Bool(true)) && m.get("id").and_then(Value::as_str) != me).count())
    }

    pub(crate) fn here(&self) -> &[Person] {
        self.line.as_ref().map_or(&[], |l| &l.here)
    }

    fn face(&self, p: &Person, cx: &mut Context<Self>) -> Div {
        let side = if self.window_note { 18.0 } else { 15.0 };
        let url = self
            .shared()
            .and_then(|s| s.get("members")?.as_array()?.iter().find(|m| m.get("id").and_then(Value::as_str) == Some(&p.id))?.get("avatar")?.as_str().map(str::to_owned));
        // The ring is css's box-shadow: outside the circle, taking no room.
        let (ring, r) = if self.window_note { ("glass-top", 2.0) } else { ("panel", 1.5) };
        div().flex_none().p(pt(r)).mt(pt(-r)).mb(pt(-r)).mr(pt(-r)).ml(pt(-3.0 - r)).rounded_full().bg(c(ring)).child(face(&p.name, p.color, url.as_deref(), side, cx))
    }

    fn capsule(&self, chip: Option<&Chip>, cx: &mut Context<Self>) -> AnyElement {
        let own = self.window_note;
        let me = state::me(cx);
        let size = if own { 12.0 } else { 11.0 };
        let mut dim = false;
        let mut faces: Vec<AnyElement> = Vec::new();
        let mut word = String::new();
        let tip;
        if self.shared().is_none() {
            word = t("notes.share.btn");
            tip = t("notes.share.btnTip");
        } else {
            let others = self.others_shared(me.as_deref());
            let with = tp("notes.share.sharedWith", &[("count", &count(others))]);
            if chip.is_some_and(|c| c.tone == Tone::Off) {
                dim = true;
                word = t("notes.share.shared");
                tip = tp("notes.share.offlineTip", &[("count", &count(others))]);
            } else {
                let here = self.here().to_vec();
                let mut said = Vec::new();
                if !here.is_empty() {
                    said.push(tp("notes.share.here", &[("count", &count(here.len())), ("names", &names(here.iter().map(|p| p.name.as_str())))]));
                }
                let mine = self.ai_now(cx);
                if let Some(a) = &mine {
                    said.push(tp("notes.ai.mineWorking", &[("by", &a.by)]));
                    let sign = match a.waits.map(|u| u.saturating_duration_since(std::time::Instant::now())) {
                        Some(left) if !left.is_zero() => crate::motion::Sign::Wait(left.as_secs_f32() / crate::motion::WAIT.as_secs_f32()),
                        _ => crate::motion::Sign::Orbit,
                    };
                    faces.push(self.ai_face(crate::panel::face_color(me.as_deref().unwrap_or(""), "", self.brief.as_ref()), sign, if own { 18.0 } else { 14.0 }, cx).into_any_element());
                }
                for p in &here {
                    if let Some((by, waits)) = &p.ai {
                        said.push(tp("notes.ai.friendWorking", &[("whose", &tp("notes.ai.whose", &[("who", &p.name), ("by", by)]))]));
                        faces.push(self.ai_face(p.color, if *waits { crate::motion::Sign::Wait(1.0) } else { crate::motion::Sign::Orbit }, if own { 18.0 } else { 14.0 }, cx).into_any_element());
                    }
                }
                if faces.is_empty() && here.is_empty() {
                    word = t("notes.share.onlyYou");
                    tip = if others > 0 { tp("notes.share.alone", &[("count", &count(others))]) } else { t("notes.share.aloneNew") };
                } else {
                    let room = match (own, self.wide()) {
                        (true, w) if w > 400.0 => 4,
                        (false, w) if w >= 304.0 => 3,
                        _ => 2,
                    };
                    let max = (room as usize).saturating_sub(faces.len()).max(1);
                    let shown = if here.len() > max { max - 1 } else { here.len() };
                    if here.len() == 1 && faces.is_empty() {
                        word = here[0].name.clone();
                    }
                    faces.extend(here[..shown].iter().map(|p| self.face(p, cx).into_any_element()));
                    if here.len() > shown {
                        faces.push(div().px(pt(3.0)).rounded_full().bg(c("glass-top")).text_color(c("accent-pale")).text_size(pt(9.0)).child(format!("+{}", here.len() - shown)).into_any_element());
                    }
                    said.push(with);
                    tip = said.join(" · ");
                }
            }
        }
        let solo = faces.is_empty();
        let stale = chip.is_some_and(|c| c.tone == Tone::Wait);
        let label = tp("notes.share.aria", &[("tip", &tip)]);
        div()
            .id("note-share")
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(5.0))
            .h(pt(if own { 22.0 } else { 17.0 }))
            .ml(pt(4.0))
            .pl(pt(if solo { 7.0 } else { 5.0 }))
            .pr(pt(if solo && own { 10.0 } else { 8.0 }))
            .border_1()
            .when(dim, |d| d.border_dashed())
            .border_color(ca("accent", 0.3))
            .rounded_full()
            .when(!dim, |d| d.bg(ca("accent", 0.08)))
            .font_family(shape::sans())
            .text_size(pt(size))
            .line_height(pt(size + 3.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(if dim { "txt3" } else { "txt2" }))
            .whitespace_nowrap()
            .cursor(shape::pointer())
            .hover(|s| s.border_color(ca("accent", 0.65)).bg(ca("accent", 0.16)).text_color(c("hi")))
            .role(Role::Button)
            .aria_label(label)
            .tooltip(orbiterm_ui::tip(tip))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    // The press puts an open sheet away: its click must not bring it back.
                    this.closing = this.sheet.is_some();
                    cx.stop_propagation();
                }),
            )
            .on_click(cx.listener(|this, _, window, cx| {
                if !std::mem::take(&mut this.closing) {
                    this.toggle_sheet(window, cx);
                }
            }))
            .when(solo, |d| d.child(svg_icon(icons::PEOPLE, if own { 15.0 } else { 13.0 }, c(if dim { "txt3" } else { "accent-soft" }))))
            .when(!solo, |d| d.child(div().flex().items_center().pl(pt(3.0)).when(stale, |d| d.opacity(0.55)).children(faces)))
            .when(!word.is_empty(), |d| d.child(div().max_w(pt(130.0)).overflow_hidden().text_ellipsis().child(word)))
            .into_any_element()
    }

    // ---------- the lock ----------

    fn trust_kind(&self) -> &'static str {
        if self.shared().is_some() { "shared" } else { "local" }
    }

    /// The lock says its word once: the first time the note is opened, and when it was shared or isn't any more.
    pub(crate) fn first_word(&mut self, cx: &mut Context<Self>) {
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
        cx.notify();
    }

    fn set_trust(&mut self, open: bool, pinned: bool, cx: &mut Context<Self>) {
        if self.trust.open && !open {
            self.trust.closed = Some(Instant::now());
        }
        (self.trust.open, self.trust.pinned, self.trust.hover) = (open, pinned, None);
        cx.notify();
    }

    fn lock(&self, cx: &mut Context<Self>) -> AnyElement {
        let own = self.window_note;
        let kind = self.trust_kind();
        let word = t("notes.trust.word");
        let open = self.trust.open;
        let says = self.trust.speaks();
        div()
            .id("note-lock")
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(5.0))
            .h(pt(if own { 22.0 } else { 17.0 }))
            .px(pt(if own { 6.0 } else { 3.0 }))
            .rounded_full()
            .text_size(pt(if own { 12.0 } else { 11.0 }))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("accent-pale"))
            .when(open || says, |d| d.bg(ca("accent", 0.16)))
            .hover(|s| s.bg(ca("accent", 0.16)))
            .role(Role::Button)
            .aria_label(tp("notes.trust.aria", &[("word", &word), ("where", &mach(&format!("notes.trust.{kind}.where")))]))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                if this.trust.pinned || this.trust.open == *over {
                    this.trust.hover = None;
                    return;
                }
                // Right after it closed (the pointer passing between marks) it opens at once.
                let soon = this.trust.closed.is_some_and(|c| c.elapsed() < Duration::from_millis(300));
                let wait = match (*over, soon) {
                    (true, true) => 1,
                    (true, false) => 350,
                    _ => 150,
                };
                let over = *over;
                this.trust.hover = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(wait)).await;
                    let _ = this.update(cx, |p, cx| p.set_trust(over, false, cx));
                }));
            }))
            .on_click(cx.listener(|this, _, _, cx| {
                let on = !this.trust.pinned;
                this.set_trust(on, on, cx);
            }))
            .child(lock_icon(self.shared().is_some(), if own { 16.0 } else { 14.0 }))
            .when(says || self.wide() >= 704.0, |d| d.child(word))
            .when(open, |d| {
                d.child(div().absolute().bottom(pt(-9.0)).right(pt(-26.0)).child(deferred(anchored().anchor(Anchor::TopRight).snap_to_window_with_margin(px(8.0)).child(self.trust_card(cx))).with_priority(2)))
            })
            .into_any_element()
    }

    fn trust_card(&self, cx: &mut Context<Self>) -> AnyElement {
        let me = state::me(cx);
        let friends = self.others_shared(me.as_deref());
        let shared = self.shared().is_some();
        let enc = || t("notes.trust.enc");
        let node = |svg, title: String, under: String, off: bool| {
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
                .border_1()
                .map(|d| if off { d.border_dashed().border_color(ca("accent-soft", 0.3)) } else { d.bg(ca("accent", 0.1)).border_color(ca("accent", 0.3)) })
                .text_size(pt(11.0))
                .line_height(pt(14.0))
                .text_center()
                .child(svg_icon(svg, 20.0, c(if off { "txt3" } else { "accent-soft" })))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c(if off { "txt3" } else { "txt" })).child(title))
                .child(div().text_color(c("txt3")).child(under))
        };
        let gap = |off: bool| div().flex_none().self_center().w(pt(16.0)).border_t_1().when(off, |d| d.border_dashed()).border_color(ca("accent-soft", if off { 0.3 } else { 0.6 }));
        let here = node(glyph::LAPTOP_LOCK, mach("notes.trust.local.here"), enc(), false);
        let map = div().flex().items_stretch().mb(pt(11.0));
        let (map, rows) = if shared {
            let them = if friends > 0 {
                node(glyph::FRIENDS, tp("notes.trust.shared.friends", &[("count", &count(friends))]), enc(), false)
            } else {
                node(glyph::FRIENDS, t("notes.trust.shared.friendsNone"), t("notes.trust.shared.noOneYet"), true)
            };
            (
                map.child(here).child(gap(false)).child(node(glyph::CLOUD_LOCK, t("notes.trust.server"), enc(), false)).child(gap(friends == 0)).child(them),
                vec![(glyph::SWAP, t("notes.trust.shared.https")), (glyph::FRIENDS, t("notes.trust.shared.invited")), (glyph::TRASH, t("notes.trust.shared.delete"))],
            )
        } else {
            (
                map.child(here)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_none()
                            .items_center()
                            .self_center()
                            .px(pt(6.0))
                            .text_size(pt(11.0))
                            .text_color(c("txt3"))
                            .child(svg_icon(glyph::NO_SEND, 16.0, c("txt3")))
                            .child(t("notes.trust.local.noSend")),
                    )
                    .child(node(glyph::CLOUD, t("notes.trust.server"), t("notes.trust.local.noCopy"), true)),
                vec![(glyph::KEY, mach("notes.trust.local.key")), (glyph::EYE, t("notes.trust.local.ai"))],
            )
        };
        popover()
            .id("note-trust")
            .w(pt(312.0))
            .px(pt(14.0))
            .py(pt(12.0))
            .rounded(pt(12.0))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| this.set_trust(false, false, cx)))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(pt(6.0))
                    .mb(pt(10.0))
                    .text_size(pt(13.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("hi"))
                    .child(lock_icon(shared, 15.0))
                    .child(t("notes.trust.word"))
                    .child(div().text_color(c("txt2")).font_weight(FontWeight::MEDIUM).child(mach(if shared { "notes.trust.shared.where" } else { "notes.trust.local.where" }))),
            )
            .child(map)
            .child(div().flex().flex_col().gap(pt(7.0)).children(rows.into_iter().map(|(svg, text)| {
                div().flex().items_start().gap(pt(9.0)).child(div().pt(pt(2.0)).child(svg_icon(svg, 14.0, c("accent-soft")))).child(div().flex_1().min_w_0().child(text))
            })))
            .backdrop(18.0, 1.5, pt(12.0))
            .into_any_element()
    }

    // ---------- all of it ----------

    /// The strip while the note is out in its window: the way back, lit.
    pub(crate) fn back_item(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        self.id.as_ref()?;
        Some(self.mini("note-pop", glyph::WINDOW, t("notes.pop.dock"), true).on_click(cx.listener(|this, _, _, cx| this.dock(cx))).into_any_element())
    }

    pub(crate) fn strip_items(&mut self, chip: Option<Chip>, _: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let own = self.window_note;
        let can_share = state::sharing(cx).is_some() || self.shared().is_some();
        let cap = can_share.then(|| self.capsule(chip.as_ref(), cx));
        out.extend(chip.map(|k| self.chip_view(k)));
        out.push(self.lock(cx));
        if let Some(cap) = cap {
            out.push(cap);
            out.push(div().flex_none().w(px(1.0)).h(pt(if own { 16.0 } else { 12.0 })).mx(pt(if own { 4.0 } else { 2.0 })).bg(crate::line()).into_any_element());
        }
        let Some(id) = self.id.clone() else { return out };
        let hidden = self.brief.as_ref().is_some_and(|b| b.ai_hidden);
        if hidden || orbiterm_notes::ai::mode() != orbiterm_notes::ai::Mode::Off {
            let tip = t(match (hidden, self.shared().is_some()) {
                (true, _) => "notes.ai.tipHidden",
                (_, true) => "notes.ai.tipSeenShared",
                _ => "notes.ai.tipSeen",
            });
            let id = id.clone();
            out.push(
                self.mini_code("note-eye", if hidden { '\u{eae7}' } else { '\u{ea70}' }, tip, hidden)
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if let Some(lib) = state::library(cx) {
                            lib.set_ai_hidden(&id, !hidden);
                        }
                    }))
                    .into_any_element(),
            );
        }
        if !own {
            out.push(
                self.mini("note-pop", glyph::WINDOW, t("notes.pop.open"), false)
                    .aria_label(SharedString::from(t("notes.pop.openAria")))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let id = id.clone();
                        cx.defer(move |cx| window::show(&id, cx));
                    }))
                    .into_any_element(),
            );
            return out;
        }
        let top = window::on_top(&id, cx);
        let key = id.clone();
        out.push(
            self.mini_code("note-top", if top { '\u{eba0}' } else { '\u{eb2b}' }, t(if top { "notes.top.off" } else { "notes.top.on" }), top)
                .on_click(cx.listener(move |_, _, _, cx| {
                    let id = key.clone();
                    cx.defer(move |cx| window::set_on_top(&id, !top, cx));
                }))
                .into_any_element(),
        );
        out.push(self.mini_code("note-delete", '\u{ea81}', t("notes.delete.tip"), false).on_click(cx.listener(|this, _, window, cx| this.ask_delete(window, cx))).into_any_element());
        out.push(
            self.mini("note-close", icons::CLOSE, t("notes.win.closeTip"), false)
                .aria_label(t("notes.win.closeAria"))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let id = id.clone();
                    cx.defer(move |cx| window::close_window(&id, cx));
                }))
                .into_any_element(),
        );
        out
    }
}

/// A padlock, with a small cloud on it when the server keeps a copy too.
fn lock_icon(shared: bool, side: f32) -> Svg {
    let icon = svg_icon(if shared { glyph::LOCK_SHARED } else { glyph::LOCK }, side, c("accent-soft"));
    if shared { icon.w(pt(side * 19.5 / 16.0)) } else { icon }
}

/// A person: their picture, or their first letter on their colour.
pub(crate) fn face(name: &str, color: Hsla, url: Option<&str>, side: f32, cx: &mut App) -> Div {
    let pic = url.and_then(|u| orbiterm_ui::pictures::picture(u, (side * 3.0) as u32, cx));
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(side))
        .rounded_full()
        .overflow_hidden()
        .bg(color)
        .text_color(rgb(0x1a1209))
        .font_family(shape::sans())
        .text_size(pt(side * 0.55))
        .line_height(pt(side * 0.6))
        .font_weight(FontWeight::BOLD)
        .map(|d| match pic {
            Some(p) => d.child(img(p).size_full().rounded_full()),
            None => d.child(name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into())),
        })
}

/// The ground of what floats over a note.
pub(crate) fn popover() -> Div {
    div()
        .occlude()
        .border_1()
        .border_color(ca("accent-soft", 0.32))
        .bg(ca("glass-top", 0.9))
        .shadow(vec![
            BoxShadow { color: black().opacity(0.55), offset: point(px(0.0), px(12.0)), blur_radius: px(32.0), spread_radius: px(0.0), inset: false },
            BoxShadow { color: ca("accent", 0.12), offset: point(px(0.0), px(0.0)), blur_radius: px(24.0), spread_radius: px(0.0), inset: false },
        ])
        .text_size(pt(12.0))
        .line_height(pt(17.0))
        .text_color(c("txt2"))
        .font_weight(FontWeight::NORMAL)
        .whitespace_normal()
}
