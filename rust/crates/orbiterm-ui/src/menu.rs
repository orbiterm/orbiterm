//! The menus: the system's own where today's app opens one (`Menu::system`), else drawn as its pages draw them (`Menu::open`).

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as native;

use super::{backdrop::{self, BackdropExt}, c, ca, em, line, mono, scope::cpx, system, TEXT};
use gpui::prelude::*;
use gpui::*;
use std::cell::Cell;
use std::rc::Rc;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

pub enum Item {
    Action { label: SharedString, danger: bool, icon: Option<&'static str>, more: More, act: Act },
    /// One of several, with what there is to know of it under its name.
    Choice { label: SharedString, detail: SharedString, on: bool, more: More, act: Act },
    /// Shown, but not to be chosen now.
    Off { label: SharedString, more: More },
    /// What the list is of.
    Head(SharedString),
    /// A list of its own beside it; drawn, it follows below.
    Under { label: SharedString, items: Vec<Item> },
    Separator,
}

/// What only the system's menus show of an item.
#[derive(Default)]
pub struct More {
    /// The key that does the same, as the app writes it: "⇧⌘P", "Ctrl+Shift+P".
    pub keys: SharedString,
    /// Why it can't be chosen now.
    pub why: SharedString,
    /// The Mac's only.
    pub picture: Option<Picture>,
}

pub enum Picture {
    /// One of Apple's SF Symbols.
    Symbol(&'static str),
    /// A letter on a round of its colour.
    Disc { initial: SharedString, color: (u8, u8, u8) },
}

impl Item {
    pub fn new(label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item::Action { label: label.into(), danger: false, icon: None, more: More::default(), act: Rc::new(act) }
    }

    pub fn off(label: SharedString) -> Item {
        Item::Off { label, more: More::default() }
    }

    /// Dimmed, not left out, when it can't be chosen now.
    pub fn only_if(self, can: bool) -> Item {
        match self {
            Item::Action { label, more, .. } | Item::Choice { label, more, .. } if !can => Item::Off { label, more },
            item => item,
        }
    }

    fn more(mut self, set: impl FnOnce(&mut More)) -> Item {
        if let Item::Action { more, .. } | Item::Choice { more, .. } | Item::Off { more, .. } = &mut self {
            set(more);
        }
        self
    }

    /// The key that does the same.
    pub fn keys(self, keys: impl Into<SharedString>) -> Item {
        self.more(|m| m.keys = keys.into())
    }

    /// Why it can't be chosen now.
    pub fn why(self, why: impl Into<SharedString>) -> Item {
        self.more(|m| m.why = why.into())
    }

    pub fn picture(self, picture: Picture) -> Item {
        self.more(|m| m.picture = Some(picture))
    }

    /// A small picture before the words (the friends page's menu).
    pub fn icon(mut self, svg: &'static str) -> Item {
        if let Item::Action { icon, .. } = &mut self {
            *icon = Some(svg);
        }
        self
    }

    pub fn danger(label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item::Action { label: label.into(), danger: true, icon: None, more: More::default(), act: Rc::new(act) }
    }

    pub fn choice(label: impl Into<SharedString>, detail: impl Into<SharedString>, on: bool, act: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item::Choice { label: label.into(), detail: detail.into(), on, more: More::default(), act: Rc::new(act) }
    }
}

/// The items one after the other as the kit draws them: what is under one follows it.
fn drawn(items: Vec<Item>) -> Vec<Item> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Item::Head(label) => out.push(Item::off(label)),
            Item::Under { label, items } => {
                out.push(Item::off(label));
                out.extend(drawn(items));
            }
            item => out.push(item),
        }
    }
    out
}

/// What the `n`th of those that can be picked does, counted as the system's menus count them.
fn nth(items: &[Item], n: &mut usize) -> Option<Act> {
    for item in items {
        match item {
            Item::Action { act, .. } | Item::Choice { act, .. } => {
                if *n == 0 {
                    return Some(act.clone());
                }
                *n -= 1;
            }
            Item::Under { items, .. } => {
                if let Some(act) = nth(items, n) {
                    return Some(act);
                }
            }
            _ => {}
        }
    }
    None
}

