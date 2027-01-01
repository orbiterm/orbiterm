//! What the layouts that come from Herdr share: its colour names in our themes, its buttons by their sizes, a key's cap, an
//! agent's state mark, a folder's mark, a menu's rows. The numbers are Herdr T3's own (`shared/button.js`, `status-mark.js`,
//! `project.js`, `tokens.js`), in px of a window at its usual text size.

use crate::lucide;
use gpui::prelude::*;
use gpui::*;
use orbiterm_model::inbox::State;
use orbiterm_ui::scope::cpx;
use orbiterm_ui::{c, shape};

/// A length of theirs: it grows with the text-size setting.
pub fn u(px: f32) -> Pixels {
    cpx(px)
}

/// A colour by the name Herdr's themes give it.
pub fn ink(name: &str) -> Hsla {
    c(match name {
        "background" => "code-bg",
        "foreground" => "txt",
        "canvas" | "chrome" => "dock-chrome",
        "surface" | "popover" => "dock-surface",
        "hover" => "dock-hover",
        "raised" => "dock-raised",
        "selected" => "dock-selected",
        "border" => "dock-border",
        "input" => "dock-input",
        "muted" => "dock-muted",
        "solid" => "dock-solid",
        "solid_foreground" => "dock-on-solid",
        "accent_foreground" => "ink",
        "working" | "ring" => "accent",
        "blocked" => "amber",
        "done" => "green",
        "error" => "red",
        "idle" => "dim",
        other => other,
    })
}

/// A colour as thin as the two hex digits Herdr writes after it ("12": 7 %).
pub fn thin(color: Hsla, share: u8) -> Hsla {
    color.opacity(f32::from(share) / 255.0)
}

/// The words' font: the interface's, not the terminal's.
pub fn font() -> SharedString {
    shape::sans()
}

/// An icon `size` px big.
pub fn ic(svg_text: &'static str, size: f32, color: Hsla) -> Svg {
    svg().data(svg_text.as_bytes()).size(u(size)).flex_none().text_color(color)
}

/// Words of `size` px on a line `line` px high.
pub trait Words: Styled + Sized {
    fn words(self, size: f32, line: f32) -> Self {
        self.text_size(u(size)).line_height(u(line))
    }
}

impl<E: Styled> Words for E {}

/// A button's size: its height, side padding, gap, text, icon and corner.
#[derive(Clone, Copy)]
pub enum Size {
    Default,
    Sm,
    Xs,
    Micro,
}

impl Size {
    fn dims(self) -> (f32, f32, f32, f32, f32, f32) {
        match self {
            Size::Default => (32.0, 12.0, 8.0, 14.0, 16.0, 8.0),
            Size::Sm => (28.0, 10.0, 6.0, 14.0, 16.0, 8.0),
            Size::Xs => (24.0, 8.0, 4.0, 12.0, 14.0, 8.0),
            Size::Micro => (20.0, 6.0, 4.0, 11.0, 12.0, 4.0),
        }
    }
}

/// What a button lies on, which says how it lights under the pointer.
#[derive(Clone, Copy)]
pub enum On {
    /// The bars round the terminals.
    Chrome,
    /// A card, a terminal's header.
    Card,
}

/// How a button's ground lights: under the pointer, and lit for good.
pub fn lights(on: On) -> (Hsla, Hsla) {
    let fg = ink("foreground");
    match on {
        On::Chrome => (thin(fg, 0x0a), thin(fg, 0x12)),
        On::Card => (thin(fg, 0x12), thin(fg, 0x1f)),
    }
}

/// The group a button is for what is in it: an icon lights with its button.
pub const LIT: &str = "dock-button";

/// A quiet button with words (and an icon before them).
pub fn button(id: impl Into<ElementId>, size: Size, on: On) -> Stateful<Div> {
    let (h, px, gap, text, _, radius) = size.dims();
    let (hover, _) = lights(on);
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(u(h))
        .px(u(px))
        .gap(u(gap))
        .rounded(u(radius))
        .words(text, h.min(20.0))
        .text_color(ink("dim"))
        .cursor(shape::pointer())
        .hover(move |s| s.bg(hover).text_color(ink("foreground")))
}

