//! The page itself: the poll, what the votes made, and the Build board (roadmap.css `.rm-*`, `.vb-*`, `.bld-board`).

mod board;

use super::art::*;
use super::model::*;
use super::{KEY, Roadmap};
use crate::common::{iso_ms, people, read_font, upper};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::{c, ca, fmt, icon, one_line, panel};
use std::time::Duration;

const WIDE: f32 = 1240.0;
const NARROW: f32 = 700.0;

/// "Mon, 3 Nov".
pub fn day(iso: &str) -> String {
    match iso_ms(iso) {
        Some(ms) => format!("{}, {}", fmt::weekday(ms), fmt::day(chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| d.with_timezone(&chrono::Local).date_naive()).unwrap_or_default())),
        None => String::new(),
    }
}

/// "5 min ago" for ten days, then the day (roadmap.js `ago`).
pub fn ago(iso: &str) -> String {
    match iso_ms(iso) {
        Some(ms) if orbiterm_base::now_ms() - ms >= 864_000_000.0 => day(iso),
        _ => crate::common::ago(iso),
    }
}

/// The whole time, for the pointer over an "ago".
pub fn full(iso: &str) -> String {
    iso_ms(iso).map(crate::inbox::items::full_time).unwrap_or_default()
}

pub(crate) fn count(key: &str, n: i64) -> String {
    tp(key, &[("count", &n.to_string())])
}

#[derive(Clone, Copy, PartialEq)]
enum Row {
    /// The poll alone, as a page.
    Big,
    /// The board's first column, five across.
    Column,
    /// The first column across the top, rows as lines.
    Across,
}

impl Roadmap {
    pub(crate) fn render_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        self.arm(window, cx);
        let width: f32 = window.viewport_size().width.into();
        let store = self.store.read(cx);
        let (poll, failed, board, board_gone, board_failed) = (store.poll.clone(), store.failed, store.board.clone(), store.board_gone, store.board_failed);
        let meta = t(if board_gone { "roadmap.meta.vote" } else { "roadmap.meta.board" });
        let body = match (&board, board_gone) {
            (Some(b), false) => self.board_page(poll.as_ref(), failed, b, width, cx).into_any_element(),
            _ => self.poll_page(poll.as_ref(), failed, board_failed && !board_gone, width, cx).into_any_element(),
        };
        self.phone = width <= 520.0;
        let layer = self.layer(width, cx);
        panel(t("roadmap.tag"), meta)
            .size_full()
            .font_family(read_font())
            .text_size(p(14.0))
            .text_color(c("txt"))
            .child(
                div()
                    .id("rm-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .flex()
                    .flex_col()
                    .items_center()
                    .child(div().w_full().px(p(if width <= 900.0 { 14.0 } else { 20.0 })).pb(p(44.0)).child(body)),
            )
            .children(layer)
    }

    // ---------- the poll alone ----------

