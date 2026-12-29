//! How Monaco's find and replace bar looks: the field with its three switches, the count, the arrows, find in selection, close;
//! under it, when the chevron is open, what to put in the place.
use super::find::Find;
use super::*;
use crate::codicon::ci;
use orbiterm_base::{t, tp};

/// A click on one of the bar's buttons: it isn't one on the text under it.
trait Act: StatefulInteractiveElement + Sized {
    fn act<V: 'static>(self, cx: &Context<V>, f: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static) -> Self {
        self.on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            f(this, window, cx)
        }))
    }
}
impl<T: StatefulInteractiveElement> Act for T {}

/// How wide the bar is in css pixels, and what gives way when the text is narrow (Monaco's `_tryUpdateWidgetWidth`).
#[derive(Clone, Copy)]
struct Room {
    width: f32,
    /// "3 of 14" is there.
    count: bool,
    /// So are the arrows, the switches in the field and the buttons that replace.
    buttons: bool,
}

impl Room {
    /// `free`: from the text's left edge to the minimap, less the bar's distance from it.
    fn of(free: f32) -> Self {
        const WIDE: f32 = 419.0;
        const COUNT: f32 = 69.0;
        let (count, buttons) = (WIDE < free, WIDE - COUNT < free + 50.0);
        let width = if !buttons { 170.0 } else if WIDE - COUNT >= free { 257.0 } else { (free - 15.0).min(WIDE) };
        Room { width, count, buttons }
    }

    fn field(self) -> f32 {
        self.width - 55.0 - 24.0 - if self.buttons { 50.0 } else { 0.0 } - if self.count { 72.0 } else { 0.0 }
    }
}

fn field(input: &Entity<InputState>, width: f32, switches: Vec<Stateful<Div>>, window: &Window, cx: &App) -> Div {
    let focused = input.focus_handle(cx).is_focused(window);
    div()
        .flex()
        .flex_none()
        .items_center()
        .w(pt(width))
        .h(pt(25.0))
        .pl(pt(6.0))
        .pr(pt(1.0))
        .rounded(pt(4.0))
        .border_1()
        .border_color(if focused { ca("accent", 0.53) } else { transparent_black() })
        .child(div().flex_1().min_w_0().text_size(pt(13.0)).child(Input::new(input)))
        .children(switches)
}

/// A button of the bar; `size`: its side.
fn button(id: &'static str, name: &str, tip_text: String, size: f32) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(size))
        .aria_label(tip_text.clone())
        .tooltip(tip(tip_text))
        .child(ci(name, widget_fg()))
}

/// One that is on or off.
fn switch(id: &'static str, name: &str, tip_text: String, size: f32, on: bool) -> Stateful<Div> {
    let d = button(id, name, tip_text, size).ml(pt(2.0)).rounded(pt(if size > 20.0 { 5.0 } else { 3.0 })).border_1().cursor_pointer();
    if on { d.border_color(c("accent")).bg(ca("accent", 0.21)) } else { d.border_color(transparent_black()).hover(|s| s.bg(rgba(0x5a5d5e80))) }
}

/// One that does something; `off`: there is nothing to do it to.
fn press(id: &'static str, name: &str, tip_text: String, off: bool) -> Stateful<Div> {
    let d = button(id, name, tip_text, 22.0).ml(pt(3.0)).rounded(pt(5.0));
    if off { d.opacity(0.5) } else { d.cursor_pointer().hover(|s| s.bg(rgba(0x5a5d5e4f))) }
}

impl Tools {
    /// How wide the bar is, and how far its right edge is from the editor's.
    fn bar_room(&self, cx: &App) -> (Room, f32) {
        let (editor, p) = (f32::from(self.state.read(cx).input_bounds().size.width), self.placed);
        (Room::of((editor + p.right - p.mini_w) / p.scale - 28.0), p.mini_w + 28.0 * p.scale)
    }

    /// Whether the selection would be under the bar when that opens: the text goes down then.
    pub(super) fn under_bar(&self, cx: &App) -> bool {
        let (s, (room, right), p) = (self.state.read(cx), self.bar_room(cx), self.placed);
        let (inner, sel) = (s.input_bounds(), s.selected_range());
        let at = |place: usize| s.range_to_bounds(&(place..place)).map(|b| b.origin);
        let (from, to) = (at(sel.start), at(sel.end));
        let bar = inner.right() + px(p.right - right - room.width * p.scale);
        let row = |place: usize| s.text().offset_to_point(place).row;
        from.is_none_or(|b| b.y - inner.top() + px(p.top) < px(33.0 * p.scale)) && (row(sel.start) != row(sel.end) || from.is_some_and(|b| b.x > bar) || to.is_some_and(|b| b.x > bar))
    }

