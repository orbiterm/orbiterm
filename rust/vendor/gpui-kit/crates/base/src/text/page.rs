//! ORBITERM: a text laid out as a web page lays it out. Two blocks under one another share the larger of their margins, lists
//! have a browser's markers, a table is as wide as its cells, long code scrolls, and the page scrolls with its edges.
use std::collections::{HashMap, HashSet};

use gpui::{
    AnyElement, App, Bounds, Edges, Entity, FontWeight, GlobalElementId, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, PathBuilder, Pixels, ScrollHandle, SharedString, StatefulInteractiveElement as _, StyleRefinement,
    Styled as _, TextRun, Window, canvas, div, fill, point, prelude::FluentBuilder as _, px, size,
};

use super::{
    document::NodeRenderOptions,
    node::{BlockNode, CodeBlock, ColumnumnAlign, NodeContext, Table, block_element_id, body_font_size, heading_size, measure_table_columns, table_cell_padding_x, CELL_PAD_PX},
    stream_fade::TextLeafKey,
};
use crate::{StyledExt as _, scrollable_mask::horizontal_scroll_area};

/// The names of the surfaces an HTML block makes: a block moved to the middle or the right, and one that opens at a click.
pub(super) const CENTER: &str = "page-center";
pub(super) const RIGHT: &str = "page-right";
pub(super) const DETAILS: &str = "page-details";

/// What a page has beside the colours and sizes of [`super::TextViewStyle`].
#[derive(Clone, PartialEq)]
pub struct PageStyle {
    /// The page's greatest width, its padding included.
    pub width: Pixels,
    pub padding: Edges<Pixels>,
    pub line_height: Pixels,
    /// Titles and strong words.
    pub strong: Hsla,
    /// The ground of every second row of a table.
    pub stripe: Hsla,
    /// A key (`<kbd>`).
    pub key: StyleRefinement,
    /// Its signs are typed.
    pub typed: Option<Typed>,
}

/// A page whose signs are letters of its text: `-` before a list's item, `[x]` before a task.
#[derive(Clone, PartialEq)]
pub struct Typed {
    /// A title has as many # before it as it is deep, in this colour.
    pub titles: Option<Hsla>,
    /// A list's marks and numbers.
    pub items: Hsla,
    /// A task's box, open and done.
    pub open: Hsla,
    pub done: Hsla,
    /// A line across the page: how long each of its dashes is, and how far it is from one to the next. Whole without.
    pub dashes: Option<(Pixels, Pixels)>,
}

impl Typed {
    fn rule(&self, color: Hsla) -> gpui::Div {
        let Some((long, step)) = self.dashes else { return div().w_full().h(px(1.)).bg(color) };
        let paint = move |bounds: Bounds<Pixels>, _, window: &mut Window, _: &mut App| {
            let mut x = Pixels::ZERO;
            while x < bounds.size.width {
                let dash = size(long.min(bounds.size.width - x), bounds.size.height);
                window.paint_quad(fill(Bounds::new(bounds.origin + point(x, Pixels::ZERO), dash), color));
                x += step;
            }
        };
        div().w_full().h(px(1.)).child(canvas(|_, _, _| {}, paint).size_full())
    }
}

/// What the page keeps of its blocks, by their place on it: a row out of sight isn't drawn, and forgets.
#[derive(Default)]
pub(super) struct Kept {
    /// The `<details>` that are open.
    opened: HashSet<GlobalElementId>,
    /// How far code and tables are scrolled sideways.
    across: HashMap<GlobalElementId, ScrollHandle>,
}

struct Page<'a> {
    style: &'a PageStyle,
    kept: &'a Entity<Kept>,
    node_cx: &'a NodeContext,
    em: Pixels,
}

