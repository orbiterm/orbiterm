//! Clean Up's groups and their rows (cleanup.css `.cu-group`, `.cu-row`).

use crate::cleanup_own as own;
use crate::cleanup_page::{CleanupPage, Phase, ago, fmt, span, trash};
use crate::cleanup_parts::*;
use crate::icons;
use crate::motion::{mix, out, part};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::i18n::lower;
use orbiterm_base::{t, tp};
use orbiterm_engine::cleanup::{Chat, List, Program, Worktree};
use orbiterm_ui::hand::{self, Pieces, State};
use orbiterm_ui::scope::cpx;
use orbiterm_ui::shape::{self, badge_ink};
use orbiterm_ui::{c, ca, mono, one_line, sysmono};

/// What a row shows, whatever it is of.
struct Row {
    id: String,
    tile: (&'static str, Hsla),
    title: String,
    detail: Words,
    /// The second line of small print: (what, its number).
    kids: Vec<(String, Option<String>)>,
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
    /// The number and the word under it.
    sum: (AnyElement, String),
}

fn group_sum(v: f64, disk: bool, word: String) -> (AnyElement, String) {
    let word = if v > 0.0 { word } else { t("cleanup.sum.nothing") };
    sum_of(div().child(if v > 0.0 { fmt(v, disk) } else { "—".into() }), word)
}

fn sum_of(number: Div, word: String) -> (AnyElement, String) {
    (number.text_color(c(hand::either("accent-soft", "accent"))).font_family(sysmono()).font_weight(FontWeight::SEMIBOLD).text_size(r(hand::either(1.0, 0.8125))).line_height(r(1.125)).into_any_element(), word)
}

/// An icon and a word, for what a row's worktree is.
fn state(svg: &'static str, color: Hsla, text: String) -> AnyElement {
    div().flex().items_center().gap(r(0.375)).text_color(color).child(icon(svg, hand::either(0.875, 1.0), color)).child(text).into_any_element()
}

fn worded(text: String) -> AnyElement {
    div().text_color(c(hand::either("dim", "txt3"))).when(!hand::own(), |d| d.italic()).child(text).into_any_element()
}

/// What needs a look first.
fn warn() -> Hsla {
    c(hand::either("amber", "warn"))
}

/// `.pill` in a row.
fn pill(key: &str, color: Hsla) -> Div {
    div().flex_none().px(cpx(5.0)).border_1().text_color(color).font_family(mono()).text_size(r(0.6875)).line_height(relative(1.4)).child(shape::spaced(&t(key), 0.05))
}

impl CleanupPage {
    fn step_of(&self, id: &str, verb: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        let st = self.steps.get(id)?;
        let words = match verb {
            "end" => [t("cleanup.step.ending"), t("cleanup.step.ended"), t("cleanup.step.didntStop")],
            "stop" => [t("cleanup.step.stopping"), t("cleanup.step.stopped"), t("cleanup.step.didntStop")],
            _ => [t("cleanup.step.moving"), tp("cleanup.step.inTrash", &[("trash", &trash())]), t("cleanup.step.couldntMove")],
        };
        let [now, done, bad] = words;
        let dot = |line: Hsla, ink: Hsla, sign: &'static str, size: f32, weight: f32| div().flex().flex_none().items_center().justify_center().size(r(1.0)).rounded_full().border(cpx(1.5)).border_color(line).text_color(ink).text_size(r(size)).font_weight(FontWeight(weight)).child(sign);
        let good = |word| {
            if hand::own() {
                return (c("accent"), own::step(true).into_any_element(), word);
            }
            // The tick lands a little too large.
            let came = if cx.reduce_motion() { 1.0 } else { part(st.at, 0.0, 240.0) };
            let size = if came < 0.6 { mix(0.6, 1.04, out(came / 0.6)) } else { mix(1.04, 1.0, (came - 0.6) / 0.4) };
            let mark = dot(c("accent-soft"), c("ink"), "\u{2713}", 0.6 * size, 700.0).size(r(size)).bg(c("accent-soft"));
            (c("accent-soft"), div().flex().flex_none().items_center().justify_center().size(r(1.0)).child(mark).into_any_element(), word)
        };
        let failed = |word| (c("red-soft"), if hand::own() { own::step(false) } else { dot(c("red"), c("red"), "\u{2715}", 0.55, 800.0) }.into_any_element(), word);
        let (color, dot, word) = match st.state {
            "now" if hand::own() => (hand::on(), hand::turning(SharedString::from(format!("now-{id}")), hand::on(), cx).into_any_element(), now),
            "now" => (c("hi"), spinner(self.turn(0.8, cx)).into_any_element(), now),
            "done" => good(done),
            "gone" => good(t("cleanup.step.alreadyGone")),
            "use" => failed(t("cleanup.step.stillInUse")),
            _ => failed(bad),
        };
        let again = self.phase == Phase::Done && !matches!(st.state, "now" | "done" | "gone");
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

    fn row(&self, i: usize, last: bool, row: Row, narrow: bool, cx: &mut Context<Self>) -> AnyElement {
        let Row { id, tile, title, detail, kids, status, size, disk, off, reason, checked } = row;
        let gone = self.steps.get(&id).is_some_and(|s| s.state == "done" || s.state == "gone");
        let seen = if gone { 0.5 } else if off { 0.55 } else { 1.0 };
        let locked = off || self.phase != Phase::Pick;
        let size = match size {
            Some(s) => {
                let text = fmt(s, disk);
                let (n, unit) = text.split_once(' ').unwrap_or((&text, ""));
                div().flex().items_baseline().child(format!("{n} ")).child(div().text_color(c("txt3")).text_size(r(0.75)).font_weight(FontWeight::MEDIUM).child(unit.to_owned())).into_any_element()
            }
            None if disk => skeleton(cx).into_any_element(),
            None => "—".into_any_element(),
        };
        let status = div().flex().flex_none().items_center().gap(r(0.375)).text_size(r(0.75)).text_color(c("txt3")).child(status);
        let line = |d: Div| d.mt(r(0.125)).text_size(r(0.75)).text_color(c("txt3")).overflow_hidden().whitespace_nowrap().text_ellipsis();
        let text = div()
            .min_w_0()
            .opacity(seen)
            .child(one_line(title.clone()).text_size(r(hand::either(0.875, 0.8125))).text_color(c("txt")).font_weight(FontWeight::SEMIBOLD))
            .child(line(div()).child(detail.el()))
            .when(!kids.is_empty(), |d| {
                let parts = kids.into_iter().enumerate().flat_map(|(i, (name, number))| {
                    let words = format!("{}{name}{}", if i > 0 { " · " } else { "" }, if number.is_some() { " " } else { "" });
                    [Some(div().flex_none().child(words)), number.map(|n| div().flex_none().text_color(c("txt2")).font_family(sysmono()).text_size(r(0.75 * 0.92)).relative().top(cpx(-1.0)).child(n))]
                });
                d.child(line(div()).flex().items_baseline().children(parts.flatten()))
            });
        let tick = check_box(checked, false, locked).when(hand::own() && !locked, |d| d.group_hover("cu-row", |s| s.text_color(hand::on())));
        let toggled = if checked { Toggled::True } else { Toggled::False };
        let name = if reason.is_empty() { title } else { format!("{title}. {reason}") };
        let row_id = SharedString::from(format!("cu-row-{id}"));
        let tick = if locked {
            tick.id(SharedString::from(format!("cu-tick-{id}"))).role(Role::CheckBox).aria_toggled(toggled).aria_label(name)
        } else {
            let id = id.clone();
            tickable(SharedString::from(format!("cu-tick-{id}")), toggled, name, tick, cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.toggle(&id, cx);
            }))
        };
        div()
            .id(row_id)
            .text_selectable(true)
            .flex()
            .items_center()
            .gap(r(0.875))
            .min_h(r(hand::either(3.5, 3.0)))
            .px(r(if narrow { 1.0 } else { 1.25 }))
            .py(r(hand::either(0.625, 0.375)))
            .map(|d| {
                if hand::own() {
                    let mark = || div().absolute().left_0().top_0().bottom_0().w(cpx(2.0)).bg(c("accent"));
                    return d.relative().group("cu-row").when(checked, |d| d.child(mark()));
                }
                d.when(i > 0, |d| d.border_t_1().border_color(hand::rim(0.08))).when(last, |d| d.rounded_b(r(1.0))).when(checked, |d| d.bg(hand::pick(0.075)))
            })
            .transition(orbiterm_ui::motion::ms(120).only(&[Fading::Background]).calm())
            .when(!locked, |d| d.cursor(shape::pointer()).when(!checked || hand::own(), |d| d.hover(|d| d.bg(hand::touch(0.05)))).on_click(cx.listener(move |this, _, _, cx| this.toggle(&id, cx))))
            .child(tick)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(r(hand::either(2.0, 1.5)))
                    .rounded(r(0.6))
                    .when(!hand::own(), |d| d.bg(cream(0.05)).shadow(vec![inside(if tile.1 == c("red-soft") { ca("red", 0.4) } else { ca("accent", 0.22) }, 0.0, 1.0)]))
                    .opacity(seen)
                    .child(icon(tile.0, hand::either(1.05, 1.0), tile.1)),
            )
            .map(|d| if narrow { d.child(div().flex_1().min_w_0().flex().flex_col().items_start().gap(r(0.25)).child(text.max_w_full()).child(status)) } else { d.child(text.flex_1()).child(status) })
            .child(div().flex().flex_none().justify_end().w(r(if narrow { 4.75 } else { 5.25 })).text_size(r(hand::either(0.875, 0.75))).font_family(sysmono()).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).opacity(seen).child(size))
            .into_any_element()
    }

    fn chat_row(&self, x: &Chat, cx: &mut Context<Self>) -> Row {
        let free = Self::chat_free(x);
        let status = self.step_of(&x.id, "end", cx).unwrap_or_else(|| match x.status.as_str() {
            "busy" => pill("cleanup.pill.working", c("accent")).border_color(c("accent")).as_word(c("accent")).into_any_element(),
            "waiting" => pill("cleanup.pill.needsYou", badge_ink()).border_color(c("warn")).bg(c("warn")).as_state(c("warn")).into_any_element(),
            _ => div().into_any_element(),
        });
        let when = match (&x.blocker, x.status.as_str()) {
            (Some(b), _) => tp("cleanup.chat.blocked", &[("blocker", b)]),
            (_, "idle") => tp("cleanup.idleFor", &[("span", &span(x.idle_ms))]),
            (_, "busy") => t("cleanup.chat.working"),
            _ => t("cleanup.chat.waiting"),
        };
        let kids = x.kids.len() > 1 || x.kids.first().is_some_and(|k| k.0 != x.ai);
        let kids = if kids { x.kids.iter().map(|(n, b)| (n.clone(), Some(fmt(*b, false)))).collect() } else { vec![] };
        let mut detail = Words::default().mark(&x.ai, c("txt2"), None).add(&format!(" · {}", x.folder));
        if let Some(w) = &x.wt {
            detail = detail.add(" · ").mark(&format!("⎇ {w}"), c(hand::either("accent-soft", "violet")), None);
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

    fn prog_row(&self, p: &Program, cx: &mut Context<Self>) -> Row {
        let locked = self.prog_locked(p);
        let port = |x: &u16| div().px(r(0.375)).border_1().border_color(ca("accent-soft", 0.45)).rounded(r(0.3)).font_family(sysmono()).text_size(r(0.6875)).line_height(r(1.25)).text_color(c("accent-soft")).font_weight(FontWeight::SEMIBOLD).child(format!(":{x}"));
        let status = self.step_of(&p.id, "stop", cx).unwrap_or_else(|| match &p.note {
            _ if locked => worded(t("cleanup.prog.endsWithChat")),
            Some(n) => state(icons::WARN, warn(), n.clone()),
            None => div().flex().gap(r(0.375)).children(p.ports.iter().map(|x| port(x).when(hand::own(), |d| d.px_0().border_0().text_color(c("sky")).font_weight(FontWeight::NORMAL).text_size(r(0.75))))).into_any_element(),
        });
        let cpu = if p.busy { tp("cleanup.prog.busy", &[("cpu", &p.cpu.round().to_string())]) } else { tp("cleanup.prog.quiet", &[("span", &span(p.quiet_ms))]) };
        let folder = &p.folder;
        let detail = match (&p.found, p.chat.as_ref().and_then(|c| self.chat(c))) {
            (Some(w), _) => format!("{w} · {folder}"),
            (_, Some(o)) => tp("cleanup.prog.inChat", &[("title", &o.title), ("folder", &o.folder), ("cpu", &cpu)]),
            _ => tp("cleanup.prog.inTerminal", &[("folder", folder), ("cpu", &cpu)]),
        };
        Row {
            id: p.id.clone(),
            tile: (prog_icon(&p.kind), c(if p.burn { "red-soft" } else { hand::either("accent-soft", "orange") })),
            title: p.name.clone(),
            detail: Words::default().add(&detail),
            kids: p.extra.iter().map(|e| (e.clone(), None)).collect(),
            status,
            size: Some(p.mem),
            disk: false,
            off: locked,
            reason: String::new(),
            checked: self.sel.contains(&p.id) || locked,
        }
    }

    fn wt_row(&self, w: &Worktree, cx: &mut Context<Self>) -> Row {
        let users = self.wt_users(w);
        let free = self.wt_free(w);
        let last = w.last_ms.map_or_else(|| t("cleanup.wt.lastUnknown"), |m| tp("cleanup.wt.lastChange", &[("ago", &ago(m))]));
        let mut detail = format!("{} · {last}", w.repo);
        let said = w.said.clone();
        let ok = c(hand::either("accent-soft", "green"));
        let held = |text: String| state(icons::IN_USE, c("txt3"), text);
        let (status, reason) = match w.state {
            "gone" => (state(icons::CHECK, ok, t("cleanup.wt.gone")), String::new()),
            "locked" => (held(t("cleanup.wt.locked")), t("cleanup.wt.locked")),
            _ if w.detail.is_some() => {
                detail = format!("{} · {}", w.repo, w.detail.as_deref().unwrap_or_default());
                (held(t("cleanup.wt.inUse")), t("cleanup.wt.inUse"))
            }
            "checking" => (div().child(t("cleanup.wt.checking")).into_any_element(), t("cleanup.wt.checkingShort")),
            "unknown" => (state(icons::WARN, warn(), said.clone()), said),
            _ if !users.is_empty() && !free => {
                detail = format!("{} · {}", w.repo, tp("cleanup.wt.aiOpen", &[("ai", &users[0].ai)]));
                (held(t("cleanup.wt.inUse")), t("cleanup.wt.inUse"))
            }
            _ if !users.is_empty() => (worded(t("cleanup.wt.freeOnceEnds")), String::new()),
            "done" => (state(icons::CHECK, ok, said), String::new()),
            _ => (state(icons::WARN, warn(), said), String::new()),
        };
        Row {
            id: w.id.clone(),
            tile: (icons::BRANCH, c(hand::either("accent-soft", "orange"))),
            title: Self::wt_name(w),
            detail: Words::default().add(&detail),
            kids: vec![],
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
        let state = if all { Toggled::True } else if some { Toggled::Mixed } else { Toggled::False };
        let name = tp("cleanup.group.tickAll", &[("title", &lower(&title))]);
        let tick = check_box(all, some, !pick);
        let tick = if pick {
            tickable(g.key, state, name, tick, cx.listener(move |this, _, _, cx| this.toggle_group(ids.clone(), cx)))
        } else {
            tick.id(g.key).role(Role::CheckBox).aria_toggled(state).aria_label(name)
        };
        let (number, word) = g.sum;
        let sum = div().flex_none().text_size(r(0.75)).text_color(c("txt3")).whitespace_nowrap();
        let sum = if narrow { sum.flex().items_baseline().gap(r(0.375)).mt(r(0.875)).child(number).child(word) } else { sum.flex().flex_col().items_end().child(number).child(word) };
        let words = div()
            .flex_1()
            .min_w_0()
            .child(div().text_color(hand::heading(c("hi"))).text_size(r(hand::either(0.9375, 0.8125))).font_weight(FontWeight(650.0)).child(title))
            .child(div().mt(r(0.125)).text_size(r(hand::either(0.8125, 0.75))).line_height(relative(1.4)).text_color(c("txt3")).child(g.sub));
        let head = div()
            .flex()
            .gap(r(0.875))
            .px(r(if narrow { 1.0 } else { 1.25 }))
            .pt(r(if narrow { 0.875 } else { 1.0 }))
            .pb(r(0.875))
            .map(|d| {
                let square = badge(g.icon);
                if narrow {
                    // The sum stands under the words; the box and the square are in the middle of the words' own row.
                    let row = div().flex().items_center().gap(r(0.875)).child(tick).child(square).child(words);
                    d.flex_col().gap(px(0.0)).child(row).child(sum.ml(r(1.125 + 2.25 + 2.0 * 0.875)))
                } else {
                    d.items_center().child(tick).child(square).child(words).child(sum)
                }
            });
        let n = g.rows.len();
        let rows = g.rows.into_iter().enumerate().map(|(i, row)| self.row(i, i + 1 == n, row, narrow, cx)).collect::<Vec<_>>();
        if hand::own() {
            let rows = div().relative().flex().flex_col().py(cpx(5.0)).children(rows).child(div().absolute().top_0().left_0().right_0().child(hand::dashes()));
            return Some(raised(1.0).child(head).child(rows));
        }
        Some(raised(1.0).overflow_hidden().child(head).child(div().flex().flex_col().border_t_1().border_color(hair()).children(rows)))
    }

    pub(crate) fn groups(&self, d: &List, narrow: bool, cx: &mut Context<Self>) -> Vec<Div> {
        let done = self.phase == Phase::Done;
        let ok = |id: &str| !done || self.steps.get(id).is_some_and(|s| s.state == "done" || s.state == "gone");
        let (cs, ps, _) = self.picked();
        let chat_mem: f64 = cs.iter().filter(|x| ok(&x.id)).map(|x| x.mem).sum();
        let prog_mem: f64 = ps.iter().filter(|x| ok(&x.id)).map(|x| x.mem).sum();
        let word = t(if done { "cleanup.sum.freed" } else { "cleanup.sum.frees" });
        let measuring = d.measuring || d.worktrees.iter().any(|w| w.state != "gone" && w.size.is_none());
        let trash = trash();
        let wts_sum = if measuring && !done {
            sum_of(div().h(r(1.125)).pt(r(0.1875)).child(skeleton(cx)), t("cleanup.sum.measuring"))
        } else {
            group_sum(self.totals().1, true, if done { tp("cleanup.sum.inTrash", &[("trash", &trash)]) } else { t("cleanup.sum.ofDisk") })
        };
        let all = [
            Group {
                key: "g-chats",
                icon: icons::CHATS_BOLD,
                title: t("cleanup.group.chats"),
                sub: t("cleanup.group.chatsSub"),
                ids: d.chats.iter().filter(|x| Self::chat_free(x)).map(|x| x.id.clone()).collect(),
                rows: d.chats.iter().map(|x| self.chat_row(x, cx)).collect(),
                sum: group_sum(chat_mem, false, word.clone()),
            },
            Group {
                key: "g-programs",
                icon: icons::GEAR_BOLD,
                title: t("cleanup.group.programs"),
                sub: t("cleanup.group.programsSub"),
                ids: d.programs.iter().filter(|x| !self.prog_locked(x)).map(|x| x.id.clone()).collect(),
                rows: d.programs.iter().map(|x| self.prog_row(x, cx)).collect(),
                sum: group_sum(prog_mem, false, word),
            },
            Group {
                key: "g-worktrees",
                icon: icons::BRANCH_BOLD,
                title: t("cleanup.group.worktrees"),
                sub: tp("cleanup.group.worktreesSub", &[("trash", &trash)]),
                ids: d.worktrees.iter().filter(|x| !self.wt_off(x)).map(|x| x.id.clone()).collect(),
                rows: d.worktrees.iter().map(|x| self.wt_row(x, cx)).collect(),
                sum: wts_sum,
            },
        ];
        all.into_iter().filter_map(|g| self.group(g, narrow, cx)).collect()
    }
}
