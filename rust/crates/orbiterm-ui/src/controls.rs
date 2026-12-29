//! Buttons, switches and the other controls the screens are made of.

use super::{c, ca, em, hair, icon, icons, line, menu, one_line};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::InputState;

#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    /// A frame only.
    Plain,
    /// The one thing to do here.
    Main,
    /// Stops or deletes something.
    Danger,
    /// Text alone, for the lesser choice.
    Quiet,
}

/// A button with a text. Give it `.on_click`, and `.child(icon(…))` for an icon after it.
pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>, look: Look) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(em(0.5))
        .h(em(2.2))
        .px(em(0.95))
        .rounded(em(0.4))
        .border_1()
        .map(|d| d.cursor(super::shape::pointer()))
        .whitespace_nowrap()
        .aria_label(label.clone())
        .map(|d| match look {
            Look::Plain => d.border_color(ca("accent", 0.4)).text_color(c("txt")).hover(|s| s.border_color(c("accent-soft")).text_color(c("hi"))),
            Look::Main => d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD).hover(|s| s.bg(c("accent-soft"))),
            Look::Danger => d.border_color(ca("red", 0.7)).text_color(c("red")).hover(|s| s.border_color(c("red")).bg(ca("red", 0.12))),
            Look::Quiet => d.border_color(transparent_black()).text_color(c("accent-soft")).hover(|s| s.bg(ca("accent", 0.1)).text_color(c("hi"))),
        })
        .child(label)
}

/// How a button that can't be used now looks; leave out its `on_click`.
pub fn off(button: Stateful<Div>) -> Stateful<Div> {
    button.opacity(0.4).cursor_not_allowed()
}

/// On or off. `change` gets the new state.
pub fn switch(id: impl Into<ElementId>, on: bool, label: impl Into<SharedString>, change: impl Fn(bool, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .flex_none()
        .w(em(2.7))
        .h(em(1.5))
        .rounded_full()
        .border_1()
        .cursor_pointer()
        .aria_label(label.into())
        .border_color(if on { c("accent") } else { ca("accent", 0.35) })
        .bg(if on { c("accent") } else { black().opacity(0.3) })
        .child(div().absolute().top(em(0.14)).left(if on { em(1.34) } else { em(0.16) }).size(em(1.06)).rounded_full().bg(if on { c("ink") } else { c("txt3") }))
        .on_click(move |_, window, cx| change(!on, window, cx))
}

/// A choice of a few, side by side.
pub fn segments<T: Clone + PartialEq + 'static>(id: &'static str, now: &T, all: &[(T, SharedString)], pick: impl Fn(&T, &mut Window, &mut App) + 'static) -> Div {
    let pick = std::rc::Rc::new(pick);
    div().flex().flex_none().p(em(0.15)).rounded(em(0.4)).border_1().border_color(hair()).bg(black().opacity(0.22)).children(all.iter().enumerate().map(|(i, (value, label))| {
        let (value, pick, on) = (value.clone(), pick.clone(), value == now);
        div()
            .id((id, i))
            .px(em(0.8))
            .py(em(0.25))
            .rounded(em(0.3))
            .cursor_pointer()
            .whitespace_nowrap()
            .aria_label(label.clone())
            .map(|d| if on { d.bg(ca("accent", 0.26)).text_color(c("hi")).font_weight(FontWeight::SEMIBOLD) } else { d.text_color(c("txt3")).hover(|s| s.text_color(c("hi"))) })
            .child(label.clone())
            .on_click(move |_, window, cx| pick(&value, window, cx))
    }))
}

/// A choice of many: shows the one picked, and the rest in a menu under it.
pub struct Select {
    options: Vec<(SharedString, SharedString)>,
    /// Drawn as the browser draws its own `<select>`.
    native: bool,
    pub value: SharedString,
    label: SharedString,
    menu: Option<(Entity<menu::Menu>, Subscription)>,
    at: Bounds<Pixels>,
}

/// The picked option's id.
pub struct Picked(pub SharedString);
impl EventEmitter<Picked> for Select {}

impl Select {
    /// `options`: id and what it says. `label` names the choice for VoiceOver.
    pub fn new(options: Vec<(SharedString, SharedString)>, value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Select { options, native: false, value: value.into(), label: label.into(), menu: None, at: Bounds::default() }
    }

    /// As a page's own `<select>` is: as wide as its longest option, with the browser's arrows, and on the Mac the system's menu.
    pub fn native(mut self) -> Self {
        self.native = true;
        self
    }