/// Where a menu comes up: a point for its left top corner, or for its right one.
#[derive(Clone, Copy)]
pub struct Place {
    at: Point<Pixels>,
    right: bool,
}

impl From<Point<Pixels>> for Place {
    fn from(at: Point<Pixels>) -> Place {
        Place { at, right: false }
    }
}

/// Where a button was drawn, for a menu that hangs from it and not from the pointer. `mark` goes into the button, which is `relative`.
#[derive(Clone, Default)]
pub struct ButtonPlace(Rc<Cell<Bounds<Pixels>>>);

impl ButtonPlace {
    pub fn mark(&self) -> impl IntoElement + use<> {
        let at = self.0.clone();
        canvas(move |b, _, _| at.set(b), |_, _, _, _| {}).absolute().inset_0()
    }

    pub fn bounds(&self) -> Bounds<Pixels> {
        self.0.get()
    }

    /// Under it, from its left edge on.
    pub fn below(&self, gap: Pixels) -> Point<Pixels> {
        let b = self.0.get();
        point(b.left(), b.bottom() + gap)
    }

    /// Under it, its right edge on the button's.
    pub fn right_below(&self, gap: Pixels) -> Place {
        let b = self.0.get();
        Place { at: point(b.right(), b.bottom() + gap), right: true }
    }
}

/// An open menu. The view that opened it keeps it and drops it on `DismissEvent`.
pub struct Menu {
    /// The system shows it: there is nothing to draw.
    system: bool,
    items: Vec<Item>,
    place: Place,
    focus: FocusHandle,
    /// What had the keys: they go back to it.
    before: Option<FocusHandle>,
    picked: Option<usize>,
    /// The chat window's menu: its own look, in this font.
    chat: Option<SharedString>,
    /// The friends page's menu (`.mn-ctx`): 180 px wide, the dashboard's font, a picture before each word.
    friends: bool,
    /// A page's `.pn-ctx` (notes): the friends' look at least 190 px wide, its border the plain line.
    panel: bool,
}

impl EventEmitter<DismissEvent> for Menu {}

impl Menu {
    pub fn open(items: Vec<Item>, place: impl Into<Place>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
        let before = window.focused(cx);
        let menu = cx.new(|cx| Menu { system: false, items: drawn(items), place: place.into(), focus: cx.focus_handle(), before, picked: None, chat: None, friends: false, panel: false });
        window.focus(&menu.read(cx).focus.clone(), cx);
        // Else the click that opens it gives the keys to the view it lies over.
        window.prevent_default();
        menu
    }

    /// The same as the system's own menu, where today's app opens one. The keys stay where they are while it is open.
    pub fn system(items: Vec<Item>, place: impl Into<Place>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
        let place = place.into();
        if !system::may_show() {
            return Menu::open(items, place, window, cx);
        }
        window.prevent_default();
        let menu = cx.new(|cx| Menu { system: true, items: Vec::new(), place, focus: cx.focus_handle(), before: None, picked: None, chat: None, friends: false, panel: false });
        let (tell, told) = async_channel::bounded(1);
        native::pop(&items, place, window, cx, tell);
        let mine = menu.downgrade();
        window
            .spawn(cx, async move |cx| {
                let picked = told.recv().await.ok().flatten();
                // An error: the window closed while the menu was open.
                let _ = cx.update(|window, cx| {
                    let _ = mine.update(cx, |_, cx| cx.emit(DismissEvent));
                    if let Some(act) = picked.and_then(|mut n| nth(&items, &mut n)) {
                        window.defer(cx, move |window, cx| act(window, cx));
                    }
                });
            })
            .detach();
        menu
    }

    /// The system's on the Mac; Windows' page draws this one itself.
    pub fn mac_system(items: Vec<Item>, place: impl Into<Place>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
        if cfg!(target_os = "macos") { Menu::system(items, place, window, cx) } else { Menu::open(items, place, window, cx) }
    }

