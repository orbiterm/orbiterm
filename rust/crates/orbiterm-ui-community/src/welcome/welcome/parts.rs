//! What the steps are drawn from: the status line, fields, the way buttons, headings and the console lines.
use super::*;

/// `.hk-input`: the page's own colours, a placeholder in dim2 and an accent caret.
pub(super) fn field_style() -> InputEditorStyle {
    InputEditorStyle { foreground: c("hi"), muted_foreground: c("dim2"), background: gpui::black().opacity(0.004), border: gpui::black().opacity(0.004), caret: c("accent"), letter_spacing: 0.12, placeholder_spacing: 0.06, placeholder_weight: Some(FontWeight::NORMAL), glow: Some((ca("accent", 0.55), 12.0)), ..InputEditorStyle::default() }
}

/// A line that types itself once, as at a console: `wait` ms, then its letters in 0.7 s.
pub(super) fn typed(id: &'static str, text: String, color: Hsla, wait: f32) -> impl IntoElement {
    let total = wait + 700.0;
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
    div().mb(cpx(3.0)).whitespace_nowrap().text_color(color).with_animation(id, Animation::new(Duration::from_millis(total as u64)), move |line, at| {
        let shown = ends[((at * total - wait).max(0.0) / 700.0 * (ends.len() - 1) as f32).round() as usize];
        line.child(StyledText::new(text.clone()).with_highlights([(shown..text.len(), HighlightStyle { color: Some(transparent_black()), ..Default::default() })]))
    })
}

/// A way in, in the two themes: a row between two lines of dashes whose name stands as `[ name ]`, or a tile.
fn own_way(id: &'static str, glyph: AnyElement, title: String, sub: String) -> Stateful<Div> {
    let characters = hand::characters();
    let name = if characters { format!("[ {title} ]") } else { title.clone() };
    div()
        .id(id)
        .group(id)
        .relative()
        .flex()
        .items_center()
        .gap(cpx(13.0))
        .w_full()
        .min_h(cpx(52.0))
        .px(cpx(10.0))
        .py(cpx(8.0))
        .cursor(ui::shape::pointer())
        .role(Role::Button)
        .aria_label(format!("{title}. {sub}"))
        .map(|d| if characters { d.children(hand::under_row()) } else { d.bg(ca("rule", 0.1)) })
        .hover(|s| s.bg(hand::pick(0.0)))
        .child(div().flex_none().w(cpx(18.0)).flex().justify_center().text_color(c("warn")).child(glyph))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(cpx(3.0))
                .min_w_0()
                .child(div().text_color(c("accent")).text_size(em(1.05)).font_weight(FontWeight::BOLD).group_hover(id, |s| s.text_color(hand::on())).child(name))
                .child(div().when(characters, |d| d.pl(em(1.2))).text_color(c("txt3")).text_size(em(0.95)).child(sub)),
        )
}

impl Welcome {
    pub(super) fn say_line(&self, cx: &App) -> Div {
        let (tone, text) = self.say.clone().unwrap_or((Tone::Plain, String::new()));
        let (color, mark) = match tone {
            Tone::Plain => (c("dim"), ""),
            Tone::Ok => (c("green"), "✓ "),
            Tone::Bad => (c("red"), hand::either("✕ ", "[!] ")),
            Tone::Wait => (c("dim"), ""),
        };
        let dots = (tone == Tone::Wait && !text.is_empty()).then(|| crate::chrome::waiting_dots(cx));
        div().min_h(em(1.4)).flex().text_color(color).child(div().min_w_0().child(if text.is_empty() { String::new() } else { format!("{mark}{text}") })).children(dots)
    }

    pub(super) fn hint(&self, text: impl Into<SharedString>, flash: bool) -> Div {
        div().mt(cpx(6.0)).text_color(if flash { c("amber") } else { c(hand::either("dim", "txt3")) }).text_size(em(0.9)).child(text.into())
    }

