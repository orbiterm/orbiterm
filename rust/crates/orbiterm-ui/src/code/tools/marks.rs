//! What is lit in the text and marked beside it: the cursor's word, the other places of the selected text, the brackets at the
//! cursor, what the find bar found, the line to go to, the page's own problems.
use super::super::brackets::pair;
use super::edge::{Boxes, Lane, Lit, Marks, lines};
use super::guides::Guides;
use super::*;

/// Of a great many places those near the cursor are lit.
const NEAR: usize = 1_500;

fn near(places: &[Range<usize>], at: usize) -> &[Range<usize>] {
    let here = places.partition_point(|r| r.start < at);
    &places[here.saturating_sub(NEAR / 2)..(here + NEAR / 2).min(places.len())]
}

fn filled(r: &Range<usize>, color: Hsla) -> RangeDecoration {
    RangeDecoration::new(r.clone()).with_style(RangeDecorationStyle::Fill).with_color(color)
}

impl Tools {
    /// Whether the text has the keys, and whether it or one of the bars over it has.
    fn keys_now(&self, window: &Window, cx: &App) -> (bool, bool) {
        let front = window.is_window_active();
        let text = self.state.read(cx).presentation().focus_handle().is_focused(window);
        (front && text, front && (text || self.bars_focused(window, cx)))
    }

    fn bars_focused(&self, window: &Window, cx: &App) -> bool {
        let find = self.find.iter().flat_map(|f| [&f.query, &f.with]);
        find.chain(self.goto.iter().map(|g| &g.input)).any(|i| i.focus_handle(cx).is_focused(window))
    }

    /// The text was changed. `go`: on to the next place of what is looked for.
    pub(super) fn typed(&mut self, go: bool, cx: &mut Context<Self>) {
        let (rev, sel, cursor) = {
            let s = self.state.read(cx);
            (s.revision(), s.selected_ranges(), s.cursor())
        };
        if rev == self.rev {
            return;
        }
        (self.rev, self.sel, self.word_only) = (rev, sel, None);
        self.words.0.clear();
        match &mut self.find {
            Some(f) => {
                f.from = cursor;
                self.search(go, cx);
            }
            None => self.relight(cx),
        }
    }

    /// The cursor may be elsewhere now, or the keys.
    pub(super) fn touched(&mut self, window: &Window, cx: &mut Context<Self>) {
        let (rev, sel, cursor, text) = {
            let s = self.state.read(cx);
            (s.revision(), s.selected_ranges(), s.cursor(), s.text().clone())
        };
        if rev != self.rev {
            return self.typed(false, cx);
        }
        let (keys, moved) = (self.keys_now(window, cx), sel != self.sel);
        if !moved && keys == self.keys {
            return;
        }
        if !keys.1 {
            self.words.0.clear();
        } else if keys.0 && (moved || !self.keys.0) {
            self.words.look(&text, &sel[0], cursor);
        }
        if moved {
            if let Some(f) = &mut self.find
                && f.now.is_some_and(|i| f.found[i..=i] != sel)
            {
                (f.now, f.from) = (None, cursor);
                self.show_found(cx);
            } else if let Some(f) = self.find.as_mut().filter(|f| f.now.is_none()) {
                f.from = cursor;
            }
            if self.word_only.as_ref() != Some(&sel) {
                self.word_only = None;
            }
        }
        (self.sel, self.keys) = (sel, keys);
        self.relight(cx);
    }

    /// How the text selected is looked for: as the find bar would, but a word that ⌘D has selected only as that word.
    pub(super) fn how(&self) -> How {
        if self.word_only.is_some() {
            return How { case: true, word: true, regex: false };
        }
        How { regex: false, ..self.find.as_ref().map_or(self.kept.how, |f| f.how) }
    }

    pub(super) fn relight(&mut self, cx: &mut Context<Self>) {
        let (how, text) = (self.how(), self.state.read(cx).text().clone());
        let query = self.find.as_ref().map(|f| (f.query.read(cx).value(), f.how)).filter(|q| !q.0.is_empty());
        let sel: &[Range<usize>] = if query.is_some() && !self.keys.0 { &[] } else { &self.sel };
        self.same.look(&text, sel, how, self.rev, query.as_ref().map(|(q, how)| (q.as_ref(), *how)));
        self.pairs = match &self.brackets {
            Some(of) if self.keys.1 && self.sel.len() <= 100 => self.sel.iter().filter(|r| r.is_empty()).filter_map(|r| pair(&text, r.start, of)).collect(),
            _ => vec![],
        };
        let at = self.sel.first().map_or(0, |r| r.start);
        let mut lit = vec![];
        let others: Vec<_> = self.same.others(&self.sel).cloned().collect();
        lit.extend(near(&others, at).iter().map(|r| filled(r, ca("selection", 0.133))));
        lit.extend(near(&self.words.0, at).iter().map(|r| filled(r, c("code-fg").opacity(0.078))));
        self.lit.set(lit, cx);
        self.mark(cx);
    }