    /// Where the drawn one hangs, kept inside the window.
    fn hung(&self) -> Anchored {
        let hung = anchored().position(self.place.at).snap_to_window_with_margin(px(8.0));
        if self.place.right { hung.anchor(Anchor::TopRight) } else { hung }
    }

    /// The look of the chat window's menus (`.mb-menu`): a plain panel, rows of 26 px, in the page's own font.
    pub fn chat_look(&mut self, font: SharedString) {
        self.chat = Some(font);
    }

    /// The look of the friends page's menu (`.mn-ctx`).
    pub fn friends_look(&mut self) {
        self.friends = true;
    }

    /// The look of a page's own right-click menu (`.pn-ctx`, as the notes use it).
    pub fn panel_look(&mut self) {
        (self.friends, self.panel) = (true, true);
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus.is_focused(window)
            && let Some(before) = self.before.take()
        {
            window.focus(&before, cx);
        }
        cx.emit(DismissEvent);
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let actions: Vec<usize> = (0..self.items.len()).filter(|i| matches!(self.items[*i], Item::Action { .. } | Item::Choice { .. })).collect();
        if actions.is_empty() {
            return;
        }
        let now = self.picked.and_then(|p| actions.iter().position(|a| *a == p));
        let next = match now {
            None if by < 0 => actions.len() - 1,
            None => 0,
            Some(i) => (i as isize + by).rem_euclid(actions.len() as isize) as usize,
        };
        self.picked = Some(actions[next]);
        cx.notify();
    }

    fn row(&self, i: usize, color: Hsla, cx: &mut Context<Self>) -> Stateful<Div> {
        let chat = self.chat.is_some();
        let fr = self.friends;
        let danger = color == c("red");
        div()
            .id(i)
            .when(!chat && !fr, |d| d.px(em(0.8)).py(em(0.35)).rounded(em(0.3)))
            .when(fr, |d| d.flex().items_center().px(cpx(9.0)).py(cpx(6.0)).rounded(cpx(4.0)))
            .when(chat, |d| d.flex().items_center().gap(em(6.0 / TEXT)).min_h(em(26.0 / TEXT)).px(em(10.0 / TEXT)).rounded(em(3.0 / TEXT)))
            .cursor_pointer()
            .when(!fr, |d| d.whitespace_nowrap())
            .text_color(color)
            .when(self.picked == Some(i) && fr, |d| if danger { d.bg(ca("red", 0.14)) } else { d.bg(ca("accent", 0.16)).text_color(c("hi")) })
            .when(self.picked == Some(i) && !chat && !fr, |d| d.bg(ca("accent", 0.22)).text_color(c("hi")))
            .when(self.picked == Some(i) && chat, |d| if danger { d.bg(ca("red", 0.18)).text_color(c("red-soft")) } else { d.bg(ca("accent", 0.2)).text_color(c("hi")) })
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                // The row the pointer came to may hear of it before the one it left.
                if *over {
                    this.picked = Some(i);
                } else if this.picked == Some(i) {
                    this.picked = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.run(i, window, cx)))
    }

    fn run(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Item::Action { act, .. } | Item::Choice { act, .. }) = self.items.get(i) else { return };
        let act = act.clone();
        self.leave(window, cx);
        window.defer(cx, move |window, cx| act(window, cx));
    }
}

