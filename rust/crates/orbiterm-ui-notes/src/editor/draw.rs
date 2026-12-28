//! Drawing the page and taking the mouse: only the blocks on the screen are shaped and painted.

use super::{files, geom, shape::Shaped, Bar, Geom, NoteEditor, Pos};
use crate::{c, ca};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_notes::util::{byte_of, len16};
use serde_json::Value;
use std::rc::Rc;

const BULLETS: [&str; 3] = ["•", "◦", "▪"];

fn bx(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
}

impl NoteEditor {
    pub(crate) fn canvas(&mut self, view: Entity<Self>, _cx: &mut Context<Self>) -> impl IntoElement {
        let v2 = view.clone();
        canvas(
            move |bounds, window, cx| {
                v2.update(cx, |ed, cx| ed.prepare(bounds, window, cx));
            },
            move |bounds, _, window, cx| {
                let v = view.clone();
                view.update(cx, |ed, cx| ed.paint_page(bounds, v, window, cx));
            },
        )
        .absolute()
        .size_full()
    }

    /// Works out which blocks are in view and shapes them.
    fn prepare(&mut self, bounds: Bounds<Pixels>, window: &mut Window, _cx: &mut Context<Self>) {
        let u = Self::unit(window);
        self.area = bounds;
        let width = f32::from(bounds.size.width) - (self.pad.1 + self.pad.3) * u;
        if (width - self.width).abs() > 0.5 {
            self.width = width;
            self.cache.clear();
            self.heights.clear();
            self.tops_dirty = true;
        }
        if self.tops_dirty || self.tops.len() != self.blocks.len() + 1 {
            self.rebuild_tops(u);
        }
        let view_h = f32::from(bounds.size.height) - (self.pad.0 + self.pad.2) * u;
        self.scroll = self.scroll.clamp(0.0, (self.total() - view_h * 0.5).max(0.0));
        for _ in 0..3 {
            let first = self.block_at_y(self.scroll);
            let mut i = first;
            let mut out = Vec::new();
            let mut shifted = 0.0;
            while i < self.blocks.len() && self.tops[i] < self.scroll + view_h + 40.0 {
                let before = self.height_of(i, u);
                let s = self.shaped(i, window);
                let after = self.height_of(i, u);
                // A block above the top that turned out another height must not push the page about.
                if self.tops[i] < self.scroll && (after - before).abs() > 0.01 {
                    shifted += after - before;
                }
                out.push((i, s));
                i += 1;
            }
            let dirty = self.tops_dirty;
            if dirty {
                self.rebuild_tops(u);
            }
            self.scroll += shifted;
            self.vis = out.into_iter().map(|(i, s)| (i, self.tops[i], s)).collect();
            if !dirty {
                break;
            }
        }
    }

