//! What is selected, found again in each frame: its texts move, are replaced, and scroll out of their lists.
use super::*;

/// Where a text stands among those of the frame. A row of a list that isn't drawn now is in front of or behind those that are.
type Place = (i64, usize, u32);

/// By how many texts or rows an end is looked for, when others came or went in front of it: a row the mouse is over shows
/// buttons instead of its time.
const FEW: i64 = 8;

/// The texts of a frame by what they are.
struct Here<'a> {
    texts: &'a [NotedText],
    at: HashMap<TextKey, usize>,
    /// The first and the last text of each list.
    lists: HashMap<u64, (usize, usize)>,
}

impl<'a> Here<'a> {
    fn new(texts: &'a [NotedText]) -> Self {
        let (mut at, mut lists) = (HashMap::with_capacity(texts.len()), HashMap::new());
        for (ix, text) in texts.iter().enumerate() {
            at.insert(text.key, ix);
            if text.key.list != 0 {
                lists.entry(text.key.list).or_insert((ix, ix)).1 = ix;
            }
        }
        Self { texts, at, lists }
    }

    fn text(&self, key: TextKey) -> Option<&NotedText> {
        self.at.get(&key).map(|ix| &self.texts[*ix])
    }

    fn place(&self, key: TextKey) -> Option<Place> {
        if let Some(ix) = self.at.get(&key) {
            return Some((*ix as i64 * 2, 0, 0));
        }
        let (first, last) = *self.lists.get(&key.list)?;
        if key.row < self.texts[first].key.row {
            Some((first as i64 * 2 - 1, key.row, key.nth))
        } else {
            (key.row > self.texts[last].key.row).then_some((last as i64 * 2 + 1, key.row, key.nth))
        }
    }

    /// The text still stands there, or can't be seen now.
    fn has(&self, key: TextKey, text: &SharedString) -> bool {
        self.text(key).map_or_else(|| self.place(key).is_some(), |t| t.text == *text || same_but(text, &t.text).is_some())
    }

    /// Finds the place again in this frame.
    fn find(&self, spot: &mut Spot) -> bool {
        if !self.has(spot.key, &spot.text) {
            let mut near = (1..=FEW).flat_map(|n| [(0, -n), (0, n), (-n, 0), (n, 0)]).filter_map(|(rows, texts)| step(spot.key, rows, texts));
            let Some(key) = near.find(|k| self.text(*k).is_some_and(|t| t.text == spot.text)) else { return false };
            spot.key = key;
        }
        self.keep(spot);
        true
    }

    /// The same place in a text of which a part has changed.
    fn keep(&self, spot: &mut Spot) {
        let Some(now) = self.text(spot.key).filter(|t| t.text != spot.text) else { return };
        let Some((front, end)) = same_but(&spot.text, &now.text) else { return };
        if spot.at > front {
            let from_end = spot.text.len().saturating_sub(spot.at).min(end);
            spot.at = (now.text.len() - from_end).min(now.shown_len());
        }
        spot.text = now.text.clone();
    }
}

/// How many rows, or texts of its view, something has moved by.
#[derive(Clone, Copy)]
struct Shift {
    view: EntityId,
    list: u64,
    by: i64,
}

impl Shift {
    fn of(&self, key: TextKey) -> Option<TextKey> {
        if key.view != self.view || key.list != self.list {
            Some(key)
        } else if key.list != 0 {
            step(key, self.by, 0)
        } else {
            step(key, 0, self.by)
        }
    }
}

fn step(key: TextKey, rows: i64, texts: i64) -> Option<TextKey> {
    let row = usize::try_from(key.row as i64 + rows).ok()?;
    let nth = u32::try_from(i64::from(key.nth) + texts).ok()?;
    Some(TextKey { row, nth, ..key })
}

/// A text of which only a small part is another now, a clock or "3s ago": how much of its front and of its end is the same.
fn same_but(was: &str, now: &str) -> Option<(usize, usize)> {
    let front: usize = was.chars().zip(now.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
    let (a, b) = (was[front..].chars().rev(), now[front..].chars().rev());
    let end: usize = a.zip(b).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
    ((front + end) * 2 >= was.len().max(now.len())).then_some((front, end))
}

/// Between two texts of a copy, as today: nothing or a space inside a line of text, a new line between two elements.
fn between(a: &NotedText, b: &NotedText) -> &'static str {
    let row = f32::from(a.seen.center().y - b.seen.center().y).abs() < f32::from(b.seen.size.height) * 0.25;
    let gap = f32::from(b.seen.left() - a.seen.right());
    if a.text.ends_with(' ') || row && gap.abs() < 1.0 {
        ""
    } else if row && (a.text.ends_with('·') || b.text.starts_with('·')) {
        " "
    } else {
        "\n"
    }
}

/// A dot between two parts of a line, cut off because its row begins with it.
fn is_hidden_dot(text: &NotedText) -> bool {
    text.text == "·" && text.seen.size.width <= px(0.0)
}

