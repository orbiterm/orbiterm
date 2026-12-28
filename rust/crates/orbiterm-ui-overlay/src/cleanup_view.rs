//! How Clean Up is drawn (cleanup.css): the picture of memory, the groups with their rows, the bar at the bottom and the summary
//! that names every item before anything ends. Sizes are the style sheet's rem.

use crate::cleanup_page::{Chat, CleanupPage, Data, GIB, Mem, Phase, Prog, SheetText, Wt, ago, fmt, span, tm, trash};
use crate::host::host;
use crate::icons;
use crate::motion::{bezier, mix, out, part, slowly};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_engine::cleanup::RunItem;
use orbiterm_model::util::lower;
use orbiterm_ui::controls::{Look, button, off, pill};
use orbiterm_ui::shape::{self, upper};
use orbiterm_ui::{c, ca, em, layer, mono, one_line, panel};
use std::ops::Range;
use std::time::{Duration, Instant};

/// The page's rem is 16 px where the app's text is 12.5.
pub(crate) fn r(n: f32) -> Rems {
    em(n * 1.28)
}

pub(crate) fn sans() -> SharedString {
    shape::ui_font().unwrap_or_else(|| shape::family_of("system"))
}

fn icon(svg: &'static str, size: f32, color: Hsla) -> Svg {
    orbiterm_ui::icon(svg, size * 1.28, color)
}

fn cream(a: f32) -> Hsla {
    Hsla::from(rgb(0xfff4e6)).opacity(a)
}

fn hair() -> Hsla {
    ca("accent", 0.14)
}

fn down(from: Hsla, to: Hsla) -> Background {
    linear_gradient(180.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0))
}

/// A sentence with some of its words in another colour, wrapped as one text.
#[derive(Default)]
pub(crate) struct Words {
    text: String,
    marks: Vec<(Range<usize>, HighlightStyle)>,
}

impl Words {
    pub(crate) fn add(mut self, text: &str) -> Self {
        self.text.push_str(text);
        self
    }

    fn mark(mut self, text: &str, color: Hsla, weight: Option<FontWeight>) -> Self {
        let from = self.text.len();
        self.text.push_str(text);
        self.marks.push((from..self.text.len(), HighlightStyle { color: Some(color), font_weight: weight, ..Default::default() }));
        self
    }

    /// A catalogue text with a number where `{size}` stands, in the number's colour.
    pub(crate) fn sized(self, key: &str, params: &[(&str, &str)], size: &str, color: Hsla) -> Self {
        let mut all = params.to_vec();
        all.push(("size", "\u{1}"));
        let text = tp(key, &all);
        match text.split_once('\u{1}') {
            Some((a, b)) => self.add(a).mark(size, color, Some(FontWeight::SEMIBOLD)).add(b),
            None => self.add(&text),
        }
    }

    /// A catalogue text with `<b>` pieces.
    fn html(mut self, text: &str, color: Hsla) -> Self {
        for (i, part) in text.split("<b>").enumerate() {
            self = match part.split_once("</b>").filter(|_| i > 0) {
                Some((b, rest)) => self.mark(b, color, Some(FontWeight::SEMIBOLD)).add(rest),
                None => self.add(part),
            };
        }
        self
    }

    pub(crate) fn el(self) -> StyledText {
        StyledText::new(self.text).with_highlights(self.marks)
    }
}

/// The worktree sheets' button.
fn act(id: &'static str, label: String, look: Look) -> Stateful<Div> {
    button(id, label, look)
        .h(r(2.25))
        .px(r(1.125))
        .rounded(r(0.625))
        .text_size(r(0.875))
        .tab_index(0)
        .focus_visible(|s| s.border_color(c("hi")))
        .map(|d| match look {
            Look::Main => d.bg(down(c("accent-soft"), c("accent"))).shadow(vec![BoxShadow { color: ca("accent", 0.3), offset: point(px(0.0), px(4.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false }]),
            _ => d.border_color(ca("accent", 0.32)).bg(white().opacity(0.04)),
        })
}

fn link(id: impl Into<ElementId>, label: String) -> Stateful<Div> {
    div().id(id).role(Role::Button).aria_label(label.clone()).tab_index(0).flex_none().cursor_pointer().text_color(c("accent-soft")).hover(|d| d.text_color(c("hi"))).focus_visible(|d| d.text_color(c("hi")).underline()).child(label)
}

fn check_box(on: bool, mixed: bool, disabled: bool) -> Div {
    let b = div().flex().flex_none().items_center().justify_center().size(r(1.125)).rounded(r(0.3)).border(px(1.5));
    match (on || mixed, disabled) {
        (true, false) => b.border_color(c("accent")).bg(c("accent")),
        (true, true) => b.border_color(ca("accent", 0.45)).bg(ca("accent", 0.35)),
        (false, true) => b.border_dashed().border_color(c("dim2")),
        (false, false) => b.border_color(c("txt3")).bg(black().opacity(0.34)),
    }
    .children(on.then(|| icon(icons::CHECK, 0.8, c("ink"))))
    .children(mixed.then(|| div().w(r(0.5)).h(px(2.0)).rounded(px(1.0)).bg(c("ink"))))
}

/// A bar where a number is still to come, a light going over it.
fn skeleton(turn: f32) -> Div {
    let light = |from: Hsla, to: Hsla| linear_gradient(90.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0));
    div().relative().w(r(3.5)).h(r(0.75)).rounded(r(0.25)).bg(cream(0.04)).overflow_hidden().child(
        div().absolute().top_0().left(relative(1.0 - 2.0 * turn)).size_full().flex().child(div().h_full().w_1_2().bg(light(cream(0.0), cream(0.1)))).child(div().h_full().w_1_2().bg(light(cream(0.1), cream(0.0)))),
    )
}

/// A row's step while it is being ended: a quarter of the ring goes round.
fn spinner(turn: f32) -> impl IntoElement {
    let (faint, lit) = (ca("accent", 0.3), c("accent"));
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let radius = f32::from(b.size.width) / 2.0 - 1.0;
            let mut arc = |from: f32, share: f32, color: Hsla| {
                let mut line = PathBuilder::stroke(px(1.5));
                for i in 0..=24 {
                    let a = (from + share * i as f32 / 24.0) * std::f32::consts::TAU;
                    let p = b.center() + point(px(radius * a.cos()), px(radius * a.sin()));
                    if i == 0 { line.move_to(p) } else { line.line_to(p) }
                }
                if let Ok(p) = line.build() {
                    window.paint_path(p, color);
                }
            };
            arc(0.0, 1.0, faint);
            arc(turn, 0.25, lit);
        },
    )
    .flex_none()
    .size(r(1.0))
}

