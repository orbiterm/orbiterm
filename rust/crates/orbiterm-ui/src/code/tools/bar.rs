//! How Monaco's find and replace bar looks: the field with its three switches, the count, the arrows, find in selection, close;
//! under it, when the chevron is open, what to put in the place.
use super::find::Find;
use super::*;
use crate::codicon::ci;
use crate::hand::{self, Looks};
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
    /// See `Tools::outside`: the fields and the switches are larger by their borders and paddings.
    outside: bool,
}

impl Room {
    /// `free`: from the text's left edge to the minimap, less the bar's distance from it.
    fn of(free: f32, outside: bool) -> Self {
        const WIDE: f32 = 419.0;
        const COUNT: f32 = 69.0;
        let (count, buttons) = (WIDE < free, WIDE - COUNT < free + 50.0);
        let width = if !buttons { 170.0 } else if WIDE - COUNT >= free { 257.0 } else { (free - 15.0).min(WIDE) };
        Room { width: width + if outside { 13.0 } else { 0.0 }, count, buttons, outside }
    }

    fn field(self) -> f32 {
        self.width - if self.outside { 87.0 } else { 79.0 } - if self.buttons { 50.0 } else { 0.0 } - if self.count { 3.0 + self.counted() } else { 0.0 }
    }

    /// The count's width.
    fn counted(self) -> f32 {
        if self.outside { 73.0 } else { 69.0 }
    }

    /// From the first row to the second.
    fn step(self) -> f32 {
        if self.outside { 32.0 } else { 28.0 }
    }

    /// One in a field, on or off.
    fn switch(self, id: &'static str, name: &str, tip_text: String, on: bool) -> Stateful<Div> {
        let d = switch(id, name, tip_text, if self.outside { 24.0 } else { 20.0 }, on).rounded(pt(3.0));
        // The page puts the sign in the corner of the larger box.
        let d = if self.outside { d.items_start().justify_start().p(pt(1.0)) } else { d };
        if on { d } else { d.hover(|s| over(s, 0x5a5d5e80)) }
    }
}

/// A button's ground under the pointer.
fn over(s: StyleRefinement, ground: u32) -> StyleRefinement {
    s.bg(if hand::own() { hand::touch(0.0) } else { rgba(ground).into() })
}

/// `pattern`: whether what is in it can be looked for.
fn field(input: &Entity<InputState>, width: f32, room: Room, pattern: bool, switches: Vec<Stateful<Div>>, window: &Window, cx: &App) -> Div {
    let focused = input.focus_handle(cx).is_focused(window);
    let border = match (focused, pattern) {
        (true, true) if hand::own() => hand::on(),
        (false, true) if hand::own() => crate::line(),
        (true, true) => ca("accent", 0.53),
        (true, false) => Hsla::from(rgb(ERROR)).blend(ca("accent", 0.53)),
        (false, true) => transparent_black(),
        (false, false) => rgb(ERROR).into(),
    };
    let row = div().flex().flex_none().pl(pt(6.0)).rounded(pt(4.0)).border_1().border_color(border).as_field();
    let text = div().flex_1().min_w_0().text_size(pt(13.0)).child(Input::new(input));
    if !room.outside {
        return row.items_center().w(pt(width)).h(pt(25.0)).pr(pt(1.0)).child(text).children(switches);
    }
    // The page's own is 2 wider than the row has room for: its right border is cut off.
    let row = row.items_start().w(pt(width + 2.0)).h(pt(29.0)).pr(pt(3.0)).child(text.mt(pt(2.0)));
    div().flex_none().self_start().w(pt(width)).overflow_hidden().child(row.children(switches.into_iter().map(|s| s.mt(pt(2.0)))))
}

/// The page's red for what can't be right, and what stands behind the words about it.
const ERROR: u32 = 0xbe1100;
const ERROR_BG: u32 = 0x5a1d1d;

/// A button of the bar; `size`: its side.
fn button(id: &'static str, name: &str, tip_text: String, size: f32, color: Hsla) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(pt(size))
        .aria_label(tip_text.clone())
        .tooltip(tip(tip_text))
        .child(ci(name, color))
}

/// One that is on or off.
fn switch(id: &'static str, name: &str, tip_text: String, size: f32, on: bool) -> Stateful<Div> {
    let chosen = if hand::blocks() { c("ink") } else { c("amber") };
    let d = button(id, name, tip_text, size, if on { hand::either(white(), chosen) } else { widget_fg() }).ml(pt(2.0)).border_1().cursor_pointer();
    match on {
        true if hand::own() => d.border_color(transparent_black()).as_chosen(),
        true => d.border_color(c("accent")).bg(hand::pick(0.21)),
        false => d.border_color(transparent_black()),
    }
}

/// One that does something; `off`: there is nothing to do it to.
fn press(id: &'static str, name: &str, tip_text: String, off: bool) -> Stateful<Div> {
    let d = button(id, name, tip_text, 22.0, widget_fg()).ml(pt(3.0)).rounded(pt(5.0));
    if off { d.opacity(0.5) } else { d.cursor_pointer().hover(|s| over(s, 0x5a5d5e4f)) }
}