impl Selecting {
    /// In a frame that is being drawn: the selection stays with its texts.
    pub(super) fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let still = {
            let here = Here::new(window.noted_texts().all());
            while let Some(shift) = self.pieces.iter().find(|p| !here.has(p.key, &p.text)).and_then(|gone| self.moved(gone, &here)) {
                self.shift(shift);
            }
            // The texts in the middle may change, the ends hold it.
            self.ends.iter_mut().flat_map(|((a, b), (c, d))| [a, b, c, d]).all(|s| here.find(s))
        };
        if still {
            if self.press.as_ref().is_some_and(|p| p.moved) {
                self.reach(window);
            }
        } else {
            self.ends = None;
            self.press = None;
            self.scrolling = None;
        }
        self.pick(window, cx);
    }

    /// Where the texts around `gone` have gone together.
    fn moved(&self, gone: &Piece, here: &Here) -> Option<Shift> {
        let (key, list) = (gone.key, gone.key.list != 0);
        let same = |t: &&NotedText| t.key.view == key.view && t.key.list == key.list && t.text == gone.text && (!list || t.key.nth == key.nth);
        let mut by: Vec<i64> = here
            .texts
            .iter()
            .filter(same)
            .map(|t| if list { t.key.row as i64 - key.row as i64 } else { i64::from(t.key.nth) - i64::from(key.nth) })
            .collect();
        by.sort_by_key(|by| by.abs());
        let together: Vec<&Piece> = self.pieces.iter().filter(|p| p.key.view == key.view && p.key.list == key.list).collect();
        let mut shifts = by.into_iter().filter(|by| *by != 0).map(|by| Shift { view: key.view, list: key.list, by });
        shifts.find(|s| together.iter().all(|p| s.of(p.key).is_some_and(|k| here.has(k, &p.text))))
    }

    fn shift(&mut self, shift: Shift) {
        let keys = self.pieces.iter_mut().map(|p| &mut p.key);
        let ends = self.ends.iter_mut().flat_map(|((a, b), (c, d))| [a, b, c, d]).map(|s| &mut s.key);
        for key in keys.chain(ends) {
            *key = shift.of(*key).unwrap_or(*key);
        }
    }

    /// Finds the texts between the two ends and shows them as selected.
    pub(super) fn pick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let before = std::mem::take(&mut self.pieces);
        let here = Here::new(window.noted_texts().all());
        let ends = self.ends.iter().flat_map(|((a, b), (c, d))| [a, b, c, d]);
        let mut ends: Vec<(Place, usize)> = ends.filter_map(|s| Some((here.place(s.key)?, s.at))).collect();
        ends.sort();
        if let ([from, .., to], true) = (&ends[..], ends.len() == 4) {
            let part = |place: Place, len: usize| {
                let start = if place == from.0 { from.1.min(len) } else { 0 };
                start..if place == to.0 { to.1.min(len) } else { len }
            };
            let within = |place: &Place| from.0 <= *place && *place <= to.0;
            let mut pieces: Vec<(Place, Piece)> = Vec::new();
            let mut last = None;
            for (ix, text) in here.texts.iter().enumerate().filter(|(_, t)| !is_hidden_dot(t)) {
                let before = last.replace(text).map_or("\n", |last| between(last, text));
                let place = (ix as i64 * 2, 0, 0);
                let len = if within(&place) { text.shown_len() } else { 0 };
                let shown = part(place, len);
                if shown.is_empty() {
                    continue;
                }
                let whole = text.whole_index(shown.start)..text.whole_index(shown.end);
                pieces.push((place, Piece { key: text.key, text: text.text.clone(), shown, whole, len, before }));
            }
            // Rows that were scrolled out of their list since.
            for piece in before.iter().filter(|p| !here.at.contains_key(&p.key)) {
                let Some(place) = here.place(piece.key).filter(within) else { continue };
                let shown = part(place, piece.len);
                if shown == piece.shown {
                    pieces.push((place, piece.clone()));
                } else if !shown.is_empty() && piece.text.len() == piece.len {
                    pieces.push((place, Piece { whole: shown.clone(), shown, ..piece.clone() }));
                }
            }
            pieces.sort_by_key(|(place, _)| *place);
            self.pieces = pieces.into_iter().map(|(_, piece)| piece).collect();
        }
        self.redraw(&before, window, cx);
    }

    /// Has the views drawn anew whose texts are selected otherwise than before.
    fn redraw(&self, before: &[Piece], window: &mut Window, cx: &mut Context<Self>) {
        let was: HashMap<TextKey, &Range<usize>> = before.iter().map(|p| (p.key, &p.shown)).collect();
        let is: HashMap<TextKey, &Range<usize>> = self.pieces.iter().map(|p| (p.key, &p.shown)).collect();
        let changed = was.iter().filter(|(k, r)| is.get(k) != Some(r)).chain(is.iter().filter(|(k, r)| was.get(k) != Some(r)));
        let views: std::collections::HashSet<EntityId> = changed.map(|(k, _)| k.view).collect();
        if !views.is_empty() {
            self.paint(window);
            Self::draw(views, cx);
        }
    }

    /// The same selection in other colours.
    pub(super) fn show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.paint(window);
        Self::draw(self.pieces.iter().map(|p| p.key.view).collect(), cx);
    }

    fn paint(&self, window: &mut Window) {
        let (color, text) = look::colors(window);
        let parts = self.pieces.iter().map(|p| (p.key, p.shown.clone())).collect();
        window.show_text_selection((!self.pieces.is_empty()).then(|| Rc::new(TextSelection { parts, color, text })));
    }

    /// Not at once: a frame may be on its way.
    fn draw(views: std::collections::HashSet<EntityId>, cx: &mut Context<Self>) {
        cx.defer(move |cx| {
            for view in views {
                cx.notify(view);
            }
        });
    }
}
