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
        .children(count.map(|n| tally(&n, 0.02)))
        .child(div().flex_1().when(rule, |d| d.h(px(1.0)).bg(hair())))
}

/// What stands beside a section's letters, with `by` em between its own.
pub fn tally(text: &str, by: f32) -> Div {
    div().flex_none().text_size(r(0.6875)).font_weight(FontWeight::MEDIUM).text_color(c("dim")).child(shape::spaced(text, by, r(0.6875)))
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
        .shadow(edges(ca("hi", 0.07), 0.0))
        .children(rows.into_iter().enumerate().map(|(i, row)| div().when(i > 0, |d| d.border_t_1().border_color(hair())).child(row)))
}

/// A tick box or a radio, `on` 0 to 1: grey, and at 1 a glint on the accent.
fn mark(on: f32, off: Hsla) -> Div {
    let on = on.min(1.0);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(r(1.125))
        .border(px(1.5 - 0.5 * on))
        .border_color(mix(c("dim"), white().opacity(0.25), on))
        .bg(mix(off, c("accent"), on))
}

/// A tick box; the row around it, which has an id, is what is pressed. The check pops in.
pub fn tick(on: bool, round: bool) -> impl IntoElement {
    turning_on("tick", on, Move::InOut(0.12), move |lit, _| {
        mark(lit, ca("deep", 0.5))
            .map(|d| if round { d.rounded_full() } else { d.rounded(r(0.3125)) })
            .child(turning_on("check", on, Move::Pop(0.22), move |k, _| {
                if lit > 0.0 { ic(icons::CHECK_HEAVY, 0.75 * (0.6 + 0.4 * k), c("ink")).opacity(lit).into_any_element() } else { Empty.into_any_element() }
            }))
            .into_any_element()
    })
}

pub fn radio(on: bool) -> impl IntoElement {
    turning_on("radio", on, Move::Pop(0.22), |k, _| {
        mark(k, c("accent").opacity(0.0)).rounded_full().when(k > 0.0, |d| d.child(div().size(r(0.5 * k)).rounded_full().bg(c("ink")))).into_any_element()
    })
}

pub fn toggled(on: bool) -> accesskit::Toggled {
    if on { accesskit::Toggled::True } else { accesskit::Toggled::False }
}

