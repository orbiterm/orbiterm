//! Drawing the page: only the blocks on the screen are shaped and painted. The cards of files are elements laid over it.

use super::rules::Kind;
use super::{geom, Drag, Geom, NoteEditor, Pos, FONT, STEP};
use crate::{c, ca, glyph, ink};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_notes::document::is_known;
use orbiterm_notes::util::len16;
use orbiterm_ui::hand;
use orbiterm_ui::shape::Hand;

const BULLETS: [&str; 3] = ["•", "◦", "▪"];

pub(super) fn bx(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

/// The page and how it scrolls, the cards in view, and the places of the page with a pointer of their own.
type Ready = (Hitbox, OwnScroll, Vec<AnyElement>, Vec<(Hitbox, CursorStyle)>);

impl NoteEditor {
    pub(crate) fn canvas(view: Entity<Self>) -> impl IntoElement {
        let v = view.clone();
        canvas(
            move |bounds, window, cx| -> Ready {
                let page = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                let (own, cards) = v.update(cx, |ed, cx| ed.prepare(&page, window, cx));
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let hands = v.read(cx).hands().into_iter().map(|(b, s)| (window.insert_hitbox(b, HitboxBehavior::Normal), s)).collect();
                    let cards = cards
                        .into_iter()
                        .map(|(mut card, at)| {
                            card.prepaint_at(at, window, cx);
                            card
                        })
                        .collect();
                    (page, own, cards, hands)
                })
            },
            move |bounds, (page, own, mut cards, hands): Ready, window, cx| {
                own.listen(&page, window, cx);
                window.set_cursor_style(CursorStyle::IBeam, &page);
                for (hitbox, style) in &hands {
                    window.set_cursor_style(*style, hitbox);
                }
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    view.update(cx, |ed, cx| ed.paint_page(window, cx));
                    // (After the page: a press on a card's button is the card's.)
                    listen(&view, page, window);
                    for card in &mut cards {
                        card.paint(window, cx);
                    }
                    view.update(cx, |ed, cx| ed.paint_over(window, cx));
                });
                own.paint(window, cx);
                if view.read(cx).focus.is_focused(window) {
                    let focus = view.read(cx).focus.clone();
                    window.handle_input(&focus, ElementInputHandler::new(bounds, view.clone()), cx);
                }
            },
        )
        .absolute()
        .size_full()
    }

    /// Works out which blocks are in view, shapes them and lays out the cards among them.
    fn prepare(&mut self, page: &Hitbox, window: &mut Window, cx: &mut Context<Self>) -> (OwnScroll, Vec<(AnyElement, Point<Pixels>)>) {
        let u = self.unit;
        // What floats over the page was placed for another size: once more, now that this one is known.
        let mut again = self.area.size != page.bounds.size;
        self.area = page.bounds;
        let width = f32::from(self.area.size.width) - (self.pad.1 + self.pad.3) * u - self.bar_room;
        if (width - self.width).abs() > 0.5 {
            // The line at the top stays there when the page gets another width.
            self.rebuild_tops();
            let first = self.block_at_y(self.scroll_y() - self.pad.0 * u);
            let into = self.scroll_y() - self.tops[first];
            let had = self.width > 0.0;
            self.width = width;
            self.guess_all();
            self.rebuild_tops();
            if had && self.scroll_y() > 0.0 {
                self.scroll_to(self.tops[first] + into.min(self.height_of(first)));
            }
        }
        self.rebuild_tops();
        if std::mem::take(&mut self.show_caret) {
            self.reveal(window);
        }
        let (view_h, tall) = (self.view_h(), self.page_h());
        let own = self.scroll.prepaint_own(page, px(tall), Some(orbiterm_ui::scroll::slim()), window, cx);
        (self.stretch, self.bar_room) = (f32::from(own.stretched(window)), f32::from(own.room()));
        let mut cards = Vec::new();
        for _ in 0..4 {
            let top = self.view_top() - self.pad.0 * u;
            let mut i = self.block_at_y(top);
            let mut y = self.tops[i];
            let mut shifted = 0.0;
            self.vis.clear();
            cards.clear();
            while i < self.blocks.len() && y < top + view_h {
                let before = self.height_of(i);
                let s = self.shaped(i, window);
                if self.blocks[i].kind == "file" && let Some(mut card) = self.file_card(i, cx) {
                    let room = size(AvailableSpace::Definite(px(self.width)), AvailableSpace::MinContent);
                    let h = f32::from(card.layout_as_root(room, window, cx).height);
                    self.set_height(i, h);
                    cards.push((i, card));
                }
                let now = self.height_of(i);
                // A block above the top that turned out another height must not push the page about.
                if self.tops[i] < top {
                    shifted += now - before;
                }
                self.vis.push((i, y, s));
                y += now;
                i += 1;
            }
            if !self.tops_dirty {
                break;
            }
            self.rebuild_tops();
            let end = (self.page_h() - view_h).max(0.0);
            if shifted != 0.0 {
                self.scroll.shift(px(shifted));
                self.seen_at += shifted;
            }
            if !(0.0..=end).contains(&self.scroll_y()) {
                self.scroll_to(self.scroll_y());
            }
        }
        // The scroll bar was made for the height guessed before.
        again |= (self.page_h() - tall).abs() > 0.5;
        if again {
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        for v in &mut self.vis {
            v.1 = self.tops[v.0];
        }
        (own, cards.into_iter().map(|(i, card)| (card, self.on_window(0.0, self.tops[i]))).collect())
    }

    /// The links, boxes and the grip: where the pointer is a hand.
    fn hands(&self) -> Vec<(Bounds<Pixels>, CursorStyle)> {
        let u = self.unit;
        let mut out = Vec::new();
        for (i, top, s) in &self.vis {
            let b = &self.blocks[*i];
            let g = geom(b, u, *i == 0);
            let place = |x: f32, y: f32, w: f32, h: f32| Bounds::new(self.on_window(x, top + y), size(px(w), px(h)));
            if !b.has_text() {
                out.push((place(0.0, 0.0, self.width, self.height_of(*i)), CursorStyle::Arrow));
                continue;
            }
            for k in &s.links {
                let (a, z) = if k.md { (k.ts, k.te) } else { (k.s, k.e) };
                out.extend(s.span_rects(&b.text, a, z).into_iter().map(|(x, y, w)| (place(g.x + x, g.top + g.pad_t + y, w, s.line_h), CursorStyle::PointingHand)));
            }
            if b.kind == "todo" && !self.locked() {
                out.push((place(b.indent as f32 * STEP * u, g.top, 14.0 * u, g.line_h), CursorStyle::PointingHand));
            }
        }
        if let Some(r) = self.grip_at() {
            out.push((r, if matches!(self.drag, Some(Drag::Grip { .. })) { CursorStyle::ClosedHand } else { CursorStyle::OpenHand }));
        }
        out
    }

    fn paint_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.focus.is_focused(window);
        let blank = self.is_blank();
        self.paint_marks(window, cx);
        for k in 0..self.vis.len() {
            self.paint_block(k, focused, blank, window, cx);
        }
        self.paint_others(window, cx);
    }

    /// What lies over the cards too: the grip, where a moved block lands.
    fn paint_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let u = self.unit;
        if let Some(Drag::Grip { slot: Some(slot), unit, .. }) = self.drag {
            // Nothing is said while it would land where it is.
            if slot < unit.0 || slot > unit.1 {
                let at = self.on_window(0.0, self.tops.get(slot).copied().unwrap_or(self.total()));
                let line = Bounds::new(at - point(px(0.0), px(1.0)), size(px(self.width), px(2.0)));
                if !hand::own() {
                    window.paint_drop_shadows(line, Corners::all(px(1.0)), &[BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.6)).blur_radius(px(6.0))]);
                }
                window.paint_quad(fill(line, hand::on()).corner_radii(px(1.0)));
            }
        }
        if let Some(r) = self.grip_at() {
            let held = matches!(self.drag, Some(Drag::Grip { .. })) || r.contains(&self.pointer);
            if hand::own() {
                let sign = shape_words("::", Font { weight: FontWeight::BOLD, ..font(orbiterm_ui::mono()) }, 13.0 * u, if held { hand::on() } else { c("dim") }, window);
                let _ = sign.paint(point(r.center().x - sign.width() / 2.0, r.top()), r.size.height, TextAlign::Left, None, window, cx);
                return;
            }
            if held {
                window.paint_quad(fill(r, ca("accent", 0.16)).corner_radii(px(5.0 * u)));
            }
            let dots = Bounds::centered_at(r.center(), size(px(10.0 * u), px(16.0 * u)));
            paint_icon(glyph::GRIP, dots, c(if held { "accent" } else { "dim" }), window, cx);
        }
    }

    /// Where the grip of the block under the pointer (or the one being moved) is.
    pub(crate) fn grip_at(&self) -> Option<Bounds<Pixels>> {
        if self.locked() {
            return None;
        }
        let i = match self.drag {
            Some(Drag::Grip { unit, .. }) => unit.0,
            Some(_) => return None,
            None => self.hover?,
        };
        let u = self.unit;
        let b = self.blocks.get(i)?;
        // Beside the first line of the page's own text size (a heading's is taller); a divider's line is all there is of it.
        let (from, line) = if b.kind == "divider" { (9.0 * u, 1.0) } else { (geom(b, u, i == 0).top, FONT * 1.5 * u) };
        let (left, tall) = (self.area.left() + px(6.0 * u), px(22.0 * u));
        let top = self.on_window(0.0, *self.tops.get(i)? + from).y + (px(line) - tall) / 2.0;
        let top = top.min(self.area.bottom() - tall).max(self.area.top()).round();
        Some(Bounds::new(point(left, top), size(px(18.0 * u), tall)))
    }

    fn hint_for(&self, i: usize, focused: bool, blank: bool) -> Option<String> {
        let b = &self.blocks[i];
        if !b.text.is_empty() || !(blank || focused && self.caret.b == i && self.bsel.is_none()) || self.waiting {
            return None;
        }
        Some(match b.kind.as_str() {
            "p" if blank => t("notes.ph.blank"),
            "p" => t("notes.ph.p"),
            "h1" | "h2" | "h3" | "quote" | "code" => t(&format!("notes.cmd.{}.name", b.kind)),
            "todo" => t("notes.ph.todo"),
            "bullet" | "num" => t("notes.ph.list"),
            _ => return None,
        })
    }

    /// What a block has beside or under its words, and whether words follow.
    fn paint_before(&self, i: usize, place: Bounds<Pixels>, g: &Geom, dim: impl Fn(Hsla) -> Hsla, window: &mut Window, cx: &mut App) -> bool {
        let (b, u) = (&self.blocks[i], self.unit);
        let (left, y, w, h) = (f32::from(place.left()), f32::from(place.top()), f32::from(place.size.width), f32::from(place.size.height));
        let mark_x = left + b.indent as f32 * STEP * u;
        match b.kind.as_str() {
            "divider" => {
                let row = bx(mark_x, y + (h - 1.0) / 2.0, w - (mark_x - left), 1.0);
                if hand::own() {
                    hand::paint_dashes(row, dim(crate::line()), window);
                } else {
                    window.paint_quad(fill(row, dim(crate::line())));
                }
                return false;
            }
            "file" => return false,
            "code" => window.paint_quad(quad(bx(left, y + g.top, w, h - g.top - g.bottom), 4.0 * u, dim(ink::code().1), 1.0, dim(crate::hair()), BorderStyle::Solid)),
            "quote" if hand::own() => hand::beside_at().iter().for_each(|x| window.paint_quad(fill(bx(left + x * u, y, u, h), dim(ink::quote().0)))),
            "quote" => window.paint_quad(fill(bx(left, y, 3.0 * u, h), dim(ink::quote().0))),
            "todo" => {
                let side = 12.0 * u;
                let r = bx(mark_x + u, y + g.top + ((g.mark - side) / 2.0).round(), side, side);
                let (px_, py) = self.local(self.pointer);
                let over = self.hover == Some(i) && !self.locked() && self.on_box(i, px_, py);
                if hand::own() {
                    paint_task(r, b.checked, dim(if over { hand::on() } else { ink::task(b.checked) }), u, window, cx);
                    return true;
                }
                if over {
                    window.paint_drop_shadows(r, Corners::default(), &[BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.5)).blur_radius(px(6.0))]);
                }
                window.paint_quad(quad(r, 0.0, if b.checked { dim(c("accent")) } else { transparent_black() }, 1.0, dim(c("accent")), BorderStyle::Solid));
                if b.checked {
                    paint_icon(glyph::TICKED, r, dim(c("ink")), window, cx);
                }
            }
            "bullet" => {
                let dot = shape_words(BULLETS[b.indent as usize % 3], font(self.family.clone()), g.font_px, dim(c("accent")), window);
                let x = mark_x + (14.0 * u - f32::from(dot.width())) / 2.0;
                let _ = dot.paint(point(px(x), px(y + g.top)), px(g.mark), TextAlign::Left, None, window, cx);
            }
            "num" => {
                // Right against the text, so the dots stand in a line.
                let n = format!("{}.", self.numbers.get(i).copied().unwrap_or(1));
                let even = Font { features: FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)])), ..font(self.family.clone()) };
                let line = shape_words(&n, even, g.font_px, dim(ink::number()), window);
                let x = (mark_x + 18.0 * u - f32::from(line.width())).max(mark_x - 4.0 * u);
                let _ = line.paint(point(px(x), px(y + g.top)), px(g.mark), TextAlign::Left, None, window, cx);
            }
            kind if !is_known(kind) => {
                window.paint_quad(quad(bx(left, y + 3.0 * u, w, h - 6.0 * u), 4.0, transparent_black(), 1.0, dim(if hand::own() { crate::hair() } else { crate::line() }), BorderStyle::Dashed));
                self.words(&t("notes.block.newer"), left + 8.0 * u + 1.0, y + 3.0 * u, FONT * 0.9 * u, dim(c(if hand::own() { "txt3" } else { "dim" })), h - 6.0 * u, window, cx);
                return false;
            }
            _ => {}
        }
        true
    }

    fn paint_block(&self, k: usize, focused: bool, blank: bool, window: &mut Window, cx: &mut App) {
        let (i, ref s) = (self.vis[k].0, self.vis[k].2.clone());
        let b = &self.blocks[i];
        let u = self.unit;
        let g = geom(b, u, i == 0);
        let (h, w) = (self.height_of(i), self.width);
        let risen = self.risen(i);
        let at = self.on_window(0.0, self.vis[k].1 + 4.0 * u * (1.0 - risen));
        let (left, y) = (f32::from(at.x), f32::from(at.y));
        let moving = matches!(self.drag, Some(Drag::Grip { unit, slot: Some(_), .. }) if i >= unit.0 && i < unit.1);
        let dim = |color: Hsla| color.opacity(if moving { 0.4 } else { risen });
        if self.bsel.is_some_and(|(a, z)| i >= a && i <= z) {
            window.paint_quad(fill(bx(left, y + g.top, w, h - g.top - g.bottom), hand::pick(0.16)));
        }
        let (text_x, text_y) = (left + g.x, y + g.top + g.pad_t);
        if !self.paint_before(i, bx(left, y, w, h), &g, dim, window, cx) {
            return;
        }
        // The selection under the letters.
        if let Some((a, z)) = self.part_in(i).filter(|_| self.link.is_none() && self.selection().is_some()) {
            let (drop, tall) = self.letters(&g, window);
            for (rx, ry, rw) in s.span_rects(&b.text, a, z) {
                // As tall as the letters, and up to those of the row above.
                let top = if ry > 0.0 { drop + tall - g.line_h } else { drop };
                window.paint_quad(fill(bx(text_x + rx, text_y + ry + top, rw, drop + tall - top), ink::selected()));
            }
            if b.text.is_empty() && self.selection().is_some_and(|(_, end)| i < end.b) {
                window.paint_quad(fill(bx(text_x, text_y + drop, g.line_h * 0.3, tall), ink::selected()));
            }
        }
        // In streamer mode the lines are bars: their length, not their words. (The pages' blur leaves large headings readable.)
        if crate::state::streamer(cx) {
            for (x, y, w) in s.span_rects(&b.text, 0, len16(&b.text)) {
                window.paint_quad(fill(bx(text_x + x, text_y + y + g.line_h * 0.28, w, g.line_h * 0.44), c("txt").opacity(0.22)).corner_radii(px(g.line_h * 0.2)));
            }
            return;
        }
        for r in &s.rules {
            let step = if r.kind == Kind::Hidden { 2.0 * r.h } else { f32::INFINITY };
            let mut x = 0.0;
            while x < r.w && (x == 0.0 || x + r.h <= r.w) {
                window.paint_quad(fill(bx(text_x + r.x + x, text_y + r.y, r.w.min(step / 2.0), r.h), r.color));
                x += step;
            }
        }
        if let Some(sign) = ink::sign(&b.kind) {
            // In the margin, where it takes no room.
            let sign = shape_words(sign, font(orbiterm_ui::mono()), 10.0 * u, dim(c("dim2")), window);
            let _ = sign.paint(point(px(left - 4.0 * u) - sign.width(), px(text_y)), px(g.line_h * 1.1), TextAlign::Left, None, window, cx);
        }
        for (li, line) in s.lines.iter().enumerate() {
            let origin = point(px(text_x), px(text_y + s.ys[li]));
            let _ = line.paint_background(origin, px(g.line_h), TextAlign::Left, None, window, cx);
            let _ = line.paint(origin, px(g.line_h), TextAlign::Left, None, window, cx);
        }
        if let Some(hint) = self.hint_for(i, focused, blank) {
            // `.nb-text.is-empty::before` floats with no height: the hint takes the block's width and wraps under itself.
            let run = TextRun { len: hint.len(), font: font(self.family.clone()), color: c("dim2"), background_color: None, underline: None, strikethrough: None };
            let room = px((w - g.x - g.right).max(40.0));
            if let Ok(lines) = window.text_system().shape_text(hint.into(), px(g.font_px), &[run], Some(room), None) {
                let mut top = text_y;
                for line in lines {
                    let _ = line.paint(point(px(text_x), px(top)), px(g.line_h), TextAlign::Left, None, window, cx);
                    top += g.line_h * (line.wrap_boundaries().len() + 1) as f32;
                }
            }
        }
        if let Some(m) = self.marked.as_ref().filter(|_| self.caret.b == i) {
            for (rx, ry, rw) in s.span_rects(&b.text, m.start, m.end) {
                window.paint_quad(fill(bx(text_x + rx, text_y + ry + g.line_h - 2.0, rw, 1.0), c("txt")));
            }
        }
        if focused && self.caret.b == i && self.bsel.is_none() && !self.locked() && (self.selection().is_none() || self.marked.is_some()) {
            let (cx_, cy) = s.point_for(&b.text, self.caret.at);
            window.paint_quad(fill(bx(text_x + cx_ - 0.5, text_y + cy + 1.0, 1.5 * u.max(1.0), g.line_h - 2.0), hand::on()));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn words(&self, text: &str, x: f32, y: f32, font_px: f32, color: Hsla, line_h: f32, window: &mut Window, cx: &mut App) {
        let line = shape_words(text, font(self.family.clone()), font_px, color, window);
        let _ = line.paint(point(px(x), px(y)), px(line_h), TextAlign::Left, None, window, cx);
    }

    /// The others' carets, selections and names.
    fn paint_others(&mut self, window: &mut Window, cx: &mut App) {
        self.others_at.clear();
        self.other_tag = None;
        let u = self.unit;
        let remote = self.remote.clone();
        for r in &remote {
            let Some((a, h)) = r.at() else { continue };
            let (s0, z0) = (a.min(h), a.max(h));
            let mut lines: Option<(f32, f32)> = None;
            let mut anchor: Option<Point<Pixels>> = None;
            let mut caret: Option<Point<Pixels>> = None;
            // The letters' own box: a selection and a caret are as tall as that, the bar and the name go by the line.
            let (mut tall, mut line) = (0.0, 0.0);
            for (i, top, s) in &self.vis {
                if *i < s0.b || *i > z0.b || !self.blocks[*i].has_text() {
                    continue;
                }
                let b = &self.blocks[*i];
                let g = geom(b, u, *i == 0);
                let at = |x: f32, y: f32| self.on_window(g.x + x, top + g.top + g.pad_t + y);
                let (drop, letters) = self.letters(&g, window);
                (tall, line) = (letters, s.line_h);
                let mut saw = |p: Point<Pixels>| {
                    let (y0, y1) = (f32::from(p.y), f32::from(p.y) + s.line_h);
                    lines = Some(lines.map_or((y0, y1), |(a, z)| (a.min(y0), z.max(y1))));
                    anchor = anchor.or(Some(p));
                };
                if s0 != z0 {
                    let from = if *i == s0.b { s0.at } else { 0 };
                    let to = if *i == z0.b { z0.at } else { len16(&b.text) };
                    for (x, y, w) in s.span_rects(&b.text, from, to) {
                        saw(at(x, y));
                        window.paint_quad(fill(Bounds::new(at(x, y + drop), size(px(w), px(tall))), r.color.opacity(0.22)).corner_radii(px(2.0 * u)));
                    }
                }
                if *i == h.b {
                    let (x, y) = s.point_for(&b.text, h.at);
                    saw(at(x, y));
                    caret = Some(at(x, y + drop));
                }
            }
            let (Some((y0, y1)), Some(anchor)) = (lines, anchor) else { continue };
            if let Some(p) = caret {
                window.paint_quad(fill(Bounds::new(p - point(px(u), px(0.0)), size(px(2.0 * u), px(tall))), r.color).corner_radii(px(u)));
                window.paint_quad(fill(Bounds::new(p - point(px(3.0 * u), px(3.0 * u)), size(px(6.0 * u), px(6.0 * u))), r.color).corner_radii(px(3.0 * u)));
            }
            // Of a selection over several lines, a bar in the margin.
            if y1 - y0 > line + 1.0 || caret.is_none() {
                window.paint_quad(fill(Bounds::new(point(self.area.origin.x + px(2.0 * u), px(y0)), size(px(3.0 * u), px(y1 - y0))), r.color.opacity(0.9)).corner_radii(px(1.5 * u)));
                let (_, top) = self.local(point(px(0.0), px(y0)));
                self.others_at.push((r.client, (0.0, top, top + y1 - y0, true)));
            }
            if let Some(p) = caret {
                let (x, y) = self.local(p);
                self.others_at.push((r.client, (x, y, y + tall, false)));
            }
            if r.just_moved() || self.other_on == Some(r.client) {
                // Streamer mode: a friend's colour, not their name.
                let name = shape_tag(if crate::state::streamer(cx) { "" } else { &r.name }, 600.0, 10.0 * u, rgb(0x1a1209).into(), window);
                let w = px((f32::from(name.width()) + 8.0 * u).min(96.0 * u));
                let h = px(12.0 * u);
                let right = self.area.origin.x + self.area.size.width;
                let to_left = anchor.x > right - px(100.0 * u);
                let below = px(y0) - h - px(u) < self.area.origin.y;
                let x = if to_left { anchor.x - w + px(u) } else { anchor.x - px(u) };
                let y = if below { px(y1 + u) } else { px(y0) - h - px(u) };
                let tag = Bounds::new(point(x, y), size(w, h));
                if self.other_on == Some(r.client) {
                    self.other_tag = Some(tag);
                }
                // Square where it stands on the caret.
                let round = |square: bool| if square { px(0.0) } else { px(3.0 * u) };
                let corners = Corners { top_left: round(below && !to_left), top_right: round(below && to_left), bottom_right: round(!below && to_left), bottom_left: round(!below && !to_left) };
                window.paint_quad(fill(tag, r.color).corner_radii(corners));
                window.with_content_mask(Some(ContentMask { bounds: tag }), |window| {
                    let _ = name.paint(point(x + px(4.0 * u), y), h, TextAlign::Left, None, window, cx);
                });
            }
        }
        self.paint_whose(window, cx);
    }

    /// How far under the top of its line the letters of a block begin, and how tall they are, as the browser measures a run of text:
    /// whole points over and under the base line.
    fn letters(&self, g: &Geom, window: &Window) -> (f32, f32) {
        let f = if g.mono { font(self.mono.clone()) } else { font(self.family.clone()) };
        let (text, size) = (window.text_system(), px(g.font_px));
        let id = text.resolve_font(&f);
        let tall = (f32::from(text.ascent(id, size)).round() + f32::from(text.descent(id, size)).abs().round()).min(g.line_h);
        (((g.line_h - tall) / 2.0).floor(), tall)
    }

    /// The letters' own box at a place of the text, on the window, as a page gets it (`getClientRects`): where it starts (a whole
    /// point), its top and its bottom.
    pub(super) fn letters_at(&mut self, p: Pos, window: &mut Window) -> (Pixels, Pixels, Pixels) {
        let (x, y, _) = self.place_of(p, window);
        let (drop, tall) = self.letters(&geom(&self.blocks[p.b], self.unit, p.b == 0), window);
        let at = self.on_window(x, y + drop);
        (at.x.floor(), at.y, at.y + px(tall))
    }
}

fn listen(view: &Entity<NoteEditor>, page: Hitbox, window: &mut Window) {
    let (v, on) = (view.clone(), page.clone());
    window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && on.is_hovered(window) {
            v.update(cx, |ed, cx| ed.mouse_down(ev, window, cx));
        }
    });
    let (v, on) = (view.clone(), page.clone());
    window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble {
            let over = on.is_hovered(window);
            v.update(cx, |ed, cx| ed.mouse_move(ev, over, window, cx));
        }
    });
    let v = view.clone();
    window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble {
            v.update(cx, |ed, cx| ed.mouse_up(ev, window, cx));
        }
    });
}

