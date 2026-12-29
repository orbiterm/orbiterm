//! What the steps are drawn from: the status line, fields, the way buttons, headings and the console lines.
use super::*;

/// `.hk-input`: the page's own colours, a placeholder in dim2 and an accent caret.
pub(super) fn field_style() -> InputEditorStyle {
    InputEditorStyle { foreground: c("hi"), muted_foreground: c("dim2"), background: gpui::black().opacity(0.004), border: gpui::black().opacity(0.004), caret: c("accent"), letter_spacing: 0.12, placeholder_spacing: 0.06, placeholder_weight: Some(FontWeight::NORMAL), glow: Some((ca("accent", 0.55), 12.0)), ..InputEditorStyle::default() }
}

pub(super) fn heading(text: String) -> Div {
    div().mb(px(7.0)).text_color(c("accent")).font_weight(FontWeight::BOLD).text_size(em(0.82)).child(ui::shape::spaced(&text, 0.18, em(0.82)))
}

/// A line that types itself once, as at a console: `wait` ms, then its letters in 0.7 s.
pub(super) fn typed(id: &'static str, text: String, color: Hsla, wait: f32) -> impl IntoElement {
    let total = wait + 700.0;
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).chain([text.len()]).collect();
    div().mb(px(3.0)).whitespace_nowrap().text_color(color).with_animation(id, Animation::new(Duration::from_millis(total as u64)), move |line, at| {
        let shown = ends[((at * total - wait).max(0.0) / 700.0 * (ends.len() - 1) as f32).round() as usize];
        line.child(StyledText::new(text.clone()).with_highlights([(shown..text.len(), HighlightStyle { color: Some(transparent_black()), ..Default::default() })]))
    })
}

impl Welcome {
    pub(super) fn say_line(&self, cx: &App) -> Div {
        let (tone, text) = self.say.clone().unwrap_or((Tone::Plain, String::new()));
        let (color, mark) = match tone {
            Tone::Plain => (c("dim"), ""),
            Tone::Ok => (c("green"), "✓ "),
            Tone::Bad => (c("red"), "✕ "),
            Tone::Wait => (c("dim"), ""),
        };
        // The three dots after a wait come one by one, 0 to 3 of them, four steps in 1.2 s (cloud.css `hk-dots`).
        let dots = (tone == Tone::Wait && !text.is_empty()).then(|| {
            let calm = cx.reduce_motion();
            div().flex().children((0..3usize).map(move |i| {
                let dot = div().child(".");
                if calm {
                    return dot.into_any_element();
                }
                dot.with_animation(("hk-dot", i), Animation::new(Duration::from_millis(1200)).repeat().with_max_fps(10.0), move |d, k| d.opacity(if ((k * 4.0) as usize) > i { 1.0 } else { 0.0 })).into_any_element()
            }))
        });
        div().min_h(em(1.4)).flex().text_color(color).child(div().min_w_0().child(if text.is_empty() { String::new() } else { format!("{mark}{text}") })).children(dots)
    }

    pub(super) fn hint(&self, text: impl Into<SharedString>, flash: bool) -> Div {
        div().mt(px(6.0)).text_color(if flash { c("amber") } else { c("dim") }).text_size(em(0.9)).child(text.into())
    }

    /// A sentence with words in it that act: `{mark}` in the text becomes the label, clickable.
    pub(super) fn linked(&self, id: &'static str, key: &str, links: Vec<(&str, String, Box<dyn Fn(&mut Window, &mut App)>)>) -> AnyElement {
        let params: Vec<(&str, &str)> = links.iter().map(|(mark, label, _)| (*mark, label.as_str())).collect();
        let text = tp(key, &params);
        let mut marks = Vec::new();
        let mut ranges: Vec<Range<usize>> = Vec::new();
        let mut actions = Vec::new();
        for (_, label, act) in links {
            if let Some(at) = text.find(&label) {
                ranges.push(at..at + label.len());
                marks.push((at..at + label.len(), HighlightStyle { color: Some(c("accent-soft")), underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(c("accent-soft")), wavy: false }), ..Default::default() }));
                actions.push(act);
            }
        }
        InteractiveText::new(id, StyledText::new(text).with_highlights(marks)).on_click(ranges, move |i, window, cx| actions[i](window, cx)).into_any_element()
    }

    pub(super) fn field(&self, prompt: &'static str, input: &Entity<InputState>, count: Option<String>, window: &Window, cx: &App) -> Div {
        let focused = input.read(cx).focus_handle(cx).contains_focused(window, cx);
        let empty = input.read(cx).value().is_empty();
        div()
            .flex()
            .items_center()
            .gap(px(9.0))
            .h(px(44.0))
            .mt(px(12.0))
            .mb(px(6.0))
            .px(px(12.0))
            .border_1()
            .border_color(if focused { c("accent") } else { ca("accent", 0.4) })
            .bg(black().opacity(0.42))
            .when(focused, |d| d.shadow(vec![BoxShadow { color: ca("accent", 0.35), offset: point(px(0.0), px(0.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false }, BoxShadow { color: ca("accent", 0.1), offset: point(px(0.0), px(0.0)), blur_radius: px(14.0), spread_radius: px(0.0), inset: true }]))
            .child(div().text_color(c("accent")).font_weight(FontWeight::BOLD).child(prompt))
            // `.hk-input::placeholder`: dim2 and regular, where what is typed is bold.
            .child(div().flex_1().min_w_0().text_size(px(18.0)).font_weight(if empty { FontWeight::NORMAL } else { FontWeight::BOLD }).text_color(if empty { c("dim2") } else { c("hi") }).child(Input::new(input)))
            .children(count.map(|n| div().text_color(c("dim")).text_size(em(0.9)).child(n)))
    }

    pub(super) fn way(&self, id: &'static str, glyph: AnyElement, title: String, sub: String, cx: &mut Context<Self>, go: fn(&mut Self, &mut Window, &mut Context<Self>)) -> Stateful<Div> {
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(13.0))
            .w_full()
            .min_h(px(54.0))
            .px(px(14.0))
            .py(px(8.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(ca("accent", 0.4))
            .bg(ca("accent", 0.06))
            .cursor_pointer()
            .aria_label(format!("{title}. {sub}"))
            .hover(|s| s.border_color(c("accent")).bg(ca("accent", 0.15)).shadow(vec![BoxShadow { color: ca("accent", 0.32), offset: point(px(0.0), px(0.0)), blur_radius: px(16.0), spread_radius: px(0.0), inset: false }]))
            .on_click(cx.listener(move |this, _, window, cx| go(this, window, cx)))
            .child(div().flex_none().w(px(18.0)).flex().justify_center().text_color(c("accent")).child(glyph))
            .child(div().flex().flex_col().gap(px(3.0)).min_w_0().child(div().text_color(c("hi")).text_size(em(1.15)).font_weight(FontWeight::BOLD).child(title)).child(div().text_color(c("dim")).text_size(em(0.95)).child(sub)))
    }

    pub(super) fn back_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        pk_button("w-back", t("cloud.welcome.back"), false).on_click(cx.listener(|this, _, window, cx| this.go(Step::Pick, window, cx)))
    }
}