/// A search field: a magnifier, the words, and the key that brings one there while it is empty. `here`: the keyboard is in it.
pub fn search(input: gpui_base::input::Input, hint: Option<String>, here: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(r(0.5))
        .h(r(2.0))
        .px(r(0.75))
        .rounded(r(0.625))
        .border_1()
        .border_color(if here { ca("accent", 0.6) } else { hair2() })
        .when(here, |d| d.shadow(vec![BoxShadow { spread_radius: px(3.0), ..shade(ca("accent", 0.18), 0.0, 0.0) }]))
        .bg(ca("deep", 0.45))
        .font_family(sans())
        .text_size(r(0.8125))
        .text_color(c("hi"))
        .child(ic(icons::LOOK, os(0.75, 0.8125), c("txt3")))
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
        .relative()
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
        .map(|d| if on { d.bg(chosen()).shadow(vec![shade(ca("accent", 0.14), 0.0, 1.25)]) } else { d.bg(ca("txt", 0.045)).child(under(more(ca("txt", 0.045), ca("txt", 0.08)), 0.6875).edge(more(hair(), hair2()))) })
        .cursor(shape::pointer())
        .tab_index(0)
        .focus_visible(focused)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |_, window, cx| pick(window, cx))
        .child(face)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(orbiterm_ui::one_line(p.name.clone()).text_size(r(0.8125)).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")))
                .children(tag.map(|tag| div().pt(r(0.125)).font_family(mono()).font_weight(FontWeight::MEDIUM).text_size(r(0.6875)).text_color(c("txt3")).child(tag))),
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
    let at = all.iter().position(|(value, ..)| value == now).unwrap_or(0);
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
        .bg(ca("glass-top", 0.6))
        .shadow([edges(ca("hi", 0.12), 0.0), vec![shade(black().opacity(0.22), 0.25, 1.0)]].concat())
        .font_family(sans())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(r(if small { 0.75 } else { 0.8125 }))
        .when(off, |d| d.opacity(0.42))
        .child(div().relative().flex().child(thumb(at, all.len())).children(all.into_iter().enumerate().map(|(i, (value, word, n))| {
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
                .px(r(if small { 0.75 } else { 1.0625 }))
                .rounded_full()
                .border_1()
                .border_color(transparent_black())
                .whitespace_nowrap()
                .text_color(if on { c("hi") } else { c("txt2") })
                .when(cfg!(windows) && !on && !off, |d| d.hover(|s| s.text_color(c("hi"))))
                .relative()
                .child({
                    div().flex().flex_col().h(px(0.0)).overflow_hidden().invisible().children(labels.iter().map(|(w, n)| {
                        div().flex().gap(r(0.375)).whitespace_nowrap().child(w.clone()).children(n.map(|n| div().font_weight(FontWeight::MEDIUM).child(n.to_string())))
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
                        .children(n.map(|n| div().font_weight(FontWeight::MEDIUM).text_color(if on { c("accent-pale") } else { c("txt3") }).child(n.to_string()))),
                )
                .when(!off, |d| {
                    d.cursor(shape::pointer())
                        .tab_index(0)
                        .focus_visible(focused)
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(move |_, window, cx| pick(&value, window, cx))
                })
        })))
}

/// What lies under the chosen one of `n` segments as wide as each other; it slides to the next.
fn thumb(at: usize, n: usize) -> impl IntoElement {
    let how = os(Move::Spring(0.3), Move::Out(0.0));
    moving("thumb", at as f32, how, move |at, _| {
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left(relative(at / n as f32))
            .w(relative(1.0 / n as f32))
            .rounded_full()
            .border_1()
            .border_color(ca("accent", 0.62))
            .bg(down(ca("accent", 0.48), ca("accent", 0.28)))
            .shadow([edges(white().opacity(0.2), 0.0), vec![shade(ca("accent", 0.2), 0.0, 1.0)]].concat())
            .into_any_element()
    })
}

/// "Are you sure" under what it is about: an icon, a question, what happens, Cancel and the answer.
#[derive(Clone)]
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
        // After a failure the Mac's answer keeps its words and gets the round arrow.
        let again = cfg!(target_os = "macos") && self.error.is_some();
        div()
            .flex()
            .items_center()
            .gap(r(0.75))
            .map(|d| if self.warm { d.px(inside(1.0)).py(inside(0.875)).rounded(r(0.75)).border_1().border_color(ca(tint, 0.3)).bg(ca(tint, 0.08)) } else { d.px(r(1.0)).pt(inside(0.875)).pb(r(0.875)).border_t_1().border_color(ca(tint, 0.3)).bg(down(ca(tint, 0.1), ca(tint, 0.05))) })
            .child(bubble(self.icon, tint, if self.warm { c("accent-soft") } else { c("red-soft") }))
            .child(
                div()
                    .id(("ask-words", self.id))
                    .role(gpui::Role::Group)
                    .aria_label(format!("{} {}", self.title, self.text))
                    .flex_1()
                    .min_w_0()
                    .child(div().pb(r(os(0.125, 0.0))).text_size(r(0.8125)).line_height(relative(os(16.0 / 13.0, 1.45))).font_weight(FontWeight::SEMIBOLD).text_color(c("hi")).child(self.title))
                    .child(spread(div(), 0.75, 15.0, 0.25, 1.4).text_color(c("txt2")).child(sentence(self.text)))
                    .children(self.error.map(|e| trouble(e).pt(r(os(0.375, 0.25))))),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(r(0.5))
                    .child(btn(("ask-no", self.id), t("env.kit.cancel"), Kind::Second, Size::Sm).off(busy).click(cancel))
                    .child({
                        let (step, words) = match self.busy {
                            Some(words) => (Step::Busy, words),
                            None => (if again { Step::Failed } else { Step::Idle }, self.button.clone()),
                        };
                        btn(("ask-yes", self.id), self.button, if self.warm { Kind::Primary } else { Kind::Confirm }, Size::Sm).step(step, words).click(go)
                    }),
            )
    }
}

type Press = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The place of a question under its row: it comes out from under it, and goes back there as it was.
#[derive(IntoElement)]
pub struct Asking {
    id: ElementId,
    ask: Option<Confirm>,
    dress: fn(Div) -> Div,
    cancel: Press,
    go: Press,
}

/// `dress`: what the caller adds to the question's box.
pub fn asking(id: impl Into<ElementId>, ask: Option<Confirm>, dress: fn(Div) -> Div, cancel: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static, go: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Asking {
    Asking { id: id.into(), ask, dress, cancel: Box::new(cancel), go: Box::new(go) }
}

impl RenderOnce for Asking {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Asking { id, ask, dress, cancel, go } = self;
        let last = window.use_keyed_state(ElementId::NamedChild(std::sync::Arc::new(id.clone()), "last".into()), cx, |_, _| None::<Confirm>);
        let open = ask.is_some();
        if open {
            last.update(cx, |last, _| *last = ask);
        }
        let shown = last.read(cx).clone();
        fold(id, open, Move::Out(0.24), Opens::Slides, move |_| {
            let Some(shown) = shown else { return Empty.into_any_element() };
            // On its way out it does nothing more.
            dress(shown.draw(cancel, move |ev, window, cx| if open { go(ev, window, cx) })).into_any_element()
        })
    }
}

/// An icon on a round wash of its colour.
pub fn bubble(svg: &'static str, tint: &str, color: Hsla) -> Div {
    div().flex().flex_none().items_center().justify_center().size(r(1.75)).rounded_full().bg(ca(tint, 0.16)).child(ic(svg, os(0.8125, 0.875), color))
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
