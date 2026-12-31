//! The menus: the system's own where today's app opens one (`Menu::system`), else drawn as its pages draw them (`Menu::open`).

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac as native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as native;

use super::hand::{self, Looks, Pieces};
use super::{backdrop::{self, BackdropExt}, c, ca, em, icons, line, mono, person, scope::cpx, system, TEXT};
use gpui::prelude::*;
use gpui::*;
use std::cell::Cell;
use std::rc::Rc;

type Act = Rc<dyn Fn(&mut Window, &mut App)>;

pub enum Item {
    Action { label: SharedString, danger: bool, icon: Option<&'static str>, more: More, act: Act },
    /// One of several, with what there is to know of it under its name.
    Choice { label: SharedString, detail: SharedString, on: bool, icon: Option<&'static str>, more: More, act: Act },
    /// Shown, but not to be chosen now.
    Off { label: SharedString, icon: Option<&'static str>, more: More },
    /// What the list is of.
    Head(SharedString),
    /// A list of its own beside it: the system's menus have it as a submenu, a drawn one unfolds it to the side.
    Under { label: SharedString, icon: Option<&'static str>, items: Vec<Item> },
    Separator,
}

/// What only some menus show of an item.
#[derive(Default)]
pub struct More {
    /// The key that does the same, as the app writes it: "⇧⌘P", "Ctrl+Shift+P". A page's own menu shows it dimmed at the right end.
    pub keys: SharedString,
    /// Why it can't be chosen now.
    pub why: SharedString,
    /// The Mac's only.
    pub picture: Option<Picture>,
    /// The chat window's only: a person's presence before their name, their unread messages after it.
    pub presence: SharedString,
    pub unread: i64,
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
        Item::Off { label, icon: None, more: More::default() }
    }

    pub fn under(label: impl Into<SharedString>, items: Vec<Item>) -> Item {
        Item::Under { label: label.into(), icon: None, items }
    }

    /// Dimmed, not left out, when it can't be chosen now.
    pub fn only_if(self, can: bool) -> Item {
        match self {
            Item::Action { label, icon, more, .. } | Item::Choice { label, icon, more, .. } if !can => Item::Off { label, icon, more },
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

    /// Somebody's chat: their presence and how many of their messages are unread.
    pub fn person(self, presence: impl Into<SharedString>, unread: i64) -> Item {
        self.more(|m| (m.presence, m.unread) = (presence.into(), unread))
    }

    /// A small picture before the words (the friends page's menu).
    pub fn icon(mut self, svg: &'static str) -> Item {
        if let Item::Action { icon, .. } | Item::Choice { icon, .. } | Item::Off { icon, .. } | Item::Under { icon, .. } = &mut self {
            *icon = Some(svg);
        }
        self
    }

    pub fn danger(label: impl Into<SharedString>, act: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item::Action { label: label.into(), danger: true, icon: None, more: More::default(), act: Rc::new(act) }
    }

    pub fn choice(label: impl Into<SharedString>, detail: impl Into<SharedString>, on: bool, act: impl Fn(&mut Window, &mut App) + 'static) -> Item {
        Item::Choice { label: label.into(), detail: detail.into(), on, icon: None, more: More::default(), act: Rc::new(act) }
    }
}

/// The items as the kit draws them: what is under one is its own list, drawn beside the menu.
fn drawn(items: Vec<Item>, inner: bool) -> Vec<Item> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        match item {
            Item::Under { label, icon, items } if !inner => out.push(Item::Under { label, icon, items: drawn(items, true) }),
            // One level only: a list inside a list follows its name.
            Item::Under { label, items, .. } => {
                out.push(Item::off(label));
                out.extend(drawn(items, true));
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
    /// It stands on the point and does not hang from it.
    up: bool,
}

impl From<Point<Pixels>> for Place {
    fn from(at: Point<Pixels>) -> Place {
        Place { at, right: false, up: false }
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
        Place { at: point(b.right(), b.bottom() + gap), right: true, up: false }
    }

    /// Over it, from its left edge on.
    pub fn above(&self, gap: Pixels) -> Place {
        let b = self.0.get();
        Place { at: point(b.left(), b.top() - gap), right: false, up: true }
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
    over: Option<Over>,
    /// The list that is unfolded beside the menu: the index of its `Under`; whether the keys are in it; the row picked in it.
    sub: Option<usize>,
    in_sub: bool,
    sub_picked: Option<usize>,
    /// Where each row was drawn, and the unfolded list.
    places: Vec<ButtonPlace>,
    sub_place: ButtonPlace,
}

/// The small menus of the page that lies over everything (the folder picker, the Ring), which the text size setting leaves alone.
#[derive(Clone, Copy, PartialEq)]
enum Over {
    /// `.pk-ctx`, `.sc-ctx`: a saved place's, at least so wide.
    Place(f32),
    /// `.pk-acct-menu`: which account a new terminal gets.
    Account,
}

/// The keys go back to what had them before a menu (`focus`) took them, if it still has them.
pub fn give_back(focus: &FocusHandle, before: &mut Option<FocusHandle>, window: &mut Window, cx: &mut App) {
    if focus.is_focused(window)
        && let Some(before) = before.take()
    {
        window.focus(&before, cx);
    }
}

impl EventEmitter<DismissEvent> for Menu {}

impl Menu {
    pub fn open(items: Vec<Item>, place: impl Into<Place>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
        let before = window.focused(cx);
        let items = drawn(items, false);
        let places = items.iter().map(|_| ButtonPlace::default()).collect();
        let menu = cx.new(|cx| Menu { system: false, items, place: place.into(), focus: cx.focus_handle(), before, picked: None, chat: None, friends: false, panel: false, over: None, sub: None, in_sub: false, sub_picked: None, places, sub_place: ButtonPlace::default() });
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
        let menu = cx.new(|cx| Menu { system: true, items: Vec::new(), place, focus: cx.focus_handle(), before: None, picked: None, chat: None, friends: false, panel: false, over: None, sub: None, in_sub: false, sub_picked: None, places: Vec::new(), sub_place: ButtonPlace::default() });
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
        // The chat's box begins 8 px inside its window: 4 px from its left top corner, 8 px from the other.
        let margin = if self.chat.is_some() { Edges { top: px(12.0), left: px(12.0), right: px(16.0), bottom: px(16.0) } } else { Edges::all(px(8.0)) };
        let hung = anchored().position(self.place.at).snap_to_window_with_margin(margin);
        if self.place.up {
            hung.anchor(Anchor::BottomLeft)
        } else if self.place.right {
            hung.anchor(Anchor::TopRight)
        } else {
            hung
        }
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

    /// The look of a saved place's menu in the folder picker and the Ring (`.pk-ctx`, `.sc-ctx`), at least `width` wide.
    pub fn place_look(&mut self, width: f32) {
        self.over = Some(Over::Place(width));
    }

    /// The look of the folder picker's list of accounts (`.pk-acct-menu`).
    pub fn account_look(&mut self) {
        self.over = Some(Over::Account);
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        give_back(&self.focus, &mut self.before, window, cx);
        cx.emit(DismissEvent);
    }

    /// The rows the keys are in: the unfolded list's, or the menu's.
    fn rows_of(&self) -> &[Item] {
        match self.sub.and_then(|s| self.items.get(s)) {
            Some(Item::Under { items, .. }) if self.in_sub => items,
            _ => &self.items,
        }
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.rows_of();
        let actions: Vec<usize> = (0..rows.len()).filter(|i| matches!(rows[*i], Item::Action { .. } | Item::Choice { .. } | Item::Under { .. })).collect();
        if actions.is_empty() {
            return;
        }
        let at = if self.in_sub { self.sub_picked } else { self.picked };
        let now = at.and_then(|p| actions.iter().position(|a| *a == p));
        let next = match now {
            None if by < 0 => actions.len() - 1,
            None => 0,
            Some(i) => (i as isize + by).rem_euclid(actions.len() as isize) as usize,
        };
        let to = Some(actions[next]);
        if self.in_sub {
            self.sub_picked = to;
        } else {
            self.picked = to;
            self.sub = None;
        }
        cx.notify();
    }

    /// Opens the list under the picked row and puts the keys in it.
    fn unfold(&mut self, i: usize, cx: &mut Context<Self>) {
        self.sub = Some(i);
        self.in_sub = true;
        self.sub_picked = match self.items.get(i) {
            Some(Item::Under { items, .. }) => items.iter().position(|it| matches!(it, Item::Action { .. } | Item::Choice { .. })),
            _ => None,
        };
        cx.notify();
    }

    /// The keys of an open menu; false for one it doesn't use.
    fn key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match key {
            "down" => self.step(1, cx),
            "up" => self.step(-1, cx),
            "right" => match self.picked.filter(|_| !self.in_sub) {
                Some(i) if matches!(self.items.get(i), Some(Item::Under { .. })) => self.unfold(i, cx),
                _ => return false,
            },
            "left" if self.in_sub => {
                (self.in_sub, self.sub, self.sub_picked) = (false, None, None);
                cx.notify();
            }
            "enter" | "space" => {
                let i = if self.in_sub { self.sub_picked } else { self.picked };
                if let Some(i) = i {
                    self.run(i, self.in_sub, window, cx);
                }
            }
            "escape" => self.leave(window, cx),
            _ => return false,
        }
        true
    }

    /// The keys and the screen reader are in the list that has the picked row: the menu, or the one unfolded beside it.
    fn keyed(&self, list: Stateful<Div>, sub: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        list.role(Role::Menu).when(self.in_sub == sub, |d| {
            d.track_focus(&self.focus).key_context("Menu").on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.key(ev.keystroke.key.as_str(), window, cx) {
                    cx.stop_propagation();
                }
            }))
        })
    }

    fn row(&self, i: usize, sub: bool, name: &SharedString, color: Hsla, cx: &mut Context<Self>) -> Stateful<Div> {
        let chat = self.chat.is_some();
        let fr = self.friends;
        let danger = color == c("red");
        let picked = if sub { self.sub_picked } else { self.picked };
        div()
            .id(if sub { ElementId::from(("sub", i)) } else { ElementId::from(i) })
            .role(Role::MenuItem)
            .aria_label(name.clone())
            .when(picked == Some(i) && self.in_sub == sub, |d| d.aria_active_descendant())
            .when(!chat && !fr && self.over.is_none(), |d| d.px(em(0.8)).py(em(0.35)).rounded(em(0.3)))
            .when(matches!(self.over, Some(Over::Place(_))), |d| d.px(px(8.0)).py(px(5.0)).rounded(px(4.0)))
            .when(self.over == Some(Over::Account), |d| d.flex().items_center().gap(px(6.0)).h(px(24.0)).pl(px(4.0)).pr(px(10.0)).rounded(px(5.0)))
            .when(fr, |d| d.flex().items_center().px(cpx(9.0)).py(cpx(6.0)).rounded(cpx(4.0)))
            .when(chat, |d| d.flex().items_center().gap(em(6.0 / TEXT)).min_h(em(26.0 / TEXT)).px(em(10.0 / TEXT)).rounded(em(3.0 / TEXT)))
            .cursor_pointer()
            .when(!fr, |d| d.whitespace_nowrap())
            .text_color(color)
            // (Before the others' own: theirs stay as they are.)
            .when(picked == Some(i) && hand::own(), |d| if danger { d.bg(ca("red", 0.12)).text_color(c("red-soft")) } else { d.as_picked() })
            .when(picked == Some(i) && fr && !hand::own(), |d| if danger { d.bg(if self.panel { ca("accent", 0.16) } else { ca("red", 0.14) }) } else { d.bg(hand::pick(0.16)).text_color(c("hi")) })
            .when(picked == Some(i) && !chat && !fr && !hand::own(), |d| match self.over {
                Some(Over::Place(_)) => d.bg(hand::pick(0.2)),
                Some(Over::Account) => d.bg(hand::pick(0.14)).text_color(c("hi")),
                None => d.bg(hand::pick(0.22)).text_color(c("hi")),
            })
            .when(picked == Some(i) && chat && !hand::own(), |d| if danger { d.bg(ca("red", 0.18)).text_color(c("red-soft")) } else { d.bg(hand::pick(0.2)).text_color(c("hi")) })
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                // The row the pointer came to may hear of it before the one it left.
                if *over {
                    if sub {
                        (this.sub_picked, this.in_sub) = (Some(i), true);
                    } else {
                        // `.pn-has:hover`: the list unfolds while the pointer is on its row (or in the list), and goes when it is on another.
                        this.sub = matches!(this.items.get(i), Some(Item::Under { .. })).then_some(i);
                        (this.picked, this.in_sub, this.sub_picked) = (Some(i), false, None);
                    }
                } else if sub && this.sub_picked == Some(i) {
                    this.sub_picked = None;
                } else if !sub && this.picked == Some(i) {
                    this.picked = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |this, _, window, cx| this.run(i, sub, window, cx)))
    }

    fn run(&mut self, i: usize, sub: bool, window: &mut Window, cx: &mut Context<Self>) {
        let rows = match self.sub.and_then(|s| self.items.get(s)) {
            Some(Item::Under { items, .. }) if sub => items,
            _ => &self.items,
        };
        match rows.get(i) {
            Some(Item::Action { act, .. } | Item::Choice { act, .. }) => {
                let act = act.clone();
                self.leave(window, cx);
                window.defer(cx, move |window, cx| act(window, cx));
            }
            // A click on the name of a list only unfolds it (as the hover does).
            Some(Item::Under { .. }) => self.unfold(i, cx),
            _ => {}
        }
    }

    /// The picture of one of the page's own rows (`.pn-ctx`): in a column of 18 px; in the list beside it 12 px in the soft accent, 7 px
    /// apart.
    fn pic(&self, sub: bool, svg: Option<&'static str>, color: Hsla) -> Option<Div> {
        let svg = svg.filter(|_| self.friends)?;
        let size = if hand::own() { 16.0 } else if sub && self.panel { 12.0 } else { 13.0 };
        let color = if color == c("txt") { hand::either(color, c("sky")) } else { color };
        let one = super::icon(svg, 1.0, if sub && self.panel && color != c("red") { c("accent-soft") } else { color }).w(cpx(size)).h(cpx(size));
        Some(if self.panel && !sub { div().w(cpx(hand::either(18.0, 22.0))).flex_none().child(one) } else { div().flex_none().mr(cpx(7.0)).child(one) })
    }

    /// What one row of the menu (or of its unfolded list) looks like.
    fn cell(&self, i: usize, item: &Item, sub: bool, cx: &mut Context<Self>) -> AnyElement {
        match item {
            Item::Off { .. } | Item::Head(_) => self.still(i, item, sub),
            Item::Under { label, icon, .. } => self
                .row(i, sub, label, c("txt"), cx)
                .aria_expanded(self.sub == Some(i))
                .relative()
                .flex()
                .items_center()
                .children(self.pic(sub, *icon, c("txt")))
                .child(label.clone())
                .child(div().ml_auto().pl(cpx(14.0)).flex_none().child(super::icon(icons::CHEVRON_RIGHT, 1.0, c("dim")).w(cpx(12.0)).h(cpx(12.0))))
                .child(self.places[i].mark())
                .into_any_element(),
            Item::Separator if hand::own() => div().w_full().my(cpx(4.0)).child(hand::dashes()).into_any_element(),
            Item::Separator if self.chat.is_some() => div().w_full().h(px(1.0)).my(em(4.0 / TEXT)).bg(ca("dim2", 0.9)).into_any_element(),
            // `.pn-ctx hr`: 4 px above and below, the soft line.
            Item::Separator if self.panel => div().w_full().h(px(1.0)).my(cpx(4.0)).bg(hand::rim(0.13)).into_any_element(),
            Item::Separator => div().h(px(1.0)).my(em(0.35)).bg(hand::rim(0.18)).into_any_element(),
            Item::Action { .. } => self.action(i, item, sub, cx),
            Item::Choice { .. } => self.choice(i, item, sub, cx),
        }
    }

    /// What can't be chosen, told as a text: a heading, or an entry that is off.
    fn still(&self, i: usize, item: &Item, sub: bool) -> AnyElement {
        let (Item::Off { label, .. } | Item::Head(label)) = item else { return div().into_any_element() };
        let still = |label: &SharedString| div().id(("still", i)).role(Role::Label).aria_label(label.clone()).child(label.clone());
        match item {
            Item::Off { label, icon, .. } if self.panel && icon.is_some() => {
                let row = div().id(("still", i)).role(Role::Label).aria_label(label.clone()).flex().items_center().px(cpx(9.0)).py(cpx(6.0));
                row.opacity(0.6).text_color(c("txt")).children(self.pic(sub, *icon, c("txt"))).child(label.clone()).into_any_element()
            }
            // `.fc-mt`: whose menu it is, over a line.
            Item::Head(label) if self.chat.is_some() => {
                let row = div().id(("still", i)).role(Role::Label).aria_label(label.clone()).flex_none().child(super::shape::spaced_line(label, 0.04));
                let row = row.mb(em(4.0 / TEXT)).pt(em(3.0 / TEXT)).px(em(10.0 / TEXT)).pb(em(6.0 / TEXT)).border_b_1().border_color(ca("dim2", 0.7)).text_size(em(11.0 / TEXT)).line_height(em(14.0 / TEXT)).text_color(c("dim"));
                if hand::own() { row.relative().border_color(transparent_black()).font_weight(FontWeight::BOLD).text_color(hand::heading(c("amber"))).child(hand::dashes().absolute().bottom_0().left_0()).into_any_element() } else { row.into_any_element() }
            }
            // `.pk-ctx .t`: the folder it is of, over a line.
            _ if self.over.is_some() => still(label)
                .max_w(px(260.0))
                .mb(px(4.0))
                .pt(px(2.0))
                .px(px(6.0))
                .pb(px(6.0))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .border_b_1()
                .border_color(hand::rim(0.2))
                .text_size(px(9.5))
                .line_height(crate::line::tall(&mono(), px(9.5)))
                .text_color(c("dim"))
                .when(hand::own(), |d| d.relative().border_color(transparent_black()).text_size(px(11.0)).line_height(px(15.0)).text_color(c("sky")).child(hand::dashes().absolute().bottom_0().left_0()))
                .into_any_element(),
            // `.pn-sub small`: the hint under the list.
            Item::Head(label) if sub && self.panel => still(label).max_w(cpx(220.0)).px(cpx(9.0)).pt(cpx(2.0)).pb(cpx(5.0)).text_size(cpx(11.0)).line_height(cpx(15.4)).text_color(c("txt3")).into_any_element(),
            _ => still(label).px(em(0.8)).py(em(0.35)).whitespace_nowrap().text_color(c("dim")).into_any_element(),
        }
    }

    fn action(&self, i: usize, item: &Item, sub: bool, cx: &mut Context<Self>) -> AnyElement {
        let Item::Action { label, danger, icon, more, .. } = item else { return div().into_any_element() };
        // The page's own menu shows the red (`.np-ctx-del:hover`) under the pointer only.
        let lit = self.panel && (if sub { self.sub_picked } else { self.picked }) == Some(i);
        let color = if *danger && self.over.is_some() { c("red-soft") } else if *danger && (lit || !self.panel) { c("red") } else if lit { c("hi") } else { c("txt") };
        // The page's own menu shows the key column as a dimmed count or key at the right end (`.np-mc`).
        let end = (self.panel && !more.keys.is_empty()).then(|| div().ml_auto().pl(cpx(14.0)).flex_none().text_color(c("dim")).child(more.keys.clone()));
        let row = self.row(i, sub, label, color, cx).when(end.is_some(), |d| d.aria_description(more.keys.clone()));
        let chat = self.chat.is_some();
        let dot = (chat && !more.presence.is_empty()).then(|| person::dot(&more.presence, 9.0, c("panel")));
        let unread = (chat && more.unread > 0).then(|| person::unread(more.unread, 13.0));
        let row = row.when(!more.presence.is_empty(), |d| d.aria_description(format!("{} {}", person::presence_label(&more.presence, false), more.unread)));
        // `.mn-ctx`: a long name wraps in the narrow menu, and a picture makes its row 1 px taller.
        if self.friends && !self.panel {
            return row.when(icon.is_some(), |d| d.pt(cpx(7.0))).children(self.pic(sub, *icon, color)).child(div().min_w_0().child(label.clone())).into_any_element();
        }
        row.children(dot).children(self.pic(sub, *icon, color)).child(label.clone()).children(unread).children(end).into_any_element()
    }

    /// One of several of which one is on.
    fn choice(&self, i: usize, item: &Item, sub: bool, cx: &mut Context<Self>) -> AnyElement {
        match item {
            Item::Choice { label, detail, on, icon, .. } if self.panel => self
                .row(i, sub, label, c("txt"), cx)
                .role(Role::MenuItemRadio)
                .aria_toggled((*on).into())
                .when(!detail.is_empty(), |d| d.aria_description(detail.clone()))
                .children(self.pic(sub, *icon, c("txt")))
                .child(label.clone())
                .when(!detail.is_empty(), |d| d.child(div().ml(cpx(6.0)).text_color(c("dim")).child(detail.clone())))
                .when(*on, |d| d.child(div().ml_auto().pl(cpx(14.0)).flex_none().child(super::icon(icons::CHECK, 1.0, c("accent")).w(cpx(13.0)).h(cpx(13.0)))))
                .into_any_element(),
            Item::Choice { label, on, more, .. } if self.over == Some(Over::Account) => self
                .row(i, sub, label, c("txt"), cx)
                .role(Role::MenuItemRadio)
                .aria_toggled((*on).into())
                .child(div().w(px(12.0)).flex_none().text_center().text_color(c("accent-soft")).child(if *on { "✓" } else { "" }))
                .children(match &more.picture {
                    Some(Picture::Disc { initial, color: (r, g, b) }) => {
                        let color = Rgba { r: *r as f32 / 255.0, g: *g as f32 / 255.0, b: *b as f32 / 255.0, a: 1.0 };
                        Some(div().flex().flex_none().items_center().justify_center().size(px(16.0)).rounded_full().bg(color).text_size(px(9.5)).font_weight(FontWeight::EXTRA_BOLD).text_color(c("ink")).as_face(color.into()).child(initial.clone()))
                    }
                    _ => None,
                })
                .child(label.clone())
                .into_any_element(),
            Item::Choice { label, detail, on, .. } => self
                .row(i, sub, label, c("txt"), cx)
                .role(Role::MenuItemRadio)
                .aria_toggled((*on).into())
                .when(!detail.is_empty(), |d| d.aria_description(detail.clone()))
                .flex()
                .gap(em(0.6))
                .child(div().w(em(0.8)).flex_none().text_color(hand::either(c("accent"), hand::on())).child(if *on { "✓" } else { "" }))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(label.clone())
                        .when(!detail.is_empty(), |d| d.child(div().text_size(em(0.85)).text_color(c("dim")).child(detail.clone()))),
                )
                .into_any_element(),
            _ => div().into_any_element(),
        }
    }

    /// The list beside the menu, unfolded from its `Under` row (`.pn-sub`): to the left when there is no room on the right.
    fn side(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.sub?;
        let Some(Item::Under { items, .. }) = self.items.get(s) else { return None };
        let at = self.places.get(s)?.bounds();
        let left = at.right() + cpx(220.0) > window.viewport_size().width;
        let (from, anchor) = if left { (point(at.left() + cpx(3.0), at.top() - cpx(6.0)), Anchor::TopRight) } else { (point(at.right() - cpx(3.0), at.top() - cpx(6.0)), Anchor::TopLeft) };
        let rows: Vec<AnyElement> = items.iter().enumerate().map(|(j, it)| self.cell(j, it, true, cx)).collect();
        let frame = self.keyed(div().id("menu-sub"), true, cx).occlude().relative().flex().flex_col().child(self.sub_place.mark()).font_family(mono()).children(rows);
        let shadow = vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.2)).blur_radius(px(18.0)), BoxShadow::new(px(0.0), px(14.0), black().opacity(0.6)).blur_radius(px(36.0))];
        let list = if hand::own() {
            let boxed = frame.min_w(cpx(190.0)).p(cpx(4.0)).border_1().as_float().text_size(if self.chat.is_some() { em(1.0).into() } else { AbsoluteLength::from(cpx(12.0)) });
            super::scope::fs(boxed).into_any_element()
        } else if let Some(font) = self.chat.clone() {
            let chat = frame.min_w(em(170.0 / TEXT)).max_w(em(260.0 / TEXT)).p(em(4.0 / TEXT)).rounded(em(4.0 / TEXT)).border_1().border_color(hand::rim(0.3)).bg(c("panel"));
            chat.font_family(font).text_size(em(13.0 / TEXT)).line_height(em(13.0 * 1.3 / TEXT)).shadow(vec![BoxShadow::new(px(0.0), px(10.0), ca("deep", 0.85)).blur_radius(px(32.0))]).into_any_element()
        } else if self.friends {
            let boxed = frame.min_w(cpx(190.0)).p(cpx(5.0)).rounded(cpx(7.0)).border_1().border_color(line()).bg(ca("surface", 0.92)).text_size(if self.panel { cpx(12.0).into() } else { AbsoluteLength::from(em(1.0)) }).shadow(shadow);
            super::scope::fs(boxed.backdrop(backdrop::MENU.0, backdrop::MENU.1, cpx(7.0))).into_any_element()
        } else {
            frame.min_w(em(14.0)).p(em(0.35)).rounded(em(0.5)).border_1().border_color(line()).bg(ca("surface", 0.92)).text_size(em(1.0)).shadow(shadow).backdrop(backdrop::MENU.0, backdrop::MENU.1, em(0.5)).into_any_element()
        };
        Some(deferred(anchored().position(from).anchor(anchor).snap_to_window_with_margin(px(8.0)).child(list)).with_priority(2).into_any_element())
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
            return deferred(Empty).into_any_element();
        }
        let rows: Vec<AnyElement> = self.items.iter().enumerate().map(|(i, item)| self.cell(i, item, false, cx)).collect();
        let side = self.side(window, cx);
        // The list beside the menu lies outside it: a press there is not one outside the menu.
        let near = self.sub_place.clone();
        let outside = move |this: &mut Menu, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Menu>| {
            if this.sub.is_none() || !near.bounds().contains(&ev.position) {
                this.leave(window, cx);
            }
        };
        let main = if let Some(font) = self.chat.clone() {
            let list = self.keyed(chat_list(window), false, cx).on_mouse_down_out(cx.listener(outside)).font_family(font).text_size(em(13.0 / TEXT)).line_height(em(13.0 * 1.3 / TEXT)).children(rows);
            deferred(self.hung().child(list)).with_priority(2)
        } else if let Some(over) = self.over {
            let list = self.keyed(over_list(over), false, cx).on_mouse_down_out(cx.listener(outside)).occlude().children(rows);
            let blur = if over == Over::Account { 0.0 } else { 12.0 };
            deferred(self.hung().child(list.backdrop(blur, 1.0, px(8.0)))).with_priority(2)
        } else {
            let fr = self.friends;
            let list = self
                .keyed(div().id("menu"), false, cx)
                .on_mouse_down_out(cx.listener(outside))
                .occlude()
                .max_h(window.viewport_size().height - px(16.0))
                .overflow_y_scroll()
                .when(!fr, |d| d.min_w(em(14.0)).p(em(0.35)).rounded(em(0.5)).border_1().border_color(line()).bg(ca("surface", 0.92)))
                .when(fr, |d| d.when(self.panel, |d| d.min_w(cpx(190.0)).border_color(line())).when(!self.panel, |d| d.w(cpx(180.0)).border_color(hand::rim(0.45))).p(cpx(5.0)).rounded(cpx(7.0)).border_1().bg(ca("surface", 0.92)))
                .flex()
                .flex_col()
                .shadow(vec![BoxShadow::new(px(0.0), px(0.0), ca("accent", 0.2)).blur_radius(px(18.0)), BoxShadow::new(px(0.0), px(14.0), black().opacity(0.6)).blur_radius(px(36.0))])
                .font_family(mono())
                .text_size(if self.panel { cpx(12.0).into() } else { AbsoluteLength::from(em(1.0)) })
                .as_float()
                .children(rows);
            if fr {
                let list = list.backdrop(backdrop::MENU.0, backdrop::MENU.1, cpx(7.0));
                deferred(self.hung().child(super::scope::fs(list))).with_priority(2)
            } else {
                deferred(self.hung().child(list.backdrop(backdrop::MENU.0, backdrop::MENU.1, em(0.5)))).with_priority(2)
            }
        };
        // Nothing of its own to lay out: the two lists are placed in the window.
        div().absolute().child(main).children(side).into_any_element()
    }
}

