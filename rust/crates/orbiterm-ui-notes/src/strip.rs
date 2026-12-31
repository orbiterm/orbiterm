//! A note's strip: its name, how its line is, who is in it, and its buttons.

use crate::motion::{self, Sign};
use crate::panel::{NotePanel, Person, face_color, svg_icon};
use crate::pop::tip_at;
use crate::trust::mach;
use crate::{c, ca, glyph, pt, state, window};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::menu::ButtonPlace;
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::shape::{self, Hand, hand as kind_of_hand};
use serde_json::Value;
use std::time::{Duration, Instant};

/// A line that is back sooner than this was never away.
const BLINK: Duration = Duration::from_millis(1500);
const OFFLINE_AFTER: Duration = Duration::from_secs(15);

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

/// What the capsule shows: the people in the note, or a word.
#[derive(Default)]
struct Who {
    faces: Vec<AnyElement>,
    word: String,
    tip: String,
    /// Offline: nobody can be seen.
    dim: bool,
}

impl NotePanel {
    pub(crate) fn strip(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let own = self.window_note;
        let streamer = state::streamer(cx);
        // On a stream nobody reads the note's first line in its window.
        let name = if own && streamer { t("notes.windowTitle") } else { self.name(cx) };
        let unsaved = (!self.saved).then(|| state::library(cx).map(|l| l.unsaved()).unwrap_or_default());
        let mut meta: Vec<String> = unsaved.iter().map(|_| t("notes.unsaved.short")).collect();
        let written = self.editor().is_none_or(|e| e.read(cx).blocks().iter().any(|b| b.kind != "p" || !b.text.is_empty()));
        if let Some(b) = &self.brief {
            if !own {
                meta.push(name.clone());
                meta.extend(b.project.clone());
            }
            if b.changed > 0.0 && written {
                meta.push(tp("notes.edited", &[("when", &state::ago(b.changed))]));
                self.ago = state::ago_holds(b.changed).map(|left| {
                    cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(left).await;
                        let _ = this.update(cx, |_, cx| cx.notify());
                    })
                });
            }
        }
        let away = self.editor().is_none();
        if !away && self.trust.due {
            self.first_word(cx);
        }
        let chip = if away { None } else { self.chip(cx) };
        let quiet = self.trust.speaks() || (own && (chip.is_some() || self.wide() < 336.0));
        let meta = (!quiet && (own || !streamer)).then(|| {
            let line = meta.join(" · ");
            div()
                .id("note-meta")
                .min_w_0()
                .child(if own { orbiterm_ui::one_line(line).text_color(c("dim")).line_height(crate::line_px(10.5, 1.45)) } else { shape::meta(line) })
                .when_some(unsaved, |d, why| d.tooltip(orbiterm_ui::tip(tp("notes.unsaved.title", &[("error", &why)]))))
        });
        let items = self.strip_items(away, chip, cx);
        let given = self.brief.as_ref().is_some_and(|b| b.given == name);
        let hint = if given { t("notes.nameHint") } else { name.clone() };
        if hand::own() {
            return if own { self.own_bar(name, hint, meta, items) } else { self.own_strip(meta, items) };
        }
        if own {
            let label = shape::tag_window(name).id("note-name").flex_shrink(1.0).min_w_0().max_w(relative(0.55)).h(pt(19.0)).mr(pt(4.0));
            let label = label.overflow_hidden().whitespace_nowrap().text_ellipsis().tooltip(orbiterm_ui::tip(hint));
            return div()
                .id("note-bar")
                .flex()
                .flex_none()
                .w_full()
                .items_center()
                .gap(pt(6.0))
                .h(pt(28.0))
                .pl(pt(12.0))
                .pr(pt(6.0))
                .border_b_1()
                .border_color(orbiterm_ui::hand::rim(0.25))
                .window_control_area(WindowControlArea::Drag)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
                .child(label)
                // The name and the grey line give way together, each by its length.
                .child(div().min_w_0().text_size(pt(10.5)).children(meta))
                .child(div().flex().flex_none().items_center().ml_auto().gap(pt(6.0)).children(items))
                .into_any_element();
        }
        // In the dashboard the strip's word stays whole; the grey line beside it gives way. Where a theme numbers its panels this one is
        // always 1: main's note is a container of its own, which counts for itself.
        let tag = shape::tag(t("app.panel.notes"), Some(1)).max_w_full().overflow_hidden().whitespace_nowrap().text_ellipsis();
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .h(pt(19.0))
            .gap(pt(8.0))
            // The panel's hide button lies over the last 24 px (`.pl-btn`), as main leaves them free.
            .pr(pt(24.0))
            .border_b_1()
            .border_color(shape::header_rule())
            .children(shape::header_ground())
            .child(div().id("note-name").flex_none().h_full().child(tag))
            .child(div().flex().flex_1().min_w_0().pr(pt(7.0)).children(meta.map(|m| m.ml_auto())))
            .children(items)
            .child(orbiterm_ui::motion::sweep())
            .into_any_element()
    }

    /// The dashboard's strip in a theme that draws its headers itself.
    fn own_strip(&self, meta: Option<Stateful<Div>>, mut items: Vec<AnyElement>) -> AnyElement {
        // The panel's hide button lies over the last of them.
        items.push(div().flex_none().w(pt(13.0)).into_any_element());
        let header = hand::Header::new(t("app.panel.notes")).tone(c(if kind_of_hand() == Hand::Blocks { "green" } else { "lime" })).tools(items);
        let header = match meta {
            Some(meta) => header.meta(meta),
            None => header,
        };
        header.into_strip(div().w_full()).into_any_element()
    }

    /// The bar of the note's own window: its name stands in the frame's top line, or in a header as high as a panel's.
    fn own_bar(&self, name: String, hint: String, meta: Option<Stateful<Div>>, items: Vec<AnyElement>) -> AnyElement {
        let characters = kind_of_hand() == Hand::Characters;
        let stroke = || div().h(px(1.0)).bg(crate::line());
        let label = orbiterm_ui::one_line(name).id("note-name").flex_shrink(1.0).max_w(relative(0.55)).font_family(orbiterm_ui::mono()).font_weight(FontWeight::BOLD).text_color(c(if characters { "amber" } else { "hi" })).tooltip(orbiterm_ui::tip(hint));
        div()
            .id("note-bar")
            .relative()
            .flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap(pt(6.0))
            .h(pt(28.0))
            .pr(pt(if characters { 12.0 } else { 6.0 }))
            .when(!characters, |d| d.pl(pt(10.0)))
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
            .when(characters, |d| d.child(stroke().flex_none().w(pt(10.0))))
            .child(label)
            .child(div().min_w_0().text_size(pt(10.5)).children(meta))
            .child(if characters { stroke().flex_1().min_w(pt(8.0)) } else { div().flex_1() })
            .child(div().flex().flex_none().items_center().gap(pt(6.0)).children(items))
            .when(characters, |d| d.child(stroke().absolute().right_0().top(pt(14.0)).w(pt(8.0))))
            .into_any_element()
    }

    /// A button of the strip. In the dashboard it is a glyph alone (`.np-pop`), in the note's window it has a ground (`.npw-top`).
    fn mini(&self, id: &'static str, glyph: Div, label: String, on: bool) -> Stateful<Div> {
        let label = SharedString::from(label);
        let own = self.window_note;
        let place = ButtonPlace::default();
        let button = div()
            .id(id)
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(pt(if own { 24.0 } else { 19.0 }))
            .cursor(shape::pointer())
            .role(Role::Button)
            .aria_label(label.clone())
            .child(place.mark())
            .tooltip(tip_at(place, label))
            // The strip under it drags the window, or the panel.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            // (On main's line a drawn glyph stands a point over the middle; ✕ and ⤢ are letters.)
            .child(if matches!(id, "note-close" | "note-pop") { glyph } else { glyph.mt(pt(-2.0)) });
        if hand::own() {
            let color = if on { hand::on() } else { c("txt2") };
            return button.text_color(color).when(on && own, |d| d.bg(hand::pick(0.22))).hover(move |s| s.text_color(if id == "note-delete" { c("red") } else { hand::on() }));
        }
        if !own {
            return button.mr(pt(2.0)).text_color(c(if on { "accent-soft" } else { "dim" })).hover(|s| s.text_color(c("accent-soft")));
        }
        button.rounded(pt(4.0)).text_color(c(if on { "accent" } else { "dim" })).when(on, |d| d.bg(orbiterm_ui::hand::pick(0.22))).hover(move |s| match (id, on) {
            ("note-delete", _) => s.bg(rgba(0xff4d_4d29)).text_color(c("red")),
            (_, true) => s.bg(orbiterm_ui::hand::touch(0.3)),
            _ => s.bg(orbiterm_ui::hand::touch(0.18)).text_color(c("hi")),
        })
    }

    // ---------- the line's health ----------

    pub(crate) fn down(&self) -> Option<Duration> {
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
        // (Its first try is still on its way; later tries, a moment each, keep the word that is there.)
        if !line.tried {
            let waits = self.editor().is_some_and(|e| e.read(cx).locked());
            return plain(Tone::Wait, "notes.chip.connecting", t(if waits { "notes.chip.arrives" } else { "notes.chip.connecting" }));
        }
        if down >= OFFLINE_AFTER || state::sharing(cx).is_some_and(|s| s.no_network()) {
            return offline();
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

    fn chip_view(&self, k: Chip, cx: &App) -> AnyElement {
        let color = match k.tone {
            Tone::Wait => c("amber"),
            Tone::Off => c("txt3"),
            Tone::Big => c("red-soft"),
        };
        let dot = div().size(pt(9.0)).flex_none().rounded_full();
        let dot = match k.tone {
            // A cursor: blinking, hollow, red.
            _ if hand::own() => cursor(k.tone, cx),
            Tone::Big => dot.bg(c("red")).into_any_element(),
            Tone::Off => dot.border(pt(1.5)).border_color(color).into_any_element(),
            Tone::Wait => motion::turning(9.0, color, cx),
        };
        let saved = (k.saved && self.window_note).then(|| div().text_color(c("txt3")).font_weight(FontWeight::MEDIUM).child(format!("· {}", mach("notes.chip.saved"))));
        div()
            .id("note-stat")
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(5.0))
            .whitespace_nowrap()
            .font_family(shape::sans())
            .text_size(pt(11.0))
            .line_height(pt(11.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(color)
            .role(Role::Status)
            .aria_label(k.tip.clone())
            .tooltip(orbiterm_ui::tip(k.tip))
            .child(dot)
            .when(self.wide() >= 336.0, |d| d.child(k.text).children(saved))
            .into_any_element()
    }

    // ---------- who is here ----------

    pub(crate) fn others_shared(&self, me: Option<&str>) -> usize {
        let members = self.shared().and_then(|s| s.get("members")?.as_array());
        members.map_or(0, |m| m.iter().filter(|m| m.get("invited") != Some(&Value::Bool(true)) && m.get("id").and_then(Value::as_str) != me).count())
    }

    pub(crate) fn here(&self) -> &[Person] {
        self.line.as_ref().map_or(&[], |l| &l.here)
    }

    /// The ring that keeps two faces apart: the strip's own ground.
    pub(crate) fn face_ring(&self) -> BoxShadow {
        let (ground, wide) = if self.window_note { ("glass-top", 2.0) } else { ("panel", 1.5) };
        BoxShadow::new(px(0.0), px(0.0), ca(ground, 1.0)).spread_radius(pt(wide))
    }

    fn face(&self, p: &Person, grey: bool, cx: &mut App) -> Div {
        let url = self
            .shared()
            .and_then(|s| s.get("members")?.as_array()?.iter().find(|m| m.get("id").and_then(Value::as_str) == Some(&p.id))?.get("avatar")?.as_str().map(str::to_owned));
        let (side, text) = if self.window_note { (18.0, 10.0) } else { (15.0, 9.0) };
        if hand::own() {
            return face(&p.name, if grey { c("txt3") } else { p.color }, url.as_deref(), side, text, cx);
        }
        let color = if grey { dulled(p.color) } else { p.color };
        face(&p.name, color, url.as_deref(), side, text, cx)
            .relative()
            .shadow(vec![self.face_ring()])
            .when(grey, |d| d.text_color(dulled(rgb(0x1a1209).into())))
            .when(grey && url.is_some(), |d| d.child(div().absolute().inset_0().rounded_full().bg(orbiterm_ui::hand::well(0.25))))
    }

    fn who(&self, chip: Option<&Chip>, cx: &mut Context<Self>) -> Who {
        if self.shared().is_none() {
            return Who { word: t("notes.share.btn"), tip: t("notes.share.btnTip"), ..Who::default() };
        }
        let me = state::me(cx);
        let others = self.others_shared(me.as_deref());
        let with = |key: &str| tp(key, &[("count", &others.to_string())]);
        if chip.is_some_and(|c| c.tone == Tone::Off) {
            return Who { word: t("notes.share.shared"), tip: with("notes.share.offlineTip"), dim: true, ..Who::default() };
        }
        let here = self.here().to_vec();
        let (mut faces, mut said): (Vec<AnyElement>, Vec<String>) = (Vec::new(), Vec::new());
        if !here.is_empty() {
            let names: Vec<&str> = here.iter().map(|p| p.name.as_str()).collect();
            said.push(tp("notes.share.here", &[("count", &here.len().to_string()), ("names", &crate::and_list(&names))]));
        }
        if let Some(a) = self.ai_now(cx) {
            said.push(tp("notes.ai.mineWorking", &[("by", &a.by)]));
            let sign = match a.waits.map(|u| u.saturating_duration_since(Instant::now())) {
                Some(left) if !left.is_zero() => Sign::Wait(left.as_secs_f32() / motion::WAIT.as_secs_f32()),
                _ => Sign::Orbit,
            };
            faces.push(self.ai_face(face_color(me.as_deref().unwrap_or(""), "", self.brief.as_ref()), sign, false, cx).into_any_element());
        }
        // (While the line is down, what the others' AIs do isn't known.)
        let live = self.line.as_ref().is_some_and(|l| l.status == "live");
        for p in here.iter().filter(|_| live) {
            if let Some((by, waits)) = &p.ai {
                said.push(tp("notes.ai.friendWorking", &[("whose", &tp("notes.ai.whose", &[("who", &p.name), ("by", by)]))]));
                faces.push(self.ai_face(p.color, if *waits { Sign::Wait(1.0) } else { Sign::Orbit }, false, cx).into_any_element());
            }
        }
        let ais = faces.len();
        if ais == 0 && here.is_empty() {
            return Who { word: t("notes.share.onlyYou"), tip: if others > 0 { with("notes.share.alone") } else { t("notes.share.aloneNew") }, ..Who::default() };
        }
        let room: usize = match (self.window_note, self.wide()) {
            (true, w) if w > 400.0 => 4,
            (false, w) if w >= 304.0 => 3,
            _ => 2,
        };
        let max = room.saturating_sub(ais).max(1);
        let shown = if here.len() > max { max - 1 } else { here.len() };
        let grey = chip.is_some_and(|c| c.tone == Tone::Wait);
        for (i, p) in here[..shown].iter().enumerate() {
            // Over the one before; beside an AI, whose dot stays in sight.
            let left = if hand::own() { 3.0 } else if i > 0 { -3.0 } else if ais > 0 { 3.0 } else { 0.0 };
            faces.push(self.face(p, grey, cx).ml(pt(left)).into_any_element());
        }
        if here.len() > shown {
            let first = faces.is_empty();
            faces.push(self.more(here.len() - shown).ml(pt(if first { 0.0 } else if shown == 0 { 3.0 } else { -3.0 })).into_any_element());
        }
        said.push(with("notes.share.sharedWith"));
        let word = if here.len() == 1 && ais == 0 { here[0].name.clone() } else { String::new() };
        Who { faces, word, tip: said.join(" · "), dim: false }
    }

    /// "+2": the people there is no room for.
    fn more(&self, n: usize) -> Div {
        let (side, pad, text) = if self.window_note { (18.0, 4.0, 10.0) } else { (15.0, 3.0, 9.0) };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(pt(side))
            .min_w(pt(side))
            .px(pt(pad))
            .rounded_full()
            .map(|d| if hand::own() { d.text_color(c("txt2")) } else { d.bg(c("glass-top")).shadow(vec![self.face_ring()]).text_color(c("accent-pale")) })
            .text_size(pt(text))
            .line_height(pt(text))
            .font_weight(FontWeight(750.0))
            .child(format!("+{n}"))
    }

    /// Who is in the note now, and the door to its share sheet.
    fn capsule(&self, chip: Option<&Chip>, cx: &mut Context<Self>) -> AnyElement {
        let own = self.window_note;
        let Who { faces, word, tip, dim } = self.who(chip, cx);
        let solo = faces.is_empty();
        let one = !solo && !word.is_empty();
        let (left, right) = match (solo, own) {
            (true, true) => (8.0, 10.0),
            (true, false) => (6.0, 8.0),
            (false, _) => (2.0, if own || one { 8.0 } else { 7.0 }),
        };
        let size = if own { 12.0 } else { 11.0 };
        div()
            .id("note-share")
            .flex()
            .flex_none()
            .items_center()
            .gap(pt(5.0))
            .h(pt(if own { 22.0 } else { 17.0 }))
            .when(!own, |d| d.ml(pt(4.0)))
            .pl(pt(left))
            .pr(pt(right))
            .border_1()
            .when(dim, |d| d.border_dashed())
            .border_color(orbiterm_ui::hand::rim(0.3))
            .rounded_full()
            .when(!dim, |d| d.bg(orbiterm_ui::hand::wash(0.08)))
            .font_family(shape::sans())
            .text_size(pt(size))
            .line_height(pt(size))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c(if dim { "txt3" } else if hand::own() { "accent" } else { "txt2" }))
            .when(hand::own(), |d| d.border_color(transparent_black()).px(pt(8.0)).as_key())
            .whitespace_nowrap()
            .cursor(shape::pointer())
            .transition(orbiterm_ui::motion::ms(120))
            .hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(orbiterm_ui::hand::rim(0.65)).bg(orbiterm_ui::hand::touch(0.16)).text_color(c("hi")) })
            .role(Role::Button)
            .aria_label(tp("notes.share.aria", &[("tip", &tip)]))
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
            .when(solo, |d| d.child(svg_icon(glyph::PEOPLE, if own { 15.0 } else { 13.0 }, c(if dim { "txt3" } else if hand::own() { "accent" } else { "accent-soft" }))))
            .when(!solo, |d| d.child(div().flex().items_center().when(one, |d| d.mr(pt(2.0))).children(faces)))
            .when(!word.is_empty(), |d| d.child(div().when(one && !hand::own(), |d| d.text_color(c("txt"))).child(word)))
            .into_any_element()
    }

    // ---------- all of it ----------

    /// The marks and buttons at the strip's right. `away`: the note is out in its window, where it is shared and written.
    fn strip_items(&mut self, away: bool, chip: Option<Chip>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut out = Vec::new();
        let Some(id) = self.id.clone() else { return out };
        let own = self.window_note;
        if !away {
            let can_share = state::sharing(cx).is_some() || self.shared().is_some();
            let cap = can_share.then(|| self.capsule(chip.as_ref(), cx));
            out.extend(chip.map(|k| self.chip_view(k, cx)));
            out.push(self.lock(cx));
            if let Some(cap) = cap {
                out.push(cap);
                out.push(div().flex_none().w(px(1.0)).h(pt(if own { 16.0 } else { 12.0 })).mx(pt(if own { 4.0 } else { 2.0 })).bg(crate::line()).into_any_element());
            }
        }
        out.extend(self.eye(&id, cx));
        if !own {
            let label = t(if away { "notes.pop.dock" } else { "notes.pop.open" });
            let open = div().text_size(pt(14.0)).line_height(pt(19.0)).child("\u{2922}");
            let pop = self.mini("note-pop", open, label, away).when(!away, |d| d.aria_label(SharedString::from(t("notes.pop.openAria"))));
            out.push(
                pop.on_click(cx.listener(move |this, _, _, cx| {
                    if away {
                        return this.dock(cx);
                    }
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
            self.mini("note-top", glyph::sign(if top { glyph::PINNED } else { glyph::PIN }, 14.0), t(if top { "notes.top.off" } else { "notes.top.on" }), top)
                .on_click(cx.listener(move |_, _, _, cx| {
                    let id = key.clone();
                    cx.defer(move |cx| window::set_on_top(&id, !top, cx));
                }))
                .into_any_element(),
        );
        out.push(self.mini("note-delete", glyph::sign(glyph::TRASH, 14.0), t("notes.delete.tip"), false).on_click(cx.listener(|this, _, window, cx| this.ask_delete(window, cx))).into_any_element());
        out.push(
            self.mini("note-close", div().text_size(pt(16.0)).line_height(pt(24.0)).child("\u{d7}"), t("notes.win.closeTip"), false)
                .aria_label(t("notes.win.closeAria"))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let id = id.clone();
                    cx.defer(move |cx| window::close_window(&id, cx));
                }))
                .into_any_element(),
        );
        out
    }

    /// Whether an AI sees the note. It only means something while AI has access; a hidden note keeps it, to be shown again.
    fn eye(&self, id: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let hidden = self.brief.as_ref().is_some_and(|b| b.ai_hidden);
        if !hidden && orbiterm_notes::ai::mode() == orbiterm_notes::ai::Mode::Off {
            return None;
        }
        let tip = t(match (hidden, self.shared().is_some()) {
            (true, _) => "notes.ai.tipHidden",
            (_, true) => "notes.ai.tipSeenShared",
            _ => "notes.ai.tipSeen",
        });
        let id = id.to_owned();
        let eye = self.mini("note-eye", glyph::sign(if hidden { glyph::EYE_OFF } else { glyph::EYE }, 14.0), tip, hidden);
        Some(
            eye.on_click(cx.listener(move |_, _, _, cx| {
                if let Some(lib) = state::library(cx) {
                    lib.set_ai_hidden(&id, !hidden);
                }
            }))
            .into_any_element(),
        )
    }
}

