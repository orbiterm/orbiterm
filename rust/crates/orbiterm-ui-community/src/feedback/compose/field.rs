//! The box for the words: the field, the files' tiles, the bar with the button for more; under it what couldn't be added.

use super::*;

/// The key that pastes, as it is written on its cap.
fn paste_key() -> &'static str {
    if cfg!(target_os = "macos") { "⌘V" } else { "Ctrl+V" }
}

/// Nothing written yet: vi's `~` down the empty lines, under the three that the hint may take.
fn unwritten() -> Option<Div> {
    let row = || div().h(cpx(19.5)).child("~");
    hand::characters().then(|| div().absolute().top(rem(0.625) + cpx(58.5)).left(rem(0.25)).text_color(hand::tree()).children((0..4).map(|_| row())))
}

impl FeedbackWindow {
    pub(super) fn field(&self, text: &str, focused: bool, cx: &Context<Self>) -> Div {
        let n = self.files.len();
        let tiles = self.files.iter().enumerate().map(|(i, f)| self.tile(i, f, cx));
        let (left, empty) = (rem(hand::either(0.75, 1.25)), text.is_empty());
        let area = div()
            .h(if n > 0 { rem(5.5) } else { rem(9.375) })
            .overflow_hidden()
            .pl(left)
            .pr(rem(0.75))
            .pt(rem(0.625))
            .text_color(c(if self.sending { "txt3" } else { "hi" }))
            .text_size(cpx(13.0))
            .line_height(relative(1.5))
            .relative()
            .child(Textarea::new(&self.body))
            // The hint is drawn here, not by the field: it is two lines that wrap, as on the page.
            .when(empty, |d| d.child(div().absolute().top(rem(0.625)).left(left).right(rem(0.75)).text_color(c(hand::either("dim2", "txt3"))).child(t("cloud.feedback.placeholder"))))
            .children(parts::prompt(rem(0.625)))
            .when(empty && n == 0, |d| d.children(unwritten()));
        chrome::pk_field(focused)
            .flex()
            .flex_col()
            .child(area)
            .when(n > 0, |d| d.child(div().id("fbk-tray").role(Role::List).aria_label(t("cloud.feedback.attached")).flex().gap(rem(0.5)).pl(left).pr(rem(0.75)).py(rem(0.625)).overflow_x_scroll().scroll_bar(orbiterm_ui::scroll::NONE).children(tiles)))
            .child(self.bar(cx))
    }

