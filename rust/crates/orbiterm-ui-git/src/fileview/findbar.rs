//! Monaco's find, replace and go-to-line bars: opening, searching, stepping, replacing and drawing them.
use super::*;

pub(super) struct Find {
    pub(super) query: Entity<InputState>,
    pub(super) with: Entity<InputState>,
    /// The second row, with what to put in its place.
    pub(super) replacing: bool,
    pub(super) case: bool,
    pub(super) word: bool,
    pub(super) regex: bool,
    /// Only what lies inside this stretch (Find in Selection).
    pub(super) only: Option<Range<usize>>,
    /// What the query is, or nothing when it isn't a pattern.
    pub(super) re: Option<regex::Regex>,
    pub(super) found: Vec<Range<usize>>,
    /// The one in front.
    pub(super) at: usize,
    pub(super) _subs: [Subscription; 2],
}

impl FileView {
    pub(super) fn open_find(&mut self, replacing: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.goto = None;
        let picked = Some(self.state.read(cx).selected_text().to_string()).filter(|s| !s.is_empty() && !s.contains('\n') && s.len() < 200);
        if self.find.is_none() {
            let query = cx.new(|cx| InputState::new(window, cx).placeholder(t("chat.find.placeholder")));
            let with = cx.new(|cx| InputState::new(window, cx).placeholder(t("editor.find.replace")));
            let subs = [
                cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| match event {
                    InputEvent::Change => this.search(true, cx),
                    InputEvent::PressEnter { shift, secondary: false } => this.step(*shift, cx),
                    _ => {}
                }),
                cx.subscribe_in(&with, window, |this, _, event: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { secondary: false, .. } = event {
                        this.replace(false, window, cx);
                    }
                }),
            ];
            self.find = Some(Find { query, with, replacing, case: false, word: false, regex: false, only: None, re: None, found: vec![], at: 0, _subs: subs });
        }
        let Some(f) = &mut self.find else { return };
        f.replacing |= replacing;
        let query = f.query.clone();
        query.update(cx, |q, cx| {
            if let Some(p) = picked {
                q.set_value(p, window, cx);
            }
            q.focus(window, cx);
            q.select_all(window, cx);
        });
        self.search(false, cx);
        cx.notify();
    }

    /// Looks for the text from the selection on. `go`: to the first place it is at from there.
    pub(super) fn search(&mut self, go: bool, cx: &mut Context<Self>) {
        let Some(f) = &mut self.find else { return };
        let query = f.query.read(cx).value().to_string();
        let text = self.state.read(cx).text().to_string();
        let pattern = if f.regex { query.clone() } else { regex::escape(&query) };
        let pattern = if f.word { format!(r"\b(?:{pattern})\b") } else { pattern };
        f.re = if query.is_empty() { None } else { regex::RegexBuilder::new(&pattern).case_insensitive(!f.case).multi_line(true).build().ok() };
        let mut found: Vec<Range<usize>> = f.re.as_ref().map(|re| re.find_iter(&text).filter(|m| !m.is_empty()).map(|m| m.range()).collect()).unwrap_or_default();
        if let Some(only) = &f.only {
            found.retain(|r| r.start >= only.start && r.end <= only.end);
        }
        f.found = found;
        let from = self.state.read(cx).selected_range().start;
        let next = f.found.partition_point(|r| r.start < from);
        f.at = if next < f.found.len() { next } else { 0 };
        self.show_found(go, cx);
    }

    pub(super) fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        let sel = self.state.read(cx).selected_range();
        let Some(f) = self.find.as_mut().filter(|f| !f.found.is_empty()) else { return };
        let (n, on) = (f.found.len(), f.found.get(f.at) == Some(&sel));
        // The user may have put the cursor elsewhere since.
        f.at = match (back, on) {
            (false, true) => (f.at + 1) % n,
            (true, true) => (f.at + n - 1) % n,
            (false, false) => f.found.partition_point(|r| r.start < sel.end) % n,
            (true, false) => (f.found.partition_point(|r| r.start < sel.start) + n - 1) % n,
        };
        self.show_found(true, cx);
    }

    /// The marks on what was found; `go`: the one in front selected, and on the screen.
    pub(super) fn show_found(&mut self, go: bool, cx: &mut Context<Self>) {
        let marks = self.find.as_ref().map_or(vec![], |f| {
            // Of a great many, those around the one in front.
            let from = f.at.saturating_sub(2000);
            let mark = |(i, r): (usize, &Range<usize>)| RangeDecoration::new(r.clone()).with_style(RangeDecorationStyle::Fill).with_color(ca("amber", if i == f.at { 0.33 } else { 0.15 }));
            f.found.iter().enumerate().skip(from).take(4000).map(mark).collect()
        });
        self.marks.set(marks, cx);
        self.paint_ruler(cx);
        if let Some(r) = self.find.as_ref().filter(|_| go).and_then(|f| f.found.get(f.at)).cloned() {
            let (row, seen) = self.state.update(cx, |s, cx| {
                s.set_selected_range(r.clone(), cx);
                (s.text().offset_to_position(r.start).line, s.visible_row_range())
            });
            // The bar lies over the first lines.
            if seen.is_none_or(|v| !(v.start + 3..v.end.saturating_sub(1)).contains(&(row as usize))) {
                self.centre = Some(row);
            }
        }
        cx.notify();
    }

    pub(super) fn replace(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        let sel = self.state.read(cx).selected_range();
        let Some(f) = self.find.as_ref().filter(|f| !f.found.is_empty()) else { return };
        let with = f.with.read(cx).value().to_string();
        let (first, last) = (f.found[0].start, f.found[f.found.len() - 1].end);
        // As VS Code: the first press only goes there.
        if !all && f.found.get(f.at) != Some(&sel) {
            return self.step(false, cx);
        }
        let found = f.found.clone();
        // A pattern's `$1` and the like; a plain text goes in as it is.
        let re = f.re.clone().filter(|_| f.regex);
        let put = move |matched: &str| re.as_ref().map_or_else(|| with.clone(), |re| re.replace(matched, with.as_str()).into_owned());
        self.state.update(cx, |s, cx| {
            if all {
                // One edit, one step to undo.
                let (text, mut out, mut at) = (s.text().slice(first..last).to_string(), String::new(), first);
                for r in &found {
                    out += &text[at - first..r.start - first];
                    out += &put(&text[r.start - first..r.end - first]);
                    at = r.end;
                }
                let top = s.scroll_y_f64();
                s.set_selected_range(first..last, cx);
                s.replace(out, window, cx);
                s.set_selected_range(first..first, cx);
                s.set_scroll_y_f64(top, cx);
            } else {
                let replaced = put(&s.selected_text().to_string());
                s.replace(replaced, window, cx);
            }
        });
        self.search(!all, cx);
    }

    pub fn open_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("git.sb.goto")));
        input.update(cx, |i, cx| i.focus(window, cx));
        let sub = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { secondary: false, .. } => {
                let text = input.read(cx).value().to_string();
                let mut parts = text.split([':', ',']).map(|p| p.trim().parse::<u32>().ok());
                if let Some(line) = parts.next().flatten().filter(|l| *l > 0) {
                    this.go_to(Place { line, column: parts.next().flatten().unwrap_or(1) }, window, cx);
                }
                this.shut_bars(window, cx);
            }
            InputEvent::Blur => {
                this.goto = None;
                cx.notify();
            }
            _ => {}
        });
        self.goto = Some((input, sub));
        cx.notify();
    }

    pub(super) fn shut_bars(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.goto = None;
        self.find = None;
        self.marks.clear(cx);
        self.paint_ruler(cx);
        self.state.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// Monaco's find widget: the field with its three switches, the count, the arrows, find in selection, close; under it,
    /// when the chevron is open, what to put in the place.
    pub(super) fn find_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let f = self.find.as_ref()?;
        let none = f.found.is_empty();
        let widget_fg: Hsla = rgb(0xcccccc).into();
        let label = if none {
            t("editor.find.none")
        } else {
            tp("editor.find.count", &[("n", &(f.at + 1).to_string()), ("total", &f.found.len().to_string())])
        };
        // Narrow cards: the field gives way, as Monaco's does, so the widget stays inside the card.
        let field = |input: &Entity<InputState>, tail: Vec<AnyElement>| {
            div()
                .flex()
                .flex_shrink(1.0)
                .min_w(u(40.0))
                .items_center()
                .w(u(221.0))
                .h(u(29.0))
                .pl(u(5.0))
                .pr(u(2.0))
                .rounded(u(4.0))
                .border_1()
                .border_color(ca("accent", 0.53))
                .child(div().flex_1().min_w_0().text_size(u(13.0)).child(Input::new(input)))
                .children(tail)
        };
        let toggle = |id: &'static str, name: &str, tip_text: String, on: bool| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(u(24.0))
                .mx(u(1.0))
                .rounded(u(3.0))
                .border_1()
                .border_color(if on { ca("accent", 0.6) } else { transparent_black() })
                .bg(if on { ca("accent", 0.2) } else { transparent_black() })
                .cursor_pointer()
                .hover(|s| s.bg(look::tool_hover()))
                .aria_label(tip_text.clone())
                .tooltip(tip(tip_text))
                .child(ci(name, widget_fg))
        };
        let button = |id: &'static str, name: &str, tip_text: String, off: bool| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(u(24.0))
                .rounded(u(5.0))
                .when(off, |d| d.opacity(0.3))
                .when(!off, |d| d.cursor_pointer().hover(|s| s.bg(look::tool_hover())))
                .aria_label(tip_text.clone())
                .tooltip(tip(tip_text))
                .child(ci(name, widget_fg))
        };
        let switches = vec![
            toggle("case", "case-sensitive", t("editor.find.case"), f.case)
                .act(cx, |this, _, _, cx| {
                    if let Some(f) = &mut this.find {
                        f.case = !f.case;
                    }
                    this.search(true, cx);
                })
                .into_any_element(),
            toggle("word", "whole-word", t("editor.find.word"), f.word)
                .act(cx, |this, _, _, cx| {
                    if let Some(f) = &mut this.find {
                        f.word = !f.word;
                    }
                    this.search(true, cx);
                })
                .into_any_element(),
            toggle("regex", "regex", t("editor.find.regex"), f.regex)
                .act(cx, |this, _, _, cx| {
                    if let Some(f) = &mut this.find {
                        f.regex = !f.regex;
                    }
                    this.search(true, cx);
                })
                .into_any_element(),
        ];
        let more = div()
            .id("more")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(u(24.0))
            .h(u(25.0))
            .mt(u(1.0))
            .mr(u(-3.0))
            .rounded(u(3.0))
            .cursor_pointer()
            .hover(|s| s.bg(look::tool_hover()))
            .aria_label(t("editor.find.replace"))
            .tooltip(tip(t("editor.find.replace")))
            .child(ci(if f.replacing { "chevron-down" } else { "chevron-right" }, widget_fg))
            .act(cx, |this, _, _, cx| {
                if let Some(f) = &mut this.find {
                    f.replacing = !f.replacing;
                }
                cx.notify();
            });
        let first = div()
            .flex()
            .min_w_0()
            .items_center()
            .child(field(&f.query, switches))
            .child(div().flex_none().w(u(71.0)).ml(u(3.0)).pl(u(2.0)).text_size(u(12.0)).text_color(widget_fg).child(label))
            .child(button("prev", "arrow-up", t("chat.find.prev"), none).act(cx, |this, _, _, cx| this.step(true, cx)))
            .child(button("next", "arrow-down", t("chat.find.next"), none).act(cx, |this, _, _, cx| this.step(false, cx)))
            .child(div().ml(u(3.0)).child(toggle("sel", "selection", t("editor.find.selection"), f.only.is_some()).act(cx, |this, _, _, cx| {
                let sel = this.state.read(cx).selected_range();
                if let Some(f) = &mut this.find {
                    f.only = if f.only.is_some() || sel.is_empty() { None } else { Some(sel) };
                }
                this.search(true, cx);
            })))
            .child(div().ml(u(2.0)).child(button("shut", "close", t("chat.find.close"), false).act(cx, |this, _, window, cx| this.shut_bars(window, cx))));
        let second = f.replacing.then(|| {
            div()
                .flex()
                .items_center()
                .mt(u(2.0))
                .child(field(&f.with, vec![]))
                .child(div().ml(u(3.0)).child(button("one", "replace", t("editor.find.replace"), none).act(cx, |this, _, window, cx| this.replace(false, window, cx))))
                .child(button("all", "replace-all", t("editor.find.replaceAll"), none).act(cx, |this, _, window, cx| this.replace(true, window, cx)))
        });
        let right = self.mini_w + 28.0;
        // As Monaco: the card is at most as wide as the pane less its margins (the minimap and the scroll bar), and shrinks to that.
        let card = self
            .bar(u(432.0))
                .relative()
                .flex_shrink(1.0)
                .min_w_0()
                .max_w(relative(1.0))
                .items_start()
                .pt(u(3.0))
                .pb(u(2.0))
                .pl(u(5.0))
                .pr(u(3.0))
                .rounded_b(u(4.0))
                .border_0()
                .overflow_hidden()
                .shadow(vec![])
                .bg(look::code_bg())
                .text_color(widget_fg)
                .child(div().absolute().left_0().top_0().bottom_0().w(u(2.5)).bg(ca("accent", 0.45)))
                .child(more)
                .child(div().flex().flex_col().flex_1().min_w_0().child(first).children(second));
        Some(div().absolute().top_0().left(u(5.0)).right(px(right)).flex().justify_end().child(card))
    }

    pub(super) fn bar(&self, width: Rems) -> Div {
        div()
            .absolute()
            .top_0()
            .w(width)
            .max_w(relative(0.9))
            .flex()
            .p(u(4.0))
            .rounded_b(u(6.0))
            .border_1()
            .border_color(hair())
            .bg(c("panel"))
            .shadow_md()
            .font_family(shape::family_of("system"))
            .text_size(u(12.0))
            .occlude()
    }
}
