//! Lists and choosing: sections, cards, tick boxes, search, friends, segments, questions.
use super::*;

/// The capital letters above a part, with a count. `hot`: somebody waits for an answer. `rule`: a line to the end.
pub fn section(text: String, count: Option<String>, hot: bool, rule: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(r(0.5))
        .text_size(r(0.6875))
        .when(hot, |d| d.child(div().flex_none().size(r(0.375)).rounded_full().bg(c("accent")).shadow(vec![glow(0.9, 8.0, 0.0)])))
        .child(div().flex_none().font_weight(FontWeight::BOLD).text_color(if hot { c("accent-soft") } else { c("txt3") }).child(shape::spaced(&shape::upper(&text), 0.1, r(0.6875))))
        .children(count.map(|n| div().flex_none().text_color(c("dim")).child(shape::spaced(&n, 0.02, r(0.6875)))))
        .child(div().flex_1().when(rule, |d| d.h(px(1.0)).bg(hair())))
}

/// The corners of a `card`'s first and last row that are filled: a box doesn't cut its rows to its own round corners.
pub fn ends<E: Styled>(row: E, first: bool, last: bool) -> E {
    let row = if first { row.rounded_t(r(0.8125)) } else { row };
    if last { row.rounded_b(r(0.8125)) } else { row }
}

/// A list in one box, a hairline between its rows.
pub fn card(rows: Vec<AnyElement>) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(r(0.875))
        .overflow_hidden()
        .border_1()
        .border_color(hair())
        .bg(ca("txt", 0.045))
        .children(rows.into_iter().enumerate().map(|(i, row)| div().when(i > 0, |d| d.border_t_1().border_color(hair())).child(row)))
}

/// A tick box; the row around it is what is pressed.
pub fn tick(on: bool, round: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(1.125))
        .map(|d| if round { d.rounded_full() } else { d.rounded(r(0.3125)) })
        .border(px(1.5))
        .border_color(if on { c("accent") } else { c("dim") })
        .bg(if on { c("accent") } else { ca("deep", 0.5) })
        .when(on, |d| d.child(ic(icons::CHECK, 0.75, c("ink"))))
}

pub fn radio(on: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(1.125))
        .rounded_full()
        .border(px(1.5))
        .border_color(if on { c("accent") } else { c("dim") })
        .when(on, |d| d.bg(c("accent")).child(div().size(r(0.5)).rounded_full().bg(c("ink"))))
}

pub fn toggled(on: bool) -> accesskit::Toggled {
    if on { accesskit::Toggled::True } else { accesskit::Toggled::False }
}

/// A search field: a magnifier, the words, and the key that brings one there while it is empty.
pub fn search(input: gpui_base::input::Input, hint: Option<String>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.5))
        .h(r(2.0))
        .px(r(0.75))
        .rounded(r(0.625))
        .border_1()
        .border_color(hair2())
        .bg(ca("deep", 0.45))
        .font_family(sans())
        .text_size(r(0.8125))
        .text_color(c("hi"))
        .child(ic(icons::LOOK, 0.8125, c("txt3")))
        .child(div().flex_1().min_w_0().child(input))
        .children(hint.map(|h| div().flex_none().text_size(r(0.6875)).font_weight(FontWeight::SEMIBOLD).text_color(c("dim")).child(h)))
}

/// A friend to pick: face, name, tag, a round tick.
pub fn friend(id: impl Into<ElementId>, p: &EnvPerson, on: bool, cx: &mut App, pick: impl Fn(&mut Window, &mut App) + 'static) -> impl IntoElement {
    let tag = ek::tag(p.tag);
    let label = tag.as_ref().map_or_else(|| p.name.clone(), |tag| format!("{} {tag}", p.name));
    let face = face(p, 2.0, cx);
    div()
        .id(id)
        .role(accesskit::Role::CheckBox)
        .aria_label(label)
        .aria_toggled(toggled(on))
        .flex()
        .min_w_0()
        .items_center()
        .gap(r(0.625))
        .pl(r(0.625))
        .pr(r(0.75))
        .h(r(3.25))
        .rounded(r(0.75))
        .border_1()
        .border_color(if on { ring() } else { hair() })
        .map(|d| if on { d.bg(chosen()) } else { d.bg(ca("txt", 0.045)).hover(|s| s.bg(ca("txt", 0.08)).border_color(hair2())) })
        .cursor(shape::pointer())
        .tab_index(0)
        .focus_visible(|s| s.border_color(c("hi")))
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| pick(window, cx))
        .child(face)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(orbiterm_ui::one_line(p.name.clone()).text_size(r(0.8125)).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")))
                .children(tag.map(|tag| div().font_family(mono()).text_size(r(0.6875)).text_color(c("txt3")).child(tag))),
        )
        .child(tick(on, true))
}

/// One of what `segments` offers: its value, its word, and how many there are.
pub type Seg<T> = (T, String, Option<usize>);

