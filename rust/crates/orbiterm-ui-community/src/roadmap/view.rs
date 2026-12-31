//! The page itself: the poll, what the votes made, and the Build board (roadmap.css `.rm-*`, `.vb-*`, `.bld-board`).

mod board;

use super::art::*;
use super::model::*;
use super::why::Why;
use super::{KEY, Roadmap};
use crate::common::{iso_ms, people, upper};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_ui::hand::{self, Looks, Pieces, State, either};
use orbiterm_ui::line::{CssFont, holding};
use orbiterm_ui::motion::{ms, toward};
use orbiterm_ui::shape::spaced;
use orbiterm_ui::{c, ca, em, fmt, icon, one_line, panel_numbered};
use std::time::Duration;

const WIDE: f32 = 1240.0;
const NARROW: f32 = 700.0;

/// "Mon, Nov 3", in Turkish "3 Kas Pzt" (what `Intl` gives for weekday, day and month).
pub fn day(iso: &str) -> String {
    match iso_ms(iso) {
        Some(ms) => {
            let d = fmt::day(chrono::DateTime::from_timestamp_millis(ms as i64).map(|d| d.with_timezone(&chrono::Local).date_naive()).unwrap_or_default());
            if orbiterm_base::i18n::lang() == "tr" { format!("{d} {}", fmt::weekday(ms)) } else { format!("{}, {d}", fmt::weekday(ms)) }
        }
        None => String::new(),
    }
}

