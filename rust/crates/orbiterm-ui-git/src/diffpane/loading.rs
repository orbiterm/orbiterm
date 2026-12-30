//! Reading a diff or a file and making its rows.
use super::tops::{Room, heights};
use super::*;

pub(super) fn make(abs: String, text: Arc<str>, toggles: DiffToggles, lang: Option<&'static highlight::Lang>) -> Ready {
    let model = diff::view(&abs, &text, toggles);
    let color = |side: &[Text]| lang.map_or(vec![], |l| highlight::lex(&side.iter().skip(1).map(|l| l.as_ref()).collect::<Vec<_>>().join("\n"), l));
    let (runs_a, runs_b) = (color(&model.side_a), color(&model.side_b));
    let mut flat = Vec::with_capacity(model.rows.len());
    for (i, row) in model.rows.iter().enumerate() {
        if model.mode == ViewMode::Inline && matches!(row, Row::Mod { .. }) {
            flat.extend([(i as u32, 1), (i as u32, 2)]);
        } else {
            flat.push((i as u32, 0));
        }
    }
    let mut marks: Vec<Block> = vec![];
    for side in ['a', 'b'] {
        let on = |(i, part): &(u32, u8)| match &model.rows[*i as usize] {
            Row::Mod { .. } => *part == 0 || (*part == 1) == (side == 'a'),
            Row::Del { .. } => side == 'a',
            Row::Ins { .. } => side == 'b',
            _ => false,
        };
        let mut open = false;
        for (ix, f) in flat.iter().enumerate() {
            let now = on(f);
            match marks.last_mut().filter(|_| open && now) {
                Some(m) => m.to = ix + 1,
                None if now => marks.push(Block { side, from: ix, to: ix + 1 }),
                None => {}
            }
            open = now;
        }
    }
    Ready { model: Box::new(model), text, runs_a, runs_b, flat, marks: marks.into() }
}

impl DiffPane {
    /// Reads the diff again (a change in the work tree), keeping the toggles and the place.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let toggles = self.toggles();
        self.load(toggles, cx);
    }

    pub fn set_toggles(&mut self, toggles: DiffToggles, cx: &mut Context<Self>) {
        toggles.save();
        let State::Ready(r) = &self.state else { return self.load(toggles, cx) };
        // The rows again from the text we have: no second git call.
        let (abs, text) = (r.model.abs.clone(), r.text.clone());
        let lang = highlight::language_of(&self.spec.path);
        self.read(move || State::Ready(Arc::new(make(abs, text, toggles, lang))), cx);
    }

    pub(super) fn load(&mut self, toggles: DiffToggles, cx: &mut Context<Self>) {
        let spec = self.spec.clone();
        let lang = highlight::language_of(&spec.path);
        self.read(
            move || match diff::diff(&spec.root, &spec.path, spec.staged, &spec.commit) {
                Err(note) => State::Note { abs: String::new(), note },
                Ok(d) => match d.diff {
                    Some(text) if !text.is_empty() => State::Ready(Arc::new(make(d.abs, text.into(), toggles, lang))),
                    _ => State::Note { abs: d.abs, note: d.note.unwrap_or_else(|| t("git.ed.noChanges")) },
                },
            },
            cx,
        );
    }

    pub(super) fn read(&mut self, job: impl FnOnce() -> State + Send + 'static, cx: &mut Context<Self>) {
        self.seq += 1;
        let (seq, room, texts) = (self.seq, self.room(), cx.text_system().clone());
        cx.spawn(async move |this, cx| {
            let job = async move {
                let state = job();
                let high = match (&state, room) {
                    (State::Ready(r), Some(room)) => Some((heights(r, &room, &texts), room)),
                    _ => None,
                };
                (state, high)
            };
            let (state, high) = cx.background_executor().spawn(job).await;
            let _ = this.update(cx, |this, cx| {
                if seq == this.seq {
                    this.finish(state, high, cx);
                }
            });
        })
        .detach();
    }

    /// `high`: the rows' heights in a room, if it had one.
    fn finish(&mut self, state: State, high: Option<(Vec<f32>, Room)>, cx: &mut Context<Self>) {
        let was = matches!(self.state, State::Ready(_)).then(|| self.scroll().0);
        let same = match (&self.state, &state) {
            (State::Ready(a), State::Ready(b)) => a.text == b.text,
            _ => false,
        };
        let count = if let State::Ready(r) = &state { r.flat.len() } else { 0 };
        self.state = state;
        self.list.reset_with_uniform_height(count, px(self.line_h));
        self.fitted = (0.0, 0.0);
        match high {
            Some((high, room)) if self.room().as_ref() == Some(&room) => self.stand(&high, &room, cx),
            _ => self.fit(cx),
        }
        match was {
            Some(top) => self.list.scroll_by(px(top)),
            None if count > 0 => self.first = Some(0),
            None => {}
        }
        if !same {
            (self.sel, self.cursor, self.blame) = (None, None, None);
            self.blame_seq += 1;
        }
        cx.emit(Changed);
        cx.notify();
    }

    /// Goes to the previous (-1) or the next (1) change.
    pub fn reveal(&mut self, step: i64, window: &Window, cx: &mut Context<Self>) {
        let State::Ready(r) = &self.state else { return };
        if let Some(k) = diff::reveal(&r.model.starts, self.at, step, false) {
            self.put(k, f32::from(window.viewport_size().height) - 90.0);
            cx.notify();
        }
    }

    /// Block `k` a third down the screen, which is `guess` high as long as it wasn't drawn.
    pub(super) fn put(&mut self, k: usize, guess: f32) {
        let State::Ready(r) = &self.state else { return };
        let Some(row) = r.model.starts.get(k).map(|r| *r as u32) else { return };
        self.at = Some(k);
        let ix = r.flat.iter().position(|(i, _)| *i == row).unwrap_or(0);
        self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.0) });
        let seen = f32::from(self.list.viewport_bounds().size.height);
        let height = if seen > 0.0 { seen } else { guess };
        self.list.scroll_by(px(-height / 3.0));
    }

    pub(super) fn release(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        if self.drag.take().is_some() {
            cx.notify();
        }
    }
}
