//! ORBITERM: what typing in an editor does by itself (which bracket is closed, what goes around a selection, how a new line begins)
//! can be said by the program: see `InputBaseState::set_typing`.

use gpui::{Context, Window};
use ropey::Rope;
use std::ops::Range;
use std::rc::Rc;

use super::cursor::CursorSelection;
use super::undo_manager::EditIntent;
use super::{InputBaseState, InputModeKind};

#[derive(Clone, Copy)]
pub enum Typed<'a> {
    /// One letter.
    Text(&'a str),
    NewLine,
    Backspace,
    Tab,
    /// The lines of the selections a step in, and out.
    Indent,
    Outdent,
}

/// What comes of it.
#[derive(Clone, Default)]
pub struct TypedEdit {
    /// In the text's order.
    pub edits: Vec<(Range<usize>, String)>,
    /// What is selected afterwards, one for each selection, in the text as it is then.
    pub select: Vec<Range<usize>>,
    /// The pairs whose closing half came by itself, in the text as it is then.
    pub closed: Vec<(Range<usize>, Range<usize>)>,
}

/// Asked with the selections in the text's order and the pairs whose closing half nobody typed. None: it is done as in any field.
pub type TypingOf = Rc<dyn Fn(&Rope, &[Range<usize>], &[(Range<usize>, Range<usize>)], Typed) -> Option<TypedEdit>>;

impl<M: InputModeKind> InputBaseState<M> {
    pub fn set_typing(&mut self, typing: TypingOf) {
        self.typing = Some(typing);
        // Its own rules would come after the program's.
        self.mode.set_auto_close(false);
    }

    /// True: it was done as the program says.
    pub(super) fn typed(&mut self, what: Typed, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.silent_replace_text || self.ime_marked_range.is_some() || !self.is_editable() {
            return false;
        }
        let Some(typing) = self.typing.clone() else { return false };
        self.selections.merge_overlapping();
        let before: Vec<CursorSelection> = self.selections.iter().copied().collect();
        let mut order: Vec<usize> = (0..before.len()).collect();
        order.sort_by_key(|i| before[*i].start);
        let places: Vec<Range<usize>> = order.iter().map(|i| before[*i].start..before[*i].end).collect();
        let Some(done) = typing(&self.text, &places, self.mode.auto_closed_pairs().all(), what) else { return false };
        if done.edits.is_empty() {
            return true;
        }
        let intent = match what {
            Typed::Text(typed) => self.typing_intent(&done.edits, typed),
            Typed::Backspace => EditIntent::Backspace,
            _ => EditIntent::Atomic,
        };
        self.undo_manager.begin_transaction_with(intent);
        self.undo_manager.set_pending_intent(intent);
        self.replace_text_in_ranges(&done.edits, window, cx);
        for (open, close) in done.closed {
            self.mode.track_auto_closed_pair(open, close);
        }
        // The active one goes first.
        let mut after: Vec<_> = order.into_iter().zip(done.select).collect();
        after.sort_by_key(|(i, _)| *i);
        for (n, (i, at)) in after.into_iter().enumerate() {
            let reversed = before[i].reversed && !matches!(what, Typed::Text(_));
            if n == 0 {
                self.set_selected_range_with_direction(at, reversed, cx);
            } else {
                let id = self.selections.generate_id();
                self.selections.add(CursorSelection { reversed: reversed && !at.is_empty(), ..CursorSelection::new(id, at.start, at.end) });
            }
        }
        self.selections.merge_overlapping();
        self.update_preferred_column();
        self.undo_manager.record_auto_closed_pairs_after(self.mode.auto_closed_pairs().clone());
        self.undo_manager.record_selections(before, self.selections.iter().copied().collect());
        self.undo_manager.commit_transaction();
        self.pause_blink_cursor(cx);
        if let (Typed::Text(typed), [at]) = (what, places.as_slice()) {
            M::on_text_typed(self, at, typed, window, cx);
        }
        true
    }
}