/// A square button with only an icon. `label`: its tooltip and its name for a screen reader.
pub fn icon_button(id: impl Into<ElementId>, svg_text: &'static str, label: String, size: Size, on: On) -> Stateful<Div> {
    let (h, _, _, _, icon, _) = size.dims();
    let label = SharedString::from(label);
    button(id, size, on).group(LIT).w(u(h)).px(u(0.0)).role(Role::Button).aria_label(label.clone()).tooltip(tip(label)).child(ic(svg_text, icon, ink("dim")).group_hover(LIT, |s| s.text_color(ink("foreground"))))
}

/// The same lit for good: what it shows is open.
pub fn lit(button: Stateful<Div>, on: On) -> Stateful<Div> {
    button.bg(lights(on).1).text_color(ink("foreground"))
}

/// The note under the pointer, as theirs is.
pub fn tip(text: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = text.into();
    move |_, cx| cx.new(|_| Tip(text.clone())).into()
}

struct Tip(SharedString);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .text_selectable(false)
            .max_w(u(320.0))
            .px(u(8.0))
            .py(u(4.0))
            .rounded(u(6.0))
            .border_1()
            .border_color(ink("border"))
            .bg(ink("popover"))
            .text_color(ink("foreground"))
            .font_family(font())
            .words(12.0, 16.0)
            .shadow_md()
            .child(self.0.clone())
    }
}

/// A key as it is drawn on its cap.
pub fn keycap(text: impl Into<SharedString>) -> Div {
    let fg = ink("foreground");
    div().flex().flex_none().items_center().justify_center().h(u(20.0)).min_w(u(20.0)).px(u(4.0)).rounded(u(4.0)).bg(thin(fg, 0x12)).text_color(fg.opacity(0.75)).font_weight(FontWeight::MEDIUM).words(12.0, 16.0).child(text.into())
}

/// The keys of a shortcut, each on its cap: the Mac's signs, Windows' names.
pub fn keys(mac: &str, windows: &str) -> Div {
    let caps: Vec<Div> = if cfg!(target_os = "macos") { mac.chars().map(|k| keycap(k.to_string())).collect() } else { windows.split('+').map(|k| keycap(k.to_owned())).collect() };
    div().flex().flex_none().items_center().gap(u(2.0)).children(caps)
}

/// The colour a state has.
pub fn state_ink(state: State) -> Hsla {
    ink(match state {
        State::Working => "working",
        State::Blocked => "blocked",
        State::Failed => "error",
        State::Done => "done",
        State::Idle => "idle",
    })
}

/// An agent's state in a `size` px slot: a dashed ring at work, "!" on its colour when it needs its person or failed, a dot
/// once it is done. None: it idles.
pub fn status_mark(state: State, size: f32) -> Option<AnyElement> {
    let color = state_ink(state);
    Some(match state {
        State::Working => ic(lucide::CIRCLE_DASHED, size, color).into_any_element(),
        State::Blocked | State::Failed => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(u(size))
            .rounded(u(4.0))
            .bg(thin(color, 0x26))
            .text_color(color)
            .font_weight(FontWeight::BOLD)
            .words(if size < 14.0 { 10.0 } else { 11.0 }, size)
            .child("!")
            .into_any_element(),
        State::Done => div().flex().flex_none().items_center().justify_center().size(u(size)).child(div().size(u(6.0)).rounded_full().bg(color)).into_any_element(),
        State::Idle => return None,
    })
}

/// The colours a folder's mark can have, as their dark themes have them (`project.js`).
const PALETTE: [u32; 18] = [
    0x9ca3af, 0xf87171, 0xfb923c, 0xfbbf24, 0xfacc15, 0xa3e635, 0x4ade80, 0x34d399, 0x2dd4bf, 0x22d3ee, 0x38bdf8, 0x60a5fa, 0x818cf8, 0xa78bfa, 0xc084fc, 0xe879f9, 0xf472b6, 0xfb7185,
];

