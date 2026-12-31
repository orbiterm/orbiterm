//! Drawing the rows: cells, the ruler and the sticky lines.
use super::line_text::{lay, over_text, under_text};
use super::*;

/// What a side of a row is.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Look {
    Same,
    /// Removed or inserted: its words are marked, or (`whole`) the line is.
    Changed { whole: bool },
}

pub(super) struct Cell<'a> {
    pub(super) side: char,
    pub(super) n: u32,
    pub(super) text: &'a str,
    pub(super) runs: Option<&'a Vec<Run>>,
    pub(super) marks: &'a [Mark],
    pub(super) look: Look,
    /// The numbers before it: its own, or both sides' (inline).
    pub(super) nums: [Option<u32>; 2],
}

/// A place in the text of one side: the line, from 1, and the byte in it.
pub(super) type Spot = (u32, usize);

/// The selected part of line `n`.
pub(super) fn picked(sel: &Option<(char, Spot, Spot)>, side: char, n: u32, len: usize) -> Option<Range<usize>> {
    let (s, a, b) = sel.as_ref()?;
    let (from, to) = if a <= b { (a, b) } else { (b, a) };
    if *s != side || n < from.0 || n > to.0 {
        return None;
    }
    let start = if n == from.0 { from.1.min(len) } else { 0 };
    let end = if n == to.0 { to.1.min(len) } else { len };
    (start < end || n != to.0).then_some(start..end)
}

const MINUS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="20"><rect x="0" y="9.5" width="7" height="1.2"/></svg>"#;
const PLUS: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="20"><rect x="0" y="9.5" width="7" height="1.2"/><rect x="2.9" y="6.5" width="1.2" height="7.2"/></svg>"#;

/// The same as letters in their own colour, as the two themes with a hand of their own have them.
fn paint_letter(plus: bool, row: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    let style = window.text_style();
    let run = TextRun { len: 1, font: Font { weight: FontWeight::BOLD, ..style.font() }, color: sign_color(plus), background_color: None, underline: None, strikethrough: None };
    let line = window.text_system().shape_line(if plus { "+" } else { "-" }.into(), style.font_size.to_pixels(window.rem_size()), &[run], None);
    let _ = line.paint(row.origin + point(cpx(3.0), px(0.0)), row.size.height, TextAlign::Left, None, window, cx);
}

fn sign_color(plus: bool) -> Hsla {
    c(if plus { "green" } else { "red" })
}

/// The column of the signs: one on each line a text wraps over.
fn signs(sign: Option<bool>, line_h: f32) -> Div {
    div().relative().flex_none().w(cpx(16.0)).children(sign.map(|plus| {
        canvas(
            |_, _, _| {},
            move |b, _, window, cx| {
                if hand::own() {
                    let mut y = b.top();
                    while y + px(1.0) < b.bottom() {
                        paint_letter(plus, Bounds::new(point(b.left(), y), size(b.size.width, px(line_h))), window, cx);
                        y += px(line_h);
                    }
                    return;
                }
                let (name, svg) = if plus { ("git-diff-plus", PLUS) } else { ("git-diff-minus", MINUS) };
                let (high, mut y) = (cpx(20.0), b.top());
                while y + px(1.0) < b.bottom() {
                    let at = Bounds::new(point(b.left() + cpx(3.0), y + (px(line_h) - high) / 2.0), size(cpx(8.0), high));
                    let _ = window.paint_svg(at, name.into(), Some(svg), TransformationMatrix::unit(), look::ln(), cx);
                    y += px(line_h);
                }
            },
        )
        .absolute()
        .size_full()
    }))
}

/// What is told of lines that are left out.
fn gap_words(hidden: usize) -> String {
    if hidden > 0 { tp("git.ed.hidden", &[("count", &hidden.to_string())]) } else { "\u{22EF}".to_string() }
}

/// Where the changes are, down the strip. Painted, not laid out: a big diff has thousands of them. Those that touch are one.
fn paint_marks(marks: Arc<[Block]>, tops: Rc<[f32]>, view: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |b, _, window, _| {
            let mut quad = |side: char, y: f32, end: f32| {
                let (x, color) = if side == 'a' { (0.0, "a1") } else { (15.0, "a2") };
                let (inset, color) = if hand::own() { (1.5, sign_color(side != 'a')) } else { (0.0, ca(color, 0.65)) };
                window.paint_quad(fill(Bounds::new(b.origin + point(cpx(x + inset), px(y)), gpui::size(cpx(15.0 - 2.0 * inset), px(end - y))), color));
            };
            let part = f32::from(b.size.height) / tops.last().copied().unwrap_or(0.0).max(view).max(1.0);
            // The last row goes on to the end of the view.
            let rows = tops.len().saturating_sub(1);
            let at = |row: usize| if row == rows { f32::from(b.size.height) } else { tops.get(row).copied().unwrap_or(0.0) * part };
            for side in ['a', 'b'] {
                let mut run: Option<(f32, f32)> = None;
                for m in marks.iter().filter(|m| m.side == side) {
                    let (y, end) = (at(m.from), at(m.to).max(at(m.from) + 2.0));
                    match &mut run {
                        Some((_, last)) if y <= *last => *last = last.max(end),
                        _ => {
                            if let Some((y, end)) = run.replace((y, end)) {
                                quad(side, y, end);
                            }
                        }
                    }
                }
                if let Some((y, end)) = run {
                    quad(side, y, end);
                }
            }
        },
    )
    .absolute()
    .size_full()
}