impl Tools {
    /// How wide the bar is, and how far its right edge is from the editor's.
    fn bar_room(&self, cx: &App) -> (Room, f32) {
        let (editor, p) = (f32::from(self.state.read(cx).input_bounds().size.width), self.placed);
        (Room::of((editor + p.right - p.mini_w) / p.scale - 28.0, self.outside), p.mini_w + 28.0 * p.scale)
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
            .map(|d| if self.outside { d.h(pt(f.height())).w(pt(24.0)) } else { d.bottom(pt(4.0)).w(pt(18.0)) })
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| over(s, 0x5a5d5e4f))
            .aria_label(label.clone())
            .tooltip(tip(label))
            .child(ci(if f.replacing { "chevron-down" } else { "chevron-right" }, widget_fg()))
            .act(cx, |this, _, cx| this.turn_replace(cx));
        let row = |top: f32| div().absolute().left(pt(26.0)).top(pt(top)).h(pt(25.0)).flex().items_center();
        let shut = press("shut", "close", t("chat.find.close"), false).absolute().right(pt(4.0)).top(pt(5.0));
        let bar = div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(c("code-bg"))
            .text_color(widget_fg())
            .when(hand::own(), |d| d.border_1().as_float())
            .font_family(shape::system())
            .text_size(pt(12.0))
            .line_height(pt(19.0))
            .occlude()
            .when(!hand::own(), |d| d.child(div().absolute().left_0().top_0().bottom_0().w(pt(2.0)).bg(ca("accent", 0.27))))
            .children(self.writable(cx).then_some(more))
            .child(row(3.0).children(self.find_row(f, room, window, cx)))
            .when(f.replacing, |d| d.child(row(3.0 + room.step()).children(self.replace_row(f, room, window, cx))))
            .child(shut.act(cx, |this, window, cx| this.shut(window, cx)));
        let bad = f.bad() && f.query.focus_handle(cx).is_focused(window);
        Some(div().absolute().top(pt(4.0)).right(px(right)).w(pt(room.width)).h(pt(f.height())).child(bar).when(bad, |d| d.child(self.bad_pattern(room))))
    }

    /// Under the field: what is in it can't be looked for.
    fn bad_pattern(&self, room: Room) -> Div {
        let more = if room.outside { 9.6 } else { -2.0 };
        div()
            .absolute()
            .left(pt(26.0))
            .top(pt(2.0 + if room.outside { 29.0 } else { 25.0 }))
            .w(pt(room.field() + more))
            .p(pt(4.8))
            .border_1()
            .border_color(rgb(ERROR))
            .bg(rgb(ERROR_BG))
            .text_color(c("code-fg"))
            .font_family(shape::system())
            .text_size(pt(12.0))
            .line_height(pt(17.0))
            .child(t("editor.find.badPattern"))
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
        let count = div().flex_none().w(pt(room.counted())).ml(pt(3.0)).pl(pt(2.0)).when(!room.outside, |d| d.pt(pt(1.0))).whitespace_nowrap().when(hand::own(), |d| d.text_color(c("amber"))).when(missing, |d| d.text_color(rgb(0xf48771))).child(label);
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
            room.switch("case", "case-sensitive", t("editor.find.case"), f.how.case).act(cx, turn(|f| &mut f.how.case)),
            room.switch("word", "whole-word", t("editor.find.word"), f.how.word).act(cx, turn(|f| &mut f.how.word)),
            room.switch("regex", "regex", t("editor.find.regex"), f.how.regex).act(cx, turn(|f| &mut f.how.regex)),
        ];
        let field = field(&f.query, room.field(), room, !f.bad(), if room.buttons { switches } else { vec![] }, window, cx);
        let arrows = [
            press("prev", "arrow-up", t("chat.find.prev"), none).act(cx, |this, window, cx| this.step(true, window, cx)),
            press("next", "arrow-down", t("chat.find.next"), none).act(cx, |this, window, cx| this.step(false, window, cx)),
        ];
        // There has to be something selected, or it is on.
        let any = f.only || self.sel.iter().any(|r| !r.is_empty());
        let inside = switch("sel", "selection", t("editor.find.selection"), if room.outside { 30.0 } else { 22.0 }, f.only).rounded(pt(5.0));
        let inside = if room.outside { inside.items_start().pt(pt(3.0)) } else { inside };
        let inside = if any { inside.when(!f.only, |d| d.hover(|s| over(s, 0x5a5d5e4f))).act(cx, |this, _, cx| this.turn_scope(cx)) } else { inside.opacity(0.4).cursor_default() };
        let mut row = vec![field.into_any_element()];
        row.extend(room.count.then(|| count.into_any_element()));
        row.extend(arrows.into_iter().filter(|_| room.buttons).map(IntoElement::into_any_element));
        row.push(inside.into_any_element());
        row
    }

    /// What to put in its place.
    fn replace_row(&self, f: &Find, room: Room, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let none = f.query.read(cx).value().is_empty();
        let keep = room.switch("keep", "preserve-case", t("editor.find.keepCase"), f.keep).act(cx, |this, _, cx| {
            if let Some(f) = &mut this.find {
                f.keep = !f.keep;
            }
            cx.notify();
        });
        let buttons = [
            press("one", "replace", t("editor.find.replace"), none).act(cx, |this, window, cx| this.replace(false, window, cx)),
            press("all", "replace-all", t("editor.find.replaceAll"), none).act(cx, |this, window, cx| this.replace(true, window, cx)),
        ];
        let wider = if room.outside { 2.0 } else { 0.0 };
        let mut row = vec![field(&f.with, room.field() + wider, room, true, vec![keep], window, cx).into_any_element()];
        row.extend(buttons.into_iter().filter(|_| room.buttons).map(IntoElement::into_any_element));
        row
    }
}
