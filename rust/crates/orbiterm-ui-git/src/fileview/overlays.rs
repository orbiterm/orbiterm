//! What is drawn over the code: the banner, sticky lines, the code itself, and the minimap's colours.
use super::*;
use orbiterm_ui::hand::{self, Looks};

/// Where a box goes that tells of something in the text: over it where the window has the room, else under it.
pub(super) fn beside(what: Bounds<Pixels>, tall: f32) -> Pixels {
    let tall = look::cpx(tall);
    if what.top() - look::cpx(30.0) >= tall { what.top() - tall } else { what.bottom() }
}

/// A line of dashes at the foot of `d`.
fn under(d: Div) -> Div {
    d.relative().child(div().absolute().left_0().right_0().bottom_0().child(hand::dashes()))
}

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
                .border_color(hand::rim(0.32))
                .when(hand::own(), |d| d.px(u(10.0)).text_color(c("accent")).font_weight(FontWeight::BOLD).as_key())
                .cursor_pointer()
                .hover(|s| if hand::own() { s.as_key_over() } else { s.border_color(c("accent")) })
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
            .map(|d| if hand::own() { under(d).text_color(c("warn")).bg(ca("warn", 0.12)) } else { d.border_b_1().border_color(ca("amber", 0.35)).bg(ca("amber", 0.09)) })
            .text_size(u(12.0))
            .line_height(look::line_of(12.0))
            .when(hand::own(), |d| d.child(div().font_weight(FontWeight::BOLD).child("!")))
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
            let (text, runs) = syntax.colored(row);
            let text = text.trim_end_matches(['\r', '\n']).to_string();
            let runs: Vec<_> = runs.into_iter().filter(|(r, _)| r.end <= text.len()).collect();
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
        Some(div().absolute().top_0().left_0().right(look::cpx(14.0) + px(tools.mini_w())).h(height).overflow_hidden().children(lines).map(|d| if hand::own() { under(d) } else { d }))
    }

    /// The corner of what the code is in: the text begins under the room of the find bar.
    pub(super) fn corner(&self, cx: &App) -> Point<Pixels> {
        self.state.read(cx).input_bounds().origin - point(px(0.0), px(self.tools.read(cx).above()))
    }

    /// The light behind what a box is open for.
    fn told_of(&self, cx: &App) -> Option<Div> {
        let (at, corner) = (self.state.read(cx).range_to_bounds(self.colored().or(self.lain_on())?)?, self.corner(cx));
        Some(div().absolute().left(at.left().floor() - corner.x).top(at.top() - corner.y).w(at.size.width.round()).h(at.size.height).bg(rgba(0x264f7840)))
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
            .font_features(FontFeatures(Arc::new(vec![("calt".into(), 0), ("liga".into(), 0)])))
            .text_size(px(size))
            .line_height(px(line_h))
            .text_color(look::code_fg())
            .children(ruler.map(|x| div().absolute().top_0().bottom_0().left(x).map(|d| if hand::own() { d.child(hand::upright()) } else { d.w(px(1.0)).bg(look::code_fg().opacity(0.1)) })))
            .child(self.tools.read(cx).under(cx))
            .children(self.told_of(cx))
            .child(EditorView::new(&self.state))
            .child(self.tools.clone())
            .children(self.sticky(cx))
            .children(self.suggest_box(window, cx))
            .children(self.palette.as_ref().map(|(p, _)| deferred(p.clone())))
            .children(self.problem(cx).map(deferred))
            .children(self.popover(cx).map(deferred))
            .children(self.color_box(cx).map(deferred))
            .on_hover(cx.listener(|this, over: &bool, window, cx| {
                if !over {
                    this.unhovered(window, cx);
                    this.leave_color(cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                if std::mem::take(&mut this.typed) {
                    cx.notify();
                }
                if ev.pressed_button.is_none() {
                    this.over_color(ev.position, false, cx);
                }
            }))
            .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, _, cx| this.over_color(ev.position, true, cx)))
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
            let colors = line.runs.iter().filter_map(|(r, st)| Some((r.clone(), st.color?))).collect();
            (text, colors)
        });
        (key, cells)
    }
}