fn shape_words(text: &str, font: Font, font_px: f32, color: Hsla, window: &Window) -> ShapedLine {
    let run = TextRun { len: text.len(), font, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text.to_owned().into(), px(font_px), &[run], None)
}

/// `[ ]` and `[x]`, in the place of the box: its two sides with arms to the inside, or a thin box with a square in it.
pub(crate) fn paint_task(r: Bounds<Pixels>, done: bool, color: Hsla, u: f32, window: &mut Window, cx: &mut App) {
    let (x, y, side) = (f32::from(r.left()), f32::from(r.top()), f32::from(r.size.width));
    if orbiterm_ui::shape::hand() == Hand::Blocks {
        window.paint_quad(quad(r, 0.0, transparent_black(), 1.0, color, BorderStyle::Solid));
        if done {
            window.paint_quad(fill(bx(x + 3.0 * u, y + 3.0 * u, side - 6.0 * u, side - 6.0 * u), color));
        }
        return;
    }
    let arm = 3.0 * u;
    for (x, y, w, h) in [(x, y, 1.0, side), (x + side - 1.0, y, 1.0, side), (x, y, arm, 1.0), (x, y + side - 1.0, arm, 1.0), (x + side - arm, y, arm, 1.0), (x + side - arm, y + side - 1.0, arm, 1.0)] {
        window.paint_quad(fill(bx(x, y, w, h), color));
    }
    if done {
        let tick = shape_words("x", Font { weight: FontWeight::BOLD, ..font(orbiterm_ui::mono()) }, 10.0 * u, color, window);
        let _ = tick.paint(point(r.center().x - tick.width() / 2.0, r.top() - px(0.5 * u)), r.size.height, TextAlign::Left, None, window, cx);
    }
}

/// The small name tags: the interface font (css `--font-sans`), a weight, ink on a colour.
pub(super) fn shape_tag(text: &str, weight: f32, font_px: f32, color: Hsla, window: &Window) -> ShapedLine {
    let mut f = font(orbiterm_ui::shape::sans());
    f.weight = FontWeight(weight);
    let run = TextRun { len: text.len(), font: f, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text.to_owned().into(), px(font_px), &[run], None)
}

pub(super) fn paint_icon(svg: &'static str, bounds: Bounds<Pixels>, color: Hsla, window: &mut Window, cx: &App) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    svg.hash(&mut h);
    let name = SharedString::from(format!("notes-{:x}.svg", h.finish()));
    let _ = window.paint_svg(bounds, name, Some(svg.as_bytes()), TransformationMatrix::unit(), color, cx);
}