/// "5 min ago" for ten days, then the day (roadmap.js `ago`).
pub fn ago(iso: &str) -> String {
    let Some(ms) = iso_ms(iso) else { return String::new() };
    match ((orbiterm_base::now_ms() - ms) / 60_000.0).round() as i64 {
        ..1 => t("common.time.now"),
        m @ 1..60 => count("common.time.min", m),
        m @ 60..1440 => count("common.time.hour", m / 60),
        m @ 1440..14_400 => count("common.time.day", m / 1440),
        _ => day(iso),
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
        // css px, as the page's media queries see it (main's text size is a page zoom)
        let width: f32 = f32::from(window.viewport_size().width) / orbiterm_ui::scope::zoom();
        let store = self.store.read(cx);
        let (poll, failed, board, board_gone, board_failed) = (store.poll.clone(), store.failed, store.board.clone(), store.board_gone, store.board_failed);
        let meta = t(if board_gone { "roadmap.meta.vote" } else { "roadmap.meta.board" });
        let body = match (&board, board_gone) {
            (Some(b), false) => self.board_page(poll.as_ref(), failed, b, width, cx).into_any_element(),
            _ => self.poll_page(poll.as_ref(), failed, board_failed && !board_gone, width, cx).into_any_element(),
        };
        self.phone = width <= 520.0;
        self.writing = self.composer.focus_handle(cx).is_focused(window);
        let layer = self.layer(width, cx);
        panel_numbered(t("roadmap.tag"), meta, Some(1))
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
                    .child(div().w_full().px(p(if width <= 900.0 { 14.0 } else { 20.0 })).pb(p(if width <= 900.0 { 40.0 } else { 44.0 })).child(body)),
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
                page = page.child(centered(empty_line(text)));
            }
            Some(po) if po.ballot.is_empty() => {
                page = page.child(centered(div().mt(p(26.0)).mb(p(24.0)).flex().flex_col().items_center().child(headline(t("roadmap.empty.head"))).child(div().mt(p(8.0)).text_color(c("dim")).text_size(p(13.0)).child(t("roadmap.empty.sub")))));
                page = page.child(centered(div()).child(self.made(po)));
            }
            Some(po) => {
                let (status, caption) = self.status_and_caption(po, false);
                let head = centered(div().mt(p(26.0)).mb(p(24.0)).flex().flex_col().items_center().child(headline(t("roadmap.question"))).child(status).child(div().mt(p(8.0)).text_color(c("dim")).text_size(p(13.0)).child(caption)));
                page = page.child(head).child(centered(self.poll_rows(po, Row::Big, width, cx))).child(centered(div()).child(self.made(po)));
            }
        }
        let idea = centered(div().mt(p(34.0)).mb(p(18.0)).flex().items_center().justify_between().gap(p(18.0)).px(p(18.0)).py(p(14.0)).rounded(p(12.0)).border_1().map(|d| if hand::own() { d } else { d.border_dashed() }).border_color(hand::rim(either(0.32, 0.13))))
            .child(rich(&t("roadmap.idea.box"), &[], &IDEA).flex_1())
            .child(self.ghost("idea-box", cx));
        page = page.child(idea);
        if board_failed {
            page = page.child(centered(empty_line(t("roadmap.page.boardOffline"))));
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
            .border_color(hand::rim(0.5))
            .text_color(either(c("accent-soft"), c("accent")))
            .text_size(p(14.0))
            .font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD))
            .as_key()
            .cursor_pointer()
            .aria_label(t("roadmap.idea.btn"))
            .hover(|s| s.border_color(c("accent")).text_color(c("hi")).shadow(glow(ca("accent", 0.35), 12.0)).as_key_over())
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
            div().size(p(11.0)).rounded_full().border(px(either(1.5, 1.0))).border_color(if on { c("accent") } else { either(c("accent"), orbiterm_ui::line()) }).when(on, |d| d.bg(c("accent")).shadow(glow(ca("accent", 0.7), 8.0)))
        }));
        let base = div().flex().when(!short, |d| d.w_full()).items_center().gap(p(if short { 7.0 } else { 9.0 })).mt(p(if short { 0.0 } else { 14.0 })).text_size(p(size)).text_color(c("txt2")).when(!short, |d| d.justify_center());
        let status = if hand::own() && short && !self.nudge && !(poll.revealed && k >= n) {
            // In these letters the words run on after the dots.
            let said = if k > 0 { count("roadmap.status.more", poll.left()) } else { count("roadmap.status.choose", n) };
            let rest = t(if poll.revealed { "roadmap.status.toUse" } else { "roadmap.status.toSee" });
            let word = |w: &str, strong: bool| div().when(strong, |d| d.text_color(c("hi")).font_weight(FontWeight::BOLD)).child(w.to_owned());
            div().flex().flex_wrap().items_center().gap_x(em(0.6)).text_size(p(size)).text_color(c("txt2")).child(dots).children(said.split(' ').map(|w| word(w, true)).chain(rest.split(' ').map(|w| word(w, false))).collect::<Vec<_>>())
        } else if self.nudge {
            // A shake of the head, once for every tap too many.
            let line = base.text_color(c("amber")).child(dots.flex_none()).child(div().min_w_0().child(t("roadmap.status.free"))).with_animation(("rm-shake", self.nudges), Animation::new(Duration::from_millis(350)), |d, at| d.relative().left(px(5.0 * -(at * 5.0 * std::f32::consts::PI).sin() * (1.0 - at))));
            div().child(line)
        } else if poll.revealed && k >= n {
            base.text_color(c("green"))
                .child(icon(CHECK, either(if short { 15.0 } else { 20.0 }, 16.0) / orbiterm_ui::TEXT, c("green")))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(t("roadmap.status.thanks")))
                .when(!short, |d| d.child(div().text_color(c("txt2")).child(t("roadmap.status.change"))))
        } else {
            let said = if k > 0 { count("roadmap.status.more", poll.left()) } else { count("roadmap.status.choose", n) };
            base.child(dots.flex_none()).child(div().min_w_0().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(said)).child(div().min_w_0().child(t(if poll.revealed { "roadmap.status.toUse" } else { "roadmap.status.toSee" })))
        };
        let mut parts: Vec<String> = Vec::new();
        if short && poll.revealed && k >= n {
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
            let (cs, tsz, wsz, bsz) = match variant {
                Row::Big => (26.0, 17.0, 15.0, 13.0),
                Row::Column => (20.0, 13.5, 12.0, 11.0),
                Row::Across => (20.0, 14.0, 12.0, 11.0),
            };
            let check = div()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(p(cs))
                .rounded_full()
                .border(px(2.0))
                .border_color(if it.mine { c("accent") } else { ca("accent", 0.6) })
                .when(it.mine, |d| d.bg(c("accent")).when(!small, |d| d.shadow(glow(ca("accent", 0.55), 12.0))))
                .transition(ms(150))
                .when(!it.mine, |d| d.group_hover("opt", |s| s.border_color(c("accent"))))
                .when(it.mine, |d| d.child(icon(CHECK, (if small { 12.0 } else { 15.0 }) / orbiterm_ui::TEXT, c("ink"))));
            let check = match hand::check(it.mine) {
                // As high as the title's line, so that it stands beside its first one.
                Some(sign) => div().flex_none().flex().items_center().justify_center().w(p(if small { 24.0 } else { 26.0 })).h(p(cs)).text_size(p(if small { 13.0 } else { 14.0 })).child(sign),
                None => check,
            };
            let title = div().text_color(c("hi")).text_size(p(tsz)).font_weight(either(FontWeight::SEMIBOLD, FontWeight::BOLD)).line_height(relative(1.35)).when(hand::own(), |d| d.group_hover("opt", |s| s.text_color(hand::on()))).child(it.title.clone());
            let why = (!it.why.is_empty() || it.by.is_some()).then(|| {
                // 64ch of the system's font at the two sizes.
                let (lines, widest) = if small { (1.4, 484.0) } else { (1.5, 590.0) };
                let by = it.by.as_ref().map(|by| format!("· {}", tp("roadmap.opt.by", &[("name", &by.handle())])).into());
                div().max_w(p(widest)).text_color(c("txt2")).text_size(p(wsz)).line_height(relative(lines)).child(Why { text: it.why.replace('\n', " ").into(), by, by_size: bsz, one_line: variant == Row::Across })
            });
            let meter = poll.revealed.then(|| {
                let (high, round) = if small { (6.0, 3.0) } else { (8.0, 4.0) };
                div().h(p(high)).w_full().rounded(p(round)).overflow_hidden().when(!hand::own(), |d| d.bg(ca("accent", 0.12))).child({
                    if hand::own() {
                        let own = move |k: f32| hand::bar(k, c(if top { "amber" } else { "accent" }), hand::RAIL).unwrap_or_else(|| div().into_any_element());
                        return div().size_full().child(toward("far", share as f32, Duration::from_millis(600), own).calm());
                    }
                    let bar = div().h_full().rounded(p(round)).bg(if top { c("amber") } else { c("accent-soft") });
                    let bar = bar.when(top, |d| d.shadow(glow(ca("amber", 0.5), 8.0)));
                    if grow {
                        bar.with_animation(("rm-grow", id as usize), Animation::new(Duration::from_millis(900)).with_easing(|t| orbiterm_ui::ease::bezier(0.2, 0.8, 0.2, 1.0, t)), move |d, at| d.w(relative(share as f32 * at))).into_any_element()
                    } else {
                        toward("far", share as f32, Duration::from_millis(600), move |k| bar.w(relative(k)).into_any_element()).curve(|t| orbiterm_ui::ease::bezier(0.2, 0.8, 0.2, 1.0, t)).calm().into_any_element()
                    }
                })
            });
            let num = poll.revealed.then(|| {
                let pct = div().text_color(c("hi")).font_family(orbiterm_ui::mono()).font_weight(FontWeight::BOLD).text_size(p(if small { 14.0 } else { 17.0 })).child(fmt::percent(share, 0));
                let tail = if top {
                    div().px(p(7.0)).py(p(1.0)).rounded(p(5.0)).bg(ca("amber", 0.16)).text_color(c("amber")).as_word(c("amber")).font_family(orbiterm_ui::mono()).text_size(p(if small { 11.0 } else { 12.0 })).font_weight(FontWeight::EXTRA_BOLD).child(format!("#{rank}"))
                } else {
                    div().text_color(c("dim")).text_size(p(bsz)).whitespace_nowrap().child(count("roadmap.votes", it.votes))
                };
                (pct, tail)
            });
            let body = match variant {
                Row::Big => {
                    let main = div().flex_1().min_w_0().flex().flex_col().gap(p(5.0)).pt(p(2.0)).child(title).children(why).children(meter.map(|m| div().mt(p(9.0)).child(m)));
                    let right = num.map(|(a, b)| div().min_w(p(58.0)).pt(p(1.0)).flex().flex_col().items_end().gap(p(4.0)).child(a).child(b));
                    div().flex().items_start().gap(p(16.0)).child(check).child(main).child(share_in(id, grow, right))
                }
                Row::Column => {
                    let line = match (meter, num) {
                        (Some(m), Some((a, b))) => Some(div().flex().items_center().gap(p(10.0)).mt(p(4.0)).child(div().flex_1().child(m)).child(share_in(id, grow, Some(div().min_w(p(74.0)).flex().flex_row_reverse().items_center().justify_end().gap(p(6.0)).child(a).child(b))))),
                        _ => None,
                    };
                    let main = div().flex_1().min_w_0().flex().flex_col().gap(p(3.0)).child(title.min_h(p(cs))).children(why).children(line);
                    div().flex().items_start().gap(p(10.0)).child(check).child(main)
                }
                Row::Across => {
                    let text = div().flex_1().min_w_0().flex().flex_col().gap(p(2.0)).child(title).children(why.map(|w| w.line_clamp(1)));
                    let phone = width <= 520.0;
                    // The bars' place is kept while there are none, so nothing moves when they come.
                    let bar = (!phone || meter.is_some()).then(|| div().flex_none().map(|d| if phone { d.w_full() } else { d.w(relative(0.3)).min_w(p(90.0)) }).children(meter));
                    let right = num.map(|(a, b)| div().min_w(p(76.0)).flex().flex_row_reverse().items_center().justify_end().gap(p(8.0)).child(a).child(b));
                    div().flex().items_center().gap(p(10.0)).child(check).child(div().flex_1().min_w_0().flex().map(|d| if phone { d.flex_col().gap(p(7.0)) } else { d.items_center().gap(p(16.0)) }).child(text.when(phone, |d| d.w_full())).children(bar)).child(share_in(id, grow, right))
                }
            };
            let (above, aside, below) = match variant {
                Row::Big => (17.0, 20.0, 17.0),
                Row::Column => (10.0, either(11.0, 4.0), 11.0),
                Row::Across => (10.0, 14.0, 10.0),
            };
            let on = it.mine;
            div()
                .id(("opt", id as usize))
                .w_full()
                .group("opt")
                .px(p(aside))
                .pt(p(above))
                .pb(p(below))
                .rounded(p(12.0))
                .when(!hand::own(), |d| d.border_1())
                .relative()
                .cursor_pointer()
                .aria_label(format!("{}. {}", it.title, t(if it.mine { "roadmap.opt.mine" } else { "roadmap.opt.vote" })))
                .tooltip(orbiterm_ui::tip(t(if it.mine { "roadmap.opt.mine" } else { "roadmap.opt.vote" })))
                .map(|d| {
                    if hand::own() {
                        let picked = on && hand::blocks();
                        d.bg(if picked { ca("accent", 0.12) } else { hand::wash(0.035) }).when(picked, |d| d.shadow(edge(ca("accent", 0.6))))
                    } else if on && small {
                        d.border_color(orbiterm_ui::hand::rim(0.5)).bg(orbiterm_ui::hand::wash(0.07))
                    } else if on {
                        d.border_color(c("accent")).bg(orbiterm_ui::hand::pick(0.12))
                    } else {
                        d.border_color(orbiterm_ui::hand::rim(0.2)).bg(orbiterm_ui::hand::wash(0.035))
                    }
                })
                .transition(ms(150))
                .hover(|s| if hand::own() { if on && hand::blocks() { s } else { s.bg(hand::tile_over()) } } else if on { s } else { s.border_color(orbiterm_ui::hand::rim(0.6)).bg(orbiterm_ui::hand::touch(0.07)) })
                .child(body)
                .children(hand::under_row())
                .on_click(cx.listener(move |this, _, window, cx| this.vote(id, window, cx)))
        });
        let gap = if hand::characters() { 0.0 } else if small || hand::blocks() { 6.0 } else { 10.0 };
        div().flex().flex_col().gap(p(gap)).children(rows)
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
                .relative()
                .map(|d| if hand::own() { d.child(hand::dashes().absolute().bottom_0().left_0()) } else { d.border_b_1().border_color(ca("accent", 0.09)) })
                .child(div().flex_none().w(p(112.0)).flex().child(div().px(p(9.0)).py(px(2.0)).rounded(p(10.0)).bg(bg).text_color(color).as_word(color).font_family(orbiterm_ui::mono()).text_size(p(11.0)).font_weight(FontWeight::BOLD).child(spaced(&pill, 0.05))))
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
        let h3 = |text: String, first: bool| if let Some(own) = hand::section(&upper(&text)) { own.mt(p(if first { 0.0 } else { 22.0 })).mb(p(6.0)).text_size(p(12.0)) } else { div().mt(p(if first { 0.0 } else { 22.0 })).mb(p(6.0)).text_color(c("dim")).font_family(orbiterm_ui::mono()).font_weight(FontWeight::BOLD).text_size(p(12.0)).child(spaced(&upper(&text), 0.14)) };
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
                    line(it, t(if prog { "roadmap.made.progress" } else { "roadmap.made.planned" }), if prog { either(c("cyan"), c("amber")) } else { either(c("accent-soft"), c("sky")) }, if prog { ca("cyan", 0.14) } else { ca("accent", 0.16) })
                }))
            })
            .when(!shipped.is_empty(), |d| {
                d.child(h3(t("build.st.shipped"), next.is_empty())).children(shipped.iter().map(|it| line(it, it.version.clone().filter(|v| !v.is_empty()).unwrap_or_else(|| t("build.st.shipped")), c("green"), ca("green", 0.14))))
            })
    }

    // ---------- the board's first column ----------

    fn vote_col(&mut self, poll: Option<&Poll>, failed: bool, variant: Row, width: f32, cx: &mut Context<Self>) -> Div {
        let across = variant == Row::Across;
        let mut inner = div().flex().flex_col();
        let mut foot = div().mt(p(12.0)).map(|d| if across { d.mx(p(6.0)).mb(p(4.0)).flex().flex_wrap().items_center().gap_x(p(16.0)).gap_y(p(4.0)) } else { d.mx(p(4.0)).mb(p(2.0)) });
        match poll {
            None => {
                inner = inner.child(if failed { board::empty(t("roadmap.offline.title"), Some(t("roadmap.offline.sub"))) } else { board::empty(t("common.loading"), None) });
            }
            Some(po) if po.ballot.is_empty() => {
                inner = inner.child(board::empty(t("roadmap.empty.title"), Some(t("roadmap.empty.sub"))));
            }
            Some(po) => {
                let (status, caption) = self.status_and_caption(po, true);
                inner = inner.child(self.poll_rows(po, variant, width, cx));
                foot = foot.child(status).child(div().text_color(c("txt3")).text_size(p(12.0)).line_height(relative(1.45)).map(|d| if across { d.min_w_0().flex_grow(1.0).flex_shrink(1.0).flex_basis(p(260.0)) } else { d.mt(p(5.0)).mb(p(10.0)) }).child(caption));
            }
        }
        let ghost = self.ghost("idea-col", cx).tooltip(orbiterm_ui::tip(t("roadmap.idea.title"))).justify_center().text_size(p(13.0)).map(|d| if across { d.h(p(32.0)).ml_auto() } else { d.w_full().h(p(34.0)) });
        let foot = foot.child(ghost);
        let count_ = poll.map(|p_| p_.ballot.len());
        self.column_frame("vote", div().child(t("roadmap.question")).into_any_element(), count_.map(|n| n as i64), div().flex().flex_col().child(inner).child(foot))
    }
}

