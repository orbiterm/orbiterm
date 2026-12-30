//! What moves in the list (chats.css, 200 to 250 ms): a folder opens and shuts, an archived chat or folder shrinks away, a starred chat
//! grows in where it lands.

use super::*;
use crate::ui::ease;

pub(super) enum Moving {
    /// Folders, by their keys.
    Open(String),
    Shut(String),
    /// Chats and folders on their way out.
    Leave(HashSet<String>),
    /// A chat just starred or not any more, for its new place.
    Arrive(String, bool),
}

const FOLD: Duration = Duration::from_millis(200);
const SHRINK: Duration = Duration::from_millis(250);

/// How long a live card takes to come in.
const ARRIVE: f32 = 0.38;

/// `sl-card-in`, at `k`: a card drops into its place from a little above, and a hair past it.
pub(super) fn card_in(card: Stateful<Div>, k: f32) -> AnyElement {
    if k >= 1.0 {
        return card.into_any_element();
    }
    let on = ease::bezier(0.34, 1.3, 0.64, 1.0, k);
    ui::motion::looping(Duration::from_secs(1), move |_| card.top(em(-0.6 * (1.0 - on))).opacity(on.min(1.0)).into_any_element()).into_any_element()
}

/// `--sl-ease`.
fn glide(k: f32) -> f32 {
    ease::bezier(0.22, 1.0, 0.36, 1.0, k)
}