    fn poll_page(&mut self, poll: Option<&Poll>, failed: bool, board_failed: bool, width: f32, cx: &mut Context<Self>) -> Div {
        let centered = |d: Div| d.max_w(p(820.0)).mx_auto().w_full();
        let mut page = div().flex().flex_col();
        match poll {
            None => {
                let text = t(if failed { "roadmap.page.offline" } else { "roadmap.page.loading" });
                page = page.child(div().p(p(26.0)).text_center().text_size(p(15.0)).text_color(c("dim")).child(text));
            }
            Some(po) if po.ballot.is_empty() => {
                page = page.child(centered(div().mt(p(26.0)).mb(p(24.0)).text_center().child(div().text_color(c("hi")).text_size(p(26.0)).font_weight(FontWeight::BOLD).child(t("roadmap.empty.head"))).child(div().mt(p(8.0)).text_color(c("dim")).text_size(p(13.0)).child(t("roadmap.empty.sub")))));
                page = page.child(centered(div()).child(self.made(po)));
            }
            Some(po) => {
                let (status, caption) = self.status_and_caption(po, false);
                let head = centered(div().mt(p(26.0)).mb(p(24.0)).flex().flex_col().items_center().child(div().text_color(c("hi")).text_size(p(26.0)).font_weight(FontWeight::BOLD).child(t("roadmap.question"))).child(status).child(div().mt(p(8.0)).text_color(c("dim")).text_size(p(13.0)).child(caption)));
                page = page.child(head).child(centered(self.poll_rows(po, Row::Big, width, cx))).child(centered(div()).child(self.made(po)));
            }
        }
        let idea = centered(div().mt(p(34.0)).mb(p(18.0)).flex().items_center().justify_between().gap(p(18.0)).px(p(18.0)).py(p(14.0)).rounded(p(12.0)).border_1().border_dashed().border_color(ca("accent", 0.32)).text_color(c("txt2")).text_size(p(14.0)))
            .child(div().flex_1().child(rich(&t("roadmap.idea.box"), p(14.0), c("txt2"))))
            .child(self.ghost("idea-box", cx));
        page = page.child(idea);
        if board_failed {
            page = page.child(div().p(p(26.0)).text_center().text_size(p(15.0)).text_color(c("dim")).child(t("roadmap.page.boardOffline")));
        }
        page
    }

    fn ghost(&self, id: &'static str, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id(id)
            .flex_none()
            .flex()
            .items_center()
            .h(p(36.0))
            .px(p(16.0))
            .rounded(p(8.0))
            .border_1()
            .border_color(ca("accent", 0.5))
            .text_color(c("accent-soft"))
            .text_size(p(14.0))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .aria_label(t("roadmap.idea.btn"))
            .tooltip(orbiterm_ui::tip(t("roadmap.idea.title")))
            .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
            .child(t("roadmap.idea.btn"))
            .on_click(cx.listener(|this, _, window, cx| this.idea(window, cx)))
    }

    // ---------- the poll's parts ----------

    /// The line that counts your votes, and the caption of the round.
    fn status_and_caption(&self, poll: &Poll, short: bool) -> (Div, String) {
        let (n, k) = (poll.need(), poll.used());
        let size = if short { 13.0 } else { 16.0 };
        let dots = div().flex().gap(p(5.0)).children((0..n).map(|i| {
            let on = i < k;
            div().size(p(11.0)).rounded_full().border(px(1.5)).border_color(c("accent")).when(on, |d| d.bg(c("accent")).shadow(vec![BoxShadow { color: ca("accent", 0.7), offset: point(px(0.0), px(0.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }]))
        }));
        let base = div().flex().items_center().gap(p(if short { 7.0 } else { 9.0 })).mt(p(if short { 0.0 } else { 14.0 })).text_size(p(size)).text_color(c("txt2")).when(!short, |d| d.justify_center());
        let status = if self.nudge {
            // A shake of the head, once for every tap too many.
            let line = base.text_color(c("amber")).child(dots).child(t("roadmap.status.free")).with_animation(("rm-shake", self.nudges), Animation::new(Duration::from_millis(350)), |d, at| d.relative().left(px(5.0 * -(at * 5.0 * std::f32::consts::PI).sin() * (1.0 - at))));
            div().child(line)
        } else if poll.revealed && k == n {
            base.text_color(c("green"))
                .child(icon(CHECK, if short { 15.0 } else { 20.0 } / orbiterm_ui::TEXT, c("green")))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(t("roadmap.status.thanks")))
                .when(!short, |d| d.child(div().text_color(c("txt2")).child(t("roadmap.status.change"))))
        } else {
            let said = if k > 0 { count("roadmap.status.more", n - k) } else { count("roadmap.status.choose", n) };
            base.child(dots).child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(said)).child(t(if poll.revealed { "roadmap.status.toUse" } else { "roadmap.status.toSee" }))
        };
        let mut parts: Vec<String> = Vec::new();
        if short && poll.revealed && k == n {
            parts.push(t("roadmap.caption.change"));
        }
        parts.push(count("roadmap.caption.top", poll.round.top));
        if let Some(e) = poll.round.ends_at.as_deref().filter(|e| !e.is_empty()) {
            parts.push(tp("roadmap.caption.closes", &[("date", &day(e))]));
        }
        if poll.voters > 0 {
            parts.push(count("roadmap.caption.voters", poll.voters));
        }
        (status.relative().child(self.spot("status")), parts.join(" · ").replace(". · ", ". "))
    }