/// A person: their picture, or their first letter on their colour.
pub(crate) fn face(name: &str, color: Hsla, url: Option<&str>, side: f32, text: f32, cx: &mut App) -> Div {
    let pic = url.and_then(|u| orbiterm_ui::pictures::picture(u, (side * 3.0) as u32, cx));
    let letter = || name.trim().chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "?".into());
    if hand::own() {
        // A square in the person's colour with the letter in it.
        let frame = div().flex().flex_none().items_center().justify_center().size(pt(side)).overflow_hidden().border_1().border_color(color).text_color(color);
        return match pic {
            Some(p) => frame.child(img(p).size_full()),
            None => frame.text_size(pt(text)).line_height(pt(text)).font_weight(FontWeight::BOLD).child(letter()),
        };
    }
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
        .text_size(pt(text))
        .line_height(pt(text))
        .font_weight(FontWeight(750.0))
        .map(|d| match pic {
            Some(p) => d.child(img(p).size_full().rounded_full()),
            None => d.child(letter()),
        })
}

/// How the line is, as a terminal's cursor.
fn cursor(tone: Tone, cx: &App) -> AnyElement {
    let block = div().flex_none().w(pt(7.0)).h(pt(12.0));
    match tone {
        Tone::Big => block.bg(c("red")).into_any_element(),
        Tone::Off => block.border_1().border_color(c("txt3")).into_any_element(),
        Tone::Wait if cx.reduce_motion() => block.bg(c("amber")).into_any_element(),
        Tone::Wait => block.with_animation("cursor", Animation::new(Duration::from_secs(1)).repeat().with_max_fps(4.0), |d, t| if t < 0.5 { d.bg(c("amber")) } else { d }).into_any_element(),
    }
}

/// `filter: grayscale(0.85) brightness(0.75)`: somebody who was here when the line went down.
fn dulled(color: Hsla) -> Hsla {
    let c = Rgba::from(color);
    let grey = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let part = |v: f32| (grey * 0.85 + v * 0.15) * 0.75;
    Rgba { r: part(c.r), g: part(c.g), b: part(c.b), a: c.a }.into()
}