    /// The bar under the box: the button for files, what else goes, how many there are.
    fn bar(&self, cx: &Context<Self>) -> Div {
        let n = self.files.len();
        let full = n >= feedback::MAX_FILES;
        let has_video = self.files.iter().any(|f| f.kind == Kind::Video);
        let add_off = self.busy() || full;
        let add = div()
            .id("fbk-add")
            .group("fbk-add")
            .flex()
            .flex_none()
            .items_center()
            .gap(rem(0.4375))
            .h(rem(1.75))
            .pl(rem(0.5))
            .pr(rem(0.625))
            .rounded(rem(0.375))
            .border_1()
            .whitespace_nowrap()
            .text_size(rem(0.75))
            .line_height(relative(1.0))
            .aria_label(t("cloud.feedback.attach"))
            .child(match (hand::own(), add_off) {
                // Eight squares, or as thin as the others.
                (true, off) => parts::glyph(parts::PLUS, if hand::characters() { 8.0 } else { 14.0 }, c(if off { "dim2" } else { "accent" })),
                (_, true) => parts::glyph(parts::PLUS, 14.0, c("dim")),
                _ => parts::glyph(parts::PLUS, 14.0, c("accent-soft")).group_hover("fbk-add", |s| s.text_color(c("hi"))),
            })
            .child(t("cloud.feedback.attach"));
        let add = if hand::own() {
            let add = add.h_full().px(rem(0.75)).border_color(transparent_black()).font_weight(FontWeight::BOLD).text_color(c(if add_off { "dim2" } else { "accent" })).as_key();
            if add_off { add.cursor_default() } else { add.cursor(ui::shape::pointer()).hover(|s| s.as_key_over()).on_click(cx.listener(|this, _, _, cx| this.pick(cx))) }
        } else if add_off {
            add.border_color(ca("dim2", 0.9)).text_color(c("dim")).cursor_default()
        } else {
            add.border_color(hand::rim(0.35))
                .bg(hand::wash(0.08))
                .text_color(c("accent-soft"))
                .cursor(ui::shape::pointer())
                .hover(|s| s.border_color(c("accent")).bg(hand::touch(0.16)).text_color(c("hi")))
                .on_click(cx.listener(|this, _, _, cx| this.pick(cx)))
        };
        let kbd = div().px(rem(0.25)).py(rem(0.125)).rounded(rem(0.1875)).bg(parts::cream(0.08)).text_color(c("txt2")).child(paste_key());
        let kbd = if hand::own() { kbd.bg(c("txt2")).text_color(c("bg")).font_weight(FontWeight::BOLD) } else { kbd };
        let hint = if full {
            div().child(t("cloud.feedback.full"))
        } else if n > 0 && has_video {
            div().child(tp("cloud.feedback.morePhotos", &[("count", &(feedback::MAX_FILES - n).to_string())]))
        } else {
            parts::with_piece("cloud.feedback.hint", "key", &[], kbd).flex_nowrap().whitespace_nowrap()
        };
        let count = if n > 0 {
            parts::with_piece("cloud.feedback.count", "n", &[], div().text_color(if hand::own() { c(if full { "warn" } else { "sky" }) } else if full { c("accent-soft") } else { c("hi") }).font_weight(FontWeight::BOLD).child(n.to_string()))
        } else {
            div().child(t("cloud.feedback.upTo"))
        };
        let count = if hand::own() { div().flex().text_color(c(if full { "warn" } else { "sky" })).child("[").child(count).child("]") } else { count };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(rem(0.625))
            .map(|d| if hand::own() { d.h(rem(2.0)).pr(rem(0.375)).bg(ca("rule", 0.13)) } else { d.h(rem(2.25)).px(rem(0.375)).border_t_1().border_color(hand::rim(0.16)).bg(hand::wash(0.035)) })
            .child(add)
            .child(div().flex_1().min_w_0().overflow_hidden().h_full().flex().items_center().whitespace_nowrap().text_size(rem(0.6875)).line_height(relative(1.0)).text_color(c("dim")).child(hint.min_w_0().overflow_hidden().text_ellipsis()))
            .child(div().flex_none().pr(rem(0.375)).text_size(rem(0.6875)).line_height(relative(1.0)).text_color(c("txt3")).child(count))
    }

    /// Why a file wasn't added, until the user puts it away.
    pub(super) fn note(&self, i: usize, note: &Note, cx: &Context<Self>) -> Div {
        let same = note.same.is_some();
        let tone = if same { c("amber") } else { c("red-soft") };
        let line = if same { ca("amber", 0.4) } else { ca("red", 0.38) };
        let bg = if same { ca("amber", 0.07) } else { ca("red", 0.08) };
        let name = div().text_color(c("hi")).font_weight(FontWeight::SEMIBOLD).child(parts::mid(&note.name, 30));
        div()
            .flex()
            .items_start()
            .gap(rem(0.5))
            .pl(rem(0.625))
            .pr(rem(0.25))
            .py(rem(0.5))
            .rounded(rem(0.375))
            .border_1()
            .border_color(line)
            .bg(bg)
            .when(hand::own(), |d| d.relative().px(rem(0.25)).py(rem(0.375)).border_0().bg(transparent_black()).when(i > 0, |d| d.children(hand::parting())))
            .text_color(tone)
            .text_size(rem(0.71875))
            .line_height(relative(1.45))
            .child(div().flex_none().w(rem(1.0)).mt(rem(0.125)).child(parts::glyph(if same { parts::SAME } else { parts::WARN }, 14.0, tone)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(if note.name.is_empty() { div() } else { parts::with_piece("cloud.feedback.notAdded", "name", &[], name) })
                    .child(div().child(note.why.clone())),
            )
            .child(
                div()
                    .id(("fbk-nx", i))
                    .group("fbk-nx")
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(rem(1.5))
                    .rounded(rem(0.25))
                    .text_color(c("txt3"))
                    .cursor_pointer()
                    .hover(|s| s.bg(parts::cream(0.08)))
                    .aria_label(t("cloud.feedback.dismiss"))
                    .child(parts::glyph(parts::X, 12.0, c("txt3")).group_hover("fbk-nx", |s| s.text_color(c("hi"))))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if i < this.notes.len() {
                            let gone = this.notes.remove(i);
                            if gone.same.is_some() && this.same == gone.same {
                                this.same = None;
                            }
                            cx.notify();
                        }
                    })),
            )
    }
}