/// A choice of a few in one capsule, the chosen one lit. The shared kit's has no counts and other corners.
pub fn segments<T: Clone + PartialEq + 'static>(id: &'static str, label: String, now: &T, all: Vec<Seg<T>>, small: bool, off: bool, pick: impl Fn(&T, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let pick = Rc::new(pick);
    // Segments are one width (EnvEqualWidths, grid 1fr on the web page): each holds an unseen copy of every label, so the widest sets them all.
    let labels: Vec<(String, Option<usize>)> = all.iter().map(|(_, w, n)| (w.clone(), *n)).collect();
    div()
        .id(id)
        .role(accesskit::Role::TabList)
        .when(!label.is_empty(), |d| d.aria_label(label))
        .flex()
        .flex_none()
        .p(r(0.1875))
        .rounded_full()
        .border_1()
        .border_color(hair())
        .bg(ca("deep", 0.45))
        .font_family(sans())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(r(if small { 0.75 } else { 0.8125 }))
        .when(off, |d| d.opacity(0.42))
        .children(all.into_iter().enumerate().map(|(i, (value, word, n))| {
            let (on, pick) = (value == *now, pick.clone());
            div()
                .id((id, i))
                .role(accesskit::Role::Tab)
                .aria_label(word.clone())
                .aria_selected(on)
                .flex()
                .items_center()
                .justify_center()
                .gap(r(0.375))
                .h(r(if small { 1.5 } else { 1.875 }))
                .px(r(if small { 0.75 } else { 1.0 }))
                .rounded_full()
                .border_1()
                .border_color(if on { ca("accent", 0.62) } else { transparent_black() })
                .whitespace_nowrap()
                .text_color(if on { c("hi") } else { c("txt2") })
                .when(on, |d| d.bg(down(ca("accent", 0.48), ca("accent", 0.28))))
                .when(!on && !off, |d| d.hover(|s| s.text_color(c("hi")).bg(ca("txt", 0.05))))
                .relative()
                .child({
                    div().flex().flex_col().h(px(0.0)).overflow_hidden().invisible().children(labels.iter().map(|(w, n)| {
                        div().flex().gap(r(0.375)).whitespace_nowrap().child(w.clone()).children(n.map(|n| div().text_size(r(0.6875)).child(n.to_string())))
                    }))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(r(0.375))
                        .absolute()
                        .inset_0()
                        .child(word)
                        .children(n.map(|n| div().text_size(r(0.6875)).text_color(if on { c("accent-pale") } else { c("txt3") }).child(n.to_string()))),
                )
                .when(!off, |d| {
                    d.cursor(shape::pointer())
                        .tab_index(0)
                        .focus_visible(|s| s.border_color(c("hi")))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(move |_, window, cx| pick(&value, window, cx))
                })
        }))
}

/// "Are you sure" under what it is about: an icon, a question, what happens, Cancel and the answer.
pub struct Confirm {
    pub id: usize,
    pub icon: &'static str,
    pub title: String,
    pub text: String,
    pub button: String,
    /// Its warm look, for bringing something back; else red.
    pub warm: bool,
    pub busy: Option<String>,
    pub error: Option<String>,
}

impl Confirm {
    pub fn draw(self, cancel: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, go: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Div {
        let tint = if self.warm { "accent" } else { "red" };
        let busy = self.busy.is_some();
        div()
            .flex()
            .items_center()
            .gap(r(0.75))
            .px(r(1.0))
            .py(r(0.875))
            .map(|d| if self.warm { d.rounded(r(0.75)).border_1().border_color(ca(tint, 0.3)).bg(ca(tint, 0.08)) } else { d.border_t_1().border_color(ca(tint, 0.3)).bg(down(ca(tint, 0.1), ca(tint, 0.05))) })
            .child(bubble(self.icon, tint, if self.warm { c("accent-soft") } else { c("red-soft") }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().text_size(r(0.8125)).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")).child(self.title))
                    .child(div().text_size(r(0.75)).text_color(c("txt2")).child(self.text))
                    .children(self.error.map(|e| trouble(e).pt(r(0.25)))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(r(0.5))
                    .child(btn(("ask-no", self.id), t("env.kit.cancel"), Kind::Second, Size::Sm).off(busy).click(cancel))
                    .child({
                        let words = self.busy.unwrap_or_default();
                        btn(("ask-yes", self.id), self.button, if self.warm { Kind::Primary } else { Kind::Confirm }, Size::Sm).step(if busy { Step::Busy } else { Step::Idle }, words).click(go)
                    }),
            )
    }
}

/// An icon on a round wash of its colour.
pub fn bubble(svg: &'static str, tint: &str, color: Hsla) -> Div {
    div().flex().flex_none().items_center().justify_center().size(r(1.75)).rounded_full().bg(ca(tint, 0.16)).child(ic(svg, 0.875, color))
}

/// "1 file", "4 variables": what the catalog says for a number.
pub fn count(key: &str, n: usize) -> String {
    Msg::with(key, &[("count", n.to_string())]).render()
}

/// Names after each other as the language joins them: "Ada, Linus and Grace".
pub fn names(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => {
            let and = if orbiterm_base::i18n::lang() == "tr" { " ve " } else if first.len() > 1 { ", and " } else { " and " };
            format!("{}{and}{last}", first.join(", "))
        }
    }
}