pub(crate) fn size(n: i64) -> String {
    if (1..=3).contains(&n) { t(&format!("build.size.{n}")) } else { String::new() }
}

/// The page's heading.
pub(crate) fn headline(text: String) -> Div {
    if hand::own() {
        return div().text_color(hand::heading(c("hi"))).text_size(p(26.0)).font_weight(FontWeight::BOLD).child(text);
    }
    // Word by word, so that it can wrap; a space at this size is 5.2 wide.
    let words = text.split(' ').map(|word| spaced(word, -0.01));
    div().text_color(c("hi")).text_size(p(26.0)).font_weight(FontWeight::BOLD).child(div().flex().flex_wrap().gap_x(p(5.2)).children(words))
}

/// A line that says there is nothing to show (`.mn-empty`).
fn empty_line(text: String) -> Div {
    div().px(p(8.0)).py(p(18.0)).text_center().text_size(p(15.0)).text_color(c("dim")).child(text)
}

/// The share and the place at a row's end; they fade in when the results have just come.
fn share_in(id: i64, grow: bool, num: Option<Div>) -> AnyElement {
    let num = num.unwrap_or_else(div).flex_none();
    if !grow {
        return num.into_any_element();
    }
    num.with_animation(("rm-fade", id as usize), Animation::new(Duration::from_millis(600)).with_easing(orbiterm_ui::ease::ease), |d, at| d.opacity(at)).into_any_element()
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
