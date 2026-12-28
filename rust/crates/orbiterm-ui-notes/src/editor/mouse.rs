//! The mouse on the page: placing the caret, selecting, picking blocks up, the wheel.

use super::{files, geom, Drag, EditorEvent, NoteEditor, Pos, STEP};
use gpui::*;
use orbiterm_notes::document::Block;
use orbiterm_notes::util::len16;
use std::time::Duration;

/// A link pressed, opened when the button is let go of without having moved.
pub(crate) struct LinkPress {
    pub href: String,
    pub at: Point<Pixels>,
}

/// How far a press may wander and still be a click.
const STILL: f32 = 4.0;

impl NoteEditor {
    /// A point of the window as the page has it: x from its left, y from the note's top.
    pub(crate) fn local(&self, p: Point<Pixels>) -> (f32, f32) {
        let u = self.unit;
        (f32::from(p.x - self.area.origin.x) - self.pad.3 * u, f32::from(p.y - self.area.origin.y) - self.pad.0 * u + self.scroll)
    }

    fn moved(&self, from: Point<Pixels>) -> bool {
        (self.pointer - from).magnitude() > STILL as f64
    }

    /// The box of a to-do, with a little room around it.
    pub(crate) fn on_box(&self, i: usize, x: f32, y: f32) -> bool {
        let (b, u) = (&self.blocks[i], self.unit);
        let g = geom(b, u, i == 0);
        let left = b.indent as f32 * STEP * u;
        b.kind == "todo" && x >= left - 2.0 * u && x <= left + 16.0 * u && y - self.tops[i] <= g.top + g.line_h
    }

    /// The link drawn at a place of the page.
    fn link_under(&mut self, i: usize, x: f32, y: f32, window: &mut Window) -> Option<String> {
        if !self.blocks[i].has_text() {
            return None;
        }
        let s = self.shaped(i, window);
        let b = &self.blocks[i];
        let g = geom(b, self.unit, i == 0);
        let (x, y) = (x - g.x, y - self.tops[i] - g.top - g.pad_t);
        let on = |a: usize, z: usize| s.span_rects(&b.text, a, z).iter().any(|(rx, ry, rw)| x >= *rx && x <= rx + rw && y >= *ry && y <= ry + s.line_h);
        s.links.iter().find(|k| if k.md { on(k.ts, k.te) } else { on(k.s, k.e) }).map(|k| k.href.clone())
    }