    pub fn set(&mut self, options: Vec<(SharedString, SharedString)>, value: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.options = options;
        self.value = value.into();
        cx.notify();
    }

    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let items = self
            .options
            .iter()
            .map(|(id, text)| {
                let (this, id, on) = (this.clone(), id.clone(), *id == self.value);
                let pick = move |_: &mut Window, cx: &mut App| {
                    let _ = this.update(cx, |s, cx| {
                        s.value = id.clone();
                        cx.emit(Picked(id.clone()));
                        cx.notify();
                    });
                };
                if self.native { menu::Item::choice(text.clone(), "", on, pick) } else { menu::Item::new(format!("{} {text}", if on { "✓" } else { " " }), pick) }
            })
            .collect();
        let under = point(self.at.left(), self.at.bottom() + px(3.0));
        let menu = if self.native { menu::Menu::mac_system(items, under, window, cx) } else { menu::Menu::open(items, under, window, cx) };
        let gone = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, gone));
        cx.notify();
    }

    /// The browser's own control: `padding: 0 10px` and its room for the arrows, which WebKit counts in and Chromium adds.
    fn plain(&self, d: Stateful<Div>, shown: SharedString, window: &Window) -> Stateful<Div> {
        let mut font = window.text_style().font();
        (font.family, font.weight) = (super::shape::sans(), FontWeight::MEDIUM);
        let size = super::pt(13.0).to_pixels(window.rem_size());
        let wide = |text: &SharedString| {
            let run = TextRun { len: text.len(), font: font.clone(), color: black(), background_color: None, underline: None, strikethrough: None };
            window.text_system().shape_line(text.clone(), size, &[run], None).width
        };
        let longest = self.options.iter().map(|(_, text)| wide(text)).fold(px(0.0), Pixels::max);
        let (before, after, arrows) = if cfg!(target_os = "macos") { (8.0, 22.0, ARROWS) } else { (14.0, 29.0, ARROW) };
        let one = super::pt(1.0).to_pixels(window.rem_size());
        d.h(super::pt(32.0))
            .w((longest.ceil() + one * (before + after) + px(2.0)).min(one * 240.0))
            .pl(super::pt(before))
            .pr(super::pt(after))
            .rounded(super::pt(7.0))
            .border_color(ca("accent", 0.45))
            .text_color(c("txt"))
            .font_family(super::shape::sans())
            .font_weight(FontWeight::MEDIUM)
            .text_size(super::pt(13.0))
            .line_height(relative(1.0))
            .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
            // Clipped where it is too long, not shortened with dots.
            .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().child(shown))
            .child(svg().data(arrows.as_bytes()).absolute().right(super::pt(5.0)).size(super::pt(9.0)).text_color(c("txt")))
    }
}

/// The arrows of a `<select>`, as WebKit and Chromium draw them.
const ARROWS: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-4.5 -5.5 9 11" fill="none" stroke="#000" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M-2.950-1.700 0-4.500 2.950-1.700M-2.950 1.700 0 4.500 2.950 1.700"/></svg>"##;
const ARROW: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="-4.500 -4.500 9 9" fill="none" stroke="#000" stroke-width="1.500"><path d="M-4-2 0 2 4-2"/></svg>"##;

impl Render for Select {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.options.iter().find(|(id, _)| *id == self.value).map_or_else(|| self.value.clone(), |(_, text)| text.clone());
        let this = cx.weak_entity();
        div()
            .id("select")
            .relative()
            .flex()
            .items_center()
            .border_1()
            .map(|d| d.cursor(super::shape::pointer()))
            .role(Role::ComboBox)
            .aria_label(format!("{}: {shown}", self.label))
            .tab_index(0)
            .focus_visible(|s| s.border_color(c("hi")))
            .on_click(cx.listener(|this, _, window, cx| this.open(window, cx)))
            .map(|d| {
                if self.native {
                    return self.plain(d, shown, window);
                }
                d.gap(em(0.6))
                    .h(em(2.2))
                    .px(em(0.75))
                    .min_w(em(10.0))
                    .rounded(em(0.4))
                    .border_color(ca("accent", 0.35))
                    .bg(black().opacity(0.22))
                    .hover(|s| s.border_color(c("accent-soft")))
                    .child(one_line(shown).flex_1().text_color(c("hi")))
                    .child(icon(icons::CHEVRON_DOWN, 0.85, c("txt3")))
            })
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = this.update(cx, |s, _| s.at = bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}

/// A line of settings: what it is and what it does at the left, its control at the right.
pub fn row(title: impl Into<SharedString>, hint: impl Into<SharedString>, control: impl IntoElement) -> Div {
    let hint = hint.into();
    div()
        .flex()
        .items_center()
        .gap(em(1.5))
        .py(em(0.75))
        .border_b_1()
        .border_color(hair())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().text_color(c("hi")).child(title.into()))
                .when(!hint.is_empty(), |d| d.child(div().mt(em(0.15)).text_color(c("txt3")).text_size(em(0.92)).child(hint))),
        )
        .child(div().flex_none().child(control))
}

