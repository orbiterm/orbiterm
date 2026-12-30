//! How high the rows are. The list knows it of those it has drawn; the strips, the scroll bar and the jumps ask for all.
use super::line_text::drawn;
use super::*;

/// From this many rows on their heights are worked out aside. A smaller diff stands right in its next picture.
const MANY: usize = 2000;

/// What a row's height depends on, beside its text.
#[derive(Clone, PartialEq)]
pub(super) struct Room {
    width: f32,
    size: f32,
    line_h: f32,
    ch: f32,
    /// One of the page's pixels.
    dot: f32,
    css: bool,
}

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

    /// None: nothing was drawn yet.
    pub(super) fn room(&self) -> Option<Room> {
        let width = f32::from(self.list.viewport_bounds().size.width);
        (width > 0.0).then(|| Room { width, size: self.size, line_h: self.line_h, ch: self.ch, dot: f32::from(cpx(1.0)), css: highlight::is_css(&self.spec.path) })
    }

    /// Whether the rows' heights still have to come, so that nothing should be seen yet.
    pub(super) fn unknown(&self) -> bool {
        matches!(&self.state, State::Ready(r) if r.flat.len() >= MANY) && self.fitted.0 <= 0.0
    }

    /// Works out the rows' heights for the width they have now.
    pub(super) fn fit(&mut self, cx: &mut Context<Self>) {
        let (State::Ready(r), Some(room)) = (&self.state, self.room()) else { return };
        if self.fitting || self.fitted == (room.width, room.size) {
            return;
        }
        let (r, texts) = (r.clone(), cx.text_system().clone());
        if r.flat.len() < MANY {
            return self.stand(&heights(&r, &room, &texts), &room, cx);
        }
        self.fitting = true;
        cx.spawn(async move |this, cx| {
            let (r, room, high) = cx.background_executor().spawn(async move { (r.clone(), room.clone(), heights(&r, &room, &texts)) }).await;
            let _ = this.update(cx, |this, cx| {
                this.fitting = false;
                if matches!(&this.state, State::Ready(now) if Arc::ptr_eq(now, &r)) {
                    this.stand(&high, &room, cx);
                }
                // The width may be another by now.
                this.fit(cx);
            });
        })
        .detach();
    }

    /// Takes the rows' heights: where each row starts, and tells the list.
    pub(super) fn stand(&mut self, high: &[f32], room: &Room, cx: &mut Context<Self>) {
        self.fitted = (room.width, room.size);
        let mut tops = Vec::with_capacity(high.len() + 1);
        let mut top = 0.0;
        for h in high {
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

    /// Where the row of a side's line starts.
    pub(super) fn top_of(&self, side: char, line: u32) -> f32 {
        let State::Ready(r) = &self.state else { return 0.0 };
        let row = r.flat.iter().position(|(i, _)| r.model.rows[*i as usize].number(side) == Some(line));
        row.and_then(|row| self.tops.get(row)).copied().unwrap_or(0.0)
    }
}

pub(super) fn heights(r: &Ready, room: &Room, texts: &Arc<TextSystem>) -> Vec<f32> {
    let mut wrapper = texts.line_wrapper(gpui::font(look::code_font()), px(room.size));
    let (width, numbers) = match r.model.mode {
        ViewMode::Split => ((room.width - 35.0 * room.dot) / 2.0, 5.0),
        ViewMode::Inline => (room.width, 8.0),
        ViewMode::Single => (room.width, 5.0),
    };
    let more = if r.model.mode == ViewMode::Inline { 6.0 } else { 3.0 };
    let width = width - numbers * room.ch - (more + 16.0 + 14.0) * room.dot;
    let mut lines = |text: &str| {
        let width = width - leading(text).0 as f32 * room.ch;
        // A tab is four columns at most, any other byte one.
        if (text.len() + 3 * text.bytes().filter(|b| *b == b'\t').count()) as f32 * room.ch <= width && !room.css {
            return 1;
        }
        let text = drawn(text, room.css).0;
        1 + wrapper.wrap_line(&[LineFragment::text(&text)], px(width.max(1.0)), IndentAdjustment::NoIndent).count()
    };
    let mut row = |(i, part): &(u32, u8)| {
        let n = match &r.model.rows[*i as usize] {
            Row::Gap { .. } => return 20.0 * room.dot,
            Row::Eq { ta, tb, .. } if r.model.mode == ViewMode::Split => lines(ta).max(lines(tb)),
            Row::Mod { ta, tb, .. } if *part == 0 => lines(ta).max(lines(tb)),
            Row::Mod { ta: text, .. } if *part == 1 => lines(text),
            Row::Mod { tb: text, .. } | Row::Eq { tb: text, .. } | Row::Del { ta: text, .. } | Row::Ins { tb: text, .. } => lines(text),
        };
        n as f32 * room.line_h
    };
    r.flat.iter().map(&mut row).collect()
}
