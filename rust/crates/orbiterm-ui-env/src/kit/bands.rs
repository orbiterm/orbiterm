//! Bands above a text and their buttons.
use super::*;

/// Something a screen says above its content: an icon, the words, and what can be done about it. warn: a choice to make;
/// info: quiet.
pub fn band(tone: Tone, svg: &'static str, words: Vec<AnyElement>, actions: Vec<AnyElement>) -> Div {
    let info = tone == Tone::Info;
    let tint = if tone == Tone::Danger { "red" } else { "amber" };
    let color = match tone {
        Tone::Info => c("txt3"),
        Tone::Warn => c("amber"),
        Tone::Danger => c("red-soft"),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.75))
        .pl(r(0.5))
        .pr(r(0.375))
        .py(r(0.375))
        .min_h(r(if info { 2.25 } else { 2.75 }))
        .rounded(r(0.75))
        .border_1()
        .border_color(if info { hair() } else { ca(tint, if tone == Tone::Danger { 0.34 } else { 0.3 }) })
        .bg(if info { ca("deep", 0.35) } else { ca(tint, 0.08) })
        .font_family(sans())
        .child(if info { div().flex().flex_none().items_center().justify_center().size(r(1.5)).child(ic(svg, 0.8125, color)) } else { bubble(svg, tint, color) })
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(r(0.4375))
                .text_size(r(if info { 0.75 } else { 0.8125 }))
                .text_color(if info { c("txt2") } else { c("txt") })
                .children(words),
        )
        .when(!actions.is_empty(), |d| d.child(div().flex().flex_none().items_center().gap(r(0.375)).children(actions)))
}

/// A band's words: two lines at most.
pub fn say(text: String) -> AnyElement {
    div().min_w_0().line_clamp(2).child(text).into_any_element()
}

/// Two answers of the same weight in one capsule: "Theirs | Mine".
pub fn pair(id: usize, first: (String, impl Fn(&mut Window, &mut App) + 'static), second: (String, impl Fn(&mut Window, &mut App) + 'static)) -> Div {
    let half = |which: &'static str, label: String| {
        div()
            .id((which, id))
            .role(accesskit::Role::Button)
            .aria_label(label.clone())
            .flex()
            .items_center()
            .h(r(1.625))
            .px(r(0.75))
            .rounded_full()
            .text_size(r(0.75))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("txt"))
            .cursor(shape::pointer())
            .tab_index(0)
            .focus_visible(|s| s.bg(ca("accent", 0.3)))
            .hover(|s| s.bg(ca("accent", 0.18)))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(label)
    };
    div()
        .flex()
        .flex_none()
        .p(r(0.125))
        .rounded_full()
        .border_1()
        .border_color(hair2())
        .bg(ca("deep", 0.45))
        .child(half("pair-a", first.0).on_click(move |_, window, cx| first.1(window, cx)))
        .child(half("pair-b", second.0).on_click(move |_, window, cx| second.1(window, cx)))
}