    pub(crate) fn mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let writing = self.focus.is_focused(window).then_some(self.caret.b);
        window.focus(&self.focus, cx);
        self.pointer = ev.position;
        self.slash = None;
        self.link_down = None;
        self.rebuild_tops();
        let u = self.unit;
        let (x, y) = self.local(ev.position);
        if ev.button == MouseButton::Right {
            return self.context_menu(ev.position, x, y, window, cx);
        }
        if ev.button != MouseButton::Left {
            return;
        }
        self.goal_x = None;
        if self.on_bar(ev.position) {
            self.drag = Some(Drag::Bar { at: ev.position.y, scroll: self.scroll });
            return cx.notify();
        }
        if y > self.total() {
            self.drag = Some(Drag::Below { at: ev.position, slid: false });
            return;
        }
        let i = self.block_at_y(y);
        if self.hover == Some(i) && x < -3.0 * u && x > -26.0 * u && !self.locked() {
            self.drag = Some(Drag::Grip { unit: self.unit_of(i), at: ev.position, slot: None });
            return cx.notify();
        }
        if self.on_box(i, x, y) && !self.locked() {
            self.drag = Some(Drag::Todo(i));
            return;
        }
        if !self.blocks[i].has_text() {
            self.clear_selection();
            self.drag = Some(Drag::Blocks { from: i });
            return cx.notify();
        }
        let link = self.link_under(i, x, y, window);
        if let Some(href) = link {
            let held = ev.modifiers.secondary(cx);
            if held || writing != Some(i) && self.selection().is_none() && !ev.modifiers.shift {
                self.link_down = Some(LinkPress { href, at: ev.position });
            }
            if held {
                return;
            }
        }
        let p = self.pos_at(x, y, window);
        let b = p.b;
        match ev.click_count {
            2 => {
                let (s, e) = self.word_at(p);
                self.set_caret(Pos { b, at: e }, false);
                self.anchor = Some(Pos { b, at: s });
            }
            n if n >= 3 => {
                self.set_caret(Pos { b, at: len16(&self.blocks[b].text) }, false);
                self.anchor = Some(Pos { b, at: 0 });
            }
            _ => self.set_caret(p, ev.modifiers.shift),
        }
        self.drag = Some(Drag::Text { from: self.anchor.unwrap_or(p) });
        cx.emit(EditorEvent::Caret);
        cx.notify();
    }

    pub(crate) fn mouse_move(&mut self, ev: &MouseMoveEvent, over: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.pointer = ev.position;
        if self.drag.is_some() {
            if ev.pressed_button == Some(MouseButton::Left) {
                self.drag_on(window, cx);
                return self.edge_scroll(window, cx);
            }
            // Let go of outside the window.
            self.drag = None;
            self.edge = None;
            cx.notify();
        }
        let (x, y) = self.local(ev.position);
        let hover = (over && y >= 0.0 && y <= self.total() && x > -28.0 * self.unit && self.menu.is_none()).then(|| self.block_at_y(y));
        if hover != self.hover {
            self.hover = hover;
            cx.notify();
        }
        if over {
            self.capsule_hover(x, y, window, cx);
        }
        self.others_hover(over, x, y, cx);
    }

    /// What the pressed button is doing, at the pointer's place now.
    fn drag_on(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.rebuild_tops();
        let (x, y) = self.local(self.pointer);
        let end = self.total();
        match self.drag {
            Some(Drag::Text { from }) => {
                let to = self.text_near(x, y.clamp(-1.0, end), window);
                if to == self.caret && self.bsel.is_none() {
                    return;
                }
                self.set_caret(to, false);
                self.anchor = (to != from).then_some(from);
                self.link_down = self.link_down.take().filter(|l| (self.pointer - l.at).magnitude() <= STILL as f64);
                cx.emit(EditorEvent::Caret);
            }
            Some(Drag::Blocks { from }) => {
                let i = self.block_at_y(y.clamp(0.0, end));
                if i == from && self.bsel.is_none() {
                    return;
                }
                self.anchor = None;
                self.bsel = Some((from.min(i), from.max(i)));
            }
            Some(Drag::Below { at, .. }) => {
                if !self.moved(at) {
                    return;
                }
                let from = self.last_place();
                self.drag = Some(Drag::Below { at, slid: true });
                let to = self.text_near(x, y.clamp(-1.0, end), window);
                self.set_caret(to, false);
                self.anchor = (to != from).then_some(from);
                cx.emit(EditorEvent::Caret);
            }
            Some(Drag::Grip { unit, at, .. }) => {
                if !self.moved(at) {
                    return;
                }
                // Before the first of the other blocks whose middle is under the pointer.
                let n = self.blocks.len();
                let slot = (0..n).filter(|i| *i < unit.0 || *i >= unit.1).find(|i| self.tops[*i] + self.height_of(*i) / 2.0 > y).unwrap_or(n);
                self.drag = Some(Drag::Grip { unit, at, slot: Some(slot) });
                self.hover = None;
            }
            Some(Drag::Bar { at, scroll }) => {
                let k = (self.total() + (self.pad.0 + self.pad.2) * self.unit) / self.view_h().max(1.0);
                self.scroll = (scroll + f32::from(self.pointer.y - at) * k).clamp(0.0, self.max_scroll());
                self.scrolled();
            }
            _ => return,
        }
        cx.notify();
    }

    /// How far a held drag scrolls the page at a time; 0 while the pointer is over it.
    fn edge_step(&self) -> f32 {
        let (y, top, end) = (f32::from(self.pointer.y), f32::from(self.area.origin.y), f32::from(self.area.origin.y + self.area.size.height));
        let (room, most, k) = match self.drag {
            Some(Drag::Grip { slot: Some(_), .. }) => (28.0, 24.0, 3.0),
            Some(Drag::Text { .. } | Drag::Blocks { .. } | Drag::Below { slid: true, .. }) => (0.0, 30.0, 2.0),
            _ => return 0.0,
        };
        let past = if y < top + room { y - top - room } else if y > end - room { y - end + room } else { return 0.0 };
        past.signum() * (4.0 + past.abs() / k).min(most)
    }

    /// The page scrolls by itself while the pointer is held past its edge, and only then.
    fn edge_scroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edge_step() == 0.0 {
            self.edge = None;
            return;
        }
        if self.edge.is_some() {
            return;
        }
        self.edge = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(45)).await;
                let on = this.update_in(cx, |ed, window, cx| {
                    let to = (ed.scroll + ed.edge_step()).clamp(0.0, ed.max_scroll());
                    if to != ed.scroll {
                        ed.scroll = to;
                        ed.drag_on(window, cx);
                        cx.notify();
                    }
                    ed.edge_step() != 0.0
                });
                if !on.unwrap_or(false) {
                    break;
                }
            }
            let _ = this.update(cx, |ed, _| ed.edge = None);
        }));
    }

    pub(crate) fn mouse_up(&mut self, ev: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if ev.button != MouseButton::Left {
            return;
        }
        self.pointer = ev.position;
        self.edge = None;
        if let Some(l) = self.link_down.take()
            && !self.moved(l.at) && self.selection().is_none() {
                self.open_href(&l.href, cx);
            }
        let Some(drag) = self.drag.take() else { return };
        match drag {
            Drag::Below { slid: false, .. } => self.click_below(window, cx),
            Drag::Grip { unit, slot: Some(slot), .. } => self.move_unit(unit, slot, cx),
            Drag::Todo(i) => {
                let (x, y) = self.local(ev.position);
                if i < self.blocks.len() && self.on_box(i, x, y) {
                    self.toggle_todo(i, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    /// A click under the last block: the caret in a fresh line there, or in the last one when it is empty.
    fn click_below(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last = self.blocks.len() - 1;
        let b = &self.blocks[last];
        if self.locked() || b.kind == "p" && b.text.is_empty() {
            let to = self.last_place();
            self.set_caret(to, false);
            return self.finish_move(window, cx);
        }
        let id = b.id.clone();
        self.structural(cx, |d| {
            d.stop_capturing();
            d.insert(Some(&id), &[Block::new("p", "")]).pop().map(|id| orbiterm_notes::document::Focus { id, at: 0 })
        });
        self.reveal(window);
    }

    pub(crate) fn wheel(&mut self, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let by = f32::from(ev.delta.pixel_delta(px(19.5 * self.unit)).y);
        let to = (self.scroll - by).clamp(0.0, self.max_scroll());
        if to == self.scroll {
            return;
        }
        self.scroll = to;
        self.scrolled();
        cx.stop_propagation();
        cx.notify();
    }

    /// What floats beside a place in the text goes when the text moves away under it.
    fn scrolled(&mut self) {
        self.capsule = None;
        self.link_off = true;
        self.hover = None;
    }

    /// The scroll bar's thumb: (top, height) on the window, when there is something to scroll.
    pub(crate) fn thumb(&self) -> Option<(f32, f32)> {
        let view = self.view_h();
        let total = self.total() + (self.pad.0 + self.pad.2) * self.unit;
        if total <= view + 0.5 {
            return None;
        }
        let h = (view * view / total).max(24.0);
        Some((f32::from(self.area.origin.y) + self.scroll / self.max_scroll().max(1.0) * (view - h), h))
    }

    fn on_bar(&self, p: Point<Pixels>) -> bool {
        let right = f32::from(self.area.origin.x + self.area.size.width) - f32::from(p.x);
        (0.0..9.0).contains(&right) && self.thumb().is_some_and(|(y, h)| f32::from(p.y) >= y && f32::from(p.y) <= y + h)
    }

    pub(crate) fn dropped(&mut self, paths: &[std::path::PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        let (_, y) = self.local(window.mouse_position());
        self.rebuild_tops();
        let after = if y > self.total() { self.blocks.len() - 1 } else { self.block_at_y(y) };
        let id = self.blocks[after].id.clone();
        self.take_files(files::Given::paths(paths), id, false, cx);
    }
}