    /// An empty layer over an element that notes where it is drawn, for `reveal`.
    fn spot(&self, name: &'static str) -> impl IntoElement + use<> {
        let spots = self.spots.clone();
        canvas(move |at, _, _| _ = spots.borrow_mut().insert(name, at), |_, _, _, _| {}).absolute().inset_0().size_full()
    }

    fn poll_rows(&mut self, poll: &Poll, variant: Row, width: f32, cx: &mut Context<Self>) -> Div {
        let grow = self.celebrate.is_some_and(|at| at.elapsed() < Duration::from_secs(1));
        let total: i64 = poll.ballot.iter().map(|i| i.votes).sum();
        let small = variant != Row::Big;
        let rows = poll.ballot.iter().map(|it| {
            let id = it.id;
            let rank = if poll.revealed { poll.rank(it.votes) } else { 0 };
            let top = rank > 0 && rank as i64 <= poll.round.top && it.votes > 0;
            let share = if total > 0 { it.votes as f64 / total as f64 } else { 0.0 };
            let (cs, tsz, wsz, bsz) = if small { (20.0, 13.5, 12.0, 11.0) } else { (26.0, 17.0, 15.0, 13.0) };
            let check = div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(p(cs))
                .rounded_full()
                .border(px(2.0))
                .border_color(if it.mine { c("accent") } else { ca("accent", 0.6) })
                .when(it.mine, |d| d.bg(c("accent")).when(!small, |d| d.shadow(vec![BoxShadow { color: ca("accent", 0.55), offset: point(px(0.0), px(0.0)), blur_radius: px(12.0), spread_radius: px(0.0), inset: false }])))
                .when(it.mine, |d| d.child(icon(CHECK, (if small { 12.0 } else { 15.0 }) / orbiterm_ui::TEXT, c("ink"))));
            let title = div().text_color(c("hi")).text_size(p(tsz)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.35)).child(it.title.clone());
            let why = (!it.why.is_empty() || it.by.is_some()).then(|| {
                let lh = if small { 1.4 } else { 1.5 };
                let by = it.by.as_ref().map(|by| tp("roadmap.opt.by", &[("name", &by.handle())]));
                if let Some(by) = by {
                    // Two sizes in one run of text: the words flow, the byline (smaller, one unit) follows the last one.
                    let words = it.why.split_whitespace().map(|w| w.to_owned()).collect::<Vec<_>>();
                    div()
                        .max_w(p(64.0 * 8.0))
                        .flex()
                        .flex_wrap()
                        .items_baseline()
                        .gap_x(p(wsz * 0.27))
                        .text_color(c("txt2"))
                        .text_size(p(wsz))
                        .line_height(relative(lh))
                        .children(words.into_iter().map(|w| div().child(w)))
                        .child(div().text_color(c("dim")).text_size(p(bsz)).whitespace_nowrap().child(format!("· {by}")))
                } else {
                    div().max_w(p(64.0 * 8.0)).text_color(c("txt2")).text_size(p(wsz)).line_height(relative(lh)).child(it.why.clone())
                }
            });
            let meter = poll.revealed.then(|| {
                div().h(p(if small { 6.0 } else { 8.0 })).w_full().rounded(p(4.0)).overflow_hidden().bg(ca("accent", 0.12)).child({
                    let bar = div().h_full().rounded(p(4.0)).bg(if top { c("amber") } else { c("accent-soft") });
                    if grow {
                        bar.with_animation(("rm-grow", id as usize), Animation::new(Duration::from_millis(900)).with_easing(ease_out_quint()), move |d, at| d.w(relative(share as f32 * at))).into_any_element()
                    } else {
                        bar.w(relative(share as f32)).into_any_element()
                    }
                })
            });
            let num = poll.revealed.then(|| {
                let pct = div().text_color(c("hi")).font_family(orbiterm_ui::mono()).font_weight(FontWeight::EXTRA_BOLD).text_size(p(if small { 14.0 } else { 17.0 })).child(fmt::percent(share, 0));
                let tail = if top {
                    div().px(p(if small { 6.0 } else { 7.0 })).py(px(1.0)).rounded(p(5.0)).bg(ca("amber", 0.16)).text_color(c("amber")).font_family(orbiterm_ui::mono()).text_size(p(if small { 11.0 } else { 12.0 })).font_weight(FontWeight::EXTRA_BOLD).child(format!("#{rank}"))
                } else {
                    div().text_color(c("dim")).text_size(p(bsz)).whitespace_nowrap().child(count("roadmap.votes", it.votes))
                };
                (pct, tail)
            });
            let body = match variant {
                Row::Big => {
                    let main = div().flex_1().min_w_0().flex().flex_col().gap(p(5.0)).pt(p(2.0)).child(title).children(why).children(meter.map(|m| div().mt(p(4.0)).child(m)));
                    let right = num.map(|(a, b)| div().flex_none().min_w(p(58.0)).flex().flex_col().items_end().gap(p(4.0)).child(a).child(b));
                    div().flex().items_start().gap(p(16.0)).child(check).child(main).children(right)
                }
                Row::Column => {
                    let line = match (meter, num) {
                        (Some(m), Some((a, b))) => Some(div().flex().items_center().gap(p(6.0)).mt(p(4.0)).child(div().flex_1().child(m)).child(div().flex_none().min_w(p(74.0)).flex().flex_row_reverse().items_center().justify_between().gap(p(6.0)).child(a).child(b))),
                        _ => None,
                    };
                    let main = div().flex_1().min_w_0().flex().flex_col().gap(p(3.0)).child(title).children(why).children(line);
                    div().flex().items_start().gap(p(10.0)).child(check).child(main)
                }
                Row::Across => {
                    let text = div().flex_1().min_w_0().flex().flex_col().gap(p(2.0)).child(title).children(why.map(|w| w.line_clamp(1)));
                    let phone = width <= 520.0;
                    let bar = meter.map(|m| div().flex_none().map(|d| if phone { d.w_full() } else { d.w(relative(0.3)).min_w(p(90.0)) }).child(m));
                    let right = num.map(|(a, b)| div().flex_none().min_w(p(76.0)).flex().flex_row_reverse().items_center().justify_between().gap(p(8.0)).child(a).child(b));
                    div().flex().items_center().gap(p(10.0)).child(check).child(div().flex_1().min_w_0().flex().map(|d| if phone { d.flex_col().gap(p(7.0)) } else { d.items_center().gap(p(16.0)) }).child(text.when(phone, |d| d.w_full())).children(bar)).children(right)
                }
            };
            let pad = match variant {
                Row::Big => (17.0, 20.0),
                Row::Column => (10.0, 11.0),
                Row::Across => (10.0, 14.0),
            };
            let on = it.mine;
            div()
                .id(("opt", id as usize))
                .w_full()
                .px(p(pad.1))
                .py(p(pad.0))
                .rounded(p(12.0))
                .border_1()
                .cursor_pointer()
                .aria_label(format!("{}. {}", it.title, t(if it.mine { "roadmap.opt.mine" } else { "roadmap.opt.vote" })))
                .tooltip(orbiterm_ui::tip(t(if it.mine { "roadmap.opt.mine" } else { "roadmap.opt.vote" })))
                .map(|d| {
                    if on && small {
                        d.border_color(ca("accent", 0.5)).bg(ca("accent", 0.07))
                    } else if on {
                        d.border_color(c("accent")).bg(ca("accent", 0.12))
                    } else {
                        d.border_color(ca("accent", 0.2)).bg(ca("accent", 0.035))
                    }
                })
                .hover(|s| if on { s } else { s.border_color(ca("accent", 0.6)).bg(ca("accent", 0.07)) })
                .child(body)
                .on_click(cx.listener(move |this, _, window, cx| this.vote(id, window, cx)))
        });
        div().flex().flex_col().gap(p(if small { 6.0 } else { 10.0 })).children(rows)
    }

    /// What the votes made: coming next, and shipped.
    fn made(&self, poll: &Poll) -> Div {
        let line = |it: &Moved, pill: String, color: Hsla, bg: Hsla| {
            div()
                .flex()
                .items_center()
                .gap(p(14.0))
                .px(p(4.0))
                .py(p(11.0))
                .border_b_1()
                .border_color(ca("accent", 0.09))
                .child(div().flex_none().w(p(112.0)).flex().child(div().px(p(9.0)).py(px(2.0)).rounded(p(10.0)).bg(bg).text_color(color).font_family(orbiterm_ui::mono()).text_size(p(11.0)).font_weight(FontWeight::BOLD).whitespace_nowrap().child(pill)))
                .child(one_line(it.title.clone()).flex_1().text_color(c("hi")).text_size(p(15.0)).font_weight(FontWeight::SEMIBOLD))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_color(c("dim"))
                        .text_size(p(13.0))
                        .child(count("roadmap.votes", it.votes))
                        .when(it.mine, |d| d.child(" · ").child(div().text_color(c("accent-soft")).child(t("roadmap.made.yours")))),
                )
        };
        let h3 = |text: String, first: bool| div().mt(p(if first { 0.0 } else { 22.0 })).mb(p(6.0)).text_color(c("dim")).font_family(orbiterm_ui::mono()).text_size(p(12.0)).child(upper(&text));
        let next: Vec<&Moved> = poll.moved.iter().filter(|i| i.status == "progress" || i.status == "planned").collect();
        let shipped: Vec<&Moved> = poll.moved.iter().filter(|i| i.status == "shipped").collect();
        if next.is_empty() && shipped.is_empty() {
            return div();
        }
        div()
            .mt(p(40.0))
            .when(!next.is_empty(), |d| {
                d.child(h3(t("roadmap.made.next"), true)).children(next.iter().map(|it| {
                    let prog = it.status == "progress";
                    line(it, t(if prog { "roadmap.made.progress" } else { "roadmap.made.planned" }), if prog { c("cyan") } else { c("accent-soft") }, if prog { ca("cyan", 0.14) } else { ca("accent", 0.16) })
                }))
            })
            .when(!shipped.is_empty(), |d| {
                d.child(h3(t("build.st.shipped"), next.is_empty())).children(shipped.iter().map(|it| line(it, it.version.clone().filter(|v| !v.is_empty()).unwrap_or_else(|| t("build.st.shipped")), c("green"), ca("green", 0.14))))
            })
    }

    // ---------- the board ----------

    // ---------- columns and cards ----------

    fn vote_col(&mut self, poll: Option<&Poll>, failed: bool, variant: Row, width: f32, cx: &mut Context<Self>) -> Div {
        let mut inner = div().flex().flex_col();
        let mut foot = div().mx(p(4.0)).mt(p(12.0)).mb(px(2.0));
        match poll {
            None => {
                let text = if failed { vec![t("roadmap.offline.title"), t("roadmap.offline.sub")] } else { vec![t("common.loading")] };
                inner = inner.child(self.empty_box(div().p(p(20.0)).child(text[0].clone()).when(text.len() > 1, |d| d.child(div().text_color(c("txt3")).text_size(p(12.0)).child(text[1].clone()))).into_any_element()));
            }
            Some(po) if po.ballot.is_empty() => {
                inner = inner.child(self.empty_box(div().p(p(20.0)).child(t("roadmap.empty.title")).child(div().text_color(c("txt3")).text_size(p(12.0)).child(t("roadmap.empty.sub"))).into_any_element()));
            }
            Some(po) => {
                let (status, caption) = self.status_and_caption(po, true);
                inner = inner.child(self.poll_rows(po, variant, width, cx));
                let across = variant == Row::Across;
                foot = foot.when(across, |d| d.flex().flex_wrap().items_center().gap(p(16.0))).child(status).child(div().mt(p(5.0)).mb(p(10.0)).text_color(c("txt3")).text_size(p(12.0)).line_height(relative(1.45)).when(across, |d| d.flex_1().min_w(p(260.0)).m(px(0.0))).child(caption));
            }
        }
        let ghost = self.ghost("idea-col", cx).justify_center().text_size(p(13.0)).map(|d| if variant == Row::Across { d.h(p(32.0)).ml_auto() } else { d.w_full().h(p(34.0)) });
        let foot = foot.child(ghost);
        let count_ = poll.map(|p_| p_.ballot.len());
        self.column_frame("vote", div().child(t("roadmap.question")).into_any_element(), count_.map(|n| n as i64), div().flex().flex_col().child(inner).child(foot))
    }
}