/// The box of the overlay page's small menus.
fn over_list(over: Over) -> Stateful<Div> {
    let shade = |color: Hsla, dy: f32, blur: f32| BoxShadow::new(px(0.0), px(dy), color).blur_radius(px(blur));
    let list = div().id("menu").flex().flex_col().rounded(px(8.0)).border_1();
    match over {
        Over::Place(width) => list
            .min_w(px(width))
            .p(px(6.0))
            .border_color(hand::rim(0.5))
            .bg(ca("surface", 0.8))
            .font_family(mono())
            .text_size(px(11.0))
            .line_height(crate::line::tall(&mono(), px(11.0)))
            .shadow(vec![shade(black().opacity(0.6), 12.0, 30.0), shade(ca("accent", 0.25), 0.0, 18.0)])
            .as_float(),
        Over::Account => list
            .min_w(px(176.0))
            .p(px(4.0))
            .border_color(hand::rim(0.45))
            .bg(ca("surface", 0.97))
            .font_family(super::shape::sans())
            .text_size(px(12.0))
            .line_height(px(14.0))
            .shadow(vec![shade(black().opacity(0.55), 10.0, 28.0)])
            .as_float(),
    }
}

/// The chat window's menu box: the plain panel with its border and shadow.
fn chat_list(window: &Window) -> Stateful<Div> {
    div()
        .id("menu")
        .occlude()
        .max_h(window.viewport_size().height - px(16.0))
        .overflow_y_scroll()
        .min_w(em(170.0 / TEXT))
        .max_w(em(260.0 / TEXT))
        .p(em(4.0 / TEXT))
        .flex()
        .flex_col()
        .rounded(em(4.0 / TEXT))
        .border_1()
        .border_color(hand::rim(0.3))
        .bg(c("panel"))
        .shadow(vec![BoxShadow::new(px(0.0), px(10.0), ca("deep", 0.85)).blur_radius(em(32.0 / TEXT).to_pixels(window.rem_size()))])
        .as_float()
}
