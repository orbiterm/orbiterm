//! Selecting, copying, blame and scrolling.
use super::*;

impl DiffPane {
    /// The mouse went down on a line: the cursor is there, and a drag selects from there. Two clicks take the word, three
    /// the line.
    pub(super) fn press(&mut self, side: char, n: u32, at: usize, ev: &MouseDownEvent, cx: &mut Context<Self>) {
        let State::Ready(r) = &self.state else { return };
        let text = r.line(side, n).to_string();
        let (from, to) = match ev.click_count {
            1 => (at, at),
            2 => {
                let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
                let from = text[..at].char_indices().rev().take_while(|(_, c)| word(*c)).last().map_or(at, |(i, _)| i);
                (from, text[at..].char_indices().find(|(_, c)| !word(*c)).map_or(text.len(), |(i, _)| at + i))
            }
            _ => (0, text.len()),
        };
        self.sel = Some((side, (n, from), (n, to)));
        self.selecting = true;
        let row = r.flat.iter().position(|(i, _)| r.model.rows[*i as usize].number(side) == Some(n)).unwrap_or(0);
        let top = self.list.bounds_for_item(row).map_or(px(0.0), |b| b.top() - self.list.viewport_bounds().top()) - self.list.scroll_px_offset_for_scrollbar().y;
        self.cursor = Some(Cursor { line: n, side, col: text[..at].chars().count() as u32 + 1, top: f32::from(top) });
        self.ask_blame(side, n, cx);
        cx.emit(Changed);
        cx.notify();
    }

    pub(super) fn ask_blame(&mut self, side: char, line: u32, cx: &mut Context<Self>) {
        self.blame = None;
        self.blame_seq += 1;
        let seq = self.blame_seq;
        let spec = &self.spec;
        // The old side of a commit is its parent's; of a change, the last commit's.
        let at = match (side, spec.commit.is_empty()) {
            ('b', _) => spec.commit.clone(),
            (_, false) => spec.parent.clone().unwrap_or_default(),
            _ => "HEAD".to_string(),
        };
        let (root, path) = (spec.root.clone(), spec.path.clone());
        cx.spawn(async move |this, cx| {
            let b = cx.background_executor().spawn(async move { diff::blame(&root, &path, line, &at).ok() }).await;
            let _ = this.update(cx, |this, cx| {
                if seq == this.blame_seq {
                    this.blame = b;
                    cx.emit(Changed);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn copy(&self, cx: &mut App) {
        let State::Ready(r) = &self.state else { return };
        let Some((side, a, b)) = self.sel else { return };
        let (from, to) = if a <= b { (a, b) } else { (b, a) };
        let mut out: Vec<&str> = vec![];
        for n in from.0..=to.0 {
            let text = r.line(side, n);
            if let Some(part) = picked(&self.sel, side, n, text.len()).and_then(|p| text.get(p)) {
                out.push(part);
            }
        }
        let text = out.join("\n");
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// How far it is scrolled, the height of all of it, and of the part in view, in pixels.
    pub(super) fn scroll(&self) -> (f32, f32, f32) {
        let view = f32::from(self.list.viewport_bounds().size.height);
        let max = f32::from(self.list.max_offset_for_scrollbar().y);
        (-f32::from(self.list.scroll_px_offset_for_scrollbar().y), view + max, view)
    }

    pub(super) fn scroll_to(&mut self, top: f32, cx: &mut Context<Self>) {
        let (now, total, view) = self.scroll();
        self.list.scroll_by(px(top.clamp(0.0, (total - view).max(0.0)) - now));
        cx.notify();
    }

    pub(super) fn drag_to(&mut self, at: f32, size: f32, cx: &mut Context<Self>) {
        let (_, total, view) = self.scroll();
        self.scroll_to((at - self.grab) / (view - size).max(1.0) * (total - view), cx);
    }
}
