//! What is drawn over the code: the banner, sticky lines, hover popover, the code itself, and the minimap's colours.
use super::*;

impl FileView {
    pub(super) fn banner(&self, banner: Banner, cx: &mut Context<Self>) -> Div {
        let button = |id: &'static str, label: String, f: fn(&mut Editor, u64) -> Next| {
            div()
                .id(id)
                .flex_none()
                .px(u(9.0))
                .py(u(3.0))
                .rounded(u(5.0))
                .border_1()
                .border_color(hair())
                .cursor_pointer()
                .hover(|s| s.border_color(c("accent")))
                .child(label)
                .act(cx, move |this: &mut Self, _, window, cx| this.with(window, cx, f))
        };
        let (text, buttons) = match banner {
            Banner::Conflict(m) => (m, vec![button("use-disk", t("editor.useDisk"), |e, id| e.use_disk(id)), button("keep-mine", t("editor.keepMine"), |e, id| e.keep_mine(id))]),
            Banner::Failed(m) => (m, vec![button("retry", t("common.retry"), |e, id| e.retry(id))]),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(8.0))
            .px(u(12.0))
            .py(u(6.0))
            .border_b_1()
            .border_color(ca("amber", 0.35))
            .bg(ca("amber", 0.09))
            .text_size(u(12.0))
            .child(div().flex_1().min_w_0().child(text))
            .children(buttons)
    }

    /// The first lines of the blocks the top of the view is in, kept over it, the last one pushed out by its block's end (Monaco's
    /// sticky scroll).
    pub(super) fn sticky(&self, cx: &mut Context<Self>) -> Option<Div> {
        let s = self.state.read(cx);
        let (line_h, tools, syntax) = (s.line_height()?, self.tools.read(cx), self.syntax.borrow());
        let (mut rows, mut push) = (vec![], px(0.0));
        while rows.len() < 5 && push == px(0.0) {
            // Where the next of them would stand, and the line under it there.
            let at = line_h * rows.len() as f32;
            let Some(line) = tools.line_at(at, cx) else { break };
            let mut open = syntax.above(line);
            if tools.line_top(line, cx) < at && syntax.above(line + 1).contains(&line) {
                open.push(line);
            }
            let Some(row) = open.get(rows.len()).copied() else { break };
            rows.push(row);
            let bottom = at + line_h;
            let end = (line + 1..s.text().lines_len()).map(|l| (l, tools.line_top(l, cx))).take_while(|(_, y)| *y < bottom).find(|(l, _)| syntax.ends(row, *l));
            push = end.map_or(push, |(_, y)| y - bottom);
        }
        if rows.is_empty() {
            return None;
        }
        let (gutter, shown) = (code::text_left(s)?, rows.len());
        // The first over the others: what is pushed out goes behind the one before it.
        let lines = rows.into_iter().enumerate().rev().map(|(i, row)| {
            let (text, line) = syntax.line(row);
            let text = text.trim_end_matches(['\r', '\n']).to_string();
            let runs: Vec<_> = line.runs.into_iter().filter(|(r, _)| r.end <= text.len()).collect();
            div()
                .id(("sticky", row))
                .absolute()
                .top(line_h * i as f32 + if i + 1 == shown { push } else { px(0.0) })
                .left_0()
                .w_full()
                .h(line_h)
                .flex()
                .overflow_hidden()
                .whitespace_nowrap()
                .cursor_pointer()
                .bg(look::code_bg())
                .child(div().flex_none().w(gutter).pr(look::cpx(26.0)).text_right().text_color(look::ln()).child((row + 1).to_string()))
                .child(StyledText::new(text).with_highlights(runs))
                .act(cx, move |this: &mut Self, _, window, cx| {
                    this.go_to(Place { line: row as u32 + 1, column: 1 }, window, cx);
                    this.focus(window, cx);
                })
        });
        let height = line_h * shown as f32 + push;
        Some(div().absolute().top_0().left_0().right(look::cpx(14.0) + px(tools.mini_w())).h(height).overflow_hidden().children(lines))
    }

    /// The problem under the mouse.
    pub(super) fn popover(&self, cx: &App) -> Option<Div> {
        let s = self.state.read(cx);
        let told = self.told.filter(|at| *at == s.cursor()).and_then(|at| self.problems.iter().find(|p| p.0.start == at));
        let (range, message): (_, SharedString) = match (told, s.diagnostic_popover()) {
            (Some((range, _, key)), _) => (range.clone(), t(key).into()),
            (_, Some(e)) if !self.typed => (e.range.clone(), e.message.clone()),
            _ => return None,
        };
        let at = s.range_to_bounds(&range)?;
        let origin = s.input_bounds().origin;
        Some(
            div()
                .absolute()
                .left(at.left() - origin.x)
                .top(at.bottom() - origin.y + px(2.0))
                .max_w(u(420.0))
                .px(u(8.0))
                .py(u(4.0))
                .rounded(u(5.0))
                .border_1()
                .border_color(hair())
                .bg(c("panel"))
                .shadow_md()
                .font_family(shape::family_of("system"))
                .text_size(u(12.0))
                .child(message),
        )
    }

    pub(super) fn code(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let (font, size, scale) = (look::code_font(), look::code_size(), look::zoom());
        let line_h = code::line_height(size / scale) * scale;
        let focused = window.is_window_active() && self.state.read(cx).presentation().focus_handle().is_focused(window);
        self.state.update(cx, |s, _| s.set_editor_style(editor_style(focused)));
        let (key, cells) = self.cells();
        let share = self.share.take();
        self.tools.update(cx, |t, cx| {
            if let Some(share) = share {
                t.go_down(share);
            }
            t.prepare(code::Frame { font: font.clone(), size, line_h, scale, top: 4.0 * scale, cells, key }, window, cx);
        });
        // VS Code's ruler, 120 characters in.
        let ruler = code::text_left(self.state.read(cx)).map(|x| x + s120(&font, size, window));
        div()
            .id("fe-code")
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family(font)
            .text_size(px(size))
            .line_height(px(line_h))
            .text_color(look::code_fg())
            .children(ruler.map(|x| div().absolute().top_0().bottom_0().left(x).w(px(1.0)).bg(look::code_fg().opacity(0.1))))
            .child(self.tools.read(cx).under(cx))
            .child(EditorView::new(&self.state))
            .child(self.tools.clone())
            .children(self.sticky(cx))
            .children(self.suggest_box(window, cx))
            .children(self.palette.as_ref().map(|(p, _)| deferred(p.clone())))
            .children(self.popover(cx).map(deferred))
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                if std::mem::take(&mut this.typed) {
                    cx.notify();
                }
            }))
            .into_any_element()
    }

    /// The minimap's lines in their colours, and what changes with those.
    fn cells(&self) -> (u64, code::Cells) {
        let fg = look::code_fg();
        let key = {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut h = DefaultHasher::new();
            (self.lang.map(|l| l.id), fg.h.to_bits(), fg.l.to_bits(), c("a12").h.to_bits(), c("a1").h.to_bits(), c("a14").h.to_bits()).hash(&mut h);
            h.finish()
        };
        let syntax = self.syntax.clone();
        let cells: code::Cells = Rc::new(move |row| {
            let Ok(syntax) = syntax.try_borrow() else { return Default::default() };
            let (mut text, line) = syntax.line(row);
            text.truncate(text.trim_end_matches(['\r', '\n']).len());
            // Brackets are plain there.
            let plain = |r: &Range<usize>| line.brackets.binary_search_by_key(&r.start, |b| b.at).is_ok();
            let colors = line.runs.iter().filter(|(r, _)| !plain(r)).filter_map(|(r, st)| Some((r.clone(), st.color?))).collect();
            (text, colors)
        });
        (key, cells)
    }
}
