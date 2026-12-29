//! The page itself: the poll, what the votes made, and the Build board (roadmap.css `.rm-*`, `.vb-*`, `.bld-board`).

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

    fn board_page(&mut self, poll: Option<&Poll>, failed: bool, b: &Board, width: f32, cx: &mut Context<Self>) -> Div {
        let task = b.me.task.as_ref();
        let mine_item = task.and_then(|t| b.building.iter().find(|i| i.id == t.id));
        let open_line: AnyElement = if let (Some(t_), true) = (task, b.me.merges == 0) {
            div().text_color(c("txt2")).child(tp("build.limit.after", &[("id", &t_.id.to_string())])).into_any_element()
        } else if let Some(r) = b.me.request {
            div().text_color(c("txt2")).child(tp("build.limit.request", &[("id", &r.to_string())])).into_any_element()
        } else {
            div().child(t("build.open.line")).into_any_element()
        };
        let mut building = b.building.clone();
        building.sort_by_key(|i| (!i.mine, i.team));
        let wide = width > WIDE;
        let vote = self.vote_col(poll, failed, if wide { Row::Column } else { Row::Across }, width, cx);
        let open = self.column("open", open_line, &b.open, b.open.len() as i64, Some(self.open_empty(cx).into_any_element()), None, cx);
        let build = self.column("build", div().child(t("build.col.build")).into_any_element(), &building, b.building.len() as i64, Some(self.empty_box(div().p(p(20.0)).child(t("build.build.empty")).into_any_element())), None, cx);
        let review = self.column("review", div().child(t("build.col.review")).into_any_element(), &b.review, b.review.len() as i64, None, None, cx);
        let total = b.shipped_count();
        let more = (total > b.shipped.len() as i64).then(|| {
            bld_btn("shipped-all", count("build.showAll", total), false, true).w_full().mt(p(4.0)).on_click(|_, _, cx| crate::common::open_url(&format!("{REPO}/pulls?q=is%3Apr+is%3Amerged"), cx)).into_any_element()
        });
        let shipped = self.column("shipped", div().child(t("build.col.shipped")).into_any_element(), &b.shipped, total, None, more, cx);
        let board = if wide {
            div().flex().items_start().gap(p(8.0)).child(div().flex_grow(1.08).flex_shrink(1.0).flex_basis(relative(0.0)).min_w_0().child(vote)).children([open, build, review, shipped].map(|c| div().flex_grow(1.0).flex_shrink(1.0).flex_basis(relative(0.0)).min_w_0().child(c)))
        } else if width > NARROW {
            div()
                .flex()
                .flex_col()
                .gap(p(8.0))
                .child(vote)
                .child(div().flex().items_start().gap(p(8.0)).children([open, build].map(|c| div().flex_1().min_w_0().child(c))))
                .child(div().flex().items_start().gap(p(8.0)).children([review, shipped].map(|c| div().flex_1().min_w_0().child(c))))
        } else {
            div().flex().flex_col().gap(p(8.0)).child(vote).child(open).child(build).child(review).child(shipped)
        };
        let made = poll.filter(|po| !po.moved.is_empty()).map(|po| self.made(po));
        div()
            .w_full()
            .max_w(p(1600.0))
            .mx_auto()
            .child(self.head(b, width, cx))
            .children(mine_item.map(|it| self.mine_strip(it, b, width, cx)))
            .child(board)
            .children(made.map(|m| div().max_w(p(820.0)).mt(p(28.0)).child(m.mt(px(0.0)))))
    }

    fn empty_box(&self, inner: AnyElement) -> AnyElement {
        div().rounded(p(11.0)).border_1().border_dashed().border_color(ca("accent", 0.13)).text_color(c("txt2")).text_size(p(13.0)).text_center().child(inner).into_any_element()
    }

    fn open_empty(&self, cx: &mut Context<Self>) -> Div {
        div().p(p(20.0)).px(p(12.0)).rounded(p(11.0)).border_1().border_dashed().border_color(ca("accent", 0.13)).text_color(c("txt2")).text_size(p(13.0)).line_height(relative(1.5)).flex().flex_col().items_center().text_center().child(t("build.open.empty.title")).child(div().text_color(c("txt3")).text_size(p(12.0)).child(t("build.open.empty.sub"))).child(
            div().mt(p(12.0)).child(bld_btn("open-empty", t("build.open.empty.btn"), false, false).on_click(cx.listener(|this, _, _, cx| this.jump("vote", cx)))),
        )
    }

    /// The page's head: what this place is, and the people on it right now.
    fn head(&mut self, b: &Board, width: f32, cx: &mut Context<Self>) -> Div {
        let people = self.people_box(b, cx);
        let side = div().flex().flex_none().flex_col().items_start().gap(p(8.0)).children(people).child(
            div()
                .id("code-on-github")
                .flex()
                .items_center()
                .gap(p(6.0))
                .when(width > 900.0, |d| d.ml(p(12.0)))
                .text_color(c("txt3"))
                .text_size(p(12.0))
                .cursor_pointer()
                .aria_label(t("build.codeOnGithub"))
                .hover(|s| s.text_color(c("hi")))
                .child(icon(GITHUB, 14.0 / orbiterm_ui::TEXT, c("txt3")))
                .child(t("build.codeOnGithub"))
                .on_click(|_, _, cx| crate::common::open_url(REPO, cx)),
        );
        let left = div().min_w_0().flex_shrink(1.0).child(div().text_color(c("hi")).text_size(p(26.0)).font_weight(FontWeight::BOLD).child(t("build.head.title"))).child(div().mt(p(6.0)).text_color(c("txt2")).text_size(p(15.0)).line_height(relative(1.5)).child(t("build.head.sub")));
        div().mt(p(if width <= 900.0 { 16.0 } else { 20.0 })).mb(p(16.0)).w_full().min_w_0().flex().gap(p(16.0)).map(|d| if width <= 900.0 { d.flex_col().items_start() } else { d.items_center().justify_between() }).child(left).child(side)
    }

    /// The people on it: who builds now, or who shipped.
    fn people_box(&mut self, b: &Board, cx: &mut Context<Self>) -> Option<AnyElement> {
        struct P {
            name: String,
            me: bool,
            pic: Option<String>,
        }
        fn builders(items: &[&Job], you: bool) -> Vec<P> {
            let mut seen: Vec<String> = Vec::new();
            let mut out = Vec::new();
            for it in items {
                let me = you && it.mine;
                let n = it.who_name();
                let k = if me {
                    "me:".to_owned()
                } else if it.team {
                    "team:".to_owned()
                } else if let Some(id) = it.by.as_ref().map(|b| b.id.clone()).filter(|i| !i.is_empty()) {
                    format!("id:{id}")
                } else {
                    format!("name:{n}#{}", it.by.as_ref().map(|b| b.tag).unwrap_or(0))
                };
                if !seen.contains(&k) {
                    seen.push(k);
                    out.push(P { name: n, me, pic: it.picture().map(str::to_owned) });
                }
            }
            out
        }
        let mut building: Vec<&Job> = b.building.iter().chain(b.review.iter()).collect();
        building.sort_by_key(|i| !i.mine);
        let a = builders(&building, true);
        let few = a.len() < 2;
        let shipped: Vec<&Job> = b.shipped.iter().collect();
        let done = builders(&shipped, false);
        let who = if few { &done } else { &a };
        if who.is_empty() {
            return None;
        }
        let names = |l: &[P]| {
            let n: Vec<String> = l.iter().map(|x| if x.me { t("build.you") } else { x.name.clone() }).collect();
            if n.len() > 4 {
                tp("build.people.more", &[("names", &n[..3].join(", ")), ("count", &(n.len() - 3).to_string())])
            } else {
                people(&n)
            }
        };
        let line = if few { count("build.people.few", b.shipped_count()) } else { count("build.people.many", a.len() as i64) };
        let sub = if few { tp("build.people.latest", &[("names", &names(&done))]) } else { names(&a) };
        let stack = div().flex().flex_none().children(who.iter().take(5).enumerate().map(|(i, x)| div().ml(p(if i == 0 { 0.0 } else { -7.0 })).rounded_full().border(px(2.0)).border_color(c("panel")).child(person_av(&x.name, 30.0, x.pic.as_deref(), x.me, cx)))).when(who.len() > 5, |d| {
            d.child(div().ml(p(-7.0)).size(p(34.0)).flex().items_center().justify_center().rounded_full().text_color(c("txt2")).font_family(orbiterm_ui::mono()).text_size(p(11.0)).font_weight(FontWeight::BOLD).child(format!("+{}", who.len() - 5)))
        });
        let go = if few { "shipped" } else { "build" };
        Some(
            div()
                .id("people")
                .flex()
                .flex_none()
                .items_center()
                .gap(p(12.0))
                .pl(p(11.0))
                .pr(p(12.0))
                .py(p(9.0))
                .rounded(p(14.0))
                .bg(ca("accent", 0.035))
                .border_1()
                .border_color(ca("accent", 0.2))
                .cursor_pointer()
                .aria_label(t(if few { "build.people.seeBuilt" } else { "build.people.seeBuilding" }))
                .tooltip(orbiterm_ui::tip(t(if few { "build.people.seeBuilt" } else { "build.people.seeBuilding" })))
                .hover(|s| s.bg(ca("accent", 0.07)).border_color(ca("accent", 0.45)))
                .child(stack)
                .child(div().flex().flex_col().child(div().text_color(c("hi")).text_size(p(15.0)).font_weight(FontWeight::SEMIBOLD).child(line)).child(div().mt(px(2.0)).text_color(c("txt2")).text_size(p(13.0)).child(sub)))
                .child(div().ml(p(4.0)).child(icon(GO, 12.0 / orbiterm_ui::TEXT, c("txt3")).w(p(7.0)).h(p(12.0))))
                .on_click(cx.listener(move |this, _, _, cx| this.jump(go, cx)))
                .into_any_element(),
        )
    }

    /// Your task, above the board: the code to paste in your pull request's title, and where the code is.
    fn mine_strip(&mut self, it: &Job, b: &Board, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let Some(t_) = b.me.task.as_ref() else { return div().id("mine-strip") };
        let left = (t_.days - t_.day).max(0);
        let late = left <= 2;
        let id = it.id;
        let date = t_.due_at.as_deref().map(day).unwrap_or_default();
        let when = rich(&tp(if left == 1 { "build.mine.when_one" } else { "build.mine.when_other" }, &[("date", &date), ("count", &left.to_string())]), p(13.0), c("txt2"));
        let acts = div()
            .flex()
            .when(width <= 900.0, |d| d.flex_wrap().w_full())
            .gap(p(8.0))
            .child(bld_btn("mine-post", t("build.mine.post"), false, false).on_click(cx.listener(move |this, _, window, cx| {
                this.focus_compose = true;
                this.pick(id, window, cx);
            })))
            .child(
                bld_icon("mine-copy", COPY, format!("{} TASK-{id}", t("common.copy")), false)
                    .tooltip(orbiterm_ui::tip(t("build.mine.copyTitle")))
                    .on_click(cx.listener(move |this, _, _, cx| this.copy(format!("TASK-{id}"), cx))),
            )
            .child(bld_icon("mine-code", GITHUB, t("build.openCode"), !late).on_click(|_, _, cx| crate::common::open_url(REPO, cx)));
        let nudge = late.then(|| {
            let more = if t_.extended { String::new() } else { format!(" {}", t("build.nudge.more")) };
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(p(8.0))
                .pl(p(16.0))
                .pr(p(12.0))
                .py(p(10.0))
                .rounded(p(10.0))
                .bg(ca("accent", 0.08))
                .child(div().flex_1().min_w(p(224.0)).child(rich(&format!("{}{more}", tp(if left == 1 { "build.nudge.left_one" } else { "build.nudge.left_other" }, &[("count", &left.to_string())])), p(13.0), c("txt2"))))
                .child(
                    div()
                        .flex()
                        .gap(p(6.0))
                        .when(!t_.extended, |d| d.child(bld_btn("mine-extend", t("build.nudge.extend"), true, false).on_click(cx.listener(|this, _, _, cx| this.extend_task(cx)))))
                        .child(bld_btn("mine-back", t(if self.sure_back { "build.sureBack" } else { "build.giveBack" }), false, true).on_click(cx.listener(|this, ev, _, cx| this.give_back(ev, cx)))),
                )
        });
        div()
            .id("mine-strip")
            .aria_label(t("build.mine.aria"))
            .mb(p(24.0))
            .px(p(20.0))
            .py(p(16.0))
            .rounded(p(12.0))
            .bg(ca("accent", 0.1))
            .border_1()
            .border_color(c("accent"))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(p(16.0))
            .when(t_.day <= 1, |d| d.child(div().w_full().flex().items_center().gap(p(6.0)).text_color(c("hi")).text_size(p(14.0)).font_weight(FontWeight::SEMIBOLD).child(icon(CHECK_SMALL, 16.0 / orbiterm_ui::TEXT, c("accent"))).child(t("build.mine.yes"))))
            .child(
                div()
                    .child(div().text_color(c("accent")).font_family(orbiterm_ui::mono()).text_size(p(12.0)).font_weight(FontWeight::BOLD).child(upper(&tp("build.mine.label", &[("id", &id.to_string())]))))
                    .child(div().id("mine-title").mt(p(2.0)).text_color(c("hi")).text_size(p(17.0)).font_weight(FontWeight::BOLD).cursor_pointer().aria_label(it.title.clone()).hover(|s| s.underline()).child(it.title.clone()).on_click(cx.listener(move |this, _, window, cx| this.pick(id, window, cx))))
                    .when(!late, |d| d.child(div().mt(p(4.0)).child(when))),
            )
            .child(acts)
            .children(nudge)
    }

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

    fn column_frame(&self, kind: &'static str, line: AnyElement, count_: Option<i64>, body: Div) -> Div {
        let color = status_color(kind);
        let title = if kind == "vote" { t("roadmap.vote") } else { t(&format!("build.st.{kind}")) };
        div()
            .relative()
            .w_full()
            .px(p(8.0))
            .pt(p(11.0))
            .pb(p(8.0))
            .rounded(p(14.0))
            .border_1()
            .border_color(ca("accent", 0.13))
            .bg(ca("accent", 0.02))
            .child(self.spot(kind))
            .when(matches!(kind, "build" | "review" | "shipped"), |d| d.child(div().absolute().top(px(-1.0)).left(p(8.0)).right(p(8.0)).h(px(2.0)).bg(color.opacity(0.55))))
            .child(
                div()
                    .px(p(4.0))
                    .pb(p(9.0))
                    .child(div().flex().items_center().gap(p(7.0)).text_color(c("hi")).text_size(p(15.0)).font_weight(FontWeight::BOLD).child(status_icon(kind, 15.0, color)).child(title).children(count_.map(|n| div().text_color(c("txt3")).font_family(orbiterm_ui::mono()).text_size(p(13.0)).font_weight(FontWeight::SEMIBOLD).child(n.to_string()))))
                    .child(div().mt(p(3.0)).text_color(c("txt3")).text_size(p(12.0)).line_height(relative(1.4)).child(line)),
            )
            .child(body)
            .children(self.flash.filter(|(k, at)| *k == kind && at.elapsed() < Duration::from_millis(1400)).map(|(_, at)| {
                // Lit for a moment, then it fades (`vb-flash`).
                div()
                    .absolute()
                    .inset_0()
                    .rounded(p(14.0))
                    .border(px(1.5))
                    .border_color(c("accent"))
                    .shadow(vec![BoxShadow { color: ca("accent", 0.35), offset: point(px(0.0), px(0.0)), blur_radius: px(18.0), spread_radius: px(0.0), inset: false }])
                    .with_animation(SharedString::from(format!("vb-flash-{at:?}")), Animation::new(Duration::from_millis(1400)), |d, at| d.opacity(((1.0 - at) / 0.6).min(1.0)))
            }))
    }

    fn column(&mut self, kind: &'static str, line: AnyElement, items: &[Job], count_: i64, empty: Option<AnyElement>, after: Option<AnyElement>, cx: &mut Context<Self>) -> Div {
        let cards = items.iter().map(|it| self.card(it, kind, cx)).collect::<Vec<_>>();
        let body = div().flex().flex_col().child(div().flex().flex_col().gap(p(6.0)).children(cards).when(items.is_empty(), |d| d.children(empty))).children(after);
        self.column_frame(kind, line, Some(count_), body)
    }

    /// One card: the title, a line of facts, and the person slot every card has.
    fn card(&mut self, it: &Job, kind: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let id = it.id;
        let you = it.mine;
        let sub = |s: String| div().text_color(c("txt3")).text_size(p(11.5)).font_family(orbiterm_ui::mono()).child(s);
        let (m, who): (String, Div) = match kind {
            "open" => {
                let m = tp(if it.votes == 1 { "build.card.open_one" } else { "build.card.open_other" }, &[("size", &size(it.size)), ("count", &it.votes.to_string())]);
                let others = (it.asks - 1).max(0);
                let who = if it.locked {
                    div().flex().items_center().gap(p(7.0)).child(icon(LOCK, 14.0 / orbiterm_ui::TEXT, c("txt3"))).child(t("build.card.locked"))
                } else if it.asked {
                    let tail = format!("{}{}", if others > 0 { format!("· {} · ", count("build.card.others", others)) } else { "· ".into() }, t("build.card.waiting"));
                    div().flex().items_center().gap(p(7.0)).child(person_av("", 22.0, None, true, cx)).child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(t("build.card.asked"))).child(tail)
                } else {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(p(7.0))
                        .child(nobody(22.0))
                        .child(format!("{}{}", t("build.card.nobody"), if it.asks > 0 { format!(" · {}", count("build.card.askedN", it.asks)) } else { String::new() }))
                        .when(it.first, |d| d.child(div().px(p(7.0)).py(px(2.0)).rounded(p(6.0)).bg(ca("accent", 0.08)).text_color(c("txt2")).text_size(p(11.0)).font_weight(FontWeight::SEMIBOLD).whitespace_nowrap().child(t("build.card.firstTask"))))
                };
                (m, who)
            }
            "build" => {
                let m = if it.team { t("build.card.team") } else if it.day > 0 { tp("build.card.day", &[("day", &it.day.to_string()), ("days", &it.days.to_string())]) } else { t("build.card.pickedToday") };
                (m, self.builder(it, you, cx))
            }
            "review" => {
                let m = match it.pr {
                    Some(n) => tp("build.card.pr", &[("pr", &n.to_string())]),
                    None => t("build.card.reviewNoPr"),
                };
                (m, self.builder(it, you, cx))
            }
            _ => {
                let m = match it.version.as_deref().filter(|v| !v.is_empty()) {
                    Some(v) => tp("build.card.shippedIn", &[("version", v)]),
                    None => t("build.card.merged"),
                };
                (m, self.builder(it, false, cx))
            }
        };
        let up = (kind == "build" || kind == "review").then(|| it.last_update.as_ref().map(up_line)).flatten();
        div()
            .id(("card", id as usize))
            .flex()
            .flex_col()
            .gap(p(4.0))
            .w_full()
            .px(p(10.0))
            .pt(p(10.0))
            .pb(p(9.0))
            .rounded(p(12.0))
            .border_1()
            .border_color(if you { c("accent") } else { ca("accent", 0.2) })
            .bg(ca("accent", 0.035))
            .cursor_pointer()
            .aria_label(it.title.clone())
            .hover(move |s| if you { s.bg(ca("accent", 0.07)) } else { s.bg(ca("accent", 0.07)).border_color(ca("accent", 0.45)) })
            .child(div().text_color(if kind == "open" && it.locked { c("txt2") } else { c("hi") }).text_size(p(13.5)).font_weight(FontWeight::SEMIBOLD).line_height(relative(1.35)).child(it.title.clone()))
            .child(sub(m))
            .children(up)
            .child(div().mt(p(4.0)).text_color(c("txt2")).text_size(p(12.0)).child(who))
            .on_click(cx.listener(move |this, _, window, cx| this.pick(id, window, cx)))
            .into_any_element()
    }

    /// The builder on a card: their picture and name, a click on them opens their profile.
    fn builder(&mut self, it: &Job, you: bool, cx: &mut Context<Self>) -> Div {
        let name = it.who_name();
        let inner = div().flex().items_center().gap(p(7.0)).child(if you { person_av("", 22.0, it.picture(), true, cx) } else { person_av(&name, 22.0, it.picture(), false, cx) }).child(div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).group_hover("pp", |s| s.underline()).child(if you { t("build.you") } else { name.clone() }));
        match it.by.as_ref().filter(|b| !it.team && !b.id.is_empty()) {
            Some(by) => {
                let pid = by.id.clone();
                let tip = tp("build.person.profile", &[("name", &by.handle())]);
                div().child(
                    inner
                        .id(("pp", it.id as usize))
                        .group("pp")
                        .cursor_pointer()
                        .aria_label(tip.clone())
                        .tooltip(orbiterm_ui::tip(tip))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.open_profile(&pid, window, cx);
                        })),
                )
            }
            None => div().child(inner),
        }
    }
}

/// A card's quiet line: when it was last updated, or the word if it is slower than planned or stuck.
fn up_line(u: &LastUpdate) -> Div {
    let k = health(&u.status);
    let warn = k != "on_track";
    div()
        .flex()
        .items_center()
        .gap(p(5.0))
        .text_color(if warn { c("accent-soft") } else { c("txt3") })
        .font_family(orbiterm_ui::mono())
        .text_size(p(11.5))
        .when(warn, |d| d.child(health_icon(k, 12.0, c("accent-soft"))))
        .child(if warn { format!("{} · {}", t(&format!("build.hp.{k}")), ago(&u.at)) } else { format!("{} {}", t("build.card.updated"), ago(&u.at)) })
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
