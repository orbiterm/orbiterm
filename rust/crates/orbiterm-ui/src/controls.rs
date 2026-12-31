//! Buttons, the choice of one of many, and the other controls the screens are made of.

use super::hand::{self, Looks};
use super::{c, ca, em, icon, icons, menu, one_line};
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
            Look::Quiet => d.border_color(transparent_black()).text_color(c("accent-soft")).hover(|s| s.bg(hand::touch(0.1)).text_color(c("hi"))),
        })
        .when(hand::own(), |d| match look {
            Look::Plain => d.text_color(c("txt2")).as_key().hover(|s| s.as_key_over()),
            Look::Main => d.as_main_key().hover(|s| s.as_main_key_over()),
            Look::Danger => d.as_key().hover(|s| s.bg(ca("red", 0.12))),
            Look::Quiet => d,
        })
        .child(label)
}

/// How a button that can't be used now looks; leave out its `on_click`.
pub fn off(button: Stateful<Div>) -> Stateful<Div> {
    button.opacity(0.4).cursor_not_allowed()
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
            .when(hand::own(), |d| d.border_color(super::line()).as_field())
            .hover(|s| s.border_color(hand::on()).text_color(c("hi")))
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
                    .as_field()
                    .hover(|s| s.border_color(if hand::own() { hand::on() } else { c("accent-soft") }))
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
        .child(div().text_color(hand::heading(c("hi"))).font_weight(FontWeight::BOLD).text_size(em(1.2)).child(title.into()))
        .child(div().max_w(em(34.0)).text_color(c("txt3")).child(text.into()))
}

/// The tick box a page has from its browser (`accent-color: var(--accent)`): WebKit's on the Mac, Chromium's on Windows, each with
/// its own way to keep the tick seen on a light accent. `u` makes a length of css pixels.
pub fn page_check(on: bool, u: impl Fn(f32) -> Pixels) -> Div {
    if let Some(check) = hand::check(on) {
        return check;
    }
    const WEBKIT: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12" fill="none" stroke="#000" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 6.400 5.250 8.900 9 3.500"/></svg>"##;
    const CHROMIUM: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 13 13" fill="none" stroke="#000" stroke-width="1.9"><path d="M2.700 6.900 5.250 9.300 10.400 2.700"/></svg>"##;
    let win = cfg!(windows);
    let (side, corner) = if win { (13.0, 2.0) } else if on { (12.0, 3.5) } else { (11.0, 3.2) };
    let margin = (16.0 - side) / 2.0;
    let d = div().flex_none().size(u(side)).rounded(u(corner));
    let d = if win { d.m(u(3.0)).ml(u(4.0)) } else { d.mx(u(margin)).my(u(margin - 2.0)) };
    if !on {
        return d.bg(white()).border_1().border_color(rgb(if win { 0x767676 } else { 0x8a8a8a }));
    }
    let mut ground = Rgba::from(c("accent"));
    let linear = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let bright = 0.2126 * linear(ground.r) + 0.7152 * linear(ground.g) + 0.0722 * linear(ground.b);
    let mut ink = white();
    if win && 1.05 / (bright + 0.05) < 3.0 {
        ink = rgb(0x3b3b3b).into();
    } else if !win && bright > 0.5 {
        let k = (0.5 / bright).powf(1.0 / 2.25);
        ground = Rgba { r: ground.r * k, g: ground.g * k, b: ground.b * k, a: ground.a };
    }
    d.bg(ground).child(svg().data(if win { CHROMIUM } else { WEBKIT }.as_bytes()).size_full().text_color(ink))
}

/// The end of a search field with something in it: the x that empties it, as each system's browser draws its own.
pub fn search_clear(field: &Entity<InputState>, cx: &App) -> Option<Stateful<Div>> {
    const ROUND: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14"><mask id="x"><path fill="#fff" d="M0 0h14v14H0z"/><path stroke="#000" stroke-width="1.1" stroke-linecap="round" d="m4.500 4.500 5 5M9.500 4.500l-5 5"/></mask><circle cx="7" cy="7" r="7" mask="url(#x)"/></svg>"##;
    const PLAIN: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 14 14"><path stroke="#000" stroke-width="1.6" d="m3 3 8 8M11 3l-8 8"/></svg>"##;
    let (svg_text, color) = if hand::own() { (PLAIN, c("red")) } else if cfg!(windows) { (PLAIN, c("txt3")) } else { (ROUND, rgb(0x434343).into()) };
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