pub(crate) fn size(n: i64) -> String {
    if (1..=3).contains(&n) { t(&format!("build.size.{n}")) } else { String::new() }
}

/// A text with `<b>…</b>` parts (bold, in the page's bright colour) and `<code>` parts, as one element.
pub(crate) fn rich(text: &str, size_: Rems, color: Hsla) -> Div {
    let mut plain = String::new();
    let mut marks: Vec<(std::ops::Range<usize>, HighlightStyle)> = Vec::new();
    let mut rest = text;
    while let Some(a) = rest.find('<') {
        plain.push_str(&rest[..a]);
        let after = &rest[a..];
        let Some(close) = after.find('>') else { break };
        let tag = &after[1..close];
        let end_tag = format!("</{tag}>");
        match (tag, after[close + 1..].find(&end_tag)) {
            ("b" | "code", Some(e)) => {
                let inner = &after[close + 1..close + 1 + e];
                let from = plain.len();
                plain.push_str(inner);
                marks.push((from..plain.len(), if tag == "b" { HighlightStyle { color: Some(c("hi")), font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() } } else { HighlightStyle { color: Some(c("txt2")), background_color: Some(black().opacity(0.35)), ..Default::default() } }));
                rest = &after[close + 1 + e + end_tag.len()..];
            }
            _ => {
                rest = &after[close + 1..];
            }
        }
    }
    plain.push_str(rest);
    div().text_size(size_).text_color(color).line_height(relative(1.45)).child(StyledText::new(plain).with_highlights(marks))
}

impl Render for Roadmap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.render_page(window, cx);
        div()
            .id(KEY)
            .size_full()
            .track_focus(&self.focus)
            .key_context("Roadmap")
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                // ⌘/Ctrl+Return in the composer posts the update; the app's own ⌘Return never sees it.
                if ev.keystroke.key == "enter" && (ev.keystroke.modifiers.platform || ev.keystroke.modifiers.control) && this.sel != 0 && this.composer.focus_handle(cx).is_focused(window) {
                    cx.stop_propagation();
                    this.post_update(window, cx);
                }
            }))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key != "escape" || (this.sel == 0 && this.reward == 0) {
                    return;
                }
                cx.stop_propagation();
                // In the composer with something typed, a first Esc only leaves the field (the text stays, as a draft does).
                if this.reward == 0 && this.composer.focus_handle(cx).is_focused(window) && !this.composer.read(cx).value().trim().is_empty() {
                    return window.focus(&this.focus, cx);
                }
                if this.reward != 0 {
                    this.close_reward(cx);
                } else {
                    this.pick(0, window, cx);
                }
            }))
            .child(page)
    }
}