/// A part's heading inside a page.
pub fn heading(text: impl Into<SharedString>) -> Div {
    div().pt(em(1.6)).pb(em(0.5)).text_color(c("accent-soft")).font_weight(FontWeight::BOLD).text_size(em(1.05)).child(text.into())
}

/// A small label with a colour of its own ("WORKING", "NEW").
pub fn pill(text: impl Into<SharedString>, color: Hsla) -> Div {
    div().flex_none().px(em(0.45)).border_1().border_color(color).text_color(color).text_size(em(0.82)).child(text.into())
}

/// How far something is, 0 to 1.
pub fn meter(share: f32, color: Hsla) -> Div {
    div().h(px(5.0)).w_full().bg(white().opacity(0.07)).child(div().h_full().w(relative(share.clamp(0.0, 1.0))).bg(color))
}

/// A picture from the web in a circle, the first letter of the name until it is there.
pub fn avatar(url: Option<&str>, name: &str, size: f32, cx: &mut App) -> Div {
    // Twice the size on the screen's points, at the app's largest text.
    let picture = url.and_then(|u| crate::pictures::picture(u, (size * 32.0) as u32, cx));
    let letter = name.chars().next().map(|l| l.to_uppercase().to_string()).unwrap_or_default();
    let first = div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .text_color(c("accent-soft"))
        .text_size(em(size * 0.45))
        .font_weight(FontWeight::BOLD)
        .child(letter);
    div()
        .relative()
        .flex_none()
        .size(em(size))
        .rounded_full()
        .overflow_hidden()
        .bg(ca("accent", 0.16))
        .child(first)
        .when_some(picture, |d, p| d.child(img(p).absolute().inset_0().size_full().rounded_full().object_fit(ObjectFit::Cover)))
}

/// What stands where a list has nothing: an icon, a title, a sentence.
pub fn empty(svg_text: &'static str, title: impl Into<SharedString>, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(em(0.6))
        .p(em(2.0))
        .text_center()
        .child(icon(svg_text, 2.6, ca("accent", 0.8)))
        .child(div().text_color(c("hi")).font_weight(FontWeight::BOLD).text_size(em(1.2)).child(title.into()))
        .child(div().max_w(em(34.0)).text_color(c("txt3")).child(text.into()))
}

/// A page's body: a scrolling column, no wider than text reads well.
pub fn column(id: impl Into<ElementId>, scroll: &ScrollHandle, width: f32) -> (Stateful<Div>, Div) {
    let outer = div().id(id).size_full().overflow_y_scroll().track_scroll(scroll).flex().flex_col().items_center();
    let inner = div().w_full().max_w(em(width)).px(em(2.0)).pb(em(3.0));
    (outer, inner)
}

/// The end of a search field with something in it: the x that empties it, as each system's browser draws its own.
pub fn search_clear(field: &Entity<InputState>, cx: &App) -> Option<Stateful<Div>> {
    const ROUND: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14"><mask id="x"><path fill="#fff" d="M0 0h14v14H0z"/><path stroke="#000" stroke-width="1.1" stroke-linecap="round" d="m4.500 4.500 5 5M9.500 4.500l-5 5"/></mask><circle cx="7" cy="7" r="7" mask="url(#x)"/></svg>"##;
    const PLAIN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14"><path stroke="#000" stroke-width="1.6" d="m3 3 8 8M11 3l-8 8"/></svg>"##;
    let (svg_text, color) = if cfg!(windows) { (PLAIN, c("txt3")) } else { (ROUND, rgb(0x434343).into()) };
    let (field, side) = (field.clone(), super::scope::cpx(14.0));
    (!field.read(cx).value().is_empty()).then(|| {
        div()
            .id("search-clear")
            .flex_none()
            .size(side)
            .cursor_default()
            .role(Role::Button)
            .aria_label(orbiterm_base::t("chats.search.clear"))
            .child(svg().data(svg_text.as_bytes()).size_full().text_color(color))
            .on_click(move |_, window, cx| {
                field.update(cx, |s, cx| {
                    s.replace_all("", window, cx);
                    s.focus(window, cx);
                })
            })
    })
}

/// A line around a box that belongs together.
pub fn card() -> Div {
    div().p(em(1.0)).rounded(em(0.5)).border_1().border_color(line()).bg(c("panel"))
}
