//! Monaco's find and replace: opening, searching, stepping and replacing.
use super::super::lights::word_of;
use super::replace::With;
use super::*;
use orbiterm_base::t;

/// What the bar was when it was shut, or its text left: it opens with that again.
#[derive(Clone, Default)]
pub struct Kept {
    query: String,
    with: String,
    pub(super) how: How,
    keep: bool,
    /// It is open.
    open: bool,
    /// Its second row was there.
    replacing: bool,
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

    /// Those to be lit, and whether each is the one gone to: of a great many, the ones around the cursor.
    fn near(&self) -> impl Iterator<Item = (&Range<usize>, bool)> {
        let from = self.found.partition_point(|r| r.start < self.from).max(self.now.unwrap_or(0)).saturating_sub(2000);
        self.found.iter().enumerate().skip(from).take(4000).map(|(i, r)| (r, Some(i) == self.now))
    }

    /// Those that `Spots` draws.
    pub(super) fn spots(&self) -> Vec<(Range<usize>, bool)> {
        self.near().filter(|(r, now)| *now || r.is_empty()).map(|(r, now)| (r.clone(), now)).collect()
    }

    /// What was asked for isn't a pattern.
    pub(super) fn bad(&self) -> bool {
        self.how.regex && self.search.is_none() && !self.asked.is_empty()
    }
}

/// The next one from a place on: not the empty one (of `$`) that is there itself.
fn onward(found: &[Range<usize>], at: usize) -> usize {
    let next = found.partition_point(|r| r.start < at);
    (next + usize::from(found.get(next) == Some(&(at..at)))) % found.len()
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
            self.build(replacing, window, cx);
            // The room that is there anyway counts, unless the second row comes or goes now.
            let there = if self.kept.replacing == replacing { self.placed.top / self.placed.scale } else { 0.0 };
            if let Some(f) = &self.find {
                self.make_room(f.height() - there, true, cx);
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

    /// The bar with what it had when it was shut.
    fn build(&mut self, replacing: bool, window: &mut Window, cx: &mut Context<Self>) {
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
        for field in [&query, &with] {
            field.update(cx, |f, _| f.set_editor_style(InputEditorStyle { muted_foreground: rgb(0xaaaaaa).into(), ..Default::default() }));
        }
        let from = self.state.read(cx).cursor();
        self.find = Some(Find { query, with, replacing, how: kept.how, keep: kept.keep, only: false, asked: SharedString::default(), search: None, found: vec![], at: 0, now: None, from, _subs: subs });
    }

    /// The row for what to put in its place, there or not.
    pub(super) fn turn_replace(&mut self, cx: &mut Context<Self>) {
        let Some(f) = &mut self.find else { return };
        f.replacing = !f.replacing;
        // The one gone to doesn't stand out any more.
        f.now = None;
        let height = f.height();
        self.owed = false;
        self.make_room(height, true, cx);
        self.show_found(cx);
    }

    /// The room above the text of a file that came in front while the bar was open: it is made once something is looked for or the text
    /// is scrolled.
    pub(super) fn pay_room(&mut self, cx: &mut Context<Self>) {
        if let Some(f) = self.find.as_ref().filter(|_| self.owed) {
            let height = f.height();
            self.owed = false;
            self.make_room(height, true, cx);
        }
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
        if go {
            self.pay_room(cx);
        }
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
        if go && !f.found.is_empty() {
            let next = onward(&f.found, f.from);
            self.go_found(next, cx);
        } else {
            self.show_found(cx);
        }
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
        let at = if back {
            let (before, n) = (f.found.partition_point(|r| r.end <= sel.start), f.found.len());
            let here = before > 0 && f.found[before - 1] == (sel.start..sel.start);
            (before + 2 * n - 1 - usize::from(here)) % n
        } else {
            onward(&f.found, sel.end)
        };
        self.go_found(at, cx);
    }

    /// To one of those found: it is selected, and on the screen.
    fn go_found(&mut self, i: usize, cx: &mut Context<Self>) {
        self.pay_room(cx);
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
        let mark = |(r, now): (&Range<usize>, bool)| RangeDecoration::new(r.clone()).with_style(RangeDecorationStyle::Fill).with_color(Spots::color(now));
        let found = f.near().filter(|(r, _)| !r.is_empty()).map(mark).collect();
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
        let put = |r: &Range<usize>| search.groups(&text, r).map_or_else(|| text[r.clone()].to_string(), |found| with.put(&found));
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
        if self.find.is_some() {
            self.leave(cx);
            self.state.update(cx, |s, cx| s.focus(window, cx));
            self.relight(cx);
        }
    }

    /// Another file takes this one's place, and the bar with what is in it: the page has one editor for all of them.
    pub fn give_bar(&mut self, cx: &mut Context<Self>) -> Kept {
        self.kept.open = self.find.is_some();
        self.leave(cx);
        self.kept.clone()
    }

    /// The bar as the file before this one had it; the text has the keys, and no room is made above it.
    pub fn take_bar(&mut self, kept: Kept, window: &mut Window, cx: &mut Context<Self>) {
        self.kept = kept;
        if self.find.is_none() && std::mem::take(&mut self.kept.open) {
            self.build(self.kept.replacing && self.writable(cx), window, cx);
            self.owed = true;
            self.search(false, cx);
        }
    }

    fn leave(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.find.take() else { return };
        self.kept = Kept { query: f.query.read(cx).value().to_string(), with: f.with.read(cx).value().to_string(), how: f.how, keep: f.keep, open: self.kept.open, replacing: f.replacing };
        self.owed = false;
        self.make_room(0.0, true, cx);
        self.found.clear(cx);
        self.scope.clear(cx);
    }
}