    /// A sentence with words in it that act: `{mark}` in the text becomes the label, clickable.
    pub(super) fn linked(&self, id: &'static str, key: &str, links: Vec<(&str, String, Box<dyn Fn(&mut Window, &mut App)>)>) -> AnyElement {
        let params: Vec<(&str, &str)> = links.iter().map(|(mark, label, _)| (*mark, label.as_str())).collect();
        let text = tp(key, &params);
        let color = c(hand::either("accent-soft", "sky"));
        let mut marks = Vec::new();
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut actions = Vec::new();
        for (_, label, act) in links {
            if let Some(at) = text.find(&label) {
                ranges.push(at..at + label.len());
                marks.push((at..at + label.len(), HighlightStyle { color: Some(color), underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(color), wavy: false }), ..Default::default() }));
                actions.push(act);
            }
        }
        InteractiveText::new(id, StyledText::new(text).with_highlights(marks)).on_click(ranges, move |i, window, cx| actions[i](window, cx)).into_any_element()
    }

    pub(super) fn field(&self, prompt: &'static str, input: &Entity<InputState>, count: Option<usize>, window: &Window, cx: &App) -> Div {
        let focused = input.read(cx).focus_handle(cx).contains_focused(window, cx);
        let empty = input.read(cx).value().is_empty();
        div()
            .flex()
            .items_center()
            .gap(cpx(9.0))
            .h(cpx(44.0))
            // Its own margin above is 0 after a heading and goes into the one of a paragraph.
            .mb(cpx(6.0))
            .px(cpx(12.0))
            .border_1()
            .border_color(if focused { c("accent") } else { ca("accent", 0.4) })
            .bg(black().opacity(0.42))
            .transition(ui::motion::ms(200))
            .when(focused, |d| d.shadow(vec![BoxShadow { color: ca("accent", 0.35), offset: point(px(0.0), px(0.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false }, BoxShadow { color: ca("accent", 0.1), offset: point(px(0.0), px(0.0)), blur_radius: px(14.0), spread_radius: px(0.0), inset: true }]))
            .when(hand::own(), |d| d.shadow(Vec::new()).border_color(if focused { hand::on() } else { ui::line() }).as_field())
            .child(div().font_weight(FontWeight::BOLD).map(|d| if hand::own() { d.text_color(c("warn")).child(prompt) } else { d.text_color(c("accent")).child(glow(prompt, 8.0, ca("accent", 0.8))) }))
            // `.hk-input::placeholder`: dim2 and regular, where what is typed is bold.
            .child(div().flex_1().min_w_0().text_size(cpx(hand::either(18.0, 15.0))).font_weight(if empty { FontWeight::NORMAL } else { FontWeight::BOLD }).text_color(if empty { c("dim2") } else { c("hi") }).child(Input::new(input)))
            .children(count.map(|n| div().text_color(c(if n >= MAX { "amber" } else { "dim" })).text_size(em(0.9)).child(format!("{n}/{MAX}"))))
    }

    pub(super) fn way(&self, id: &'static str, glyph: AnyElement, title: String, sub: String, cx: &mut Context<Self>, go: fn(&mut Self, &mut Window, &mut Context<Self>)) -> Stateful<Div> {
        if hand::own() {
            return own_way(id, glyph, title, sub).on_click(cx.listener(move |this, _, window, cx| go(this, window, cx)));
        }
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(cpx(13.0))
            .w_full()
            .min_h(cpx(54.0))
            .px(cpx(14.0))
            .py(cpx(8.0))
            .rounded(cpx(8.0))
            .border_1()
            .border_color(hand::rim(0.4))
            .bg(hand::wash(0.06))
            .cursor(ui::shape::pointer())
            .role(Role::Button)
            .aria_label(format!("{title}. {sub}"))
            .transition(ui::motion::ms(150))
            .hover(|s| s.border_color(c("accent")).bg(hand::touch(0.15)).shadow(vec![BoxShadow { color: ca("accent", 0.32), offset: point(px(0.0), px(0.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false }]))
            .on_click(cx.listener(move |this, _, window, cx| go(this, window, cx)))
            .child(div().flex_none().w(cpx(18.0)).flex().justify_center().text_color(c("accent")).child(glyph))
            .child(div().flex().flex_col().gap(cpx(3.0)).min_w_0().child(div().text_color(c("hi")).text_size(em(1.15)).font_weight(FontWeight::BOLD).child(title)).child(div().text_color(c("dim")).text_size(em(0.95)).child(sub)))
    }

    pub(super) fn back_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        pk_button("w-back", t("cloud.welcome.back"), false).on_click(cx.listener(|this, _, window, cx| this.go(Step::Pick, window, cx)))
    }
}