/// A folder's own colour: always the same for a name.
pub fn space_ink(name: &str) -> Hsla {
    let seed = name.trim().to_lowercase();
    let seed = if seed.is_empty() { "project" } else { &seed };
    let at = seed.chars().fold(0usize, |i, ch| (i * 31 + ch as usize) % PALETTE.len());
    rgb(PALETTE[at]).into()
}

/// A folder's mark: its first letter on its colour, `size` px square.
pub fn space_mark(name: &str, size: f32) -> Div {
    let letter = name.trim().chars().find(|ch| ch.is_alphanumeric()).map(|ch| ch.to_uppercase().to_string());
    let color = space_ink(name);
    let mark = div().flex().flex_none().items_center().justify_center().size(u(size)).rounded(u(size / 4.0));
    match letter {
        Some(letter) => mark.bg(thin(color, 0x24)).text_color(color).font_family(orbiterm_ui::sysmono()).font_weight(FontWeight::BOLD).words(size * 8.25 / 16.0, size).child(letter),
        None => mark.child(ic(lucide::FOLDER, size - 2.0, ink("dim"))),
    }
}

/// The AI a tool's name stands for ("Claude Code", "agy"), as the marks know it; "" for none.
pub fn program(tool: &str) -> &'static str {
    match tool.to_lowercase().as_str() {
        "claude" | "claude code" => "claude",
        "codex" => "codex",
        "antigravity" | "agy" => "antigravity",
        "cursor" => "cursor",
        _ => "",
    }
}

/// The AI in a card's corner, in a `size` px slot: the app's own mark for it, where Herdr has the AI's logo.
pub fn program_mark(program: &str, size: f32, color: Hsla) -> Svg {
    let drawing = match program {
        "claude" => orbiterm_ui::icons::CLAUDE,
        "codex" => orbiterm_ui::icons::CODEX,
        "antigravity" => orbiterm_ui::icons::AGY,
        "cursor" => orbiterm_ui::icons::CURSOR,
        _ => lucide::TERMINAL,
    };
    ic(drawing, size, color)
}

/// A menu's frame.
pub fn menu_panel() -> Div {
    div()
        .occlude()
        .flex()
        .flex_col()
        .p(u(4.0))
        .rounded(u(8.0))
        .border_1()
        .border_color(ink("border"))
        .bg(ink("popover"))
        .text_color(ink("foreground"))
        .font_family(font())
        .words(14.0, 20.0)
        .shadow_lg()
}

/// One row of a menu: an icon (or its room), the words, what stands at its end.
pub fn menu_row(id: impl Into<ElementId>, icon: Option<&'static str>, label: impl Into<SharedString>) -> Stateful<Div> {
    menu_row_with(id, icon.map(|i| ic(i, 16.0, ink("muted")).into_any_element()), label)
}

/// One of the app's screens as the app draws it: an icon of its font by its name, or an svg's text.
pub fn place_icon(icon: &'static str, size: f32, color: Hsla) -> AnyElement {
    if icon.starts_with("<svg") {
        return ic(icon, size, color).into_any_element();
    }
    div().flex().flex_none().items_center().justify_center().size(u(size)).font_family("codicon").words(size, size).text_color(color).child(orbiterm_ui::codicon::glyph(icon).to_string()).into_any_element()
}

/// A menu's row with any mark at its head.
pub fn menu_row_with(id: impl Into<ElementId>, mark: Option<AnyElement>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .min_h(u(28.0))
        .px(u(8.0))
        .py(u(4.0))
        .gap(u(8.0))
        .rounded(u(4.0))
        .cursor(shape::pointer())
        .role(Role::MenuItem)
        .hover(|s| s.bg(ink("raised")))
        .children(mark)
        .child(div().flex_1().min_w_0().overflow_hidden().whitespace_nowrap().text_ellipsis().child(label.into()))
}

/// The line between two groups of a menu.
pub fn menu_rule() -> Div {
    div().flex_none().h(u(1.0)).mx(u(-4.0)).my(u(4.0)).bg(ink("border"))
}