    fn paint_page(&mut self, bounds: Bounds<Pixels>, view: Entity<Self>, window: &mut Window, cx: &mut Context<Self>) {
        let u = Self::unit(window);
        let focused = self.focus.is_focused(window);
        let (left, top) = (f32::from(bounds.origin.x) + self.pad.3 * u, f32::from(bounds.origin.y) + self.pad.0 * u);
        let right = left + self.width;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            let vis = self.vis.clone();
            let blank = self.is_blank();
            self.caret_rect = None;
            for (i, ctop, s) in &vis {
                let y = top + ctop - self.scroll;
                self.paint_block(*i, y, left, s, focused, blank, window, cx);
            }
            self.paint_others(top, left, &vis, window, cx);
            self.paint_grip(left, top, right, u, window, cx);
            // The scroll bar.
            let view_h = f32::from(bounds.size.height);
            let total = (self.total() + (self.pad.0 + self.pad.2) * u).max(1.0);
            if total > view_h {
                let th = (view_h * view_h / total).max(24.0);
                let ty = f32::from(bounds.origin.y) + self.scroll / total * view_h;
                window.paint_quad(fill(bx(f32::from(bounds.origin.x + bounds.size.width) - 5.0, ty, 3.0, th), ca("accent", 0.3)).corner_radii(px(2.0)));
            }
        });
        if focused {
            window.handle_input(&self.focus, ElementInputHandler::new(bounds, view.clone()), cx);
        }
        let v = view.clone();
        window.on_mouse_event(move |ev: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && bounds.contains(&ev.position) {
                v.update(cx, |ed, cx| ed.mouse_down(ev, window, cx));
            }
        });
        let v = view.clone();
        window.on_mouse_event(move |ev: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && (bounds.contains(&ev.position) || ev.pressed_button.is_some()) {
                v.update(cx, |ed, cx| ed.mouse_move(ev, bounds, window, cx));
            }
        });
        let v = view.clone();
        window.on_mouse_event(move |ev: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                v.update(cx, |ed, cx| ed.mouse_up(ev, window, cx));
            }
        });
        let v = view;
        window.on_mouse_event(move |ev: &ScrollWheelEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && bounds.contains(&ev.position) {
                v.update(cx, |ed, cx| ed.wheel(ev, window, cx));
            }
        });
    }

    fn number_at(&self, i: usize) -> usize {
        let ind = self.blocks[i].indent;
        let mut n = 1;
        let mut j = i;
        while j > 0 {
            j -= 1;
            let b = &self.blocks[j];
            if b.kind == "num" && b.indent == ind {
                n += 1;
            } else if b.is_list() && b.indent > ind {
                continue;
            } else {
                break;
            }
        }
        n
    }

    fn hint_for(&self, i: usize, blank: bool) -> Option<String> {
        let b = &self.blocks[i];
        if !b.text.is_empty() {
            return None;
        }
        let here = self.caret.b == i;
        if !here && !blank {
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

    #[allow(clippy::too_many_arguments)]
    fn paint_block(&mut self, i: usize, y: f32, left: f32, s: &Rc<Shaped>, focused: bool, blank: bool, window: &mut Window, cx: &mut Context<Self>) {
        let u = Self::unit(window);
        let b = self.blocks[i].clone();
        let g = geom(&b, u, i == 0);
        let h = self.height_of(i, u);
        let w = self.width;
        if self.bsel.is_some_and(|(a, z)| i >= a && i <= z) {
            window.paint_quad(fill(bx(left - 4.0, y, w + 8.0, h), ca("accent", 0.16)));
        }
        let text_x = left + g.x;
        let text_y = y + g.top + g.pad_t;
        match b.kind.as_str() {
            "divider" => {
                window.paint_quad(fill(bx(left + g.x, y + h / 2.0, w - g.x, 1.0), crate::line()));
                return;
            }
            "file" => return self.paint_file(i, &b, y, left, &g, u, window, cx),
            k if !orbiterm_notes::document::is_known(k) => {
                window.paint_quad(quad(bx(left, y + 3.0 * u, w, h - 6.0 * u), 4.0 * u, gpui::transparent_black(), 1.0, crate::line(), BorderStyle::Dashed));
                self.paint_small(&t("notes.block.newer"), left + 8.0 * u, y + 3.0 * u, 11.5 * u, c("dim"), h - 6.0 * u, window, cx);
                return;
            }
            "code" => {
                let bounds = bx(left, y + g.top, w, h - g.top - g.bottom);
                window.paint_quad(quad(bounds, 4.0 * u, c("code-bg"), 1.0, crate::hair(), BorderStyle::Solid));
            }
            "quote" => window.paint_quad(fill(bx(left, y, 3.0 * u, h), c("accent"))),
            _ => {}
        }
        // The marker of a list.
        let ind = b.indent as f32 * 20.0 * u;
        let color = self.color_of(&b);
        match b.kind.as_str() {
            "todo" => {
                let side = 12.0 * u;
                let r = bx(left + ind + 1.0, y + (g.line_h - side) / 2.0, side, side);
                window.paint_quad(quad(r, 0.0, if b.checked { c("accent") } else { gpui::transparent_black() }, 1.0, c("accent"), BorderStyle::Solid));
                if b.checked {
                    self.paint_small("✓", f32::from(r.origin.x) + 1.5 * u, f32::from(r.origin.y) - 1.0 * u, 11.0 * u, c("ink"), side, window, cx);
                }
            }
            "bullet" => self.paint_small(BULLETS[b.indent as usize % 3], left + ind + 3.0 * u, y, g.font_px, c("accent"), g.line_h, window, cx),
            "num" => {
                let n = format!("{}.", self.number_at(i));
                self.paint_small(&n, left + ind, y, g.font_px, c("accent"), g.line_h, window, cx);
            }
            _ => {}
        }
        // The selection under the letters.
        if let Some((a, z)) = self.selection().filter(|(a, z)| i >= a.b && i <= z.b && !(a == z)) {
            let from = if i == a.b { a.at } else { 0 };
            let to = if i == z.b { z.at } else { len16(&b.text) };
            for (rx, ry, rw) in s.span_rects(&b.text, from, to) {
                let rw = if i < z.b { rw + g.line_h * 0.3 } else { rw };
                window.paint_quad(fill(bx(text_x + rx, text_y + ry, rw.max(2.0), g.line_h), ca("accent", 0.35)));
            }
        }
        // The text.
        for (li, line) in s.lines.iter().enumerate() {
            let origin = point(px(text_x), px(text_y + s.ys[li]));
            let _ = line.paint_background(origin, px(g.line_h), TextAlign::Left, None, window, cx);
            let _ = line.paint(origin, px(g.line_h), TextAlign::Left, None, window, cx);
        }
        if let Some(hint) = self.hint_for(i, blank) {
            self.paint_small(&hint, text_x, text_y, g.font_px, c("dim2"), g.line_h, window, cx);
        }
        // The caret.
        if self.caret.b == i && b.has_text() {
            let (px_, py_) = s.point_for(&b.text, self.caret.at);
            let r = bx(text_x + px_, text_y + py_, 1.5 * u.max(1.0), g.line_h);
            self.caret_rect = Some(r);
            self.caret_win = Some(point(r.origin.x, r.origin.y + px(g.line_h + 4.0)));
            if focused && (self.selection().is_none() || self.marked.is_some()) {
                window.paint_quad(fill(r, c("accent")));
            }
        }
        // A masked value under the pointer.
        if let Some((hb, hs, he)) = self.hover_secret
            && hb == i {
                let (x0, y0) = s.point_for(&b.text, hs);
                let (x1, _) = s.point_for(&b.text, he);
                let _ = x1;
                self.secret_cap = Some(point(px(text_x + x0), px(text_y + y0)));
            }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_small(&self, text: &str, x: f32, y: f32, font_px: f32, color: Hsla, line_h: f32, window: &mut Window, cx: &mut App) {
        let run = TextRun { len: text.len(), font: font(self.family.clone()), color, background_color: None, underline: None, strikethrough: None };
        let line = window.text_system().shape_line(text.to_owned().into(), px(font_px), &[run], None);
        let _ = line.paint(point(px(x), px(y)), px(line_h), TextAlign::Left, None, window, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_file(&mut self, i: usize, b: &orbiterm_notes::document::Block, y: f32, left: f32, g: &Geom, u: f32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = b.file().cloned() else { return };
        let h = g.fixed.unwrap_or(52.0 * u);
        let w = self.width;
        let name = f.get("name").and_then(Value::as_str).unwrap_or("file").to_owned();
        let size = f.get("size").and_then(Value::as_u64).unwrap_or(0);
        let sha = f.get("sha").and_then(Value::as_str).unwrap_or("").to_owned();
        let card = bx(left, y + 3.0 * u, w, h - 6.0 * u);
        window.paint_quad(quad(card, 6.0 * u, black().opacity(0.2), 1.0, crate::hair(), BorderStyle::Solid));
        let mut tx = left + 12.0 * u;
        let pic = g.fixed.is_some_and(|x| x > 100.0 * u);
        if pic && let Some(img) = self.picture_of(&sha, cx) {
            let size_px = img.size(0);
            let (iw, ih) = (size_px.width.0 as f32, size_px.height.0 as f32);
            let room = (h - 12.0 * u, w - 24.0 * u);
            let k = (room.0 / ih).min(room.1 / iw).min(1.0);
            let r = bx(left + 6.0 * u, y + 6.0 * u, iw * k, ih * k);
            let _ = window.paint_image(r, Corners::all(px(4.0 * u)), img, 0, false);
            tx = left + 6.0 * u + iw * k + 12.0 * u;
        } else {
            window.paint_quad(quad(bx(left + 10.0 * u, y + h / 2.0 - 13.0 * u, 26.0 * u, 26.0 * u), 5.0 * u, ca("accent", 0.12), 1.0, ca("accent", 0.3), BorderStyle::Solid));
            self.paint_small("▤", left + 17.0 * u, y + h / 2.0 - 10.0 * u, 14.0 * u, c("accent"), 20.0 * u, window, cx);
            tx = left + 46.0 * u;
        }
        let note = self.file_note(&f);
        let meta = format!("{} · {}{}", files::kind_text(&name), files::size_text(size), note.as_ref().map_or(String::new(), |n| format!(" · {n}")));
        self.paint_small(&name, tx, y + h / 2.0 - 17.0 * u, 12.5 * u, c("hi"), 18.0 * u, window, cx);
        self.paint_small(&meta, tx, y + h / 2.0 + 1.0 * u, 11.0 * u, c("dim"), 16.0 * u, window, cx);
        // Its two buttons, at the right: save, and remove from the note.
        self.paint_small("⤓", left + w - 54.0 * u, y + h / 2.0 - 10.0 * u, 14.0 * u, c("txt3"), 20.0 * u, window, cx);
        self.paint_small("✕", left + w - 26.0 * u, y + h / 2.0 - 10.0 * u, 13.0 * u, c("txt3"), 20.0 * u, window, cx);
        let _ = i;
    }

    fn paint_others(&mut self, top: f32, left: f32, vis: &[(usize, f32, Rc<Shaped>)], window: &mut Window, cx: &mut Context<Self>) {
        let u = Self::unit(window);
        let remote = self.remote.clone();
        for r in &remote {
            let Some((id, at)) = &r.caret else { continue };
            let Some(i) = self.index.get(id).copied() else { continue };
            let Some((_, ctop, s)) = vis.iter().find(|(vi, _, _)| *vi == i) else { continue };
            let b = &self.blocks[i];
            let g = geom(b, u, i == 0);
            let (x, y) = s.point_for(&b.text, (*at).min(len16(&b.text)));
            let (ox, oy) = (left + g.x + x, top + ctop - self.scroll + g.top + g.pad_t + y);
            if let Some((aid, aat)) = &r.anchor
                && aid == id && aat != at {
                    let (a, z) = ((*aat).min(*at), (*aat).max(*at));
                    for (rx, ry, rw) in s.span_rects(&b.text, a, z) {
                        window.paint_quad(fill(bx(left + g.x + rx, top + ctop - self.scroll + g.top + g.pad_t + ry, rw, g.line_h), r.color.opacity(0.22)));
                    }
                }
            // The block it is in carries a bar, as the page's own does.
            window.paint_quad(fill(bx(left - 12.0 * u, top + ctop - self.scroll + g.top, 3.0 * u, s.height), r.color.opacity(0.9)));
            window.paint_quad(fill(bx(ox - 1.0, oy, 2.0, g.line_h), r.color));
            window.paint_quad(fill(bx(ox - 3.0, oy - 3.0, 6.0, 6.0), r.color).corner_radii(px(3.0)));
            // Their name above the caret.
            let tag = orbiterm_ui::fmt::clip(&r.name, 14);
            let tw = (tag.chars().count() as f32 * 6.2 + 8.0) * u.max(1.0);
            let ty = if oy - self.scroll.min(0.0) - 14.0 * u < f32::from(self.area.origin.y) { oy + g.line_h } else { oy - 13.0 * u };
            window.paint_quad(fill(bx(ox, ty, tw, 12.0 * u), r.color).corner_radii(px(3.0)));
            self.paint_small(&tag, ox + 4.0 * u, ty - 1.0 * u, 10.0 * u, rgb(0x1a1209).into(), 13.0 * u, window, cx);
        }
    }

    fn paint_grip(&mut self, left: f32, top: f32, right: f32, u: f32, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, Some(slot))) = &self.drag.grip {
            let y = top + self.tops.get(*slot).copied().unwrap_or(self.total()) - self.scroll;
            window.paint_quad(fill(bx(left - 4.0, y - 1.0, right - left + 8.0, 2.0), c("accent")).corner_radii(px(1.0)));
        }
        let Some(i) = self.hover.filter(|i| *i < self.blocks.len()) else { return };
        if self.read_only || self.drag.grip.is_some() && false {
            return;
        }
        let g = geom(&self.blocks[i], u, i == 0);
        let y = top + self.tops[i] - self.scroll + g.top;
        self.paint_small("⠿", left - 21.0 * u, y + 1.0 * u, 14.0 * u, c("dim"), g.line_h, window, cx);
    }

    // ---------- the mouse ----------

    fn local(&self, p: Point<Pixels>, window: &Window) -> (f32, f32) {
        let u = Self::unit(window);
        (f32::from(p.x - self.area.origin.x) - self.pad.3 * u, f32::from(p.y - self.area.origin.y) - self.pad.0 * u + self.scroll)
    }

    fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let u = Self::unit(window);
        let (x, y) = self.local(ev.position, window);
        self.bar = match self.bar.take() {
            Some(Bar::Link { .. }) => None,
            other => other,
        };
        if self.slash.is_some() {
            self.slash = None;
        }
        if ev.button == MouseButton::Right {
            return self.context_menu(ev.position, x, y, window, cx);
        }
        if ev.button != MouseButton::Left {
            return;
        }
        let i = self.block_at_y(y);
        let g = geom(&self.blocks[i], u, i == 0);
        // The grip: a block picked up.
        if x < -4.0 * u && x > -26.0 * u && !self.read_only {
            let ids = match self.bsel {
                Some((a, z)) if i >= a && i <= z => self.blocks[a..=z].iter().map(|b| b.id.clone()).collect(),
                _ => vec![self.blocks[i].id.clone()],
            };
            self.drag.grip = Some((ids, None));
            return;
        }
        let b = &self.blocks[i];
        match b.kind.as_str() {
            "todo" if x >= g.x - 20.0 * u + b.indent as f32 * 0.0 && x <= b.indent as f32 * 20.0 * u + 16.0 * u && !self.read_only => {
                self.toggle_todo(i, cx);
                return;
            }
            "file" => {
                if x > self.width - 38.0 * u {
                    self.remove_block(i, cx);
                } else if x > self.width - 66.0 * u {
                    self.save_file(i, cx);
                }
                return;
            }
            _ => {}
        }
        if !b.has_text() {
            self.bsel = Some((i, i));
            self.anchor = None;
            cx.notify();
            return;
        }
        // A click on a link with the shortcut's key opens it.
        let p = self.pos_at(x, y, window);
        if ev.modifiers.secondary() && let Some(s) = self.cache.get(&self.blocks[p.b].id)
            && let Some(k) = s.links.iter().find(|k| p.at >= k.s && p.at <= k.e) {
                cx.open_url(&k.href);
                return;
            }
        let extend = ev.modifiers.shift;
        match ev.click_count {
            2 => {
                let (s, e) = (self.word_start(p), self.word_end(p));
                self.anchor = Some(Pos { b: p.b, at: s });
                self.caret = Pos { b: p.b, at: e };
                self.bsel = None;
            }
            n if n >= 3 => {
                self.anchor = Some(Pos { b: p.b, at: 0 });
                self.caret = Pos { b: p.b, at: len16(&self.blocks[p.b].text) };
                self.bsel = None;
            }
            _ => {
                self.set_caret(p, extend);
                self.drag.text = true;
                self.anchor = self.anchor.or(Some(p));
                if self.anchor == Some(self.caret) && !extend {
                    self.anchor = None;
                    self.drag.text = true;
                    self.drag_origin = Some(p);
                }
            }
        }
        self.goal_x = None;
        self.close_slash_quiet();
        cx.emit(super::EditorEvent::Caret);
        cx.notify();
    }

    fn mouse_move(&mut self, ev: &MouseMoveEvent, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let (x, y) = self.local(ev.position, window);
        let u = Self::unit(window);
        if let Some((ids, _)) = self.drag.grip.clone() {
            if ev.pressed_button != Some(MouseButton::Left) {
                self.drag.grip = None;
                return;
            }
            let k = self.block_at_y(y);
            let mid = self.tops[k] + self.height_of(k, u) / 2.0;
            let slot = if y > mid { k + 1 } else { k };
            self.drag.grip = Some((ids, Some(slot)));
            self.edge_scroll(ev.position, bounds, window);
            cx.notify();
            return;
        }
        if self.drag.text && ev.pressed_button == Some(MouseButton::Left) {
            let p = self.pos_at(x, y.clamp(0.0, self.total()), window);
            let origin = self.anchor.or(self.drag_origin).unwrap_or(p);
            if origin.b != p.b {
                self.bsel = Some((origin.b.min(p.b), origin.b.max(p.b)));
                self.anchor = None;
                self.caret = p;
            } else {
                self.bsel = None;
                self.anchor = Some(origin);
                self.caret = p;
            }
            self.edge_scroll(ev.position, bounds, window);
            cx.notify();
            return;
        }
        // The pointer over a block: its grip; over a masked value: its capsule.
        let i = (y >= 0.0 && y <= self.total()).then(|| self.block_at_y(y));
        let mut changed = self.hover != i;
        self.hover = i;
        let secret = i.and_then(|i| {
            let b = &self.blocks[i];
            if !b.has_text() || x < 0.0 {
                return None;
            }
            let s = self.cache.get(&b.id)?;
            let p = self.pos_at(x, y, window);
            s.masks.iter().find(|m| p.at >= m.s && p.at < m.e).map(|m| (i, m.s, m.e))
        });
        if secret != self.hover_secret {
            if secret.is_none() {
                self.secret_cap = None;
            }
            self.hover_secret = secret;
            self.copied_secret = None;
            changed = true;
        }
        if changed {
            cx.notify();
        }
    }

    fn edge_scroll(&mut self, p: Point<Pixels>, bounds: Bounds<Pixels>, window: &Window) {
        let u = Self::unit(window);
        let step = 14.0 * u;
        if p.y < bounds.origin.y {
            self.scroll = (self.scroll - step).max(0.0);
        } else if p.y > bounds.origin.y + bounds.size.height {
            self.scroll += step;
        }
    }

    fn mouse_up(&mut self, ev: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if ev.button != MouseButton::Left {
            return;
        }
        self.drag.text = false;
        self.drag_origin = None;
        if let Some((ids, Some(slot))) = self.drag.grip.take() {
            let first = self.blocks.iter().position(|b| ids.contains(&b.id)).unwrap_or(0);
            let last = first + ids.len() - 1;
            if !(slot >= first && slot <= last + 1) {
                let after = slot.checked_sub(1).map(|k| self.blocks[k].id.clone());
                self.edit(|d| {
                    d.stop_capturing();
                    d.move_blocks(&ids, after.as_deref());
                });
                self.reload();
                if let Some(i) = self.index.get(&ids[0]).copied() {
                    self.bsel = Some((i, i + ids.len() - 1));
                    self.anchor = None;
                }
                self.after_edit(cx);
            } else {
                cx.notify();
            }
        }
    }

    fn wheel(&mut self, ev: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        let u = Self::unit(window);
        let d = ev.delta.pixel_delta(px(19.5 * u));
        let view_h = f32::from(self.area.size.height);
        self.scroll = (self.scroll - f32::from(d.y)).clamp(0.0, (self.total() - view_h * 0.5).max(0.0));
        self.secret_cap = None;
        cx.stop_propagation();
        cx.notify();
    }

    fn context_menu(&mut self, at: Point<Pixels>, x: f32, y: f32, window: &mut Window, cx: &mut Context<Self>) {
        use orbiterm_ui::menu::{Item, Menu};
        let p = self.pos_at(x, y, window);
        if self.selection().is_none() && self.bsel.is_none() {
            self.set_caret(p, false);
        }
        let this = cx.weak_entity();
        let act = |this: &gpui::WeakEntity<Self>, f: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let this = this.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = this.update(cx, |ed, cx| f(ed, window, cx));
            }
        };
        let mut items = Vec::new();
        let sel = self.selection().is_some() || self.bsel.is_some();
        if sel {
            items.push(Item::new(t("notes.secret.cut"), act(&this, |e, w, c| e.copy(true, w, c))));
            items.push(Item::new(t("common.copy"), act(&this, |e, w, c| e.copy(false, w, c))));
        }
        if let Some(v) = self.secret_at_caret() {
            items.push(Item::new(t("notes.secret.copy"), move |_, cx| cx.write_to_clipboard(ClipboardItem::new_string(v.clone()))));
        }
        items.push(Item::new(t("common.paste"), act(&this, |e, w, c| e.paste(w, c))));
        let masked = self.secret_at_caret().is_some();
        if sel || masked {
            let hide = !masked || sel;
            items.push(Item::new(if hide { t("notes.secret.hide") } else { t("notes.secret.show") }, act(&this, |e, _, c| e.toggle_hidden(c))));
        }
        self.menu = Some({
            let menu = Menu::open(items, at, window, cx);
            let sub = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
                this.menu = None;
                cx.notify();
            });
            (menu, sub)
        });
        cx.notify();
    }

    pub(crate) fn close_slash_quiet(&mut self) {
        self.slash = None;
    }

    /// The capsule over a masked value: Copy (without showing it) and Show.
    pub(crate) fn render_capsule(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (bi, s, e) = self.hover_secret?;
        let at = self.secret_cap?;
        let copied = self.copied_secret == Some((bi, s));
        let this = cx.weak_entity();
        let this2 = this.clone();
        let btn = |id: &'static str, label: String, done: bool| {
            div().id(id).px(crate::em(0.8)).py(crate::em(0.2)).rounded_full().cursor_pointer().text_color(if done { c("green") } else { c("txt") }).hover(|s| s.bg(ca("accent", 0.16)).text_color(c("hi"))).child(label)
        };
        let bar = div()
            .occlude()
            .flex()
            .gap(px(2.0))
            .p(px(3.0))
            .rounded_full()
            .border_1()
            .border_color(ca("accent", 0.45))
            .bg(c("panel"))
            .shadow_lg()
            .child(btn("cap-copy", if copied { t("notes.secret.copied") } else { t("notes.secret.copy") }, copied).on_click(move |_, _, cx| {
                let _ = this.update(cx, |ed, cx| {
                    if let Some(b) = ed.blocks.get(bi) {
                        cx.write_to_clipboard(ClipboardItem::new_string(orbiterm_notes::util::slice16(&b.text, s, e).to_owned()));
                    }
                    ed.copied_secret = Some((bi, s));
                    cx.notify();
                });
            }))
            .child(btn("cap-show", t("notes.secret.show"), false).on_click(move |_, _, cx| {
                let _ = this2.update(cx, |ed, cx| {
                    ed.hover_secret = None;
                    ed.secret_cap = None;
                    ed.caret = Pos { b: bi, at: s };
                    ed.anchor = Some(Pos { b: bi, at: e });
                    ed.toggle_hidden(cx);
                });
            }));
        let above = point(at.x, at.y - px(30.0));
        Some(deferred(anchored().position(above).snap_to_window_with_margin(px(6.0)).child(bar)).with_priority(2).into_any_element())
    }
}

#[allow(dead_code)]
fn _keep(a: &str) -> String {
    tp("common.ok", &[]) + a + &byte_of(a, 0).to_string()
}
