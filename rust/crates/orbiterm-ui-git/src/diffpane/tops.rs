//! How high the rows are. The list knows it of those it has drawn; the strips, the scroll bar and the jumps ask for all.
use super::line_text::drawn;
use super::*;

impl DiffPane {
    /// Goes after the list: once that has another width, its rows wrap elsewhere.
    pub(super) fn measured(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let view = cx.weak_entity();
        canvas(
            move |_, _, cx| {
                cx.defer(move |cx| {
                    let _ = view.update(cx, |this, cx| this.fit(cx));
                })
            },
            |_, _, _, _| {},
        )
        .absolute()
    }

    /// Works out where each row starts and tells the list.
    pub(super) fn fit(&mut self, cx: &mut Context<Self>) {
        let State::Ready(r) = &self.state else { return };
        let width = f32::from(self.list.viewport_bounds().size.width);
        if width <= 0.0 || self.fitted == (width, self.size) {
            return;
        }
        self.fitted = (width, self.size);
        let high = self.heights(r, width, cx);
        let mut tops = Vec::with_capacity(high.len() + 1);
        let mut top = 0.0;
        for h in &high {
            tops.push(top);
            top += h;
        }
        tops.push(top);
        self.tops = tops.into();
        // The list takes one height for all the rows it knows none of: those of the usual one first, then the others.
        let at = self.list.logical_scroll_top();
        self.list.splice(0..high.len(), high.len());
        let _ = self.list.clone().with_uniform_item_height(px(self.line_h));
        let mut others: Vec<(f32, usize)> = high.iter().enumerate().filter(|(_, h)| **h != self.line_h).map(|(ix, h)| (*h, ix)).collect();
        others.sort_by(|a, b| a.0.total_cmp(&b.0));
        for same in others.chunk_by(|a, b| a.0 == b.0) {
            for (_, ix) in same {
                self.list.splice(*ix..*ix + 1, 1);
            }
            let _ = self.list.clone().with_uniform_item_height(px(same[0].0));
        }
        self.list.scroll_to(at);
        if let Some(first) = self.first.take() {
            self.put(first, 0.0);
        }
        cx.notify();
    }

    fn heights(&self, r: &Ready, width: f32, cx: &App) -> Vec<f32> {
        let css = highlight::is_css(&self.spec.path);
        let mut wrapper = cx.text_system().line_wrapper(gpui::font(look::code_font()), px(self.size));
        let (width, numbers) = match r.model.mode {
            ViewMode::Split => ((width - f32::from(cpx(35.0))) / 2.0, 5.0),
            ViewMode::Inline => (width, 8.0),
            ViewMode::Single => (width, 5.0),
        };
        let more = if r.model.mode == ViewMode::Inline { 6.0 } else { 3.0 };
        let room = width - numbers * self.ch - f32::from(cpx(more + 16.0 + 14.0));
        let mut lines = |text: &str| {
            let room = room - leading(text).0 as f32 * self.ch;
            // A tab is four columns at most, any other byte one.
            if (text.len() + 3 * text.bytes().filter(|b| *b == b'\t').count()) as f32 * self.ch <= room && !css {
                return 1;
            }
            let text = drawn(text, css).0;
            1 + wrapper.wrap_line(&[LineFragment::text(&text)], px(room.max(1.0)), IndentAdjustment::NoIndent).count()
        };
        let mut row = |(i, part): &(u32, u8)| {
            let n = match &r.model.rows[*i as usize] {
                Row::Gap { .. } => return f32::from(cpx(20.0)),
                Row::Eq { ta, tb, .. } if r.model.mode == ViewMode::Split => lines(ta).max(lines(tb)),
                Row::Mod { ta, tb, .. } if *part == 0 => lines(ta).max(lines(tb)),
                Row::Mod { ta: text, .. } if *part == 1 => lines(text),
                Row::Mod { tb: text, .. } | Row::Eq { tb: text, .. } | Row::Del { ta: text, .. } | Row::Ins { tb: text, .. } => lines(text),
            };
            n as f32 * self.line_h
        };
        r.flat.iter().map(&mut row).collect()
    }

    /// Where the row of a side's line starts.
    pub(super) fn top_of(&self, side: char, line: u32) -> f32 {
        let State::Ready(r) = &self.state else { return 0.0 };
        let row = r.flat.iter().position(|(i, _)| r.model.rows[*i as usize].number(side) == Some(line));
        row.and_then(|row| self.tops.get(row)).copied().unwrap_or(0.0)
    }
}