/// Nothing to clean up: the planet with its star, an ember on its way round.
fn planet(turn: f32) -> impl IntoElement {
    let (line, dash) = (ca("accent", 0.35), ca("accent", 0.15));
    canvas(
        |_, _, _| (),
        move |b, _, window, _| {
            let k = f32::from(b.size.width) / 192.0;
            let at = |rx: f32, ry: f32, share: f32| {
                let a = share * std::f32::consts::TAU;
                b.center() + point(px(k * rx * a.cos()), px(k * ry * a.sin()))
            };
            let mut ellipse = |rx: f32, ry: f32, parts: usize, dashed: bool, color: Hsla| {
                let mut path = PathBuilder::stroke(px(if dashed { 1.0 } else { 1.5 } * k));
                for i in 0..parts {
                    path.move_to(at(rx, ry, i as f32 / parts as f32));
                    path.line_to(at(rx, ry, (i as f32 + if dashed { 0.4 } else { 1.05 }) / parts as f32));
                }
                if let Ok(p) = path.build() {
                    window.paint_path(p, color);
                }
            };
            ellipse(92.0, 34.0, 52, true, dash);
            ellipse(78.0, 26.0, 90, false, line);
            let mut ball = |mid: Point<Pixels>, size: f32, look: Background| {
                let half = px(size * k);
                window.paint_quad(fill(Bounds::from_corners(mid - point(half, half), mid + point(half, half)), look).corner_radii(half));
            };
            let tone = |n: u32| Hsla::from(rgb(n));
            ball(b.center(), 22.0, linear_gradient(145.0, linear_color_stop(tone(0xffd9a8), 0.0), linear_color_stop(tone(0xf88008), 0.85)));
            ball(at(78.0, 26.0, 0.5 + turn), 3.2, tone(0xffd23f).into());
            let mut star = PathBuilder::fill();
            for (i, (x, y)) in [(93.0, 50.0), (94.8, 55.2), (100.0, 57.0), (94.8, 58.8), (93.0, 64.0), (91.2, 58.8), (86.0, 57.0), (91.2, 55.2)].into_iter().enumerate() {
                let p = b.origin + point(px(x * k), px(y * k));
                if i == 0 { star.move_to(p) } else { star.line_to(p) }
            }
            star.close();
            if let Ok(p) = star.build() {
                window.paint_path(p, tone(0x1a0d00));
            }
        },
    )
    .w(r(12.0))
    .h(r(7.5))
}

fn ai_icon(key: &str) -> (&'static str, Hsla) {
    match key {
        "codex" => (icons::CODEX, c("txt")),
        "agy" => (icons::AGY, c("amber")),
        "cursor" => (icons::CURSOR, c("cyan")),
        _ => (icons::CLAUDE, c("accent-soft")),
    }
}

fn prog_icon(kind: &str) -> &'static str {
    match kind {
        "test" => icons::TEST,
        "server" => icons::SERVER,
        "browser" => icons::BROWSER,
        "flame" => icons::FLAME,
        _ => icons::GEAR,
    }
}

/// What a row shows, whatever it is of.
struct Row {
    id: String,
    tile: (&'static str, Hsla),
    title: String,
    detail: Words,
    kids: Option<String>,
    status: AnyElement,
    size: Option<f64>,
    disk: bool,
    /// It can't be ticked now, and why.
    off: bool,
    reason: String,
    checked: bool,
}

struct Group {
    key: &'static str,
    icon: &'static str,
    title: String,
    sub: String,
    /// The rows that can be ticked.
    ids: Vec<String>,
    rows: Vec<Row>,
    sum: AnyElement,
}

fn group_sum(v: f64, disk: bool, word: String) -> AnyElement {
    let word = if v > 0.0 { word } else { t("cleanup.sum.nothing") };
    sum_of(div().child(if v > 0.0 { fmt(v, disk) } else { "—".into() }), word)
}

fn sum_of(number: Div, word: String) -> AnyElement {
    div().flex().flex_col().items_end().gap(r(0.1)).child(number.text_color(c("accent-soft")).font_family(mono()).font_weight(FontWeight::SEMIBOLD).text_size(r(1.0))).child(word).into_any_element()
}

/// An icon and a word, for what a row's worktree is.
fn state(svg: &'static str, color: Hsla, text: String) -> AnyElement {
    div().flex().items_center().gap(r(0.375)).text_color(color).child(icon(svg, 0.875, color)).child(text).into_any_element()
}

fn tile_box(size: f32) -> Div {
    div().flex().flex_none().items_center().justify_center().size(r(size)).rounded(r(0.6))
}

fn worded(text: String) -> AnyElement {
    div().text_color(c("dim")).italic().child(text).into_any_element()
}

// ---------- the page ----------

impl CleanupPage {
    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = ev.keystroke.modifiers;
        match ev.keystroke.key.as_str() {
            "enter" if (m.platform || m.control) && !ev.is_held => self.confirm(window, cx),
            "escape" => {
                if self.sheet {
                    self.close_sheet(window, cx);
                } else if self.phase != Phase::Run {
                    self.back(window, cx);
                }
            }
            _ => return,
        }
        cx.stop_propagation();
    }

    /// How far something that takes `seconds` a turn is. Still without movement.
    fn turn(&self, seconds: f32, cx: &App) -> f32 {
        if cx.reduce_motion() { 0.0 } else { (self.opened.elapsed().as_secs_f32() / seconds).fract() }
    }

