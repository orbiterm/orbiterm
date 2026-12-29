//! How Clean Up is drawn (cleanup.css): the picture of memory, the groups with their rows, the bar at the bottom and the summary
//! that names every item before anything ends. Sizes are the style sheet's rem.

use crate::cleanup_page::{Chat, CleanupPage, Data, GIB, Mem, Phase, Prog, Wt, ago, fmt, span, tm, trash};
use crate::host::host;
use crate::icons;
use crate::motion::{bezier, mix, out, part, slowly};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_model::util::lower;
use orbiterm_ui::controls::{Look, off, pill};
use orbiterm_ui::shape::{self, upper};
use orbiterm_ui::{c, ca, layer, mono, one_line, panel};
use std::time::{Duration, Instant};
use crate::cleanup_parts::*;

/// What a row shows, whatever it is of.
struct Row {
    id: String,
    tile: (&'static str, Hsla),
    title: String,
    detail: Words,
    /// The second line of small print: (what, its number in mono).
    kids: Option<Vec<(String, Option<String>)>>,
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

pub(crate) fn tile_box(size: f32) -> Div {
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
            .children(kids.map(|k| {
                let parts = k.into_iter().enumerate().map(|(i, (name, number))| {
                    div()
                        .flex()
                        .flex_none()
                        .whitespace_nowrap()
                        .children((i > 0).then(|| div().child(" \u{b7} ")))
                        .child(name)
                        .children(number.map(|n| div().flex().whitespace_nowrap().child(" ").child(div().text_color(c("txt2")).font_family(mono()).text_size(r(0.75 * 0.92)).child(n))))
                });
                line(div()).flex().children(parts)
            }));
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
        let kids = (x.kids.len() > 1 || x.kids.first().is_some_and(|k| k.0 != x.ai)).then(|| x.kids.iter().map(|(n, b)| (n.clone(), Some(fmt(*b, false)))).collect::<Vec<_>>());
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
            kids: p.extra.clone().map(|e| vec![(e, None)]),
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
        let eyebrow = |text: String| div().flex().items_center().min_h(r(1.5)).text_color(k).font_family(mono()).font_weight(FontWeight::BOLD).text_size(r(0.6875)).child(shape::spaced(&upper(&text), 0.14, r(0.6875)));
        let big = |d: Div| d.text_size(r(if narrow { 1.375 } else { 1.625 })).line_height(relative(1.2)).font_weight(FontWeight::BOLD).text_color(c("hi"));
        let lead = |text: String| div().max_w(r(46.0)).text_size(r(0.9375)).text_color(c("txt2")).child(text);
        let hero = div()
            .relative()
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
                        .child(big(div()).child(Words::default().sized("cleanup.hero.freed", &[], &fmt(self.freed, false), c("hi")).el_runs(sans(), FontWeight::BOLD, c("hi"))))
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
        let monitor = link("cu-am", t(if cfg!(windows) { "cleanup.openAm.win" } else { "cleanup.openAm.mac" })).on_click(cx.listener(|_, _, _, cx| host(cx).open_activity_monitor(cx)));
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
                d.child(div().absolute().top_0().bottom_0().right_0().w(relative(picked)).bg(cream(0.16)).border(px(1.5)).border_color(c("hi")).child(div().size_full().bg(pattern_slash(cream(0.55), 5.66, 5.66))))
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
                .child(div().relative().flex_1().h_full().rounded_r(r(0.5)).border_1().border_color(k.opacity(0.55)).bg(k.opacity(0.16)).child(div().size_full().bg(pattern_slash(k.opacity(0.45), 6.8, 6.8))).child(note(div()).left_0().mb(r(0.7)).text_color(k).child(t("cleanup.legend.disk"))));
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
                    .when(swapped, |d| d.child(item(div().overflow_hidden().bg(k.opacity(0.25)).child(div().size_full().bg(pattern_slash(k.opacity(0.8), 2.83, 2.83))), t("cleanup.legend.disk"), m.swap))),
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
                    .child(div().flex_1().min_w_0().text_size(r(0.875)).text_color(c("txt2")).child(words.el_runs(sans(), FontWeight::NORMAL, c("txt2"))))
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
            .font_family(sans());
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
        let inner = div().w_full().max_w(r(68.0)).mx_auto().px(r(side)).pt(r(top)).pb(r(2.5)).text_size(r(0.875)).line_height(relative(1.35)).children(parts);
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