/// One block of the page, on its own row of the list: under the block before it, in the middle of the view.
pub(super) fn row(blocks: &[BlockNode], ix: usize, style: &PageStyle, kept: &Entity<Kept>, node_cx: &NodeContext, window: &mut Window, cx: &mut App) -> AnyElement {
    let page = Page { style, kept, node_cx, em: body_font_size(node_cx, window) };
    let block = &blocks[ix];
    let before = blocks[..ix].iter().rev().find(|block| !block.draws_nothing());
    let gap = match before {
        Some(before) if !block.draws_nothing() => page.margins(before, None, window).1.max(page.margins(block, None, window).0),
        _ => Pixels::ZERO,
    };
    let options = NodeRenderOptions { ix, is_last: true, is_first: before.is_none(), ..Default::default() };
    let shown = window.with_id(ix, |window| page.block(block, None, options, window, cx));
    let below = style.padding.bottom + page.margins(block, None, window).1;
    div()
        .id(ix)
        .w_full()
        .flex()
        .justify_center()
        .child(
            div()
                .w_full()
                .max_w(style.width)
                .pl(style.padding.left)
                .pr(style.padding.right)
                .pt(if ix == 0 { style.padding.top } else { gap })
                .when(ix + 1 == blocks.len(), |this| this.pb(below))
                .line_height(style.line_height)
                .child(div().w_full().min_w_0().child(shown)),
        )
        .into_any_element()
}

/// A line's height as the browser has it: WebKit leaves the fraction out.
fn line(height: Pixels) -> Pixels {
    if cfg!(target_os = "macos") { height.floor() } else { height }
}

/// A list with an empty line somewhere in it: its texts are paragraphs then, with room of their own.
fn is_loose(items: &[BlockNode]) -> bool {
    items.iter().any(|item| matches!(item, BlockNode::ListItem { spread: true, .. }))
}

