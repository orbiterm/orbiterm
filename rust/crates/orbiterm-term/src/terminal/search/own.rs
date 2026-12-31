//! The find bar of LuNiZz and Marcus7z, the two themes with a hand of their own (`orbiterm_ui::hand`): one bar on both systems.
use super::*;
use crate::settings::color;
use gpui::prelude::FluentBuilder;

/// What the two themes have besides the colours every theme has.
pub(in crate::terminal) struct Look {
    characters: bool,
    /// Of what is in use, and behind selected text.
    on: Hsla,
    marked: Hsla,
    /// Of its frame and of its field's.
    frame: Hsla,
    line: Hsla,
}

impl Look {
    /// None in the other themes.
    pub(in crate::terminal) fn of_theme() -> Option<Look> {
        let hex = |color: u32| Hsla::from(gpui::rgb(color));
        match orbiterm_base::themes::current().spec.id.as_str() {
            "lunizz" => {
                let line = color("rule").opacity(0.6);
                Some(Look { characters: true, on: color("amber"), marked: hex(0x7a5a2c), frame: line, line })
            }
            "marcus7z" => {
                let on = color("magenta");
                Some(Look { characters: false, on, marked: hex(0x7a2257), frame: on.opacity(0.6), line: color("rule").opacity(0.34) })
            }
            _ => None,
        }
    }

    /// The frame and the ground of what lies over a terminal.
    pub(in crate::terminal) fn float<E: Styled + FluentBuilder>(&self, d: E) -> E {
        d.border_1().border_color(self.frame).when(self.characters, |d| d.rim(gpui::Rim::Double)).bg(color("bg")).font_family(face())
    }

    /// `[x]` and `[ ]`, or a filled square and an empty one.
    pub(super) fn tick(&self, on: bool) -> Div {
        let sign = match (self.characters, on) {
            (true, true) => "[x]",
            (true, false) => "[ ]",
            (false, true) => "\u{25a0}",
            (false, false) => "\u{25a1}",
        };
        div().flex_none().whitespace_nowrap().text_color(color(if on { "accent" } else { "txt3" })).child(sign)
    }

    fn button(&self, id: &'static str, lines: &'static [&'static [(f32, f32)]], hint: &'static str) -> Stateful<Div> {
        let on = self.on;
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(20.0))
            .h(px(20.0))
            .text_color(color("txt2"))
            .hover(move |d| d.text_color(on))
            .tooltip(move |_, cx| cx.new(|_| Hint(t(hint).into())).into())
            .child(sign(lines, 12.0, 1.3))
    }

    /// What stands before the words: `>`, or a glass.
    fn prompt(&self) -> Div {
        let sign_ = div().flex_none().font_weight(FontWeight::BOLD);
        if self.characters { sign_.text_color(color("orange")).child(">") } else { sign_.text_color(self.on).child(sign(GLASS, 12.0, 1.4)) }
    }

    fn field(&self, input: &Entity<InputState>, focused: bool) -> Div {
        let field = div().flex().flex_shrink(1.0).items_center().w(px(190.0)).min_w(px(60.0)).h(px(20.0)).px(px(4.0)).border_1();
        let field = field.border_color(if focused { self.on } else { self.line }).child(Input::new(input));
        if self.characters { field.rim(gpui::Rim::OverUnder) } else { field }
    }
}

/// The one face of the two themes (`orbiterm_ui::shape`).
fn face() -> &'static str {
    crate::settings::installed(&["Menlo", "DejaVu Sans Mono", "Cascadia Mono", "Consolas"])
}

impl TerminalView {
    pub(super) fn own_bar(&self, look: Look, input: Entity<InputState>, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        input.update(cx, |input, _| {
            input.set_editor_style(InputEditorStyle {
                foreground: color("hi"),
                muted_foreground: color("txt3"),
                background: gpui::transparent_black(),
                selection: look.marked,
                caret: look.on,
                ..Default::default()
            });
        });
        let focused = input.read(cx).focus_handle(cx).is_focused(window);
        let (count, none) = self.counted();
        let finds = self.finder.look;
        let bar = look
            .float(self.bar())
            .relative()
            .min_w_0()
            .h(px(30.0))
            .pl(px(8.0))
            .pr(px(4.0))
            .gap(px(6.0))
            .text_size(px(11.5))
            .text_color(color("txt2"))
            .child(look.prompt())
            .child(look.field(&input, focused))
            // Only Windows counts them.
            .when(cfg!(windows), |d| d.child(div().flex_none().min_w(px(54.0)).text_right().whitespace_nowrap().text_size(px(10.5)).text_color(color(if none { "red" } else { "txt3" })).child(count)))
            .child(look.button("find-prev", UP, "chat.find.prev").on_click(cx.listener(|this, _, _, cx| this.find(true, false, cx))))
            .child(look.button("find-next", DOWN, "chat.find.next").on_click(cx.listener(|this, _, _, cx| this.find(false, false, cx))))
            .when(cfg!(target_os = "macos"), |d| {
                d.child(self.tick("find-case", "Aa".into(), "chat.find.case", finds.case, |l| l.case = !l.case, cx))
                    .child(self.tick("find-regex", ".*".into(), "chat.find.regex", finds.regex, |l| l.regex = !l.regex, cx))
                    .child(self.tick("find-word", t("chat.find.word"), "chat.find.word.help", finds.word, |l| l.word = !l.word, cx))
            })
            .child(look.button("find-close", CROSS, "chat.find.close").on_click(cx.listener(|this, _, window, cx| this.close_search(window, cx))));
        div().absolute().top(px(7.0)).left(px(8.0)).right(px(if cfg!(windows) { 22.0 } else { 8.0 })).flex().justify_end().child(bar)
    }
}