impl Focusable for Menu {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Menu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.system {
            return deferred(Empty);
        }
        let rows: Vec<AnyElement> = self.items.iter().enumerate().map(|(i, item)| match item {
            Item::Off { label, .. } | Item::Head(label) | Item::Under { label, .. } => div().px(em(0.8)).py(em(0.35)).whitespace_nowrap().text_color(c("dim")).child(label.clone()).into_any_element(),
            Item::Separator if self.chat.is_some() => div().w_full().h(px(1.0)).my(em(4.0 / TEXT)).bg(ca("dim2", 0.9)).into_any_element(),
            Item::Separator => div().h(px(1.0)).my(em(0.35)).bg(ca("accent", 0.18)).into_any_element(),
            Item::Action { label, danger, icon, .. } => self
                .row(i, if *danger { c("red") } else { c("txt") }, cx)
                .children(icon.filter(|_| self.friends).map(|svg| div().flex_none().mr(cpx(7.0)).child(super::icon(svg, 1.0, if *danger { c("red") } else { c("txt") }).w(cpx(13.0)).h(cpx(13.0)))))
                .child(label.clone())
                .into_any_element(),
            Item::Choice { label, detail, on, .. } => self
                .row(i, c("txt"), cx)
                .flex()
                .gap(em(0.6))
                .child(div().w(em(0.8)).flex_none().text_color(c("accent")).child(if *on { "✓" } else { "" }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(label.clone())
                        .when(!detail.is_empty(), |d| d.child(div().text_size(em(0.85)).text_color(c("dim")).child(detail.clone()))),
                )
                .into_any_element(),
        }).collect();
        if let Some(font) = self.chat.clone() {
            let list = chat_list(self, window, cx).font_family(font).text_size(em(13.0 / TEXT)).line_height(em(13.0 * 1.3 / TEXT)).children(rows);
            return deferred(self.hung().child(list)).with_priority(2);
        }
        let fr = self.friends;
        let list = div()
            .track_focus(&self.focus)
            .key_context("Menu")
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                match ev.keystroke.key.as_str() {
                    "down" => this.step(1, cx),
                    "up" => this.step(-1, cx),
                    "enter" | "space" => {
                        if let Some(i) = this.picked {
                            this.run(i, window, cx);
                        }
                    }
                    "escape" => this.leave(window, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.leave(window, cx)))
            .occlude()
            .id("menu")
            .max_h(window.viewport_size().height - px(16.0))
            .overflow_y_scroll()
            .when(!fr, |d| d.min_w(em(14.0)).p(em(0.35)).rounded(em(0.5)).border_1().border_color(line()).bg(ca("surface", 0.92)))
            .when(fr, |d| d.when(self.panel, |d| d.min_w(cpx(190.0)).border_color(line())).when(!self.panel, |d| d.w(cpx(180.0)).border_color(ca("accent", 0.45))).p(cpx(5.0)).rounded(cpx(7.0)).border_1().bg(ca("surface", 0.92)))
            .flex()
            .flex_col()
            .shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.2)).blur_radius(px(18.0)), BoxShadow::new(px(0.0), px(14.0), black().opacity(0.6)).blur_radius(px(36.0))])
            .font_family(mono())
            .text_size(em(1.0))
            .children(rows);
        if fr {
            let list = list.backdrop(backdrop::MENU.0, backdrop::MENU.1, cpx(7.0));
            return deferred(self.hung().child(super::scope::fs(list))).with_priority(2);
        }
        deferred(self.hung().child(list.backdrop(backdrop::MENU.0, backdrop::MENU.1, em(0.5)))).with_priority(2)
    }
}

/// The chat window's menu box: the keys, and the plain panel with its border and shadow.
fn chat_list(menu: &mut Menu, window: &mut Window, cx: &mut Context<Menu>) -> Stateful<Div> {
    div()
        .track_focus(&menu.focus)
        .key_context("Menu")
        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
            match ev.keystroke.key.as_str() {
                "down" => this.step(1, cx),
                "up" => this.step(-1, cx),
                "enter" | "space" => {
                    if let Some(i) = this.picked {
                        this.run(i, window, cx);
                    }
                }
                "escape" => this.leave(window, cx),
                _ => return,
            }
            cx.stop_propagation();
        }))
        .on_mouse_down_out(cx.listener(|this, _, window, cx| this.leave(window, cx)))
        .occlude()
        .id("menu")
        .max_h(window.viewport_size().height - px(16.0))
        .overflow_y_scroll()
        .min_w(em(170.0 / TEXT))
        .max_w(em(260.0 / TEXT))
        .p(em(4.0 / TEXT))
        .flex()
        .flex_col()
        .rounded(em(4.0 / TEXT))
        .border_1()
        .border_color(ca("accent", 0.3))
        .bg(c("panel"))
        .shadow(vec![BoxShadow::new(px(0.0), px(10.0), ca("deep", 0.85)).blur_radius(em(32.0 / TEXT).to_pixels(window.rem_size()))])
}
