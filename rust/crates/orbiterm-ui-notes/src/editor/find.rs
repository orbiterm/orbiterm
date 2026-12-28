//! Finding text in the note (⌘F).

use super::{NoteEditor, Pos};
use crate::{c, em};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::t;
use orbiterm_notes::util::{len16, u16_of};
use orbiterm_ui::icons;

pub(crate) struct Find {
    input: Entity<InputState>,
    q: String,
    matches: Vec<(usize, usize, usize)>,
    at: usize,
    _sub: Subscription,
}

impl NoteEditor {
    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = &self.find {
            f.input.clone().update(cx, |i, cx| i.focus(window, cx));
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("common.search")));
        let sub = cx.subscribe_in(&input, window, |this, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => {
                let q = input.read(cx).value().to_lowercase();
                let Some(f) = this.find.as_mut().filter(|f| f.q != q) else { return };
                (f.q, f.at) = (q, 0);
                this.find_again();
                this.show_found(window);
                cx.notify();
            }
            InputEvent::PressEnter { shift, .. } => this.find_step(if *shift { -1 } else { 1 }, window, cx),
            _ => {}
        });
        input.update(cx, |i, cx| i.focus(window, cx));
        self.find = Some(Find { input, q: String::new(), matches: Vec::new(), at: 0, _sub: sub });
        cx.notify();
    }

    pub(crate) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        self.focus(window, cx);
        cx.notify();
    }

    /// Searches again: the words or the note changed. What is hidden isn't found by what it says.
    pub(crate) fn find_again(&mut self) {
        let Some(f) = self.find.as_mut() else { return };
        f.matches.clear();
        if f.q.is_empty() {
            return;
        }
        let n = len16(&f.q);
        for (i, b) in self.blocks.iter().enumerate().filter(|(_, b)| b.has_text()) {
            let low = b.text.to_lowercase();
            // Lower-casing can change a letter's length: places are only the same where it didn't.
            if low.len() != b.text.len() || !low.contains(&f.q) {
                continue;
            }
            let masks = orbiterm_notes::secrets::masks(&b.text, &b.hide, &b.show);
            for (p, _) in low.match_indices(&f.q) {
                let s = u16_of(&low, p);
                if !masks.iter().any(|m| s < m.e && s + n > m.s) {
                    f.matches.push((i, s, s + n));
                }
            }
        }
        f.at = f.at.min(f.matches.len().saturating_sub(1));
    }

    /// The matches in a block, and which of them is the one shown.
    pub(crate) fn found_in(&self, i: usize) -> (Vec<(usize, usize)>, Option<usize>) {
        let Some(f) = &self.find else { return (Vec::new(), None) };
        let first = f.matches.partition_point(|m| m.0 < i);
        let list: Vec<_> = f.matches[first..].iter().take_while(|m| m.0 == i).map(|m| (m.1, m.2)).collect();
        let now = f.at.checked_sub(first).filter(|n| *n < list.len());
        (list, now)
    }

    fn show_found(&mut self, window: &mut Window) {
        let Some(&(b, s, e)) = self.find.as_ref().and_then(|f| f.matches.get(f.at)) else { return };
        self.set_caret(Pos { b, at: e }, false);
        self.anchor = Some(Pos { b, at: s });
        self.reveal(window);
    }

    pub fn find_step(&mut self, dir: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(f) = self.find.as_mut().filter(|f| !f.matches.is_empty()) else { return };
        f.at = (f.at as isize + dir).rem_euclid(f.matches.len() as isize) as usize;
        self.show_found(window);
        cx.notify();
    }

    pub(crate) fn render_find(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.find.as_ref()?;
        let count = match (f.q.is_empty(), f.matches.len()) {
            (true, _) => String::new(),
            (_, 0) => t("notes.menu.none"),
            (_, n) => format!("{} / {n}", f.at + 1),
        };
        Some(
            deferred(
                div()
                    .id("find-bar")
                    .occlude()
                    .absolute()
                    .top(px(6.0))
                    .right(px(14.0))
                    .flex()
                    .items_center()
                    .gap(em(0.6))
                    .p(em(0.4))
                    .rounded(em(0.5))
                    .border_1()
                    .border_color(orbiterm_ui::line())
                    .bg(c("panel"))
                    .shadow_lg()
                    .font_family(self.mono.clone())
                    .text_size(em(1.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(div().w(em(16.0)).child(orbiterm_ui::field(Input::new(&f.input))))
                    .child(div().min_w(em(3.0)).text_color(c("txt3")).child(count))
                    .child(orbiterm_ui::icon_button("find-close", icons::CLOSE, t("common.close")).on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx)))),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }
}
