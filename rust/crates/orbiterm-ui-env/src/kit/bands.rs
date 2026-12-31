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
        Tone::Danger => hand::either(c("red-soft"), c("red")),
    };
    let edge = if info { hand::either(hair(), orbiterm_ui::line()) } else { ca(tint, if tone == Tone::Danger { 0.34 } else { 0.3 }) };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.75))
        .pl(inside(0.5))
        .pr(inside(0.375))
        .py(inside(0.375))
        .min_h(r(if info { 2.25 } else { 2.75 }))
        .rounded(r(0.75))
        .border_1()
        .map(|d| {
            if hand::own() {
                // A line in its colour at its left, and one under it.
                let side = div().absolute().left(px(-1.0)).top(px(-1.0)).bottom(px(-1.0)).w(px(2.0)).bg(edge.opacity(1.0));
                return d.relative().border_color(transparent_black()).child(side).child(hand::dashes().absolute().left_0().bottom(px(-1.0)));
            }
            d.border_color(edge).bg(if info { ca("deep", 0.35) } else { ca(tint, 0.08) })
        })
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

fn half(id: ElementId, label: String, on: f32) -> Stateful<Div> {
    let own = hand::own();
    div()
        .id(id)
        .aria_label(label.clone())
        .flex()
        .items_center()
        .h(r(1.625))
        .px(r(0.75))
        .rounded_full()
        .text_size(r(0.75))
        .font_weight(if own && on == 0.0 { FontWeight::NORMAL } else { FontWeight::SEMIBOLD })
        .text_color(if own { c("txt2") } else { mix(c("txt"), c("ink"), on) })
        .when(on > 0.0, |d| if own { d.text_color(hand::on()).as_chosen_word() } else { d.bg(down(c("accent-soft").opacity(on), c("accent").opacity(on))) })
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .child(label)
}

fn pressable(half: Stateful<Div>, f: impl Fn(&mut Window, &mut App) + 'static) -> Stateful<Div> {
    half.cursor(shape::pointer()).tab_index(0).focus_visible(|s| s.bg(hand::touch(0.3))).on_click(move |_, window, cx| f(window, cx))
}

fn halves() -> Div {
    if hand::own() {
        return div().flex().flex_none().border_1().border_color(hair2());
    }
    div().flex().flex_none().p(inside(0.125)).rounded_full().border_1().border_color(hair2()).bg(ca("deep", 0.45))
}

/// The second half behind a line, where the two stand in one box.
fn parted(half: Stateful<Div>, second: bool) -> Stateful<Div> {
    half.when(second && hand::own(), |d| d.border_l_1().border_color(hair()))
}

/// Two answers of the same weight in one capsule: "Theirs | Mine".
pub fn pair(id: usize, first: (String, impl Fn(&mut Window, &mut App) + 'static), second: (String, impl Fn(&mut Window, &mut App) + 'static)) -> Div {
    let half = |which: &'static str, label: String| half((which, id).into(), label, 0.0).role(accesskit::Role::Button).hover(|s| s.bg(hand::touch(0.18)).text_color(hand::either(c("hi"), hand::on())));
    halves().child(pressable(half("pair-a", first.0), first.1)).child(pressable(parted(half("pair-b", second.0), true), second.1))
}

/// Theirs or mine for one name, the chosen one lit: `second` says which. `off`: it can't be changed now.
pub fn either(id: impl Into<ElementId>, label: String, words: [String; 2], second: bool, off: bool, pick: impl Fn(bool, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let pick = Rc::new(pick);
    halves().id(id).role(accesskit::Role::RadioGroup).aria_label(label).children(words.into_iter().enumerate().map(|(i, word)| {
        let (this, pick) = (i == 1, pick.clone());
        turning_on(("either-light", i), this == second, Move::InOut(0.12), move |on, _| {
            let half = parted(half(("either", i).into(), word, on), this).role(accesskit::Role::RadioButton).aria_toggled(toggled(this == second));
            if off { half.into_any_element() } else { pressable(half, move |window, cx| pick(this, window, cx)).into_any_element() }
        })
    }))
}