impl ChatsView {
    /// Shows `moving`, then runs `then`: at once when something else begins to move meanwhile.
    fn play(&mut self, moving: Moving, long: Duration, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        self.moved(cx);
        if cx.reduce_motion() {
            return then(self, cx);
        }
        self.turn += 1;
        let turn = self.turn;
        self.moving = Some(moving);
        self.after = Some(Box::new(then));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(long).await;
            let _ = this.update(cx, |this: &mut Self, cx| {
                if this.turn == turn {
                    this.moved(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// What moves is there.
    fn moved(&mut self, cx: &mut Context<Self>) {
        self.moving = None;
        if let Some(then) = self.after.take() {
            then(self, cx);
        }
    }

    /// The chats and folders shrink away, then `then` takes them off the list.
    pub(super) fn leave(&mut self, keys: impl IntoIterator<Item = String>, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) {
        self.play(Moving::Leave(keys.into_iter().collect()), SHRINK, cx, then);
    }

    pub(super) fn arrive(&mut self, id: &str, star: bool, cx: &mut Context<Self>) {
        self.reveal.replace((star && self.page.query.is_empty()).then(|| (id.to_owned(), Instant::now())));
        self.play(Moving::Arrive(id.to_owned(), star), Duration::from_millis(300), cx, |_, _| {});
    }

    /// How far a live card is on its way in: 1 once it is there.
    pub(super) fn arrived(&self, id: &str) -> f32 {
        self.came.get(id).map_or(1.0, |at| (at.elapsed().as_secs_f32() / ARRIVE).min(1.0))
    }

    /// Its session was told to end: the card fades and takes no clicks until it is gone.
    pub fn end_card(&mut self, id: &str, cx: &mut Context<Self>) {
        self.ending.insert(id.to_owned());
        cx.notify();
    }

    /// Notes the cards that are new, and forgets the ones that are gone.
    pub(super) fn note_cards(&mut self, cards: &[SessionView], cx: &App) {
        let now = Instant::now();
        let calm = cx.reduce_motion();
        self.came.retain(|id, _| cards.iter().any(|s| s.id == *id));
        self.ending.retain(|id| cards.iter().any(|s| s.id == *id));
        for s in cards {
            self.came.entry(s.id.clone()).or_insert_with(|| if calm { now.checked_sub(Duration::from_secs(1)).unwrap_or(now) } else { now });
        }
    }

    /// Opens or shuts a folder.
    pub(super) fn turn_folder(&mut self, key: &str, cwd: &str, cx: &mut Context<Self>) {
        let (key, cwd) = (key.to_owned(), cwd.to_owned());
        if !self.page.query.is_empty() {
            return self.edit(cx, |m| m.toggle_fold(&cwd));
        }
        let closing = matches!(&self.moving, Some(Moving::Shut(k)) if *k == key);
        if self.list.folders.iter().any(|f| f.key == key && !f.shut) && !closing {
            return self.play(Moving::Shut(key), FOLD, cx, move |this, cx| this.edit(cx, |m| m.toggle_fold(&cwd)));
        }
        if closing {
            // Opened again on its way: it never was shut.
            self.after = None;
        } else {
            self.edit(cx, |m| m.toggle_fold(&cwd));
        }
        self.play(Moving::Open(key), FOLD, cx, |_, _| {});
    }

    /// A folder's rows while it opens or shuts.
    pub(super) fn folding(&self, key: &str, rows: Div) -> AnyElement {
        let id = ("folding", self.turn);
        match &self.moving {
            Some(Moving::Open(k)) if k == key => rows
                .overflow_hidden()
                .with_animation(id, Animation::new(FOLD).with_easing(glide), |d, k| if k < 1.0 { d.max_h(em(60.0 * k)).opacity(k) } else { d })
                .into_any_element(),
            Some(Moving::Shut(k)) if k == key => rows
                .overflow_hidden()
                .with_animation(id, Animation::new(FOLD).with_easing(glide), |d, k| d.max_h(em(4.0 * (1.0 - k))).opacity(1.0 - k))
                .into_any_element(),
            _ => rows.into_any_element(),
        }
    }

    /// A folder's arrow, on its way round while the folder opens or shuts.
    pub(super) fn chevron(&self, key: &str, shut: bool) -> AnyElement {
        let arrow = |turn: f32| saved::sign(icons::CHEVRON_RIGHT, 1.1, c("txt3")).with_transformation(Transformation::rotate(percentage(0.25 * turn)));
        let id = ("chevron", self.turn);
        let (from, to) = match &self.moving {
            Some(Moving::Open(k)) if k == key => (0.0, 1.0),
            Some(Moving::Shut(k)) if k == key => (1.0, 0.0),
            _ => return arrow(if shut { 0.0 } else { 1.0 }).into_any_element(),
        };
        div()
            .flex_none()
            .with_animation(id, Animation::new(FOLD).with_easing(glide), move |d, k| d.child(arrow(from + (to - from) * k)))
            .into_any_element()
    }

    /// A row or a whole folder `high` em, shrinking away when it is among those that leave.
    pub(super) fn leaving(&self, key: &str, high: f32, part: Div) -> AnyElement {
        match &self.moving {
            // It takes no clicks any more: a second one on the button would bring it back.
            Some(Moving::Leave(all)) if all.contains(key) => part
                .relative()
                .overflow_hidden()
                .child(div().absolute().inset_0().cursor_default().block_mouse_except_scroll())
                .with_animation(("leaving", self.turn), Animation::new(SHRINK).with_easing(ease::ease_in_out), move |d, k| d.max_h(em(high * (1.0 - k))).opacity(1.0 - k))
                .into_any_element(),
            _ => part.into_any_element(),
        }
    }

    /// A chat's row in the place a star has just given it: it grows in from the left, with a light that goes out.
    pub(super) fn arriving(&self, r: &RowItem, row: Stateful<Div>) -> AnyElement {
        let sought = r.row.fav && self.reveal.borrow().as_ref().is_some_and(|(id, _)| *id == r.row.id);
        let row = row.when(sought, |d| d.child(self.into_sight()));
        if !matches!(&self.moving, Some(Moving::Arrive(id, star)) if *id == r.row.id && *star == r.row.fav) {
            return row.into_any_element();
        }
        div()
            .overflow_hidden()
            .rounded(em(0.35))
            .child(row)
            .with_animation(("arriving", self.turn), Animation::new(Duration::from_millis(300)), |d, k| {
                let (grown, lit) = (glide((k * 1.2).min(1.0)), glide(k));
                d.max_h(em(4.0 * grown)).opacity(grown).relative().left(em(-0.5 * (1.0 - lit))).bg(ca("accent", 0.28 * (1.0 - lit)))
            })
            .into_any_element()
    }

    /// Once for a new favourite: the list glides as far as it takes to see its whole row.
    fn into_sight(&self) -> impl IntoElement + use<> {
        let (reveal, scroll) = (self.reveal.clone(), self.scroll.clone());
        let look = move |own: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            if !reveal.take().is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(1)) {
                return;
            }
            let (view, mut to) = (scroll.bounds(), scroll.offset());
            if own.top() < view.top() {
                to.y += view.top() - own.top();
            } else if own.bottom() > view.bottom() {
                to.y -= own.bottom() - view.bottom();
            } else {
                return;
            }
            cx.defer(move |cx| scroll.glide(to, cx));
        };
        canvas(look, |_, _, _, _| {}).absolute().inset_0()
    }

    /// The bar where the folded chats went, the moment it appears: it drops in with one warm glow.
    pub(super) fn dropping_in(&self, bar: Div, fs: Pixels) -> AnyElement {
        if self.dropped == 0 {
            return bar.into_any_element();
        }
        bar.relative()
            .with_animation(("fold-in", self.dropped), Animation::new(Duration::from_millis(600)), move |d, k| {
                if k >= 1.0 {
                    return d;
                }
                let (here, glow) = (glide((k / 0.35).min(1.0)), glide(k));
                let light = BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.65 + (0.1 - 0.65) * glow)).blur_radius(fs * (2.4 + (1.4 - 2.4) * glow));
                d.top(em(-0.3 * (1.0 - here))).opacity(here).shadow(vec![light])
            })
            .into_any_element()
    }
}
