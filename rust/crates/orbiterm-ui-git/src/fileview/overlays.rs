//! What is drawn over the code: the banner, sticky lines, hover popover, the code itself, the minimap and the place bar.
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

    /// The first lines of the blocks the top of the screen is in, kept over it (VS Code's sticky scroll).
    pub(super) fn sticky(&self, cx: &mut Context<Self>) -> Option<Div> {
        let s = self.state.read(cx);
        let line_h = s.line_height()?;
        let top = -s.scroll_y_f64();
        if top < 1.0 {
            return None;
        }
        let first = s.visible_row_range()?.start;
        let syntax = self.syntax.borrow();
        // A line kept hides one more: the blocks of the line under them count.
        let mut rows = syntax.above(first);
        for _ in 0..4 {
            let next = syntax.above((first + rows.len()).min(s.text().lines_len().saturating_sub(1)));
            let next: Vec<usize> = next.into_iter().filter(|r| *r < first + rows.len()).collect();
            if next.len() <= rows.len() {
                break;
            }
            rows = next;
        }
        rows.truncate(5);
        if rows.is_empty() {
            return None;
        }
        let gutter = text_left(s)?;
        let digits = s.text().lines_len().to_string().len();
        let lines = rows.into_iter().map(|row| {
            let (text, line) = syntax.line(row);
            let text = text.trim_end_matches(['\r', '\n']).to_string();
            let runs: Vec<_> = line.runs.into_iter().filter(|(r, _)| r.end <= text.len()).collect();
            div()
                .id(("sticky", row))
                .flex()
                .h(line_h)
                .overflow_hidden()
                .whitespace_nowrap()
                .cursor_pointer()
                .hover(|s| s.bg(look::hover()))
                .child(div().flex_none().w(gutter).text_color(look::ln()).child(format!("{:>digits$}", row + 1)))
                .child(StyledText::new(text).with_highlights(runs))
                .act(cx, move |this: &mut Self, _, window, cx| {
                    this.go_to(Place { line: row as u32 + 1, column: 1 }, window, cx);
                    this.focus(window, cx);
                })
        });
        Some(div().absolute().top_0().left_0().right(px(14.0 + self.mini_w)).flex().flex_col().bg(look::code_bg()).border_b_1().border_color(hair()).children(lines))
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
        let (font, size, line_h) = (look::code_font(), look::code_size(), line_height());
        let focused = self.state.read(cx).presentation().focus_handle().is_focused(window);
        self.state.update(cx, |s, _| s.set_editor_style(editor_style(focused)));
        self.place(line_h as f64, cx);
        let mini = self.minimap(&font, size, window, cx);
        // VS Code's ruler, 120 characters in.
        let ruler = text_left(self.state.read(cx)).map(|x| x + s120(&font, size, window));
        let goto = self.goto.as_ref().map(|(input, _)| {
            self.bar(u(320.0)).left(relative(0.5)).ml(u(-160.0)).child(
                div().flex().flex_1().items_center().h(u(26.0)).px(u(7.0)).rounded(u(4.0)).border_1().border_color(c("accent")).bg(look::input_bg()).child(Input::new(input)),
            )
        });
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
            .child(EditorView::new(&self.state))
            .children(mini)
            .children(self.sticky(cx))
            .children(self.suggest_box(cx))
            .children(self.palette.as_ref().map(|(p, _)| deferred(p.clone())))
            .children(self.popover(cx).map(deferred))
            .on_mouse_move(cx.listener(|this, _, _, cx| {
                if std::mem::take(&mut this.typed) {
                    cx.notify();
                }
            }))
            .children(self.find_bar(cx).map(deferred))
            .children(goto.map(deferred))
            .into_any_element()
    }

    /// The minimap at the right of the text (Monaco's default: the characters 1 by 2 points, the slider shown under the mouse).
    pub(super) fn minimap(&mut self, font: &SharedString, size: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let id = window.text_system().resolve_font(&gpui::font(font.clone()));
        let char_w = f32::from(window.text_system().layout_width(id, px(size), '0'));
        let w = code::mini_width(self.state.read(cx), self.mini_w, char_w);
        if (w - self.mini_w).abs() > 0.5 {
            self.mini_w = w;
            self.state.update(cx, |s, _| s.set_editor_paddings(Edges { top: px(4.0), right: px(w), ..Default::default() }));
            cx.notify();
        }
        let (fg, tab) = (look::code_fg(), self.indent.tab_size as usize);
        let key = {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut h = DefaultHasher::new();
            (self.rev, self.lang.map(|l| l.id), fg.h.to_bits(), fg.l.to_bits(), c("a12").h.to_bits(), c("a1").h.to_bits(), c("a14").h.to_bits()).hash(&mut h);
            h.finish()
        };
        let view = code::mini_view(self.state.read(cx), key).filter(|_| w > 0.0)?;
        let syntax = self.syntax.clone();
        let draw: code::Cells = Rc::new(move |row| {
            let Ok(syntax) = syntax.try_borrow() else { return vec![] };
            let (text, line) = syntax.line(row);
            let colors: Vec<_> = line.runs.iter().filter_map(|(r, st)| st.color.map(|c| (r.clone(), c))).collect();
            code::cells(&text, &colors, fg, tab)
        });
        Some(div().absolute().top_0().bottom_0().right(px(14.0)).w(px(w)).child(code::minimap(&self.mini, view, draw, code::mini_jump(self.state.clone()))).into_any_element())
    }

    /// The place asked for, once the text has been laid out.
    pub(super) fn place(&mut self, line_h: f64, cx: &mut Context<Self>) {
        let view = f64::from(f32::from(self.state.read(cx).input_bounds().size.height));
        if view <= 0.0 {
            if self.centre.is_some() || self.share.is_some() {
                cx.notify();
            }
            return;
        }
        let share = self.share.take();
        if let Some(line) = self.centre.take() {
            self.state.update(cx, |s, cx| {
                let row = s.display_map().buffer_line_to_display_row(line as usize) as f64;
                s.set_scroll_y_f64(-(row * line_h - (view - line_h) / 2.0).max(0.0), cx);
            });
        } else if let Some(share) = share {
            self.state.update(cx, |s, cx| s.set_scroll_y_f64(-share * s.content_height_f64(), cx));
        }
    }
}