impl DiffPane {
    pub(super) fn cell(&self, s: Cell, cx: &mut Context<Self>) -> Div {
        let (line_h, ch) = (px(self.line_h), self.ch);
        let deleted = s.side == 'a';
        let cur = self.cursor.is_some_and(|c| (c.line, c.side) == (s.n, s.side));
        let (wash, strong) = if deleted { (look::del(), look::del_t()) } else { (look::ins(), look::ins_t()) };
        let changed = s.look != Look::Same;
        let sel = picked(&self.sel, s.side, s.n, s.text.len());
        let shown = lay(s.text, s.runs, s.marks, changed.then_some(strong), sel, self.sel_ink, highlight::is_css(&self.spec.path));
        let styled = StyledText::new(shown.text).with_highlights(shown.styles);
        let (layout, map, len, n, side, indent) = (styled.layout().clone(), Rc::new(shown.map), s.text.len(), s.n, s.side, shown.indent);
        let blame = cur.then(|| self.blame.as_ref().map(|b| b.line.clone().into())).flatten();
        let under = (!shown.lead.is_empty() || !shown.washes.is_empty()).then(|| under_text(layout.clone(), shown.lead, shown.washes, ch * indent as f32, ch));
        let over_it = (blame.is_some() || !shown.swatches.is_empty()).then(|| over_text(layout.clone(), shown.swatches, blame, self.size));
        let white: Rc<str> = s.text[..leading(s.text).1].into();
        // The byte of the line's own text under the mouse.
        let spot = move |at: Point<Pixels>| {
            let first = layout.bounds();
            if at.x < first.left() && at.y < first.top() + line_h {
                let col = (indent as f32 - f32::from(first.left() - at.x) / ch).round().max(0.0) as usize;
                return (0..=white.len()).find(|i| leading(&white[..*i]).0 >= col).unwrap_or(white.len());
            }
            let ix = layout.index_for_position(at).unwrap_or_else(|near| near);
            map.iter().rev().find(|(shown, _)| *shown <= ix).map_or(0, |(shown, own)| own + (ix - shown)).min(len)
        };
        let (down, over) = (spot.clone(), spot);
        let numbers = if s.nums[1].is_some() || self.mode() == Some(ViewMode::Inline) { 2 } else { 1 };
        let digits = if numbers == 2 { 4.0 } else { 5.0 };
        div()
            .relative()
            .flex()
            .flex_none()
            .w_full()
            .min_h(line_h)
            .pr(cpx(14.0))
            .overflow_hidden()
            .when(changed, |d| d.bg(wash))
            .when(cur && !changed, |d| d.bg(look::hover()))
            // The stronger wash over the first one, as two layers.
            .when(s.look == Look::Changed { whole: true }, |d| d.child(div().absolute().size_full().top_0().left_0().bg(strong)))
            .children((0..numbers).map(|i| {
                div()
                    .flex_none()
                    .w(px(ch * digits) + cpx(3.0))
                    .text_right()
                    .text_color(match changed {
                        true if hand::own() => sign_color(!deleted),
                        _ if cur => look::code_fg(),
                        _ => look::ln(),
                    })
                    .children(s.nums[i].map(|n| n.to_string()))
            }))
            .child(signs(changed.then_some(!deleted), self.line_h))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .pl(px(ch * indent as f32))
                    .cursor_text()
                    .children(under)
                    .child(styled)
                    .children(over_it),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    let at = down(ev.position);
                    this.press(side, n, at, ev, cx);
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                if ev.pressed_button != Some(MouseButton::Left) || !this.selecting {
                    return;
                }
                if let Some((s, _, head)) = &mut this.sel
                    && *s == side
                {
                    let to = (n, over(ev.position));
                    if *head != to {
                        *head = to;
                        cx.notify();
                    }
                }
            }))
    }

    pub(super) fn item(&mut self, ix: usize, cx: &mut Context<Self>) -> AnyElement {
        let State::Ready(r) = &self.state else { return div().into_any_element() };
        let Some(&(ri, part)) = r.flat.get(ix) else { return div().into_any_element() };
        let row = &r.model.rows[ri as usize];
        let make = |side: char, look: Look, nums: [Option<u32>; 2], cx: &mut Context<Self>| {
            let (n, text, marks): (u32, &Text, &[Mark]) = match (row, side) {
                (Row::Eq { a, ta, .. }, 'a') => (*a, ta, &[]),
                (Row::Eq { b, tb, .. }, _) => (*b, tb, &[]),
                (Row::Mod { a, ta, ma, .. }, 'a') => (*a, ta, ma),
                (Row::Mod { b, tb, mb, .. }, _) => (*b, tb, mb),
                (Row::Del { a, ta }, _) => (*a, ta, &[]),
                (Row::Ins { b, tb }, _) => (*b, tb, &[]),
                (Row::Gap { .. }, _) => return div(),
            };
            let runs = if side == 'a' { &r.runs_a } else { &r.runs_b }.get((n as usize).saturating_sub(1));
            let nums = if nums == [None, None] { [Some(n), None] } else { nums };
            self.cell(Cell { side, n, text, runs, marks, look, nums }, cx)
        };
        let (words, whole) = (Look::Changed { whole: false }, Look::Changed { whole: true });
        // Stripes of 2 with 6 between them, the first a pixel before the edge.
        let ground = if hand::own() { checkerboard(ca("rule", 0.16), f32::from(cpx(4.0))) } else { pattern_slash(look::fill(), 2.0 * self.dots, 6.0 * self.dots) };
        let hatch = || div().relative().flex_1().min_w_0().overflow_hidden().child(div().absolute().top_0().bottom_0().right_0().left(-cpx(1.0)).bg(ground));
        // A side of the two: the line, and the hatch under it when the other one wraps over more lines.
        let half = |cell: Div| div().flex().flex_col().flex_1().min_w_0().child(cell).child(hatch());
        let mid = || {
            let mid = div().flex_none().w(cpx(35.0));
            if hand::own() { mid.flex().justify_between().child(hand::upright()).child(hand::upright()) } else { mid.border_l_1().border_r_1().border_color(hair()) }
        };
        let both = |a: Div, b: Div| div().w_full().flex().child(a).child(mid()).child(b);
        match (row, r.model.mode) {
            // In the middle only between two sides, as the page's css has it.
            (Row::Gap { n }, _) if hand::own() => div()
                .w_full()
                .flex()
                .items_center()
                .gap(u(10.0))
                .h(cpx(20.0))
                .text_color(c("dim"))
                .text_size(u(12.0))
                .line_height(cpx(20.0))
                .child(hand::dashes().flex_1().w_auto())
                .child(gap_words(*n))
                .child(hand::dashes().flex_1().w_auto())
                .into_any_element(),
            (Row::Gap { n }, mode) => div()
                .w_full()
                .flex()
                .items_center()
                .when(mode == ViewMode::Split, |d| d.justify_center())
                .h(cpx(20.0))
                .bg(hand::well(0.25))
                .text_color(c("dim"))
                .font_family(look::font())
                .text_size(u(12.0))
                .line_height(cpx(20.0))
                .child(gap_words(*n))
                .into_any_element(),
            (_, ViewMode::Single) => make(r.model.single, Look::Same, [None, None], cx).into_any_element(),
            (Row::Eq { a, b, .. }, ViewMode::Inline) => make('b', Look::Same, [Some(*a), Some(*b)], cx).into_any_element(),
            (Row::Del { a, .. }, ViewMode::Inline) => make('a', whole, [Some(*a), None], cx).into_any_element(),
            (Row::Ins { b, .. }, ViewMode::Inline) => make('b', whole, [None, Some(*b)], cx).into_any_element(),
            (Row::Mod { a, .. }, ViewMode::Inline) if part == 1 => make('a', words, [Some(*a), None], cx).into_any_element(),
            (Row::Mod { b, .. }, ViewMode::Inline) => make('b', words, [None, Some(*b)], cx).into_any_element(),
            (Row::Eq { .. }, _) => both(half(make('a', Look::Same, [None, None], cx)), half(make('b', Look::Same, [None, None], cx))).into_any_element(),
            (Row::Mod { .. }, _) => both(half(make('a', words, [None, None], cx)), half(make('b', words, [None, None], cx))).into_any_element(),
            (Row::Del { .. }, _) => both(half(make('a', whole, [None, None], cx)), hatch()).into_any_element(),
            (Row::Ins { .. }, _) => both(hatch(), half(make('b', whole, [None, None], cx))).into_any_element(),
        }
    }

    /// A strip at the right of an editor: its slider, its cursor, or (`changes`) where the changes are.
    pub(super) fn ruler(&self, id: &'static str, changes: bool, mine: Option<f32>, cx: &mut Context<Self>) -> Stateful<Div> {
        let State::Ready(r) = &self.state else { return div().id(id) };
        let (top, total, view) = self.scroll();
        let total = total.max(1.0);
        let size = (view / total * view).max(if changes { 4.0 } else { 20.0 }).min(view);
        let y = top / (total - view).max(1.0) * (view - size);
        let on = self.drag == Some(id);
        let (rest, strong) = if changes { (0.18, 0.26) } else { (0.22, 0.38) };
        let marks = changes.then(|| paint_marks(r.marks.clone(), self.tops.clone(), view));
        div()
            .id(id)
            .relative()
            .flex_none()
            .h_full()
            // 13 and its line.
            .w(cpx(if changes { 30.0 } else { 14.0 }))
            .map(|d| match changes {
                _ if hand::own() => d.child(div().absolute().left_0().top_0().bottom_0().child(hand::upright())),
                true => d.bg(look::code_bg()),
                false => d.border_l_1().border_color(black().opacity(0.35)),
            })
            .children(marks)
            .children(mine.map(|at| div().absolute().left_0().right_0().h(cpx(2.0)).top(px(at / total * view)).bg(c("code-cursor"))))
            .when(changes || total > view + 1.0, |d| {
                d.child(
                    div()
                        .id("slider")
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(y))
                        .h(px(size))
                        .map(|d| if hand::own() { d.child(hand::slider(on)) } else { d.bg(ca("a7", if on { strong } else { rest })) })
                        .hover(|s| if hand::own() { s } else { s.bg(ca("a7", if changes { 0.26 } else { 0.30 })) }),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                    let at = f32::from(ev.position.y - this.list.viewport_bounds().top());
                    // On the slider it is held where it was taken; elsewhere its middle comes there.
                    this.grab = if (y..y + size).contains(&at) { at - y } else { size / 2.0 };
                    this.drag = Some(id);
                    this.drag_to(at, size, cx);
                    cx.stop_propagation();
                }),
            )
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _, cx| {
                let by = f32::from(ev.delta.pixel_delta(px(this.line_h)).y);
                let (top, ..) = this.scroll();
                this.scroll_to(top - by, cx);
                cx.stop_propagation();
            }))
    }

    /// The lines opening the blocks the top line sits in: five at most, pinned over the text of a side.
    pub(super) fn sticky(&self, side: char, cx: &mut Context<Self>) -> Option<Div> {
        let State::Ready(r) = &self.state else { return None };
        if self.scroll().0 <= 0.0 {
            return None;
        }
        let top = self.list.logical_scroll_top().item_ix;
        let line = r.flat.get(top..)?.iter().find_map(|(i, _)| r.model.rows[*i as usize].number(side))?;
        let heads = heads(line, |n| Some(r.line(side, n)));
        if heads.is_empty() {
            return None;
        }
        let shadow = BoxShadow { color: black(), offset: point(px(0.0), px(3.0)), blur_radius: px(4.0), spread_radius: px(-2.0), inset: false };
        let under = |d: Div| if hand::own() { d.relative().child(div().absolute().left_0().right_0().bottom_0().child(hand::dashes())) } else { d.shadow(vec![shadow]) };
        Some(under(div().bg(look::code_bg()).occlude()).children(heads.into_iter().map(|n| {
            let text = r.line(side, n);
            let runs = if side == 'a' { &r.runs_a } else { &r.runs_b }.get(n as usize - 1);
            let shown = lay(text, runs, &[], None, None, None, highlight::is_css(&self.spec.path));
            let styled = StyledText::new(shown.text).with_highlights(shown.styles);
            let boxes = (!shown.swatches.is_empty()).then(|| over_text(styled.layout().clone(), shown.swatches, None, self.size));
            div()
                .id(("sticky", n as usize * 2 + usize::from(side == 'b')))
                .flex()
                .h(px(self.line_h))
                .overflow_hidden()
                .cursor_pointer()
                .hover(|s| s.bg(look::hover()))
                .child(div().flex_none().w(px(self.ch * if r.model.mode == ViewMode::Inline { 4.0 } else { 5.0 }) + cpx(3.0)).text_right().text_color(look::ln()).child(n.to_string()))
                .child(div().flex_none().w(cpx(16.0)))
                .child(div().flex_1().min_w_0().pl(px(self.ch * shown.indent as f32)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(styled).children(boxes))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let State::Ready(r) = &this.state else { return };
                    if let Some(ix) = r.flat.iter().position(|(i, _)| r.model.rows[*i as usize].number(side) == Some(n)) {
                        this.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.0) });
                        cx.notify();
                    }
                }))
        })))
    }
}
