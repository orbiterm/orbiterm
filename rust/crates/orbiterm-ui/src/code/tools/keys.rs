//! The editor's keys, as Monaco has them: whole lines, a cursor for each of several places, what is folded.
use super::*;

/// As many cursors as Monaco has at most.
const CURSORS: usize = 10_000;

impl Tools {
    /// The editor's keys, before the app's. True: taken.
    pub fn key(&mut self, k: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let m = &k.modifiers;
        let mac = cfg!(target_os = "macos");
        let command = if mac { m.platform && !m.control } else { m.control && !m.platform };
        let (alone, bare) = (command && !m.alt && !m.shift, !m.control && !m.platform && !m.alt);
        let lifted = m.alt && !m.control && !m.platform;
        let writing = self.state.read(cx).presentation().focus_handle().is_focused(window);
        // The second key of ⌘K …: one that means nothing is lost.
        if std::mem::take(&mut self.waits) && writing {
            match k.key.as_str() {
                "0" if alone => self.fold_all(true, cx),
                "j" if alone => self.fold_all(false, cx),
                _ => {}
            }
            return true;
        }
        match k.key.as_str() {
            "f" if alone => self.open_find(false, window, cx),
            "f" if mac && command && m.alt => self.open_find(true, window, cx),
            "h" if !mac && alone => self.open_find(true, window, cx),
            "g" if m.control && !m.platform && !m.alt && !m.shift => self.open_goto(window, cx),
            "g" if mac && command && !m.alt => self.step(m.shift, window, cx),
            "f3" if bare => self.step(m.shift, window, cx),
            "escape" if bare && !m.shift && self.goto.is_some() => {
                self.shut_goto(cx);
                self.state.update(cx, |s, cx| s.focus(window, cx));
            }
            "escape" if bare && !m.shift && self.find.is_some() => self.shut(window, cx),
            _ if !writing => return false,
            "/" if alone => self.lines(LineOp::Comment, window, cx),
            "up" if lifted => self.lines(if m.shift { LineOp::CopyUp } else { LineOp::Up }, window, cx),
            "down" if lifted => self.lines(if m.shift { LineOp::CopyDown } else { LineOp::Down }, window, cx),
            "k" if command && m.shift && !m.alt => self.lines(LineOp::Delete, window, cx),
            "enter" if command && !m.alt => self.lines(if m.shift { LineOp::Above } else { LineOp::Below }, window, cx),
            "k" if alone => self.waits = true,
            "l" if alone => self.whole_line(cx),
            "l" if command && m.shift && !m.alt => self.every_same(cx),
            "f2" if alone => self.every_same(cx),
            "i" if lifted && m.shift => self.line_ends(cx),
            // (With ⇧ some keyboards name the letter that comes of it.)
            "\\" | "|" if command && !m.alt && (m.shift || k.key == "|") => self.other_bracket(cx),
            "[" | "{" if command && m.alt == mac && (mac || m.shift || k.key == "{") => self.fold(true, cx),
            "]" | "}" if command && m.alt == mac && (mac || m.shift || k.key == "}") => self.fold(false, cx),
            "d" if alone => self.next_same(cx),
            _ => return false,
        }
        true
    }

    pub fn lines(&mut self, op: LineOp, window: &mut Window, cx: &mut Context<Self>) {
        if !self.writable(cx) {
            return;
        }
        let mark = self.comment;
        self.state.update(cx, |s, cx| {
            if let Some((range, text, sel)) = lines::line_op(s.text(), s.selected_range(), op, mark) {
                s.set_selected_range(range, cx);
                s.replace(text, window, cx);
                s.set_selected_range(sel, cx);
            }
        });
    }

