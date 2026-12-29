//! Monaco's find and replace: opening, searching, stepping and replacing.
use super::super::lights::word_of;
use super::replace::With;
use super::*;
use orbiterm_base::t;

/// What the bar was when it was shut: it opens with that again.
#[derive(Clone, Default)]
pub(super) struct Kept {
    query: String,
    with: String,
    pub(super) how: How,
    keep: bool,
    /// It has been open once.
    opened: bool,
}

pub(super) struct Find {
    pub(super) query: Entity<InputState>,
    pub(super) with: Entity<InputState>,
    /// The second row, with what to put in its place.
    pub(super) replacing: bool,
    pub(super) how: How,
    /// What is put there gets the case of what was there.
    pub(super) keep: bool,
    /// Only in the lines that were selected (Find in Selection; `Tools::scope` has them).
    pub(super) only: bool,
    /// What was looked for last: a field also says it changed when it didn't (Enter in it).
    asked: SharedString,
    search: Option<Search>,
    pub(super) found: Vec<Range<usize>>,
    /// Which of them the cursor is at or after, counted from 1; 0: none.
    pub(super) at: usize,
    /// The one the bar has gone to: it stands out until the cursor is put elsewhere.
    pub(super) now: Option<usize>,
    /// Where the cursor was put: what is typed is looked for from there on.
    pub(super) from: usize,
    _subs: [Subscription; 2],
}

impl Find {
    /// The bar's height in css's pixels, for which there is room above the first line while it is open.
    pub(super) fn height(&self) -> f32 {
        if self.replacing { 62.0 } else { 33.0 }
    }
}

impl Tools {
    /// The find bar, with the row for what to put in its place (`replacing`), which a text that is only read hasn't.
    pub fn open_find(&mut self, replacing: bool, window: &mut Window, cx: &mut Context<Self>) {
        if replacing && !self.writable(cx) {
            return;
        }
        self.shut_goto(cx);
        let typing = self.find.as_ref().is_some_and(|f| f.query.focus_handle(cx).is_focused(window));
        let picked = if replacing && (typing || self.state.read(cx).selected_range().is_empty()) { None } else { self.picked(cx) };
        let with = replacing && (typing || picked.is_some());
        self.reveal(replacing, picked, window, cx);
        if let Some(f) = &self.find {
            let to = if with { f.with.clone() } else { f.query.clone() };
            to.update(cx, |field, cx| {
                field.focus(window, cx);
                field.select_all(window, cx);
            });
        }
    }

    /// What is selected on one line, or the word at the cursor.
    fn picked(&self, cx: &App) -> Option<String> {
        let s = self.state.read(cx);
        let (text, sel) = (s.text(), s.selected_range());
        if sel.is_empty() {
            return word_of(text, &sel).map(|w| w.0);
        }
        let one = text.offset_to_point(sel.start).row == text.offset_to_point(sel.end).row;
        (one && sel.len() < 524_288).then(|| text.slice(sel).to_string())
    }