    fn step_of(&self, id: &str, verb: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let st = self.steps.get(id)?;
        let words = match verb {
            "end" => [t("cleanup.step.ending"), t("cleanup.step.ended"), t("cleanup.step.didntStop")],
            "stop" => [t("cleanup.step.stopping"), t("cleanup.step.stopped"), t("cleanup.step.didntStop")],
            _ => [t("cleanup.step.moving"), tp("cleanup.step.inTrash", &[("trash", &trash())]), t("cleanup.step.couldntMove")],
        };
        let [now, done, bad] = words;
        let mark = |svg, size, back: Hsla, line: Hsla, ink: Hsla| div().flex().flex_none().items_center().justify_center().size(r(1.0)).rounded_full().border(px(1.5)).border_color(line).bg(back).child(icon(svg, size, ink)).into_any_element();
        let good = |word| (c("accent-soft"), mark(icons::CHECK, 0.6, c("accent-soft"), c("accent-soft"), c("ink")), word);
        let failed = |word| (c("red-soft"), mark(icons::CROSS, 0.5, transparent_black(), c("red"), c("red")), word);
        let (color, dot, word) = match st.state.as_str() {
            "now" => (c("hi"), spinner(self.turn(0.8, cx)).into_any_element(), now),
            "done" => good(done),
            "gone" => good(t("cleanup.step.alreadyGone")),
            "use" => failed(t("cleanup.step.stillInUse")),
            _ => failed(bad),
        };
        let again = self.phase == Phase::Done && !matches!(st.state.as_str(), "now" | "done" | "gone");
        let id = SharedString::from(format!("cu-again-{id}"));
        Some(
            div()
                .flex()
                .items_center()
                .gap(r(0.4))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(color)
                .child(dot)
                .child(word)
                .children(again.then(|| {
                    link(id, t("cleanup.tryAgain")).ml(r(0.25)).on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.retry(cx);
                    }))
                }))
                .into_any_element(),
        )
    }

    fn row(&self, i: usize, row: Row, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let Row { id, tile, title, detail, kids, status, size, disk, off, reason, checked } = row;
        let gone = self.steps.get(&id).is_some_and(|s| s.state == "done" || s.state == "gone");
        let seen = if gone { 0.5 } else if off { 0.55 } else { 1.0 };
        let locked = off || self.phase != Phase::Pick;
        let size = match size {
            Some(s) => {
                let text = fmt(s, disk);
                let (n, unit) = text.split_once(' ').unwrap_or((&text, ""));
                div().flex().items_baseline().gap(r(0.25)).child(n.to_owned()).child(div().text_color(c("txt3")).text_size(r(0.75)).font_weight(FontWeight::MEDIUM).child(unit.to_owned())).into_any_element()
            }
            None if disk => skeleton(self.turn(1.2, cx)).into_any_element(),
            None => "—".into_any_element(),
        };
        let status = div().flex().flex_none().items_center().gap(r(0.375)).text_size(r(0.75)).text_color(c("txt3")).child(status);
        let line = |d: Div| d.mt(r(0.125)).text_size(r(0.75)).text_color(c("txt3")).overflow_hidden().whitespace_nowrap().text_ellipsis();
        let text = div()
            .min_w_0()
            .opacity(seen)
            .child(one_line(title.clone()).text_size(r(0.875)).text_color(c("txt")).font_weight(FontWeight::SEMIBOLD))
            .child(line(div()).child(detail.el()))
            .children(kids.map(|k| line(div()).child(k)));
        div()
            .id(SharedString::from(format!("cu-row-{id}")))
            .role(Role::CheckBox)
            .aria_toggled(if checked { Toggled::True } else { Toggled::False })
            .aria_label(if reason.is_empty() { title } else { format!("{title}. {reason}") })
            .flex()
            .items_center()
            .gap(r(0.875))
            .min_h(r(3.5))
            .px(r(if narrow { 1.0 } else { 1.25 }))
            .py(r(0.625))
            .when(i > 0, |d| d.border_t_1().border_color(ca("accent", 0.08)))
            .when(checked, |d| d.bg(ca("accent", 0.075)))
            .when(!locked, |d| {
                d.tab_index(0).cursor_pointer().hover(|d| d.bg(ca("accent", if checked { 0.11 } else { 0.05 }))).focus_visible(|d| d.bg(ca("accent", 0.16))).on_click(cx.listener(move |this, _, _, cx| this.toggle(&id, cx)))
            })
            .child(check_box(checked, false, locked))
            .child(tile_box(2.0).border_1().border_color(if tile.0 == icons::FLAME { ca("red", 0.4) } else { ca("accent", 0.22) }).bg(cream(0.05)).opacity(seen).child(icon(tile.0, 1.05, tile.1)))
            .map(|d| if narrow { d.child(div().flex_1().min_w_0().flex().flex_col().gap(r(0.25)).child(text).child(status)) } else { d.child(text.flex_1()).child(status) })
            .child(div().flex().flex_none().justify_end().w(r(if narrow { 4.75 } else { 5.25 })).text_size(r(0.875)).font_family(mono()).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).opacity(seen).child(size))
            .into_any_element()
    }

    fn chat_row(&self, x: &Chat, cx: &mut Context<Self>) -> Row {
        let free = Self::chat_free(x);
        let status = self.step_of(&x.id, "end", cx).unwrap_or_else(|| match x.status.as_str() {
            "busy" => pill(t("cleanup.pill.working"), c("accent-soft")).into_any_element(),
            "waiting" => pill(t("cleanup.pill.needsYou"), c("amber")).into_any_element(),
            _ => div().into_any_element(),
        });
        let when = match (&x.blocker, x.status.as_str()) {
            (Some(b), _) => tp("cleanup.chat.blocked", &[("blocker", b)]),
            (_, "idle") => tp("cleanup.idleFor", &[("span", &span(x.idle_ms))]),
            (_, "busy") => t("cleanup.chat.working"),
            _ => t("cleanup.chat.waiting"),
        };
        let kids = (x.kids.len() > 1 || x.kids.first().is_some_and(|k| k.0 != x.ai)).then(|| x.kids.iter().map(|(n, b)| format!("{n} {}", fmt(*b, false))).collect::<Vec<_>>().join(" · "));
        let mut detail = Words::default().mark(&x.ai, c("txt2"), None).add(&format!(" · {}", x.folder));
        if let Some(w) = &x.wt {
            detail = detail.add(" · ").mark(&format!("⎇ {w}"), c("accent-soft"), None);
        }
        Row {
            id: x.id.clone(),
            tile: ai_icon(&x.ai_key),
            title: x.title.clone(),
            detail: detail.add(&format!(" · {when}")),
            kids,
            status,
            size: Some(x.mem),
            disk: false,
            off: !free,
            reason: if free { String::new() } else { when },
            checked: self.sel.contains(&x.id),
        }
    }

    fn prog_row(&self, p: &Prog, cx: &mut Context<Self>) -> Row {
        let locked = self.prog_locked(p);
        let port = |x: &u16| div().px(r(0.375)).border_1().border_color(ca("accent-soft", 0.45)).rounded(r(0.3)).font_family(mono()).text_size(r(0.6875)).text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).child(format!(":{x}"));
        let status = self.step_of(&p.id, "stop", cx).unwrap_or_else(|| match &p.note {
            _ if locked => worded(t("cleanup.prog.endsWithChat")),
            Some(n) => state(icons::WARN, c("amber"), n.clone()),
            None => div().flex().gap(r(0.25)).children(p.ports.iter().map(port)).into_any_element(),
        });
        let cpu = if p.busy == Some(true) { tp("cleanup.prog.busy", &[("cpu", &p.cpu.round().to_string())]) } else { tp("cleanup.prog.quiet", &[("span", &span(p.quiet_ms))]) };
        let folder = p.folder.clone().unwrap_or_default();
        let detail = match (&p.where_, p.chat.as_ref().and_then(|c| self.chat(c))) {
            (Some(w), _) => format!("{w} · {folder}"),
            (_, Some(o)) => tp("cleanup.prog.inChat", &[("title", &o.title), ("folder", &o.folder), ("cpu", &cpu)]),
            _ => tp("cleanup.prog.inTerminal", &[("folder", &folder), ("cpu", &cpu)]),
        };
        Row {
            id: p.id.clone(),
            tile: (prog_icon(p.kind.as_deref().unwrap_or_default()), c(if p.burn == Some(true) { "red-soft" } else { "accent-soft" })),
            title: p.name.clone().unwrap_or_default(),
            detail: Words::default().add(&detail),
            kids: p.extra.clone(),
            status,
            size: Some(p.mem),
            disk: false,
            off: locked,
            reason: String::new(),
            checked: self.sel.contains(&p.id) || locked,
        }
    }

    fn wt_row(&self, w: &Wt, cx: &mut Context<Self>) -> Row {
        let users = self.wt_users(w);
        let free = self.wt_free(w);
        let last = w.last_ms.map_or_else(|| t("cleanup.wt.lastUnknown"), |m| tp("cleanup.wt.lastChange", &[("ago", &ago(m))]));
        let mut detail = format!("{} · {last}", w.repo);
        let said = w.st.clone().unwrap_or_default();
        let held = |text: String| state(icons::IN_USE, c("txt3"), text);
        let (status, reason) = match w.state.as_str() {
            "gone" => (state(icons::CHECK, c("accent-soft"), t("cleanup.wt.gone")), String::new()),
            "locked" => (held(t("cleanup.wt.locked")), t("cleanup.wt.locked")),
            _ if w.detail.is_some() => {
                detail = format!("{} · {}", w.repo, w.detail.as_deref().unwrap_or_default());
                (held(t("cleanup.wt.inUse")), t("cleanup.wt.inUse"))
            }
            "checking" => (div().child(t("cleanup.wt.checking")).into_any_element(), t("cleanup.wt.checkingShort")),
            "unknown" => (state(icons::WARN, c("amber"), said.clone()), said),
            _ if !users.is_empty() && !free => {
                detail = format!("{} · {}", w.repo, tp("cleanup.wt.aiOpen", &[("ai", &users[0].ai)]));
                (held(t("cleanup.wt.inUse")), t("cleanup.wt.inUse"))
            }
            _ if !users.is_empty() => (worded(t("cleanup.wt.freeOnceEnds")), String::new()),
            "done" => (state(icons::CHECK, c("accent-soft"), said), String::new()),
            _ => (state(icons::WARN, c("amber"), said), String::new()),
        };
        Row {
            id: w.id.clone(),
            tile: (icons::BRANCH, c("accent-soft")),
            title: Self::wt_name(w),
            detail: Words::default().add(&detail),
            kids: None,
            status: self.step_of(&w.id, "trash", cx).unwrap_or(status),
            size: w.size.filter(|_| w.state != "gone"),
            disk: true,
            off: self.wt_off(w),
            reason,
            checked: self.sel.contains(&w.id) && free,
        }
    }

    fn group(&self, g: Group, narrow: bool, cx: &mut Context<Self>) -> Option<Div> {
        if g.rows.is_empty() {
            return None;
        }
        let pick = self.phase == Phase::Pick && !g.ids.is_empty();
        let on = g.ids.iter().filter(|i| self.sel.contains(*i)).count();
        let (all, some) = (pick && on == g.ids.len(), pick && on > 0 && on < g.ids.len());
        let (ids, title) = (g.ids, g.title);
        let tick = div()
            .id(g.key)
            .role(Role::CheckBox)
            .aria_toggled(if all { Toggled::True } else if some { Toggled::Mixed } else { Toggled::False })
            .aria_label(tp("cleanup.group.tickAll", &[("title", &lower(&title))]))
            .flex_none()
            .rounded(r(0.3))
            .child(check_box(all, some, !pick))
            .when(pick, |d| d.tab_index(0).cursor_pointer().focus_visible(|d| d.bg(ca("accent-soft", 0.6))).on_click(cx.listener(move |this, _, _, cx| this.toggle_group(ids.clone(), cx))));
        let head = div()
            .flex_1()
            .min_w_0()
            .child(div().text_color(c("hi")).text_size(r(0.9375)).font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().mt(r(0.125)).text_size(r(0.8125)).text_color(c("txt3")).child(g.sub));
        let sum = div().flex_none().text_size(r(0.75)).text_color(c("txt3")).child(g.sum);
        Some(
            div()
                .overflow_hidden()
                .rounded(r(1.0))
                .border_1()
                .border_color(hair())
                .bg(cream(0.035))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(r(0.875))
                        .px(r(if narrow { 1.0 } else { 1.25 }))
                        .pt(r(1.0))
                        .pb(r(0.875))
                        .child(tick)
                        .child(tile_box(2.25).bg(linear_gradient(155.0, linear_color_stop(c("accent-soft"), 0.1), linear_color_stop(c("accent"), 0.9))).child(icon(g.icon, 1.2, c("ink"))))
                        .child(head)
                        .child(sum),
                )
                .child(div().flex().flex_col().border_t_1().border_color(hair()).children(g.rows.into_iter().enumerate().map(|(i, row)| self.row(i, row, narrow, cx)))),
        )
    }

    fn groups(&self, d: &Data, narrow: bool, cx: &mut Context<Self>) -> Vec<Div> {
        let done = self.phase == Phase::Done;
        let ok = |id: &str| !done || self.steps.get(id).is_some_and(|s| s.state == "done" || s.state == "gone");
        let (cs, ps, _) = self.picked();
        let chat_mem: f64 = cs.iter().filter(|x| ok(&x.id)).map(|x| x.mem).sum();
        let prog_mem: f64 = ps.iter().filter(|x| ok(&x.id)).map(|x| x.mem).sum();
        let word = t(if done { "cleanup.sum.freed" } else { "cleanup.sum.frees" });
        let measuring = d.measuring || d.worktrees.iter().any(|w| w.state != "gone" && w.size.is_none());
        let trash = trash();
        let wts_sum = if measuring && !done {
            sum_of(div().h(r(1.2)).flex().items_center().child(skeleton(self.turn(1.2, cx))), t("cleanup.sum.measuring"))
        } else {
            group_sum(self.totals().1, true, if done { tp("cleanup.sum.inTrash", &[("trash", &trash)]) } else { t("cleanup.sum.ofDisk") })
        };
        let all = [
            Group {
                key: "g-chats",
                icon: icons::CHATS,
                title: t("cleanup.group.chats"),
                sub: t("cleanup.group.chatsSub"),
                ids: d.chats.iter().filter(|x| Self::chat_free(x)).map(|x| x.id.clone()).collect(),
                rows: d.chats.iter().map(|x| self.chat_row(x, cx)).collect(),
                sum: group_sum(chat_mem, false, word.clone()),
            },
            Group {
                key: "g-programs",
                icon: icons::GEAR,
                title: t("cleanup.group.programs"),
                sub: t("cleanup.group.programsSub"),
                ids: d.programs.iter().filter(|x| !self.prog_locked(x)).map(|x| x.id.clone()).collect(),
                rows: d.programs.iter().map(|x| self.prog_row(x, cx)).collect(),
                sum: group_sum(prog_mem, false, word),
            },
            Group {
                key: "g-worktrees",
                icon: icons::BRANCH,
                title: t("cleanup.group.worktrees"),
                sub: tp("cleanup.group.worktreesSub", &[("trash", &trash)]),
                ids: d.worktrees.iter().filter(|x| !self.wt_off(x)).map(|x| x.id.clone()).collect(),
                rows: d.worktrees.iter().map(|x| self.wt_row(x, cx)).collect(),
                sum: wts_sum,
            },
        ];
        all.into_iter().filter_map(|g| self.group(g, narrow, cx)).collect()
    }

    fn empty(&self, cx: &App) -> Div {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(r(0.5))
            .px(r(1.0))
            .pt(r(2.5))
            .pb(r(3.0))
            .rounded(r(1.0))
            .border_1()
            .border_color(hair())
            .bg(cream(0.035))
            .text_center()
            .child(planet(self.turn(9.0, cx)))
            .child(div().mt(r(0.5)).text_color(c("hi")).text_size(r(1.375)).font_weight(FontWeight::BOLD).child(t("cleanup.empty.title")))
            .child(div().max_w(r(30.0)).text_color(c("txt2")).text_size(r(0.9375)).child(tm("cleanup.empty.text", &[])))
    }

    fn hero(&self, m: &Mem, narrow: bool, cx: &mut Context<Self>) -> Div {
        let done = self.phase == Phase::Done;
        let (fine, out_of) = (m.pressure == "fine", m.pressure == "out");
        let k = c(if fine || done { "accent-soft" } else if out_of { "red" } else { "amber" });
        let eyebrow = |text: String| div().flex().items_center().min_h(r(1.5)).text_color(k).font_family(mono()).font_weight(FontWeight::BOLD).text_size(r(0.6875)).child(upper(&text));
        let big = |d: Div| d.text_size(r(if narrow { 1.375 } else { 1.625 })).line_height(relative(1.2)).font_weight(FontWeight::BOLD).text_color(c("hi"));
        let lead = |text: String| div().max_w(r(46.0)).text_size(r(0.9375)).text_color(c("txt2")).child(text);
        let hero = div()
            .relative()
            .overflow_hidden()
            .px(r(if narrow { 1.125 } else { 1.75 }))
            .pt(r(1.375))
            .pb(r(1.25))
            .rounded(r(1.25))
            .border_1()
            .border_color(hair())
            .bg(cream(0.035))
            .child(div().absolute().inset_0().rounded(r(1.25)).bg(linear_gradient(120.0, linear_color_stop(k.opacity(0.15), 0.0), linear_color_stop(k.opacity(0.0), 0.6))));
        if done {
            let trash = trash();
            let bad = self.steps.values().filter(|s| s.state == "bad" || s.state == "use").count();
            let mut text = if self.trashed > 0.0 { tp("cleanup.hero.trashed", &[("size", &fmt(self.trashed, true)), ("trash", &trash)]) } else { tp("cleanup.hero.noTrash", &[("trash", &trash)]) };
            if bad > 0 {
                text = format!("{text} {}", tp("cleanup.hero.bad", &[("count", &bad.to_string())]));
            }
            // The tick lands with a small bounce, a ring opening round it.
            let came = if cx.reduce_motion() { 1.0 } else { part(self.done_at, 100.0, 900.0) };
            let size = if came < 0.55 { mix(0.6, 1.06, out(came / 0.55)) } else { mix(1.06, 1.0, out((came - 0.55) / 0.45)) };
            let glow = BoxShadow { color: ca("accent", 0.7 * (1.0 - came)), offset: Point::default(), blur_radius: px(0.0), spread_radius: px(12.0 * came), inset: false };
            let ring = div()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(r(3.25))
                .child(div().flex().items_center().justify_center().size(r(3.25 * size)).rounded_full().shadow(vec![glow]).bg(linear_gradient(145.0, linear_color_stop(c("accent-soft"), 0.1), linear_color_stop(c("accent"), 0.95))).child(icon(icons::CHECK, 1.5, c("ink")).opacity(part(self.done_at, 180.0, 320.0))));
            return hero.child(
                div().relative().flex().items_center().gap(r(1.125)).child(ring).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(eyebrow(t("cleanup.hero.doneEyebrow")))
                        .child(big(div()).child(Words::default().sized("cleanup.hero.freed", &[], &fmt(self.freed, false), c("hi")).el()))
                        .child(lead(text).mt(r(0.375)))
                        .child(lead(tm("cleanup.hero.diskClears", &[])).mt(r(0.25)).text_size(r(0.8125)).text_color(c("txt3"))),
                ),
            )
            .child(self.meter(m, narrow));
        }
        let some = self.chats().iter().any(Self::chat_free) || !self.progs().is_empty() || !self.wts().is_empty();
        let (title, badge) = if fine { ("fine", "badgeFine") } else if out_of { ("out", "badgeOut") } else { ("low", "badgeLow") };
        let text = if fine { tm(if some { "cleanup.hero.fineSome" } else { "cleanup.hero.fineNone" }, &[]) } else { tm("cleanup.hero.swapped", &[("size", &fmt(m.swap, false))]) };
        let press = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(r(0.4))
            .h(r(1.5))
            .px(r(0.625))
            .rounded_full()
            .border_1()
            .border_color(k.opacity(0.45))
            .bg(k.opacity(0.13))
            .font_family(sans())
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(r(0.75))
            .child(div().size(r(0.5)).rounded_full().bg(k))
            .child(t(&format!("cleanup.hero.{badge}")));
        let mut others = Words::default();
        if !m.others.is_empty() {
            others = others.add(&t("cleanup.hero.otherApps")).add(" ");
            for (i, (name, bytes)) in m.others.iter().enumerate() {
                others = others.add(if i > 0 { " · " } else { "" }).mark(name, c("txt2"), Some(FontWeight::SEMIBOLD)).add(&format!(" {}", fmt(*bytes, false)));
            }
            others = others.add(". ");
        }
        let monitor = link("cu-am", t(if cfg!(windows) { "cleanup.openAm.win" } else { "cleanup.openAm.mac" })).on_click(cx.listener(|_, _, _, cx| host(cx).open_activity_monitor()));
        hero.child(div().relative().child(eyebrow(t("cleanup.memory")).child(div().flex_1()).child(press)))
            .child(big(div().relative()).mt(r(0.5)).mb(r(0.375)).child(tm(&format!("cleanup.hero.{title}"), &[])))
            .child(lead(text).relative())
            .child(self.meter(m, narrow))
            .child(div().relative().mt(r(0.75)).flex().flex_wrap().gap_x(r(0.35)).text_size(r(0.8125)).text_color(c("txt3")).child(div().max_w_full().child(others.add(&t("cleanup.hero.neverCloses")).el())).child(monitor))
    }

    /// Memory as a box (RAM); what didn't fit, past its wall, on the disk. Proportional; the numbers are measured.
    fn meter(&self, m: &Mem, narrow: bool) -> Div {
        let ram = m.ram.max(1.0);
        let f = if m.orb + m.oth > 0.0 { (m.appc / (m.orb + m.oth)).min(1.0) } else { 1.0 };
        let [orb, oth, sys] = [m.orb * f, m.oth * f, m.sys.max(0.0)].map(|p| (p / ram) as f32);
        let swapped = m.swap >= GIB;
        let wide = if swapped { (ram / (ram + m.swap.min(ram))) as f32 } else { 1.0 };
        // Lighter stripes over the orange, from its right end: what the ticks would free.
        let (from, to, since) = self.pick;
        let picked = mix(from, to, out(part(since, 0.0, 220.0)));
        let k = c(if m.pressure == "out" { "red" } else if m.pressure == "fine" { "accent-soft" } else { "amber" });
        let grey = [c("txt3").opacity(0.62), c("dim").opacity(0.55)];
        let bar = |share: f32| div().relative().h_full().w(relative(share)).flex_none();
        let ram_box = div()
            .flex()
            .gap(px(2.0))
            .h_full()
            .w(relative(wide))
            .flex_none()
            .overflow_hidden()
            .rounded(r(0.5))
            .bg(cream(0.06))
            .child(bar(orb).bg(down(c("accent-soft"), c("accent"))).when(picked > 0.0, |d| {
                d.child(div().absolute().top_0().bottom_0().right_0().w(relative(picked)).bg(cream(0.16)).border(px(1.5)).border_color(c("hi")).child(div().size_full().bg(pattern_slash(cream(0.55), 4.0, 4.0))))
            }))
            .child(bar(oth).bg(grey[0]))
            .child(bar(sys).bg(grey[1]));
        let note = |d: Div| d.absolute().bottom(relative(1.0)).whitespace_nowrap().text_size(r(0.6875)).font_weight(FontWeight::SEMIBOLD);
        let mut track = div().relative().flex().items_stretch().h(r(1.5)).child(ram_box);
        if swapped {
            let size = fmt(m.ram, false);
            let label = if narrow { size } else { format!("{size} · {}", tm("cleanup.meter.all", &[])) };
            track = track
                .child(div().relative().flex_none().w(px(2.0)).mx(r(0.375)).my(r(-0.5)).rounded(px(1.0)).bg(c("txt2")).child(note(div()).right(r(0.375)).mb(r(0.2)).text_color(c("txt3")).child(label)))
                .child(div().relative().flex_1().h_full().rounded_r(r(0.5)).border_1().border_color(k.opacity(0.55)).bg(k.opacity(0.16)).child(div().size_full().bg(pattern_slash(k.opacity(0.45), 4.8, 4.8))).child(note(div()).left_0().mb(r(0.7)).text_color(k).child(t("cleanup.legend.disk"))));
        }
        let freed = self.totals().0.min(m.orb);
        if self.phase == Phase::Pick && freed > 0.0 {
            let tag = div().flex_none().px(r(0.5)).py(r(0.125)).rounded_full().bg(c("hi")).text_color(c("ink")).font_family(mono()).text_size(r(0.75)).font_weight(FontWeight::BOLD).whitespace_nowrap().child(format!("−{}", fmt(freed, false)));
            track = track.child(div().absolute().bottom(relative(1.0)).mb(r(0.4)).left(relative(orb * wide * (1.0 - picked / 2.0))).w(px(0.0)).flex().justify_center().child(tag));
        }
        let os = if cfg!(windows) { "Windows" } else { "macOS" };
        let item = |dot: Div, name: String, v: f64| div().flex().items_center().gap(r(0.4)).child(dot.size(r(0.625)).rounded(r(0.2))).child(name).child(div().text_color(c("hi")).font_family(mono()).font_weight(FontWeight::SEMIBOLD).child(fmt(v, false)));
        let mut spoken = tp("cleanup.meter.aria", &[("orb", &fmt(m.orb, false)), ("oth", &fmt(m.oth, false)), ("os", os), ("sys", &fmt(m.sys, false))]);
        if swapped {
            spoken = format!("{spoken}, {}", tp("cleanup.meter.ariaDisk", &[("size", &fmt(m.swap, false))]));
        }
        div()
            .relative()
            .mt(r(2.5))
            .child(div().id("cu-meter").role(Role::Image).aria_label(spoken).child(track))
            .child(
                div()
                    .mt(r(0.875))
                    .flex()
                    .flex_wrap()
                    .gap_x(r(1.375))
                    .gap_y(r(0.5))
                    .text_size(r(0.8125))
                    .text_color(c("txt2"))
                    .child(item(div().bg(c("accent")), t("cleanup.legend.orb"), m.orb))
                    .child(item(div().bg(grey[0]), t("cleanup.legend.oth"), m.oth))
                    .child(item(div().bg(grey[1]), os.into(), m.sys))
                    .child(item(div().border_1().border_color(cream(0.3)), t("cleanup.legend.free"), m.free))
                    .when(swapped, |d| d.child(item(div().bg(k.opacity(0.7)), t("cleanup.legend.disk"), m.swap))),
            )
    }

    fn bar(&self, cx: &mut Context<Self>) -> Div {
        let failed = |id: &String| self.steps.get(id).filter(|s| s.state == "bad" || s.state == "use");
        let bold = |text: String| Words::default().mark(&text, c("hi"), Some(FontWeight::SEMIBOLD)).add(" ");
        let mut share = 0.0;
        let (words, acts) = match self.phase {
            Phase::Run => {
                let done = self.plan.iter().filter(|id| self.steps.get(*id).is_some_and(|s| s.state != "now")).count();
                share = done as f32 / self.plan.len().max(1) as f32;
                let halt = act("cu-halt", t("cleanup.bar.halt"), Look::Plain).on_click(cx.listener(|this, _, _, _| {
                    if let Some(e) = &this.engine {
                        e.halt();
                    }
                }));
                (bold(t("cleanup.bar.cleaning")).add(&tp("cleanup.bar.progress", &[("done", &done.to_string()), ("total", &self.plan.len().to_string())])), vec![halt, off(act("cu-busy", t("cleanup.bar.cleaningBtn"), Look::Main))])
            }
            Phase::Done => {
                let bad = self.plan.iter().filter(|id| failed(id).is_some()).count();
                let good = (self.plan.len() - bad).to_string();
                let words = if bad > 0 {
                    let why = self.plan.iter().filter_map(failed).find(|s| !s.text.is_empty()).map_or_else(|| t("cleanup.tryLater"), |s| s.text.clone());
                    bold(tp("cleanup.bar.partial", &[("ok", &good), ("total", &self.plan.len().to_string())])).add(&why)
                } else {
                    bold(t("cleanup.bar.done")).add(&tp("cleanup.bar.doneRest", &[("count", &good)]))
                };
                let log = act("cu-log", t("cleanup.bar.showLog"), Look::Plain).child(icon(icons::LOG, 0.9, c("txt"))).on_click(cx.listener(|_, _, _, cx| host(cx).show_log(&orbiterm_engine::cleanup::log_file())));
                let back = act("cu-back", t("cleanup.bar.back"), if bad > 0 { Look::Plain } else { Look::Main }).on_click(cx.listener(|this, _, window, cx| this.back(window, cx)));
                let again = (bad > 0).then(|| act("cu-retry", t("cleanup.tryAgain"), Look::Main).on_click(cx.listener(|this, _, _, cx| this.retry(cx))));
                (words, [Some(log), Some(back), again].into_iter().flatten().collect())
            }
            Phase::Pick => {
                let (mem, disk, n) = self.totals();
                let trash = trash();
                let ws = self.picked().2;
                let words = if n > 0 {
                    let mut words = Words::default().mark(&tp("cleanup.bar.ticked", &[("count", &n.to_string())]), c("hi"), Some(FontWeight::SEMIBOLD));
                    if mem > 0.0 {
                        words = words.add(" · ").sized("cleanup.bar.frees", &[], &fmt(mem, false), c("accent-soft"));
                    }
                    if ws.iter().any(|w| w.size.is_none()) {
                        words = words.add(" · ").add(&tp("cleanup.bar.wtsMeasuring", &[("count", &ws.len().to_string()), ("trash", &trash)]));
                    } else if !ws.is_empty() {
                        words = words.add(" · ").sized("cleanup.bar.wtsTrash", &[("trash", &trash)], &fmt(disk, true), c("accent-soft"));
                    }
                    words
                } else {
                    bold(t("cleanup.bar.nothing")).add(&t("cleanup.bar.tickHint"))
                };
                let go = act("cu-confirm", t("cleanup.cleanUp"), Look::Main);
                (words, vec![if n > 0 { go.on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx))) } else { off(go) }])
            }
        };
        let veil = |a: f32| ca("panel", a);
        div()
            .relative()
            .flex_none()
            .border_t_1()
            .border_color(hair())
            .bg(veil(0.72))
            .child(div().absolute().left_0().right_0().bottom(relative(1.0)).h(r(1.5)).bg(down(veil(0.0), veil(0.7))))
            .children((share > 0.0).then(|| div().absolute().left_0().top(px(-1.0)).h(px(2.0)).w(relative(share)).bg(linear_gradient(90.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0)))))
            .child(
                div()
                    .w_full()
                    .max_w(r(68.0))
                    .mx_auto()
                    .flex()
                    .items_center()
                    .gap(r(1.0))
                    .min_h(r(4.0))
                    .px(r(2.25))
                    .py(r(0.75))
                    .child(div().flex_1().min_w_0().text_size(r(0.875)).text_color(c("txt2")).child(words.el()))
                    .child(div().flex().flex_none().gap(r(0.5)).children(acts)),
            )
    }
}