    /// The marks beside the text and in the minimap.
    pub(super) fn mark(&mut self, cx: &mut Context<Self>) {
        let gray = Some((Lane::Left, rgba(0xa0a0a0cc).into()));
        let mut marks = vec![Marks { places: self.words.0.clone(), beside: gray, small: Some((ca("selection", 0.133), 2)) }];
        let beside = self.pairs.iter().filter(|p| p.beside).flat_map(|p| p.places.clone()).collect();
        marks.push(Marks { places: beside, beside: Some((Lane::Left, rgb(0xa0a0a0).into())), small: None });
        if let Some(line) = self.goto.as_ref().and_then(|g| g.line) {
            let start = self.state.read(cx).text().line_start_offset(line);
            marks.push(Marks { places: vec![start..start], beside: Some((Lane::Full, rgba(0x007acc99).into())), small: None });
        }
        if let Some(f) = &self.find {
            let small = (f.found.len() <= 1000).then(|| (ca("amber", 0.149), 1));
            marks.push(Marks { places: f.found.clone(), beside: Some((Lane::Left, rgba(0xd186167e).into())), small });
        }
        for bad in [false, true] {
            let color = if bad { rgba(0xff1212b3).into() } else { c("amber") };
            let places = self.problems.iter().filter(|p| p.1 == bad).map(|p| p.0.clone()).collect();
            marks.push(Marks { places, beside: Some((Lane::Right, color)), small: Some((color, 1)) });
        }
        marks.retain(|m| !m.places.is_empty());
        (self.marks, self.marked) = (Rc::new(marks), self.marked + 1);
        cx.notify();
    }

    /// What is wrong in the text, and whether it is an error or a warning.
    pub fn problems(&mut self, problems: Vec<(Range<usize>, bool)>, cx: &mut Context<Self>) {
        self.problems = problems;
        self.mark(cx);
    }

    /// What is under the text: the lines lit (the cursor's, those looked through, the one the find bar or go to line has gone to), the boxes
    /// at the brackets and the guides. The page puts this before its editor.
    pub fn under(&self, cx: &App) -> impl IntoElement + use<> {
        let s = self.state.read(cx);
        let row = |at: usize| s.text().offset_to_point(at.min(s.text().len())).row;
        let rows = |r: &Range<usize>| row(r.start)..row(r.end) + 1;
        let mut lit: Vec<Lit> = vec![];
        if self.sel.iter().all(Range::is_empty) {
            let mut at: Vec<_> = s.selected_ranges().iter().map(rows).collect();
            at.dedup();
            let more = if self.outside { 4.0 } else { 0.0 };
            lit.extend(at.into_iter().map(|lines| Lit { lines, color: c("code-fg").opacity(0.04), more }));
        }
        let gone = |lines: Range<usize>| Lit { lines, color: white().opacity(0.043), more: 0.0 };
        if let Some(f) = &self.find {
            lit.extend(self.scopes(cx).iter().map(|r| Lit { lines: rows(r), color: rgba(0x3a3d4166).into(), more: 0.0 }));
            lit.extend(f.now.map(|i| gone(rows(&f.found[i]))));
        }
        lit.extend(self.goto.as_ref().and_then(|g| g.line).map(|line| gone(line..line + 1)));
        let letter = f64::from(self.placed.letter / self.placed.scale.max(f32::EPSILON));
        let spots = Spots { places: self.find.as_ref().map_or(vec![], |f| f.spots()), letter, more: if self.outside { 2.0 } else { 0.0 } };
        let boxes = Boxes { places: self.pairs.iter().flat_map(|p| p.places.clone()).collect(), more: if self.outside { 2.0 } else { 0.0 } };
        lines(self.state.clone(), self.edge.clone(), lit, boxes, spots, Guides { tab: self.tab, letter, at: row(s.cursor()) }, self.placed.square)
    }
}