    fn reveal(&mut self, replacing: bool, picked: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let mut other = self.find.is_none();
        if other {
            let kept = self.kept.clone();
            let query = cx.new(|cx| InputState::new(window, cx).default_value(kept.query).placeholder_from(|| t("chat.find.placeholder")));
            let with = cx.new(|cx| InputState::new(window, cx).default_value(kept.with).placeholder_from(|| t("editor.find.replace")));
            let subs = [
                cx.subscribe_in(&query, window, |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change if this.find.as_ref().is_some_and(|f| f.asked != f.query.read(cx).value()) => this.search(true, cx),
                    InputEvent::PressEnter { shift, secondary: false } => this.step(*shift, window, cx),
                    InputEvent::Focus | InputEvent::Blur => this.refocused(window, cx),
                    _ => {}
                }),
                cx.subscribe_in(&with, window, |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::PressEnter { secondary: false, .. } => this.replace(false, window, cx),
                    InputEvent::Focus | InputEvent::Blur => this.refocused(window, cx),
                    _ => {}
                }),
            ];
            let from = self.state.read(cx).cursor();
            self.find = Some(Find { query, with, replacing, how: kept.how, keep: kept.keep, only: false, asked: SharedString::default(), search: None, found: vec![], at: 0, now: None, from, _subs: subs });
            let free = self.under_bar(cx);
            // Without the room that is there anyway; the first time in an editor that is added, and scrolled over.
            self.make_room(33.0 - self.placed.top / self.placed.scale, !free, cx);
            if !std::mem::replace(&mut self.kept.opened, true) {
                self.make_room(33.0, true, cx);
            }
        }
        if replacing && self.find.as_ref().is_some_and(|f| !f.replacing) {
            self.turn_replace(cx);
        }
        let Some(f) = &mut self.find else { return };
        if let Some(picked) = picked {
            let what = if f.how.regex { regex::escape(&picked) } else { picked };
            if f.query.read(cx).value() != what {
                other = true;
                f.query.update(cx, |q, cx| q.set_value(what, window, cx));
            }
        }
        if other {
            self.search(false, cx);
        }
    }

    /// The row for what to put in its place, there or not.
    pub(super) fn turn_replace(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &mut self.find else { return };
        f.replacing = !f.replacing;
        let height = f.height();
        self.make_room(height, true, cx);
    }

    /// The field's frame, and what is lit only while something of the editor has the keys.
    fn refocused(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.touched(window, cx);
        cx.notify();
    }

    /// The stretches looked through: whole lines, when they are more than one.
    pub(super) fn scopes(&self, cx: &App) -> Vec<Range<usize>> {
        if !self.find.as_ref().is_some_and(|f| f.only) {
            return vec![];
        }
        let text = self.state.read(cx).text();
        let whole = |r: Range<usize>| {
            let (first, last) = (text.offset_to_point(r.start).row, text.offset_to_point(r.end).row);
            if first == last { r } else { text.line_start_offset(first)..text.line_end_offset(last) }
        };
        self.scope.get_ranges(cx).into_iter().map(whole).collect()
    }

    /// Find in Selection, on and off.
    pub(super) fn turn_scope(&mut self, cx: &mut Context<Self>) {
        let text = self.state.read(cx).text().clone();
        let Some(f) = &mut self.find else { return };
        let mut lines = vec![];
        if !f.only {
            // A selection that ends at the start of a line ends with the one before it.
            let end = |r: &Range<usize>| {
                let at = text.offset_to_point(r.end);
                if at.column == 0 && at.row > text.offset_to_point(r.start).row { text.line_end_offset(at.row - 1) } else { r.end }
            };
            lines = self.sel.iter().map(|r| r.start..end(r)).filter(|r| !r.is_empty()).collect();
        }
        f.only = !lines.is_empty();
        // They move with the text that is put in; nothing of them is to be seen in the text itself.
        let marks = lines.into_iter().map(|r| RangeDecoration::new(r).with_style(RangeDecorationStyle::Fill).with_color(transparent_black())).collect();
        self.scope.set(marks, cx);
        self.search(true, cx);
    }

    /// Looks for the text. `go`: to the first place it is at from where the cursor was put.
    pub(super) fn search(&mut self, go: bool, cx: &mut Context<Self>) {
        let (scopes, sel) = (self.scopes(cx), self.state.read(cx).selected_range());
        let Some(f) = &mut self.find else { return };
        let text = self.state.read(cx).text();
        f.asked = f.query.read(cx).value();
        f.search = Search::new(&f.asked, f.how);
        f.found = f.search.as_ref().map_or(vec![], |s| s.all(&text.to_string()));
        if f.only {
            f.found.retain(|r| scopes.iter().any(|only| r.start >= only.start && r.end <= only.end));
        }
        f.now = None;
        let touched = f.found.iter().position(|r| r.end >= sel.start && r.start <= sel.end);
        f.at = touched.map_or_else(|| f.found.partition_point(|r| r.start < sel.start), |i| i + 1);
        let (next, n) = (f.found.partition_point(|r| r.start < f.from), f.found.len());
        if go && n > 0 { self.go_found(next % n, cx) } else { self.show_found(cx) }
        self.relight(cx);
    }

    /// The next one, or the one before; a bar that is shut opens for it, and the text keeps the keys.
    pub(super) fn step(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.find.is_none() {
            let picked = if self.kept.query.is_empty() { self.picked(cx) } else { None };
            self.reveal(false, picked, window, cx);
        }
        let sel = self.state.read(cx).selected_range();
        let Some(f) = self.find.as_ref().filter(|f| !f.found.is_empty()) else { return };
        let n = f.found.len();
        let at = if back { f.found.partition_point(|r| r.end <= sel.start) + n - 1 } else { f.found.partition_point(|r| r.start < sel.end) };
        self.go_found(at % n, cx);
    }

    /// To one of those found: it is selected, and on the screen.
    fn go_found(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(f) = &mut self.find else { return };
        (f.now, f.at) = (Some(i), i + 1);
        let to = f.found[i].clone();
        let row = self.state.update(cx, |s, cx| {
            s.set_selected_range(to.clone(), cx);
            s.text().offset_to_point(to.start).row
        });
        self.to = Some(To::Near(row as u32));
        self.show_found(cx);
    }

    /// What was found is lit; the one gone to stands out.
    pub(super) fn show_found(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &self.find else { return };
        // Of a great many, those around the cursor.
        let from = f.found.partition_point(|r| r.start < f.from).max(f.now.unwrap_or(0)).saturating_sub(2000);
        let mark = |(i, r): (usize, &Range<usize>)| RangeDecoration::new(r.clone()).with_style(RangeDecorationStyle::Fill).with_color(ca("amber", if Some(i) == f.now { 0.333 } else { 0.149 }));
        let found = f.found.iter().enumerate().skip(from).take(4000).map(mark).collect();
        self.found.set(found, cx);
        cx.notify();
    }

    pub(super) fn replace(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.writable(cx) {
            return;
        }
        let (sel, text) = {
            let s = self.state.read(cx);
            (s.selected_range(), s.text().to_string())
        };
        let Some(f) = self.find.as_mut().filter(|f| !f.found.is_empty()) else { return };
        let next = f.found.partition_point(|r| r.start < sel.start) % f.found.len();
        // The first press only goes there.
        if !all && f.found[next] != sel {
            f.from = self.state.read(cx).cursor();
            return self.go_found(next, cx);
        }
        let Some(search) = &f.search else { return };
        let with = With::new(&f.with.read(cx).value(), f.how.regex, f.keep);
        let put = |r: &Range<usize>| search.groups(&text, r).map_or_else(String::new, |found| with.put(&found));
        if !all {
            let new = put(&sel);
            self.state.update(cx, |s, cx| s.replace(new, window, cx));
            return self.typed(true, cx);
        }
        // One edit, one step to undo; the selection stays with its text.
        let (first, last) = (f.found[0].start, f.found[f.found.len() - 1].end);
        let (mut out, mut at, mut ends) = (String::new(), first, sel.clone());
        for r in &f.found {
            out += &text[at..r.start];
            let new = put(r);
            for (end, was) in [(&mut ends.start, sel.start), (&mut ends.end, sel.end)] {
                if r.end <= was {
                    *end = *end + new.len() - r.len();
                } else if r.start < was {
                    *end = *end - was + r.start;
                }
            }
            out += &new;
            at = r.end;
        }
        self.state.update(cx, |s, cx| {
            let top = s.scroll_y_f64();
            s.set_selected_range(first..last, cx);
            s.replace(out, window, cx);
            s.set_selected_range(ends, cx);
            s.set_scroll_y_f64(top, cx);
        });
        self.typed(false, cx);
    }

    /// The find bar goes, and the text has the keys.
    pub(super) fn shut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.find.take() else { return };
        self.kept = Kept { query: f.query.read(cx).value().to_string(), with: f.with.read(cx).value().to_string(), how: f.how, keep: f.keep, opened: true };
        self.make_room(0.0, true, cx);
        self.found.clear(cx);
        self.scope.clear(cx);
        self.state.update(cx, |s, cx| s.focus(window, cx));
        self.relight(cx);
    }
}