    pub(super) fn find_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let f = self.find.as_ref()?;
        let (room, right) = self.bar_room(cx);
        let label = t("editor.find.replace");
        let more = div()
            .id("more")
            .absolute()
            .left(pt(5.0))
            .top(pt(4.0))
            .bottom(pt(4.0))
            .w(pt(18.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(rgba(0x5a5d5e4f)))
            .aria_label(label.clone())
            .tooltip(tip(label))
            .child(ci(if f.replacing { "chevron-down" } else { "chevron-right" }, widget_fg()))
            .act(cx, |this, _, cx| this.turn_replace(cx));
        let row = |top: f32| div().absolute().left(pt(26.0)).top(pt(top)).h(pt(25.0)).flex().items_center();
        let shut = press("shut", "close", t("chat.find.close"), false).absolute().right(pt(4.0)).top(pt(5.0));
        let bar = div()
            .absolute()
            .top(pt(4.0))
            .right(px(right))
            .w(pt(room.width))
            .h(pt(f.height()))
            .overflow_hidden()
            .bg(c("code-bg"))
            .text_color(widget_fg())
            .font_family(shape::family_of("system"))
            .text_size(pt(12.0))
            .line_height(pt(19.0))
            .occlude()
            .child(div().absolute().left_0().top_0().bottom_0().w(pt(2.0)).bg(ca("accent", 0.27)))
            .children(self.writable(cx).then_some(more))
            .child(row(3.0).children(self.find_row(f, room, window, cx)))
            .when(f.replacing, |d| d.child(row(31.0).children(self.replace_row(f, room, window, cx))))
            .child(shut.act(cx, |this, window, cx| this.shut(window, cx)));
        Some(bar)
    }

    /// What to look for.
    fn find_row(&self, f: &Find, room: Room, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let none = f.found.is_empty();
        let label = if none {
            t("editor.find.none")
        } else {
            let at = if f.at == 0 { "?".to_string() } else { f.at.to_string() };
            let more = if f.found.len() >= MOST { "+" } else { "" };
            tp("editor.find.count", &[("n", &at), ("total", &format!("{}{more}", f.found.len()))])
        };
        let missing = none && !f.query.read(cx).value().is_empty();
        let count = div().flex_none().w(pt(69.0)).ml(pt(3.0)).pl(pt(2.0)).pt(pt(1.0)).whitespace_nowrap().when(missing, |d| d.text_color(rgb(0xf48771))).child(label);
        let turn = |f: fn(&mut Find) -> &mut bool| {
            move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
                if let Some(find) = &mut this.find {
                    let on = f(find);
                    *on = !*on;
                }
                this.search(true, cx);
            }
        };
        let switches = vec![
            switch("case", "case-sensitive", t("editor.find.case"), 20.0, f.how.case).act(cx, turn(|f| &mut f.how.case)),
            switch("word", "whole-word", t("editor.find.word"), 20.0, f.how.word).act(cx, turn(|f| &mut f.how.word)),
            switch("regex", "regex", t("editor.find.regex"), 20.0, f.how.regex).act(cx, turn(|f| &mut f.how.regex)),
        ];
        let field = field(&f.query, room.field(), if room.buttons { switches } else { vec![] }, window, cx);
        let arrows = [
            press("prev", "arrow-up", t("chat.find.prev"), none).act(cx, |this, window, cx| this.step(true, window, cx)),
            press("next", "arrow-down", t("chat.find.next"), none).act(cx, |this, window, cx| this.step(false, window, cx)),
        ];
        let inside = switch("sel", "selection", t("editor.find.selection"), 22.0, f.only).act(cx, |this, _, cx| this.turn_scope(cx));
        let mut row = vec![field.into_any_element()];
        row.extend(room.count.then(|| count.into_any_element()));
        row.extend(arrows.into_iter().filter(|_| room.buttons).map(IntoElement::into_any_element));
        row.push(inside.into_any_element());
        row
    }

    /// What to put in its place.
    fn replace_row(&self, f: &Find, room: Room, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let none = f.query.read(cx).value().is_empty();
        let keep = switch("keep", "preserve-case", t("editor.find.keepCase"), 20.0, f.keep).act(cx, |this, _, cx| {
            if let Some(f) = &mut this.find {
                f.keep = !f.keep;
            }
            cx.notify();
        });
        let buttons = [
            press("one", "replace", t("editor.find.replace"), none).act(cx, |this, window, cx| this.replace(false, window, cx)),
            press("all", "replace-all", t("editor.find.replaceAll"), none).act(cx, |this, window, cx| this.replace(true, window, cx)),
        ];
        let mut row = vec![field(&f.with, room.field(), vec![keep], window, cx).into_any_element()];
        row.extend(buttons.into_iter().filter(|_| room.buttons).map(IntoElement::into_any_element));
        row
    }
}