    fn whole_line(&mut self, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            let (sel, text) = (s.selected_range(), s.text());
            let last = text.offset_to_point(sel.end).row;
            let from = text.line_start_offset(text.offset_to_point(sel.start).row);
            let to = if last + 1 < text.lines_len() { text.line_start_offset(last + 1) } else { text.len() };
            s.set_selected_range(from..to, cx);
        });
    }

    /// The word at the cursor, then the next one like it, with a cursor each.
    fn next_same(&mut self, cx: &mut Context<Self>) {
        let (text, sel, all) = {
            let s = self.state.read(cx);
            (s.text().clone(), s.selected_range(), s.selected_ranges())
        };
        let to = if sel.is_empty() {
            word_of(&text, &sel).map(|w| w.1)
        } else {
            let search = Search::new(&text.slice(sel.clone()).to_string(), self.how());
            let places = search.map_or(vec![], |s| s.all(&text.to_string()));
            let next = places.iter().find(|r| r.start >= sel.end).or(places.first()).cloned();
            next.filter(|r| !all.contains(r))
        };
        let (Some(to), word) = (to, sel.is_empty() || self.word_only.is_some()) else { return };
        self.word_only = self.state.update(cx, |s, cx| {
            if sel.is_empty() {
                s.set_selected_range(to, cx);
            } else {
                s.add_selection(to, cx);
            }
            word.then(|| s.selected_ranges())
        });
    }

    /// A cursor for every place like what is selected (or the word at the cursor).
    fn every_same(&mut self, cx: &mut Context<Self>) {
        let s = self.state.read(cx);
        let (text, sel) = (s.text(), s.selected_range());
        let Some(this) = (if sel.is_empty() { word_of(text, &sel).map(|w| w.1) } else { Some(sel.clone()) }) else { return };
        let how = How { word: sel.is_empty() || self.how().word, ..self.how() };
        let Some(search) = Search::new(&text.slice(this.clone()).to_string(), how) else { return };
        let mut places = search.all(&text.to_string());
        places.truncate(CURSORS);
        // The one the user is at stays the one that is followed.
        if let Some(at) = places.iter().position(|p| *p == this) {
            places.swap(0, at);
        }
        self.state.update(cx, |s, cx| s.select_places(places, cx));
    }

    /// A cursor at the end of each selected line.
    fn line_ends(&mut self, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            let text = s.text();
            let rows = s.selected_ranges().into_iter().filter(|r| !r.is_empty()).flat_map(|r| {
                let last = text.offset_to_point(r.end);
                let ends = (text.offset_to_point(r.start).row..last.row).map(|row| text.line_end_offset(row));
                ends.chain((last.column > 0).then_some(r.end))
            });
            let places: Vec<_> = rows.take(CURSORS).map(|at| at..at).collect();
            s.select_places(places, cx);
        });
    }

    /// To the bracket that belongs to the one at the cursor, or to the end of what the cursor is in.
    fn other_bracket(&mut self, cx: &mut Context<Self>) {
        let at = self.state.read(cx).cursors().first().copied().unwrap_or(0);
        let Some(Pair { places: [open, close], beside }) = self.pairs.first().cloned() else { return };
        let to = if beside && (close.start == at || close.end == at) { open.start } else { close.start };
        let line = self.state.update(cx, |s, cx| {
            s.unfold_at(s.text().offset_to_position(to), cx);
            s.set_selected_range(to..to, cx);
            s.text().offset_to_point(to).row
        });
        self.to = Some(To::Near(line as u32));
        cx.notify();
    }

    /// Folds the innermost lines the cursor is in that aren't yet, or unfolds what is folded at it.
    fn fold(&mut self, fold: bool, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            let folded: Vec<usize> = s.display_map().folded_ranges().iter().map(|f| f.start_line).collect();
            let at = |s: &EditorState| s.cursors().into_iter().map(|c| s.text().offset_to_point(c).row).collect::<Vec<_>>();
            for row in at(s) {
                let of = s.fold_candidates().iter().filter(|f| (f.start_line..f.end_line).contains(&row) && folded.contains(&f.start_line) != fold);
                if let Some(line) = of.max_by_key(|f| f.start_line).map(|f| f.start_line) {
                    s.set_folded(line, fold, cx);
                }
            }
            Self::out_of_folds(s, cx);
        });
    }

    fn fold_all(&mut self, fold: bool, cx: &mut Context<Self>) {
        self.state.update(cx, |s, cx| {
            if fold { s.fold_all(cx) } else { s.unfold_all(cx) }
            Self::out_of_folds(s, cx);
        });
    }

    /// A cursor in lines that were folded away goes to the end of the line they are folded into.
    fn out_of_folds(s: &mut EditorState, cx: &mut Context<EditorState>) {
        let at = s.selected_range().end;
        let row = s.text().offset_to_point(at).row;
        if let Some(line) = s.display_map().folded_ranges().iter().filter(|f| f.start_line < row && row < f.end_line).map(|f| f.start_line).min() {
            let end = s.text().line_end_offset(line);
            s.set_selected_range(end..end, cx);
        }
    }
}
