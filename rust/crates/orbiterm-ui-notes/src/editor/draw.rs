//! Drawing the page: only the blocks on the screen are shaped and painted. The cards of files are elements laid over it.

use super::{geom, Drag, NoteEditor, Pos, FONT, STEP};
use crate::{c, ca, glyph};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::t;
use orbiterm_notes::document::is_known;
use orbiterm_notes::util::len16;
use std::time::Duration;

const BULLETS: [&str; 3] = ["•", "◦", "▪"];
/// What an AI changed lights up this long as it lands.
const LANDS: Duration = Duration::from_millis(1300);

fn bx(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

/// The cards in view, and the places of the page with a pointer of their own.
type Ready = (Hitbox, Vec<AnyElement>, Vec<(Hitbox, CursorStyle)>);

impl NoteEditor {
    pub(crate) fn canvas(view: Entity<Self>) -> impl IntoElement {
        let v = view.clone();
        canvas(
            move |bounds, window, cx| -> Ready {
                let cards = v.update(cx, |ed, cx| ed.prepare(bounds, window, cx));
                let page = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                window.with_content_mask(Some(ContentMask { bounds }), |window| {
                    let hands = v.read(cx).hands().into_iter().map(|(b, s)| (window.insert_hitbox(b, HitboxBehavior::Normal), s)).collect();
                    let cards = cards
                        .into_iter()
                        .map(|(mut card, at)| {
                            card.prepaint_at(at, window, cx);
                            card
                        })
                        .collect();
                    (page, cards, hands)
                })
            },
            move |bounds, (page, mut cards, hands): Ready, window, cx| {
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
    fn prepare(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Vec<(AnyElement, Point<Pixels>)> {
        let u = self.unit;
        if self.area.size != bounds.size {
            // What floats over the page was placed for another size: once more, now that this one is known.
            cx.on_next_frame(window, |_, _, cx| cx.notify());
        }
        self.area = bounds;
        let width = f32::from(bounds.size.width) - (self.pad.1 + self.pad.3) * u;
        if (width - self.width).abs() > 0.5 {
            // The line at the top stays there when the page gets another width.
            self.rebuild_tops();
            let first = self.block_at_y(self.scroll - self.pad.0 * u);
            let into = self.scroll - self.tops[first];
            let had = self.width > 0.0;
            self.width = width;
            self.guess_all();
            self.rebuild_tops();
            if had && self.scroll > 0.0 {
                self.scroll = self.tops[first] + into.min(self.height_of(first));
            }
        }
        self.rebuild_tops();
        if std::mem::take(&mut self.show_caret) {
            self.reveal(window);
        }
        let view_h = self.view_h();
        let mut cards = Vec::new();
        for _ in 0..4 {
            self.scroll = self.scroll.clamp(0.0, self.max_scroll());
            let top = self.scroll - self.pad.0 * u;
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
            self.scroll += shifted;
        }
        for v in &mut self.vis {
            v.1 = self.tops[v.0];
        }
        cards.into_iter().map(|(i, card)| (card, self.on_window(0.0, self.tops[i]))).collect()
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

    /// What lies over the cards too: the grip, where a moved block lands, the scroll bar.
    fn paint_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let u = self.unit;
        if let Some(Drag::Grip { slot: Some(slot), unit, .. }) = self.drag {
            // Nothing is said while it would land where it is.
            if slot < unit.0 || slot > unit.1 {
                let at = self.on_window(0.0, self.tops.get(slot).copied().unwrap_or(self.total()));
                let line = Bounds::new(at - point(px(0.0), px(1.0)), size(px(self.width), px(2.0)));
                window.paint_quad(fill(line.dilate(px(2.0)), ca("accent", 0.18)).corner_radii(px(3.0)));
                window.paint_quad(fill(line, c("accent")).corner_radii(px(1.0)));
            }
        }
        if let Some(r) = self.grip_at() {
            let held = matches!(self.drag, Some(Drag::Grip { .. }));
            if held || r.contains(&self.pointer) {
                window.paint_quad(fill(r, ca("accent", 0.16)).corner_radii(px(5.0 * u)));
            }
            let dots = Bounds::centered_at(r.center(), size(px(10.0 * u), px(16.0 * u)));
            paint_icon(glyph::GRIP, dots, c(if held { "accent" } else { "dim" }), window, cx);
        }
        if let Some((y, h)) = self.thumb() {
            let right = f32::from(self.area.origin.x + self.area.size.width);
            let held = matches!(self.drag, Some(Drag::Bar { .. }));
            window.paint_quad(fill(bx(right - 6.0, y + 2.0, 4.0, h - 4.0), ca("accent", if held { 0.55 } else { 0.3 })).corner_radii(px(2.0)));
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
        let g = geom(self.blocks.get(i)?, u, i == 0);
        let (top, h) = (*self.tops.get(i)?, self.height_of(i));
        let line = if g.fixed.is_some() { h } else { g.line_h };
        let y = (g.top + g.pad_t + (line - 22.0 * u) / 2.0).min(h - 22.0 * u).max(0.0);
        Some(Bounds::new(self.on_window(-22.0 * u, top + y), size(px(18.0 * u), px(22.0 * u))))
    }

    /// The blocks an AI changed: a warm wash on each and a molten bar beside it; `soon`, only the bar.
    fn paint_marks(&mut self, window: &mut Window, cx: &App) {
        let Some(m) = &self.marks else { return };
        let u = self.unit;
        let since = m.landed.elapsed();
        let k = 1.0 - (since.as_secs_f32() / LANDS.as_secs_f32()).min(1.0);
        let (from, to): (Hsla, Hsla) = (rgb(0xffd23f).into(), rgb(0xf88008).into());
        let mut any = false;
        for (i, top, _) in &self.vis {
            if !m.ids.contains(&self.blocks[*i].id) {
                continue;
            }
            let first = !any;
            any = true;
            let at = self.on_window(0.0, *top);
            let h = px(self.height_of(*i));
            // A sparkle over the first bar.
            if first {
                let spot = Bounds::new(point(self.area.origin.x + px(3.0 - 4.5 * u), at.y - px(12.0 * u)), size(px(9.0 * u), px(9.0 * u)));
                paint_icon(glyph::SPARK, spot, if m.soon { c("accent-soft") } else { c("amber") }, window, cx);
            }
            if !m.soon {
                let wash = Bounds::new(at - point(px(8.0 * u), px(0.0)), size(px(self.width + 16.0 * u), h));
                let near = ca("accent-soft", 0.11 + 0.2 * k * k);
                window.paint_quad(fill(wash, linear_gradient(90.0, linear_color_stop(near, 0.0), linear_color_stop(near.opacity(0.0), 1.0))).corner_radii(px(5.0 * u)));
            }
            if m.soon {
                // A dashed bar, and the words it will change outlined: a wash and a dashed line under each row.
                let dash = c("accent-soft").opacity(0.85);
                let mut y = 0.0;
                while y < f32::from(h) {
                    let len = (4.0 * u).min(f32::from(h) - y);
                    window.paint_quad(fill(Bounds::new(point(self.area.origin.x + px(2.0), at.y + px(y)), size(px(2.0), px(len))), dash));
                    y += 8.0 * u;
                }
                if let Some((_, _, s)) = self.vis.iter().find(|(j, _, _)| j == i) {
                    let b = &self.blocks[*i];
                    let g = geom(b, u, *i == 0);
                    for (x, y, w) in s.span_rects(&b.text, 0, len16(&b.text)) {
                        let p = self.on_window(g.x + x, *top + g.top + g.pad_t + y);
                        window.paint_quad(fill(Bounds::new(p, size(px(w), px(s.line_h))), c("accent-soft").opacity(0.08)).corner_radii(px(2.0 * u)));
                        let mut dx = 0.0;
                        let under = p.y + px((s.line_h + g.font_px) / 2.0 + 2.0 * u);
                        while dx < w {
                            window.paint_quad(fill(Bounds::new(point(p.x + px(dx), under), size(px((3.0 * u).min(w - dx)), px(1.0))), dash));
                            dx += 6.0 * u;
                        }
                    }
                }
                continue;
            }
            let bar = Bounds::new(point(self.area.origin.x + px(3.0), at.y), size(px(2.0), h));
            window.paint_quad(fill(bar, linear_gradient(180.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0))).corner_radii(px(1.0)));
        }
        if any && since < LANDS && !m.soon {
            window.request_animation_frame();
        }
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

    fn paint_block(&self, k: usize, focused: bool, blank: bool, window: &mut Window, cx: &mut App) {
        let (i, ref s) = (self.vis[k].0, self.vis[k].2.clone());
        let b = &self.blocks[i];
        let u = self.unit;
        let g = geom(b, u, i == 0);
        let (h, w) = (self.height_of(i), self.width);
        let at = self.on_window(0.0, self.vis[k].1);
        let (left, y) = (f32::from(at.x), f32::from(at.y));
        let moving = matches!(self.drag, Some(Drag::Grip { unit, slot: Some(_), .. }) if i >= unit.0 && i < unit.1);
        let dim = |color: Hsla| if moving { color.opacity(0.4) } else { color };
        if self.bsel.is_some_and(|(a, z)| i >= a && i <= z) {
            window.paint_quad(fill(bx(left, y, w, h), ca("accent", 0.16)).corner_radii(px(4.0 * u)));
        }
        let (text_x, text_y) = (left + g.x, y + g.top + g.pad_t);
        let mark_x = left + b.indent as f32 * STEP * u;
        match b.kind.as_str() {
            "divider" => return window.paint_quad(fill(bx(mark_x, y + (h - 1.0) / 2.0, w - (mark_x - left), 1.0), dim(crate::line()))),
            "file" => return,
            "code" => window.paint_quad(quad(bx(left, y + g.top, w, h - g.top - g.bottom), 4.0 * u, dim(c("code-bg")), 1.0, dim(crate::hair()), BorderStyle::Solid)),
            "quote" => window.paint_quad(fill(bx(left, y, 3.0 * u, h), dim(c("accent")))),
            "todo" => {
                let side = 12.0 * u;
                let r = bx(mark_x + 1.0, y + g.top + (g.line_h - side) / 2.0, side, side);
                window.paint_quad(quad(r, 2.0 * u, if b.checked { dim(c("accent")) } else { transparent_black() }, 1.0, dim(c("accent")), BorderStyle::Solid));
                if b.checked {
                    paint_icon(glyph::CHECK, r.dilate(px(-u)), dim(c("ink")), window, cx);
                }
            }
            "bullet" => {
                self.words(BULLETS[b.indent as usize % 3], mark_x + 3.0 * u, y + g.top, g.font_px, dim(c("accent")), g.line_h, window, cx);
            }
            "num" => {
                // Right against the text, so the dots stand in a line.
                let n = format!("{}.", self.numbers.get(i).copied().unwrap_or(1));
                let line = shape_words(&n, &self.family, g.font_px, dim(c("accent")), window);
                let x = (mark_x + 18.0 * u - f32::from(line.width())).max(mark_x - 4.0 * u);
                let _ = line.paint(point(px(x), px(y + g.top)), px(g.line_h), TextAlign::Left, None, window, cx);
            }
            kind if !is_known(kind) => {
                window.paint_quad(quad(bx(left, y + 3.0 * u, w, h - 6.0 * u), 4.0 * u, transparent_black(), 1.0, dim(crate::line()), BorderStyle::Dashed));
                self.words(&t("notes.block.newer"), left + 8.0 * u, y + 3.0 * u, FONT * 0.9 * u, dim(c("dim")), h - 6.0 * u, window, cx);
                return;
            }
            _ => {}
        }
        // The selection under the letters.
        if let Some((a, z)) = self.part_in(i).filter(|_| self.selection().is_some()) {
            let goes_on = self.selection().is_some_and(|(_, end)| i < end.b);
            let rects = s.span_rects(&b.text, a, z);
            let last = rects.len().saturating_sub(1);
            for (n, (rx, ry, rw)) in rects.into_iter().enumerate() {
                let rw = if goes_on && n == last { rw + g.line_h * 0.3 } else { rw };
                window.paint_quad(fill(bx(text_x + rx, text_y + ry, rw.max(1.0), g.line_h), ca("accent", 0.35)));
            }
            if goes_on && b.text.is_empty() {
                window.paint_quad(fill(bx(text_x, text_y, g.line_h * 0.3, g.line_h), ca("accent", 0.35)));
            }
        }
        // In streamer mode the lines are bars: their length, not their words.
        if crate::state::streamer(cx) {
            for (x, y, w) in s.span_rects(&b.text, 0, len16(&b.text)) {
                window.paint_quad(fill(bx(text_x + x, text_y + y + g.line_h * 0.28, w, g.line_h * 0.44), c("txt").opacity(0.22)).corner_radii(px(g.line_h * 0.2)));
            }
            return;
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
            window.paint_quad(fill(bx(text_x + cx_ - 0.5, text_y + cy + 1.0, 1.5 * u.max(1.0), g.line_h - 2.0), c("accent")));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn words(&self, text: &str, x: f32, y: f32, font_px: f32, color: Hsla, line_h: f32, window: &mut Window, cx: &mut App) {
        let line = shape_words(text, &self.family, font_px, color, window);
        let _ = line.paint(point(px(x), px(y)), px(line_h), TextAlign::Left, None, window, cx);
    }

    /// The others' carets, selections and names.
    fn paint_others(&mut self, window: &mut Window, cx: &mut App) {
        self.others_at.clear();
        let u = self.unit;
        let remote = self.remote.clone();
        for r in &remote {
            let Some((a, h)) = r.at() else { continue };
            let (s0, z0) = (a.min(h), a.max(h));
            let mut lines: Option<(f32, f32)> = None;
            let mut anchor: Option<Point<Pixels>> = None;
            let mut caret: Option<Point<Pixels>> = None;
            let mut tall = 0.0;
            for (i, top, s) in &self.vis {
                if *i < s0.b || *i > z0.b || !self.blocks[*i].has_text() {
                    continue;
                }
                let b = &self.blocks[*i];
                let g = geom(b, u, *i == 0);
                let at = |x: f32, y: f32| self.on_window(g.x + x, top + g.top + g.pad_t + y);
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
                        window.paint_quad(fill(Bounds::new(at(x, y), size(px(w), px(s.line_h))), r.color.opacity(0.22)));
                    }
                }
                if *i == h.b {
                    let (x, y) = s.point_for(&b.text, h.at);
                    saw(at(x, y));
                    caret = Some(at(x, y));
                    tall = s.line_h;
                }
            }
            let (Some((y0, y1)), Some(anchor)) = (lines, anchor) else { continue };
            if let Some(p) = caret {
                window.paint_quad(fill(Bounds::new(p - point(px(1.0), px(0.0)), size(px(2.0), px(tall))), r.color));
                window.paint_quad(fill(Bounds::new(p - point(px(3.0), px(3.0)), size(px(6.0), px(6.0))), r.color).corner_radii(px(3.0)));
            }
            // Of a selection over several lines, a bar in the margin.
            if y1 - y0 > tall + 1.0 || caret.is_none() {
                window.paint_quad(fill(Bounds::new(point(self.area.origin.x + px(2.0), px(y0)), size(px(3.0), px(y1 - y0))), r.color.opacity(0.9)).corner_radii(px(1.5)));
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
                let x = if anchor.x > right - px(100.0 * u) { anchor.x - w + px(1.0) } else { anchor.x - px(1.0) };
                let y = if px(y0) - h - px(1.0) < self.area.origin.y { px(y1 + 1.0) } else { px(y0) - h - px(1.0) };
                let tag = Bounds::new(point(x, y), size(w, h));
                window.paint_quad(fill(tag, r.color).corner_radii(px(3.0 * u)));
                window.with_content_mask(Some(ContentMask { bounds: tag }), |window| {
                    let _ = name.paint(point(x + px(4.0 * u), y), h, TextAlign::Left, None, window, cx);
                });
            }
        }
        // An AI's bar says whose it is while the pointer is on it.
        if let Some(m) = &self.marks
            && self.pointer.x < self.area.origin.x + px(14.0) && self.area.contains(&self.pointer) {
                let (_, y) = self.local(self.pointer);
                let on = self.vis.iter().find(|(i, top, _)| y >= *top && y < top + self.height_of(*i) && m.ids.contains(&self.blocks[*i].id));
                if let Some((_, top, _)) = on {
                    let label = shape_tag(if crate::state::streamer(cx) { "" } else { &m.label }, 650.0, 10.0 * u, if m.soon { c("accent-soft") } else { c("ink") }, window);
                    let at = self.on_window(0.0, *top);
                    let up = if at.y - px(13.0 * u) < self.area.origin.y { at.y + px(self.height_of(self.block_at_y(y)) + 1.0) } else { at.y - px(13.0 * u) };
                    // The sparkle, 3 px, the name; the molten ground (two stops of the page's four).
                    let tag = Bounds::new(point(self.area.origin.x + px(1.0), up), size(label.width() + px(20.0 * u), px(12.0 * u)));
                    if m.soon {
                        window.paint_quad(fill(tag, ca("glass-top", 0.9)).corner_radii(px(3.0 * u)).border_widths(px(1.0)).border_color(c("accent-soft").opacity(0.8)));
                    } else {
                        let (from, to): (Hsla, Hsla) = (rgb(0xffc060).into(), rgb(0xe86a00).into());
                        window.paint_quad(fill(tag, linear_gradient(155.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0))).corner_radii(px(3.0 * u)));
                    }
                    paint_icon(glyph::SPARK, Bounds::new(tag.origin + point(px(3.0 * u), px(1.5 * u)), size(px(9.0 * u), px(9.0 * u))), if m.soon { c("accent-soft") } else { c("ink") }, window, cx);
                    let _ = label.paint(tag.origin + point(px(15.0 * u), px(0.0)), px(12.0 * u), TextAlign::Left, None, window, cx);
                }
            }
    }

    /// Where a place of the text is on the window (its line's top left), and the line's height.
    pub fn spot(&mut self, p: Pos, window: &mut Window) -> (Point<Pixels>, f32) {
        let (x, y, h) = self.place_of(p, window);
        (self.on_window(x, y), h)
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
    let v = view.clone();
    window.on_mouse_event(move |ev: &ScrollEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble && page.should_handle_scroll(window) {
            v.update(cx, |ed, cx| ed.wheel(ev, cx));
        }
    });
}

fn shape_words(text: &str, family: &SharedString, font_px: f32, color: Hsla, window: &Window) -> ShapedLine {
    let run = TextRun { len: text.len(), font: font(family.clone()), color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text.to_owned().into(), px(font_px), &[run], None)
}

/// The small name tags: the interface font (css `--font-sans`), a weight, ink on a colour.
fn shape_tag(text: &str, weight: f32, font_px: f32, color: Hsla, window: &Window) -> ShapedLine {
    let mut f = font(orbiterm_ui::shape::sans());
    f.weight = FontWeight(weight);
    let run = TextRun { len: text.len(), font: f, color, background_color: None, underline: None, strikethrough: None };
    window.text_system().shape_line(text.to_owned().into(), px(font_px), &[run], None)
}

fn paint_icon(svg: &'static str, bounds: Bounds<Pixels>, color: Hsla, window: &mut Window, cx: &App) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    svg.hash(&mut h);
    let name = SharedString::from(format!("notes-{:x}.svg", h.finish()));
    let _ = window.paint_svg(bounds, name, Some(svg.as_bytes()), TransformationMatrix::unit(), color, cx);
}