impl Render for CleanupPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Its tab came to the front again.
        self.look(true);
        // A summary closed by a click beside it.
        if self.sheet && !layer::has_sheet(window, cx) {
            self.sheet_closed(cx);
        }
        let frame = div()
            .id("cleanup")
            .size_full()
            .track_focus(&self.focus)
            .key_context("Cleanup")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key(ev, window, cx)))
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                if this.moved.elapsed() > Duration::from_secs(10) {
                    this.moved = Instant::now();
                    cx.notify();
                }
            }))
            .font_family(sans())
            .p(px(8.0));
        let Some(d) = self.data.clone() else {
            return frame.child(panel(t("cleanup.tag"), "…").size_full()).into_any_element();
        };
        let share = if self.phase == Phase::Pick && d.mem.orb > 0.0 { (self.totals().0.min(d.mem.orb) / d.mem.orb) as f32 } else { 0.0 };
        if share != self.pick.1 {
            let now = mix(self.pick.0, self.pick.1, out(part(self.pick.2, 0.0, 220.0)));
            self.pick = (if cx.reduce_motion() { share } else { now }, share, Instant::now());
        }
        let empty = self.phase == Phase::Pick && !d.chats.iter().any(Self::chat_free) && d.programs.is_empty() && d.worktrees.is_empty();
        let measuring = d.worktrees.iter().any(|w| w.state != "gone" && w.size.is_none());
        let ms = |i: Instant| i.elapsed().as_millis();
        if !cx.reduce_motion() {
            if ms(self.opened) < 400 || ms(self.pick.2) < 220 || (self.phase == Phase::Done && ms(self.done_at) < 1000) {
                window.request_animation_frame();
            } else if window.is_window_active() && (self.phase == Phase::Run || ((measuring || empty) && ms(self.moved) < 20_000)) {
                self.tick = Some(slowly(cx));
            }
        }
        let narrow = self.width > px(0.0) && self.width < r(46.0).to_pixels(window.rem_size());
        let mut parts = vec![self.hero(&d.mem, narrow, cx)];
        if empty { parts.push(self.empty(cx)) } else { parts.extend(self.groups(&d, narrow, cx)) }
        let parts = parts.into_iter().enumerate().map(|(i, el)| {
            let up = if cx.reduce_motion() { 1.0 } else { bezier(0.22, 1.0, 0.36, 1.0, part(self.opened, i as f32 * 40.0, 260.0)) };
            div().relative().top(r(0.5 * (1.0 - up))).opacity(up).when(i > 0, |d| d.mt(r(1.25))).child(el)
        });
        let status = if d.mem.pressure == "fine" { t("cleanup.meta.fine") } else { tp("cleanup.meta.swap", &[("size", &fmt(d.mem.swap, false))]) };
        let listed = d.chats.len() + d.programs.len() + d.worktrees.len();
        let meta = if empty { t("cleanup.meta.tidy") } else { tp("cleanup.meta.listed", &[("count", &listed.to_string()), ("status", &status)]) };
        let page = cx.weak_entity();
        let measure = canvas(
            move |b, _, cx| {
                let _ = page.update(cx, |p, cx| {
                    if p.width != b.size.width {
                        p.width = b.size.width;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| (),
        );
        let (side, top) = if narrow { (1.0, 1.25) } else { (2.25, 1.75) };
        let inner = div().w_full().max_w(r(68.0)).mx_auto().px(r(side)).pt(r(top)).pb(r(2.5)).text_size(r(0.875)).line_height(relative(1.45)).children(parts);
        let scroll = div().id("cu-scroll").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).child(inner);
        let bar = (!empty).then(|| self.bar(cx));
        frame
            .child(
                panel(t("cleanup.tag"), meta)
                    .size_full()
                    .child(div().relative().flex().flex_col().flex_1().min_h_0().child(measure.absolute().size_full()).child(scroll).children(bar))
                    .child(div().id("cu-live").role(Role::Status).aria_label(self.said.clone()).absolute().size(px(1.0))),
            )
            .into_any_element()
    }
}

// ---------- the summary ----------

/// Every item by name, before anything happens. Esc or a click beside it cancels; Enter starts only from the button itself.
pub(crate) struct Summary {
    page: WeakEntity<CleanupPage>,
    text: SheetText,
    /// What it names: this and nothing else is ended.
    items: Vec<RunItem>,
    focus: FocusHandle,
    go: FocusHandle,
}

impl Summary {
    pub(crate) fn new(page: WeakEntity<CleanupPage>, text: SheetText, items: Vec<RunItem>, cx: &mut Context<Self>) -> Self {
        Summary { page, text, items, focus: cx.focus_handle(), go: cx.focus_handle().tab_index(0).tab_stop(true) }
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let _ = self.page.update(cx, |p, cx| p.close_sheet(window, cx));
    }

    fn run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items = std::mem::take(&mut self.items);
        let _ = self.page.update(cx, |p, cx| p.run(items, window, cx));
    }
}

