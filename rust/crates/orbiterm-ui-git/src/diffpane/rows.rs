//! Drawing the rows: cells, the ruler and the sticky lines.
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

/// A line made ready to draw.
pub(super) struct Shown {
    pub(super) text: SharedString,
    pub(super) styles: Vec<(Range<usize>, HighlightStyle)>,
    /// Where a byte of the drawn text comes from: (drawn, own), at each place the two run apart.
    pub(super) map: Vec<(usize, usize)>,
    /// The columns its text starts at: a long line wraps under its own indent.
    pub(super) indent: usize,
}

pub(super) fn lay(own: &str, runs: Option<&Vec<Run>>, marks: &[Mark], mark: Option<Hsla>, sel: Option<Range<usize>>, css: bool) -> Shown {
    let (cols, bytes) = leading(own);
    // Nothing is cut away that a mark or the selection has to show.
    let cut = if (mark.is_some() && marks.iter().any(|(s, _)| *s < bytes)) || sel.as_ref().is_some_and(|s| s.start < bytes) { 0 } else { bytes };
    let mut text = String::with_capacity(own.len() + 8);
    let mut map = vec![(0, cut)];
    let mut boxes = vec![];
    let swatches = if css { highlight::swatches(own) } else { vec![] };
    let mut col = if cut == 0 { 0 } else { cols };
    for (i, ch) in own[cut..].char_indices().map(|(i, ch)| (i + cut, ch)) {
        if let Some((_, color)) = swatches.iter().find(|(at, _)| *at == i) {
            boxes.push((text.len()..text.len() + 3, HighlightStyle { color: Some(*color), ..Default::default() }));
            text.push('\u{25A0}');
            map.push((text.len(), i));
        }
        if ch == '\t' {
            let n = 4 - col % 4;
            text.extend(std::iter::repeat_n(' ', n));
            col += n;
            map.push((text.len(), i + 1));
        } else {
            text.push(ch);
            col += 1;
        }
    }
    let to = |at: usize| {
        let (shown, from) = map.iter().rev().find(|(_, o)| *o <= at).copied().unwrap_or((0, cut));
        (shown + at.saturating_sub(from)).min(text.len())
    };
    let span = |r: &Range<usize>| to(r.start.max(cut))..to(r.end.max(cut));
    let better = runs.and_then(|runs| highlight::better(own, runs));
    let syntax = runs.into_iter().flatten().map(|(r, k)| (span(r), if *k == Kind::Comment { better.unwrap_or(highlight::style(*k)) } else { highlight::style(*k) })).filter(|(r, _)| !r.is_empty());
    let mut styles: Vec<_> = combine_highlights(syntax, boxes).collect();
    let mut wash = |r: Range<usize>, color: Hsla| {
        if !r.is_empty() {
            styles = combine_highlights(std::mem::take(&mut styles), [(r, HighlightStyle { background_color: Some(color), ..Default::default() })]).collect();
        }
    };
    if let Some(color) = mark {
        for (s, e) in marks {
            wash(span(&(*s..*e)), color);
        }
    }
    if let Some(s) = sel {
        wash(span(&s), ca("selection", 0.45));
    }
    Shown { text: text.into(), styles, map, indent: if cut == 0 { 0 } else { cols } }
}

