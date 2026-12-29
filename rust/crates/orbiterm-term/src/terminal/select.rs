//! Selecting text with the mouse, also past the edge, and by menu.
use super::*;

pub(super) fn selection_scroll_lines(y: f32, cell_height: f32, rows: u16) -> isize {
    let height = cell_height * rows as f32;
    let outside = if y < 0.0 { y } else if y >= height { y - height + 1.0 } else { return 0 };
    (outside / cell_height).abs().ceil().clamp(1.0, 5.0) as isize * if outside < 0.0 { -1 } else { 1 }
}

impl TerminalView {
    pub fn selected_text(&self) -> Option<String> {
        self.grid.borrow().vt.selection_text()
    }

    pub fn selection(&self) -> Option<vt::SelectionPositions> {
        self.grid.borrow().vt.selection_positions()
    }

    pub(super) fn selection_changed(&mut self, cx: &mut Context<Self>) {
        let selection = self.selection();
        if selection != self.published_selection {
            self.published_selection = selection;
            cx.emit(TerminalEvent::SelectionChanged);
        }
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.grid.borrow_mut().vt.select_all();
        self.selection_changed(cx);
        self.copy_primary(cx);
        cx.notify();
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.grid.borrow_mut().vt.clear_selection();
        self.selection_changed(cx);
        cx.notify();
    }

    /// How far past the top (negative) or the bottom of the screen the pointer is, in px; 0 inside it.
    pub(super) fn edge_distance(&self, pos: Point<Pixels>) -> f32 {
        let g = self.grid.borrow();
        let (y, height) = (f32::from(pos.y - g.origin.y), f32::from(g.cell.height) * f32::from(g.vt.rows));
        if y < 0.0 { y } else if y >= height { y - height + 1.0 } else { 0.0 }
    }

    /// A drag that an AI's full-screen view has (its selection), held past the top or bottom edge, turns that view under it:
    /// the wheel a notch or more at a time, faster the farther past the edge, and the drag follows to the edge row, so the
    /// selection grows with what comes into view. The mouse sends nothing while it is held still, so a timer drives it.
    pub(super) fn edge_drag_to(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        if self.edge_distance(pos) == 0.0 {
            self.edge_drag = None;
        } else if let Some((at, _)) = &mut self.edge_drag {
            *at = pos;
        } else if self.ai_view() {
            let task = cx.spawn(async move |this, cx| {
                loop {
                    if !this.update(cx, |this, _| this.edge_tick()).unwrap_or(false) {
                        break;
                    }
                    cx.background_executor().timer(Duration::from_millis(80)).await;
                }
            });
            self.edge_drag = Some((pos, task));
        }
    }

    pub(super) fn edge_tick(&mut self) -> bool {
        let Some(pos) = self.edge_drag.as_ref().map(|(p, _)| *p) else { return false };
        if !self.shown.get() {
            // A key brought another tab to the front meanwhile: the button is let go somewhere else.
            self.mouse(GHOSTTY_MOUSE_ACTION_RELEASE, Some(MouseButton::Left), pos, Modifiers::default());
            self.edge_drag = None;
            return false;
        }
        let d = self.edge_distance(pos);
        let mut g = self.grid.borrow_mut();
        let (cols, rows, s) = (g.vt.cols, g.vt.rows, g.scale);
        if d == 0.0 || !g.vt.mouse_tracking() || !g.buttons_down.contains(&MouseButton::Left) {
            drop(g);
            self.edge_drag = None;
            return false;
        }
        let (cw, ch) = (f32::from(g.cell.width) * s, f32::from(g.cell.height) * s);
        let size = (cols as u32, rows as u32, cw, ch);
        let col = ((f32::from(pos.x - g.origin.x) / f32::from(g.cell.width)) as i32).clamp(0, cols as i32 - 1);
        let (x, y) = ((col as f32 + 0.5) * cw, if d < 0.0 { 0.5 * ch } else { (rows as f32 - 0.5) * ch });
        let notches = (1 + (d.abs() / 30.0) as i32).min(4);
        let mut bytes = scroll_mouse_bytes(&mut g.vt, point(0, if d < 0.0 { notches } else { -notches }), Modifiers::default(), x, y, size);
        bytes.extend(g.vt.encode_mouse(GHOSTTY_MOUSE_ACTION_MOTION, Some(GHOSTTY_MOUSE_BUTTON_LEFT), 0, x, y, size, true));
        self.send_pointer_input(&g, &bytes, true);
        true
    }

    /// Starts a mouse selection. With `extend` (a single Shift+click) and a selection on
    /// screen, the press moves that selection's end instead, as in Terminal.app.
    pub(super) fn start_selection(&mut self, pos: Point<Pixels>, extend: bool, cx: &mut Context<Self>) {
        self.selecting = true;
        self.selection_pointer = pos;
        self.extending = extend && self.selection().is_some();
        if self.extending {
            // This press bypasses the normal gesture, so end its click sequence.
            self.grid.borrow_mut().vt.reset_selection_gesture();
        }
        self.select(Select::Press, pos, cx);
        self.selection_scroll = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let keep = this.update(cx, |this, cx| {
                    if !this.selecting { return false; }
                    if !this.shown.get() {
                        this.finish_selection(None, cx);
                        return false;
                    }
                    let mut g = this.grid.borrow_mut();
                    let y = f32::from(this.selection_pointer.y - g.origin.y);
                    let lines = selection_scroll_lines(y, f32::from(g.cell.height), g.vt.rows);
                    if lines != 0 {
                        g.vt.scroll_viewport(lines);
                        drop(g);
                        this.select(Select::Drag, this.selection_pointer, cx);
                    }
                    true
                }).unwrap_or(false);
                if !keep { break; }
            }
        }));
    }

    pub(super) fn finish_selection(&mut self, pos: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        self.selecting = false;
        let mut g = self.grid.borrow_mut();
        g.buttons_down.retain(|b| *b != MouseButton::Left);
        if let Some(pos) = pos {
            drop(g);
            self.select(Select::Release, pos, cx);
            self.extending = false;
        } else {
            self.extending = false;
            g.vt.clear_selection();
            drop(g);
            self.selection_changed(cx);
            cx.notify();
        }
    }

    /// Selecting with the mouse (when the program doesn't take it).
    pub(super) fn select(&mut self, step: Select, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let mut g = self.grid.borrow_mut();
        let (x, y) = local(&g, pos);
        let (cw, ch) = (f32::from(g.cell.width), f32::from(g.cell.height));
        let row = (y / ch) as u16;
        let height = ch * g.vt.rows as f32;
        // A right-to-left row shows its cells reordered: the pointer is over a visual
        // column, the selection wants the logical cell shown there. The row is read
        // from the screen now, as the autoscroll tick has just moved it.
        let x = if crate::settings::get().terminal_rtl
            && let Some(cells) = g.vt.viewport_row(row.min(g.vt.rows.saturating_sub(1)))
        {
            bidi_shift_x(&cells, x, cw, true)
        } else {
            x
        };
        let col = (x / cw) as u16;
        if self.extending {
            g.vt.extend_selection(col, row);
        } else {
            g.vt.select(step, col, row, x, y, cw, height);
        }
        drop(g);
        self.selection_changed(cx);
        if matches!(step, Select::Release) {
            if crate::settings::get().copy_on_select {
                // Copy on select, as in Herdr.
                self.copy(cx);
            } else {
                self.copy_primary(cx);
            }
        }
        cx.notify();
    }
}