impl Focusable for Summary {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.go.clone()
    }
}

impl Render for Summary {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let line = |(name, about, size): &(String, String, String), warn: bool| {
            div()
                .flex()
                .items_baseline()
                .gap(r(0.5))
                .min_w_0()
                .text_size(r(0.8125))
                .child(one_line(name.clone()).text_color(c("txt")).font_weight(FontWeight::SEMIBOLD))
                .child(div().flex_none().text_size(r(0.75)).text_color(c(if warn { "amber" } else { "txt3" })).child(about.clone()))
                .child(div().flex_1())
                .child(div().flex_none().text_size(r(0.75)).font_family(mono()).text_color(c("txt3")).child(size.clone()))
        };
        let list = div().id("cu-list").flex().flex_col().gap(r(0.875)).min_h_0().overflow_y_scroll().children(self.text.sections.iter().map(|s| {
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(r(0.375))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .font_family(mono())
                        .text_size(r(0.6875))
                        .child(div().text_color(c("txt2")).font_weight(FontWeight::BOLD).child(upper(&s.title)))
                        .child(div().text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).child(s.sum.clone())),
                )
                .child(div().flex().flex_col().gap(r(0.1875)).px(r(0.75)).py(r(0.375)).rounded(r(0.5)).border_1().border_color(ca("accent", 0.18)).bg(black().opacity(0.22)).children(s.items.iter().zip(&s.warn).map(|(item, warn)| line(item, *warn))))
        }));
        let notes = div().flex().flex_col().flex_none().gap(r(0.375)).mt(r(1.0)).pt(r(0.75)).border_t_1().border_color(ca("accent", 0.18)).children(self.text.notes.iter().map(|(svg, text, warn)| {
            let (ink, color) = if *warn { (c("amber"), c("amber")) } else { (c("accent-soft"), c("txt3")) };
            let strong = if *warn { c("hi") } else { c("txt2") };
            div().flex().items_start().gap(r(0.5)).text_size(r(0.75)).text_color(color).child(icon(svg, 0.875, ink).mt(r(0.1))).child(div().flex_1().min_w_0().child(Words::default().html(text, strong).el()))
        }));
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(r(0.75))
            .mb(r(1.0))
            .child(tile_box(2.25).rounded(r(0.7)).bg(linear_gradient(155.0, linear_color_stop(c("accent-soft"), 0.1), linear_color_stop(c("accent"), 0.9))).child(icon(icons::SPARKLE, 1.2, c("ink"))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_color(c("hi")).text_size(r(0.9375)).font_weight(FontWeight::SEMIBOLD).child(self.text.title.clone()))
                    .child(one_line(self.text.sub.clone()).mt(r(0.1)).text_size(r(0.8125)).text_color(c("txt3"))),
            );
        let go = act("cu-run", t("cleanup.sheet.run"), Look::Main).track_focus(&self.go).child(div().font_family(mono()).text_size(r(0.75)).opacity(0.7).child("↩")).on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
            // Enter has its own rule, below: a held one never starts it.
            if !matches!(ev, ClickEvent::Keyboard(k) if k.button == KeyboardButton::Enter) {
                this.run(window, cx);
            }
        }));
        let (focus, trap) = (self.focus.clone(), self.focus.clone());
        let card = div()
            .id("cu-sheet")
            .role(Role::Dialog)
            .aria_label(self.text.title.clone())
            .track_focus(&focus)
            .key_context("CleanupSheet")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                if k.key == "enter" && this.go.is_focused(window) {
                    cx.stop_propagation();
                    if !ev.is_held && !k.modifiers.modified() {
                        this.run(window, cx);
                    }
                }
            }))
            .flex()
            .flex_col()
            .w(r(34.0))
            .max_w_full()
            .max_h_full()
            .min_h_0()
            .px(r(1.25))
            .pt(r(1.125))
            .pb(r(1.0))
            .rounded(px(14.0))
            .border_1()
            .border_color(ca("accent", 0.42))
            .bg(c("panel"))
            .shadow_lg()
            .font_family(sans())
            .line_height(relative(1.45))
            .child(head)
            .child(list)
            .child(notes)
            .child(div().flex().flex_none().justify_end().gap(r(0.5)).mt(r(1.125)).child(act("cu-cancel", t("cleanup.cancel"), Look::Plain).on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)))).child(go));
        gpui_base::FocusTrapElement::focus_trap(card, "cu-trap", &trap)
    }
}