impl DiffPane {
    pub(super) fn cell(&self, s: Cell, cx: &mut Context<Self>) -> Div {
        let (line_h, ch) = (px(self.line_h), self.ch);
        let deleted = s.side == 'a';
        let cur = self.cursor.is_some_and(|c| (c.line, c.side) == (s.n, s.side));
        let (wash, strong) = if deleted { (look::del(), look::del_t()) } else { (look::ins(), look::ins_t()) };
        let changed = s.look != Look::Same;
        let sel = picked(&self.sel, s.side, s.n, s.text.len());
        let shown = lay(s.text, s.runs, s.marks, changed.then_some(strong), sel, highlight::is_css(&self.spec.path));
        let styled = StyledText::new(shown.text).with_highlights(shown.styles);
        let (layout, map, len, n, side) = (styled.layout().clone(), Rc::new(shown.map), s.text.len(), s.n, s.side);
        // The byte of the line's own text under the mouse.
        let spot = move |at: Point<Pixels>| {
            let ix = layout.index_for_position(at).unwrap_or_else(|near| near);
            map.iter().rev().find(|(shown, _)| *shown <= ix).map_or(0, |(shown, own)| own + (ix - shown)).min(len)
        };
        let (down, over) = (spot.clone(), spot);
        let sign = if !changed { "" } else if deleted { "\u{2212}" } else { "+" };
        let blame = cur.then(|| self.blame.as_ref().map(|b| b.line.clone())).flatten();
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
                    .text_color(if cur { look::code_fg() } else { look::ln() })
                    .children(s.nums[i].map(|n| n.to_string()))
            }))
            .child(div().flex_none().w(cpx(16.0)).pl(cpx(3.0)).text_color(look::ln()).child(sign))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .pl(px(ch * shown.indent as f32))
                    .cursor_text()
                    .child(div().min_w_0().child(styled))
                    .children(blame.map(|b| {
                        div().flex_1().min_w_0().pl(px(3.0 * self.size)).overflow_hidden().whitespace_nowrap().text_color(ca("a7", 0.45)).child(b)
                    })),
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
        let hatch = || div().flex_1().min_w_0().bg(pattern_slash(look::fill(), 1.0, 7.0));
        // A side of the two: the line, and the hatch under it when the other one wraps over more lines.
        let half = |cell: Div| div().flex().flex_col().flex_1().min_w_0().child(cell).child(hatch());
        let mid = || div().flex_none().w(cpx(35.0)).border_l_1().border_r_1().border_color(hair());
        let both = |a: Div, b: Div| div().w_full().flex().child(a).child(mid()).child(b);
        match (row, r.model.mode) {
            (Row::Gap { n }, _) => div()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .h(cpx(20.0))
                .bg(black().opacity(0.25))
                .text_color(c("dim"))
                .font_family(mono())
                .text_size(u(12.0))
                .child(if *n > 0 { tp("git.ed.hidden", &[("count", &n.to_string())]) } else { "\u{22EF}".to_string() })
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
        let rows = r.flat.len().max(1) as f32;
        // A short diff doesn't fill the strip: its marks sit where its rows are.
        let span = if total > view + 1.0 { 1.0 } else { (rows * self.line_h / total).min(1.0) };
        // Painted, not laid out: a big diff has thousands of them. Those that touch are one.
        let marks = changes.then(|| r.marks.clone()).map(|marks| {
            canvas(
                |_, _, _| {},
                move |b, _, window, _| {
                    let mut quad = |side: char, y: f32, end: f32| {
                        let (x, color) = if side == 'a' { (px(0.0), "a1") } else { (cpx(15.0), "a2") };
                        window.paint_quad(fill(Bounds::new(b.origin + point(x, px(y)), gpui::size(cpx(15.0), px(end - y))), ca(color, 0.65)));
                    };
                    let high = f32::from(b.size.height);
                    for side in ['a', 'b'] {
                        let mut run: Option<(f32, f32)> = None;
                        for m in marks.iter().filter(|m| m.side == side) {
                            let y = m.from as f32 / rows * high * span;
                            let end = (m.to as f32 / rows * high * span).max(y + 2.0);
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
        });
        div()
            .id(id)
            .relative()
            .flex_none()
            .h_full()
            // 13 and its line.
            .w(cpx(if changes { 30.0 } else { 14.0 }))
            .map(|d| if changes { d.bg(look::code_bg()) } else { d.border_l_1().border_color(black().opacity(0.35)) })
            .children(marks)
            .children(mine.map(|at| div().absolute().left_0().right_0().h(cpx(2.0)).top(px((at + self.line_h / 2.0) / total * view)).bg(c("code-cursor"))))
            .when(changes || total > view + 1.0, |d| {
                d.child(
                    div()
                        .id("slider")
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(y))
                        .h(px(size))
                        .bg(ca("a7", if on { strong } else { rest }))
                        .hover(|s| s.bg(ca("a7", if changes { 0.26 } else { 0.30 }))),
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
        Some(div().bg(look::code_bg()).shadow(vec![shadow]).occlude().children(heads.into_iter().map(|n| {
            let text = r.line(side, n);
            let runs = if side == 'a' { &r.runs_a } else { &r.runs_b }.get(n as usize - 1);
            let shown = lay(text, runs, &[], None, None, false);
            div()
                .id(("sticky", n as usize * 2 + usize::from(side == 'b')))
                .flex()
                .h(px(self.line_h))
                .overflow_hidden()
                .cursor_pointer()
                .hover(|s| s.bg(look::hover()))
                .child(div().flex_none().w(px(self.ch * if r.model.mode == ViewMode::Inline { 4.0 } else { 5.0 }) + cpx(3.0)).text_right().text_color(look::ln()).child(n.to_string()))
                .child(div().flex_none().w(cpx(16.0)))
                .child(div().flex_1().min_w_0().pl(px(self.ch * shown.indent as f32)).overflow_hidden().whitespace_nowrap().text_ellipsis().child(StyledText::new(shown.text).with_highlights(shown.styles)))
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