impl Page<'_> {
    /// A block's margins above and below. Where nothing stands between a block's edge and its first or last block, their
    /// margins are the block's too. `item`: the block is in a list's item, and whether that list is a loose one.
    fn margins(&self, block: &BlockNode, item: Option<bool>, window: &Window) -> (Pixels, Pixels) {
        let em = self.em;
        let edges = |children: &[BlockNode], item| {
            let of = |block: Option<&BlockNode>| block.map_or(Default::default(), |block| self.margins(block, item, window));
            let mut shown = children.iter().filter(|block| !block.draws_nothing());
            let (first, last) = (shown.next(), shown.next_back());
            (of(first).0, of(last.or(first)).1)
        };
        match block {
            BlockNode::Paragraph(paragraph) if paragraph.bare => Default::default(),
            BlockNode::Paragraph(_) => match item {
                Some(true) => (em * 0.4, em * 0.4),
                Some(false) => Default::default(),
                None => (Pixels::ZERO, em),
            },
            BlockNode::Heading { level, .. } => {
                let size = heading_size(*level, self.node_cx, window);
                (size * 1.3, size * 0.6)
            }
            BlockNode::HorizontalRule { .. } => (em * 1.6, em * 1.6),
            BlockNode::List { children, .. } => {
                let (top, bottom) = edges(children, Some(is_loose(children)));
                (top.max(if item.is_some() { em * 0.25 } else { Pixels::ZERO }), bottom.max(em))
            }
            BlockNode::ListItem { children, .. } | BlockNode::Root { children, .. } => edges(children, item),
            // A summary is a line of its own, without margins.
            BlockNode::Surface { name, .. } if name == DETAILS => Default::default(),
            BlockNode::Surface { name, children, .. } if name == CENTER || name == RIGHT => edges(children, item),
            BlockNode::Blockquote { children, .. } => {
                let (top, bottom) = edges(children, None);
                (top, bottom.max(em))
            }
            _ => (Pixels::ZERO, em),
        }
    }

    /// Blocks under one another.
    fn flow(&self, blocks: &[BlockNode], item: Option<bool>, options: NodeRenderOptions, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let rows = self.stack(blocks, item, options, window, cx);
        rows.into_iter().map(|(gap, shown)| if gap > Pixels::ZERO { div().w_full().pt(gap).child(shown).into_any_element() } else { shown }).collect()
    }

    /// Blocks and the room over each.
    fn stack(&self, blocks: &[BlockNode], item: Option<bool>, options: NodeRenderOptions, window: &mut Window, cx: &mut App) -> Vec<(Pixels, AnyElement)> {
        let mut below = None;
        let mut rows = vec![];
        for (ix, block) in blocks.iter().enumerate().filter(|(_, block)| !block.draws_nothing()) {
            let (top, bottom) = self.margins(block, item, window);
            let gap = below.map_or(Pixels::ZERO, |below: Pixels| below.max(top));
            let options = NodeRenderOptions { ix, is_last: true, is_first: below.is_none(), ..options };
            below = Some(bottom);
            rows.push((gap, window.with_id(ix, |window| self.block(block, item, options, window, cx))));
        }
        rows
    }

    fn block(&self, block: &BlockNode, item: Option<bool>, options: NodeRenderOptions, window: &mut Window, cx: &mut App) -> AnyElement {
        let style = &self.node_cx.style;
        match block {
            BlockNode::Paragraph(paragraph) => {
                paragraph.render(paragraph.span.map(|span| TextLeafKey::block(span.start)), self.node_cx, window, cx)
            }
            BlockNode::Heading { level, children, span } => {
                let size = heading_size(*level, self.node_cx, window);
                let typed = self.style.typed.as_ref();
                let marks = typed.and_then(|typed| typed.titles).map(|color| div().flex_none().text_color(color).child(format!("{} ", "#".repeat(usize::from(*level)))));
                let rule = typed.filter(|_| *level == 1).map(|typed| typed.rule(style.border()).absolute().left_0().bottom_0());
                div()
                    .relative()
                    .flex()
                    .w_full()
                    .text_size(size)
                    .line_height(line(size * 1.25))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(self.style.strong)
                    .refine_style(&style.heading(*level))
                    .children(marks)
                    .child(div().flex_1().min_w_0().child(children.render(span.map(|span| TextLeafKey::block(span.start)), self.node_cx, window, cx)))
                    .children(rule)
                    .into_any_element()
            }
            BlockNode::Blockquote { children, .. } => {
                // The marks of the lists in it are drawn in the quote's colour.
                let color = gpui::TextStyleRefinement { color: Some(style.muted_foreground()), ..Default::default() };
                let blocks = window.with_text_style(Some(color), |window| self.flow(children, None, options, window, cx));
                div().w_full().text_color(style.muted_foreground()).refine_style(style.blockquote_style()).children(blocks).into_any_element()
            }
            BlockNode::Surface { name, children, .. } if name == CENTER || name == RIGHT => {
                let blocks = self.stack(children, item, options, window, cx);
                div()
                    .w_full()
                    .children(blocks.into_iter().map(|(gap, block)| {
                        // The text's own width, moved: a text aligned inside its box isn't found under the pointer.
                        div().w_full().pt(gap).flex().flex_col().map(|this| if name == CENTER { this.items_center().text_center() } else { this.items_end().text_right() }).child(block)
                    }))
                    .into_any_element()
            }
            BlockNode::Surface { name, children, .. } if name == DETAILS => self.details(children, options, window, cx),
            BlockNode::Root { children, .. } => div().w_full().children(self.flow(children, item, options, window, cx)).into_any_element(),
            BlockNode::List { children, ordered, start, .. } => {
                div().w_full().min_w_0().children(self.list(children, ordered.then_some(start.unwrap_or(1)), options, window, cx)).into_any_element()
            }
            BlockNode::CodeBlock(code) => self.code(code, options, window, cx),
            BlockNode::Table(table) => self.table(table, options, window, cx),
            BlockNode::HorizontalRule { .. } if let Some(typed) = &self.style.typed => typed.rule(style.border()).into_any_element(),
            BlockNode::HorizontalRule { .. } => div().w_full().h(px(1.)).bg(style.border()).into_any_element(),
            _ => block.render_block(options, self.node_cx, window, cx),
        }
    }

    /// Where a line's letters stand under its top, and how high they reach over that.
    fn baseline(&self, window: &Window) -> (Pixels, Pixels) {
        let run = TextRun { len: 1, font: window.text_style().font(), color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
        let shaped = window.text_system().layout_line("x", self.em, &[run], None);
        (shaped.baseline(self.style.line_height, window.scale_factor()), shaped.ascent.round())
    }

    fn list(&self, items: &[BlockNode], first: Option<u32>, options: NodeRenderOptions, window: &mut Window, cx: &mut App) -> Vec<AnyElement> {
        let (em, loose, indent) = (self.em, is_loose(items), self.em * 2.);
        let mut below = None;
        let mut rows = vec![];
        for (n, item) in items.iter().filter(|item| item.is_list_item()).enumerate() {
            let BlockNode::ListItem { children, checked, .. } = item else { continue };
            let (top, bottom) = self.margins(item, Some(loose), window);
            let gap = below.map_or(Pixels::ZERO, |below: Pixels| below.max(top).max(em * 0.25));
            below = Some(bottom);
            let inside = window.with_id(n, |window| self.flow(children, Some(loose), NodeRenderOptions { depth: options.depth + 1, ..options }, window, cx));
            // A task's box stands before its text; in a loose list it is the text's first letter, after the marker.
            let typed = self.style.typed.as_ref().filter(|_| checked.is_some());
            let mark = (typed.is_none() && (checked.is_none() || loose)).then(|| self.marker(first.map(|first| first.saturating_add(n as u32)), options.depth, window));
            let shift = em * if loose { 19.7 / 14. } else { 4.4 / 14. };
            rows.push(
                div()
                    .w_full()
                    .pt(gap)
                    .child(
                        div()
                            .w_full()
                            .min_h(self.style.line_height)
                            .relative()
                            .pl(indent)
                            .children(mark)
                            .when_some(typed.zip(*checked), |this, (typed, done)| {
                                let (sign, color) = if done { ("[x]\u{a0}", typed.done) } else { ("[ ]\u{a0}", typed.open) };
                                this.child(div().absolute().top_0().left_0().w(indent).flex().justify_end().whitespace_nowrap().text_color(color).child(sign))
                            })
                            .when_some(checked.filter(|_| typed.is_none()), |this, checked| {
                                let (left, up) = if loose { (em * (2. / 14.), em * (10. / 14.)) } else { (em * (-15.4 / 14.), em * (9. / 14.)) };
                                this.pl(indent + shift).child(self.task(checked).left(indent + left).top(self.baseline(window).0 - up))
                            })
                            .children(inside),
                    )
                    .into_any_element(),
            );
        }
        rows
    }

    /// What stands before a list's item: its number, or a dot, a ring, a square by how deep the list is.
    fn marker(&self, number: Option<u32>, depth: usize, window: &Window) -> AnyElement {
        let (baseline, ascent) = self.baseline(window);
        let reach = (ascent * 2. / 3.).floor();
        let indent = self.em * 2.;
        if let Some(typed) = &self.style.typed {
            let sign = number.map_or_else(|| "-".to_owned(), |number| format!("{number}."));
            return div().absolute().top_0().left_0().w(indent).flex().justify_end().whitespace_nowrap().text_color(typed.items).child(format!("{sign}\u{a0}")).into_any_element();
        }
        if let Some(number) = number {
            let space = if cfg!(target_os = "macos") { (reach / 2.).floor() } else { Pixels::ZERO };
            return div().absolute().top_0().left_0().w(indent - space).flex().justify_end().whitespace_nowrap().child(format!("{number}.\u{a0}")).into_any_element();
        }
        let size = ((reach + px(1.)) / 2.).floor();
        let top = baseline - ascent + (3. * (ascent - reach) / 2.).floor();
        let left = indent - reach - px(7.);
        let color = window.text_style().color;
        let mark = div().absolute();
        let mark = match depth {
            0 => mark.left(left).top(top).size(size).rounded_full().bg(color),
            // The ring's line lies on the edge, half of it outside.
            1 => mark.left(left - px(0.5)).top(top - px(0.5)).size(size + px(1.)).rounded_full().border_1().border_color(color),
            _ => mark.left(left).top(top).size(size).bg(color),
        };
        mark.into_any_element()
    }

    /// A task's box as the system draws one that can't be clicked.
    fn task(&self, done: bool) -> gpui::Div {
        let unit = self.em / 14.;
        let sheet = div().absolute().size(unit * 12.);
        if !done {
            return sheet.child(div().absolute().inset(unit * 0.5).rounded(unit * 3.5).bg(gpui::white()).border(unit).border_color(gpui::rgb(0xbdbdbd)));
        }
        sheet.rounded(unit * 4.).bg(gpui::rgb(0xf8f8f8)).child(
            canvas(
                |_, _, _| {},
                move |bounds: Bounds<Pixels>, _, window, _| {
                    let at = |x: f32, y: f32| bounds.origin + point(unit * x, unit * y);
                    let mut path = PathBuilder::stroke(unit * 1.4);
                    path.move_to(at(2.9, 6.2));
                    path.line_to(at(5.2, 8.9));
                    path.line_to(at(9.1, 3.4));
                    if let Ok(path) = path.build() {
                        window.paint_path(path, gpui::rgb(0x8c8c8c));
                    }
                },
            )
            .size_full(),
        )
    }

    /// `<details>`: its summary, and the rest once it is clicked.
    fn details(&self, children: &[BlockNode], options: NodeRenderOptions, window: &mut Window, cx: &mut App) -> AnyElement {
        let place = window.with_global_id("details".into(), |id, _| id.clone());
        let (kept, shown) = (self.kept.clone(), self.kept.read(cx).opened.contains(&place));
        let (unit, color, baseline) = (self.em / 14., window.text_style().color, self.baseline(window).0);
        let Some((summary, rest)) = children.split_first() else { return div().into_any_element() };
        let title = self.block(summary, Some(false), options, window, cx);
        let arrow = canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, _, window, _| {
                let corners = if shown { [(0.9, -9.7), (10., -9.7), (5.4, 0.)] } else { [(1.1, -9.5), (1.1, -0.5), (10.5, -5.)] };
                let at = |(x, y): (f32, f32)| bounds.origin + point(unit * x, baseline + unit * y);
                let mut path = PathBuilder::fill();
                path.move_to(at(corners[0]));
                path.line_to(at(corners[1]));
                path.line_to(at(corners[2]));
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            },
        );
        let below = rest.iter().rfind(|block| shown && !block.draws_nothing()).map_or(Pixels::ZERO, |last| self.margins(last, None, window).1);
        let rest = if shown { self.flow(rest, None, options, window, cx) } else { vec![] };
        div()
            .w_full()
            .pb(below)
            .child(
                div()
                    .id(SharedString::from(place.to_string()))
                    .w_full()
                    .relative()
                    .pl(unit * 14.4)
                    .child(arrow.absolute().left_0().top_0().size_full())
                    .child(title)
                    .on_click(move |_, _, cx| kept.update(cx, |kept, cx| {
                        if !kept.opened.remove(&place) {
                            kept.opened.insert(place.clone());
                        }
                        cx.notify();
                    })),
            )
            .children(rest)
            .into_any_element()
    }

    /// A block of code: its lines aren't broken, the block scrolls sideways.
    fn code(&self, code: &CodeBlock, options: NodeRenderOptions, window: &mut Window, cx: &mut App) -> AnyElement {
        let style = &self.node_cx.style;
        let scroll = self.across("code-scroll", code.span, options.ix, window, cx);
        let size = style.code_block().text.font_size.map_or(self.em, |size| size.to_pixels(window.rem_size()));
        // A line is as high as the page's own letters make it, and the code's stand where those would.
        let height = line(self.em * 1.45);
        let of = |family: Option<gpui::SharedString>, size: Pixels| {
            let mut font = window.text_style().font();
            if let Some(family) = family {
                font.family = family;
            }
            let run = TextRun { len: 1, font, color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
            window.text_system().layout_line("x", size, &[run], None).baseline(height, window.scale_factor())
        };
        let lower = of(None, self.em) - of(style.code_block().text.font_family.clone(), size);
        // The code scrolls under the block's padding, not under its round corners.
        let mut frame = style.code_block().clone();
        let padding = StyleRefinement { padding: std::mem::take(&mut frame.padding), ..Default::default() };
        // As wide as its longest line: in a block it would be as wide as the page, with nothing to scroll.
        let text = div().flex().flex_none().min_w_full().line_height(height).whitespace_nowrap().refine_style(&padding).child(div().flex_none().relative().top(lower).child(code.text_element(self.node_cx)));
        div()
            .w_full()
            .bg(style.code_background())
            .border_1()
            .border_color(style.border())
            .refine_style(&frame)
            .child(horizontal_scroll_area(block_element_id("code", code.span, options.ix), &scroll, &StyleRefinement::default().flex(), text))
            .into_any_element()
    }

    /// A table: as wide as its cells; on a narrower page every column gives up in the share of what it could, down to its
    /// longest word, and then the table scrolls.
    fn table(&self, table: &Table, options: NodeRenderOptions, window: &mut Window, cx: &mut App) -> AnyElement {
        let style = &self.node_cx.style;
        let count = table.children.iter().map(|row| row.children.len()).max().unwrap_or(0);
        let extra = table_cell_padding_x(style, window.rem_size()) - CELL_PAD_PX;
        let scale = window.scale_factor();
        let most: Vec<f32> = measure_table_columns(table, count, self.node_cx, window, cx)
            .into_iter()
            .enumerate()
            // The last column is measured without the line at its right.
            .map(|(ix, width)| ((width + extra + if ix + 1 == count { 1. } else { 0. }) * scale).ceil() / scale)
            .collect();
        let whole = most.iter().sum::<f32>() + 1.;
        let room = f32::from(self.style.width - self.style.padding.left - self.style.padding.right).min(f32::from(window.viewport_size().width));
        let least = if whole <= room / 2. { most.clone() } else { self.words(table, &most, window) };
        let scroll = self.across("table-scroll", table.span, options.ix, window, cx);
        // WebKit paints a line between two cells twice, once for each.
        let (line, row_count) = (style.border(), table.children.len());
        let between = if cfg!(target_os = "macos") { line.alpha(line.a * (2. - line.a)) } else { line };
        let mut ordinal = 0;
        let mut rows = Vec::with_capacity(table.children.len());
        for (row_ix, row) in table.children.iter().enumerate() {
            // Its place under the head.
            let n = row_ix + usize::from(table.headless);
            let mut cells = Vec::with_capacity(count);
            for ix in 0..count {
                let content = row.children.get(ix).map(|cell| {
                    let key = table.span.map(|span| TextLeafKey::table_cell(span.start, ordinal));
                    ordinal += 1;
                    cell.children.render(key, self.node_cx, window, cx)
                });
                // The table's own frame has the last line.
                let (last, outer) = (ix + 1 == count, if ix + 1 == count { 1. } else { 0. });
                let (most, least) = (most[ix] - outer, least[ix] - outer);
                let align = if n == 0 { ColumnumnAlign::Left } else { table.column_align(ix) };
                cells.push(
                    div()
                        .flex()
                        .flex_col()
                        .justify_center()
                        .map(|this| match align {
                            ColumnumnAlign::Center => this.items_center().text_center(),
                            ColumnumnAlign::Right => this.items_end().text_right(),
                            _ => this,
                        })
                        .flex_basis(px(most))
                        .flex_grow(0.)
                        // Shares, times a lot: shares that come to less than one would leave some of the width.
                        .flex_shrink((most - least) / most.max(1.) * 1000.)
                        .min_w(px(least))
                        .overflow_hidden()
                        .refine_style(style.table_cell())
                        .when(!last, |this| this.border_r_1())
                        .when(row_ix + 1 < row_count, |this| this.border_b_1())
                        .border_color(between)
                        .children(content),
                );
            }
            rows.push(
                div()
                    .w_full()
                    .flex()
                    .when(n == 0, |this| this.refine_style(style.table_head()))
                    .when(n > 0 && n % 2 == 0, |this| this.bg(self.style.stripe))
                    .children(cells),
            );
        }
        div()
            .w(px(whole))
            .max_w_full()
            .child(horizontal_scroll_area(
                block_element_id("table", table.span, options.ix),
                &scroll,
                &StyleRefinement::default(),
                div().w_full().min_w(px(least.iter().sum::<f32>() + 1.)).border_1().border_color(line).children(rows),
            ))
            .into_any_element()
    }

    /// The width of each column's longest word, with the cell's padding.
    fn words(&self, table: &Table, most: &[f32], window: &Window) -> Vec<f32> {
        let style = &self.node_cx.style;
        let around = table_cell_padding_x(style, window.rem_size()) + 1.;
        let mut longest = vec![(0, String::new(), false); most.len()];
        for (row_ix, row) in table.children.iter().enumerate() {
            for (slot, cell) in longest.iter_mut().zip(&row.children) {
                let text = cell.children.text();
                let Some(word) = text.split_whitespace().max_by_key(|word| word.chars().count()) else { continue };
                let count = word.chars().count();
                if count > slot.0 {
                    *slot = (count, word.to_owned(), row_ix == 0 && !table.headless);
                }
            }
        }
        let mut font = window.text_style().font();
        longest
            .into_iter()
            .zip(most)
            .map(|((_, word, head), most)| {
                font.weight = if head { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
                let run = TextRun { len: word.len(), font: font.clone(), color: Hsla::default(), background_color: None, underline: None, strikethrough: None };
                let width = window.text_system().layout_line(&word, self.em, &[run], None).width;
                (f32::from(width).ceil() + around).min(*most)
            })
            .collect()
    }

    fn across(&self, name: &'static str, span: Option<super::node::Span>, ix: usize, window: &mut Window, cx: &mut App) -> ScrollHandle {
        let place = window.with_global_id(block_element_id(name, span, ix), |id, _| id.clone());
        self.kept.update(cx, |kept, _| kept.across.entry(place).or_default().clone())
    }
}
