//! The chat window's inside: the tabs, the conversation as a virtual list, the card on hover and the message box
//! (messages.js, the CHAT half).

pub(crate) mod ask;
mod card;
mod composer;
mod keys;
mod lines;
mod log;
mod select;
mod tabs;

use card::Card;
use keys::*;
use select::*;
use crate::body::{self, Part, Press, Read, Shown, Spot};
use crate::data::{self, Friend, WhoXp};
use crate::emoji::{self, Closed, Emoji, Picked, Picker};
use crate::parts::{self, CODE, COPY, EMOJI, NUDGE, REPLY, SEND, jolt_css, pic};
use crate::store::{Change, Draft, Entry, Messages, MessagesEvent, Msg, Nudge, Place, Sent};
use crate::{hooks, native, sans, text, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Copy, InputEditorStyle, Enter, Escape, IndentInline, InputEvent, MoveDown, MoveUp, Paste, Textarea, TextareaState};
use orbiterm_base::text::cut_utf16 as cut;
use orbiterm_base::{t, tp};
use orbiterm_cloud::messages::Quote;
use orbiterm_cloud::{orbs, xp};
use orbiterm_ui::hand::{self, Looks};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::pages::Page;
use orbiterm_ui::person::{self, Mark, admin_mark, dot, presence_color, rank_color};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{self as ui, c, ca, icons, layer, mono, one_line};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

/// The longest text, and the longest code: with its fence it is 8000.
const TEXT_MAX: usize = 2000;
const CODE_MAX: usize = 7990;
const TAB: f32 = 189.0;
const MORE: f32 = 42.0;
/// How long a new line slides in, its mark jolts, and the line a quote led to stays lit.
const SLIDE: Duration = Duration::from_millis(250);
const FLASH: Duration = Duration::from_millis(1200);
const JOLT: Duration = Duration::from_millis(1600);

impl Selected {
    fn range(&self) -> (Spot, Spot) {
        (self.from.0.min(self.to.0), self.from.1.max(self.to.1))
    }

    fn is_empty(&self) -> bool {
        let (a, b) = self.range();
        a == b
    }
}

pub struct ChatPage {
    store: Entity<Messages>,
    /// Whether it fills a window of its own: then its tabs drag that window and Esc closes a tab.
    own: bool,
    list: ListState,
    input: Entity<TextareaState>,
    /// The chat on the screen: whose draft the box holds.
    shown: Option<String>,
    holder: Option<(String, bool)>,
    /// The rows of the empty box's wrapped hint, as of the last drawing: the box is as tall as they are.
    hint: usize,
    reply: Option<Quote>,
    picker: Option<(Entity<Picker>, [Subscription; 2])>,
    menu: Option<(Entity<Menu>, Subscription)>,
    suggest: Vec<&'static Emoji>,
    suggest_at: usize,
    code: bool,
    lang: String,
    /// `/nudge` was sent from the box: it empties once the nudge went.
    nudging: bool,
    reads: HashMap<String, Rc<Read>>,
    /// Code boxes shown whole, and the one just copied.
    open: HashSet<String>,
    copied: Option<(String, Task<()>)>,
    /// The line under the mouse, whose tools show.
    over: Option<String>,
    on_tools: bool,
    selected: Option<Selected>,
    /// The drawn text of the message with the selection.
    parts: Rc<RefCell<Vec<Part>>>,
    wait_card: Option<Task<()>>,
    card: Option<Card>,
    fresh: Option<(String, Instant)>,
    flash: Option<(String, Instant)>,
    /// Whether that message was drawn since.
    found: Rc<Cell<bool>>,
    /// A word that shows for a moment above the box (main's `.mb-toast`).
    said: Option<(SharedString, Task<()>)>,
    /// Tabs that were just nudged.
    jolts: HashMap<String, Instant>,
    /// The message a quote leads to, and how many older pages it took so far.
    jump: Option<(String, u8)>,
    /// Where the page was drawn.
    area: Rc<Cell<Bounds<Pixels>>>,
    clock: Option<Task<()>>,
    drawn: Instant,
    focus: FocusHandle,
    _subs: [Subscription; 3],
}

impl Focusable for ChatPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx).clone()
    }
}

impl Page for ChatPage {
    fn title(&self, cx: &App) -> SharedString {
        let s = self.store.read(cx);
        match s.front.as_deref().filter(|_| s.tabs.len() == 1) {
            Some(f) => s.name_of(f).into(),
            _ => t("cloud.friends.message").into(),
        }
    }
}

impl ChatPage {
    pub fn new(store: Entity<Messages>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 6).submit_on_enter(true));
        let subs = [
            cx.subscribe_in(&store, window, |this, _, ev: &MessagesEvent, window, cx| this.heard(ev, window, cx)),
            cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.typed(window, cx);
                }
            }),
            cx.observe(&input, |this, input, cx| {
                if input.read(cx).hint_rows() != this.hint {
                    cx.notify();
                }
            }),
        ];
        let list = ListState::new(0, ListAlignment::Top, px(400.0));
        let page = cx.weak_entity();
        list.set_scroll_handler(move |_, _, cx| {
            let _ = page.update(cx, |p, cx| p.hide_card(cx));
        });
        let mut page = ChatPage {
            store,
            own: false,
            list,
            input,
            shown: None,
            holder: None,
            hint: 0,
            reply: None,
            picker: None,
            menu: None,
            suggest: Vec::new(),
            suggest_at: 0,
            code: false,
            lang: String::new(),
            nudging: false,
            reads: HashMap::new(),
            open: HashSet::new(),
            copied: None,
            over: None,
            on_tools: false,
            selected: None,
            parts: Rc::default(),
            wait_card: None,
            card: None,
            fresh: None,
            flash: None,
            found: Rc::default(),
            said: None,
            jolts: HashMap::new(),
            jump: None,
            area: Rc::default(),
            clock: None,
            drawn: Instant::now(),
            focus: cx.focus_handle(),
            _subs: subs,
        };
        page.swap(window, cx);
        page
    }

    /// The box a message is written in.
    pub fn input(&self) -> &Entity<TextareaState> {
        &self.input
    }

    /// The same for a window of its own.
    pub fn in_window(store: Entity<Messages>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self::new(store, window, cx);
        page.own = true;
        page
    }

    // ----- what the store says -----

    fn heard(&mut self, ev: &MessagesEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            MessagesEvent::Friends => self.swap(window, cx),
            MessagesEvent::Conv(id, change) if self.shown.as_ref() == Some(id) => self.sync(change, cx),
            MessagesEvent::Shake(id) if self.shown.as_ref() != Some(id) => _ = self.jolts.insert(id.clone(), Instant::now()),
            MessagesEvent::Say(text) => return self.say(text.clone(), cx),
            MessagesEvent::Nudged(id) => {
                if std::mem::take(&mut self.nudging) && self.shown.as_ref() == Some(id) && is_nudge(&self.input.read(cx).value()) {
                    self.input.update(cx, |i, cx| i.set_value("", window, cx));
                    self.keep_draft(cx);
                }
            }
            _ => return,
        }
        cx.notify();
    }

    /// How many rows the list has: a row above the lines and one under them.
    fn rows(&self, cx: &App) -> usize {
        self.shown.as_ref().and_then(|id| self.store.read(cx).convs.get(id)).map_or(0, |c| c.entries.len()) + 2
    }

    fn to_newest(&self) {
        self.list.scroll_to_end();
        self.list.set_follow_mode(FollowMode::Tail);
    }

    fn sync(&mut self, change: &Change, cx: &mut Context<Self>) {
        match change {
            Change::Reset => {
                self.list.reset(self.rows(cx));
                self.to_newest();
            }
            Change::Lines { at, now, fresh } => {
                let at = at.start + 1..at.end + 1;
                // The same number of lines: what is on the screen stays where it is.
                if at.len() == *now { self.list.remeasure_items(at) } else { self.list.splice(at, *now) }
                if let Some(key) = fresh {
                    self.fresh = Some((key.clone(), Instant::now()));
                    let mine = self.shown.as_ref().and_then(|id| self.store.read(cx).convs.get(id)?.entries.last()).is_some_and(|e| e.key() == *key && e.mine());
                    if mine {
                        self.to_newest();
                    }
                }
            }
            Change::Older(n) => {
                let top = self.list.logical_scroll_top();
                self.list.splice(1..1, *n);
                if *n > 0 && top.item_ix == 0 {
                    self.list.scroll_to(ListOffset { item_ix: n + 1, offset_in_item: px(0.0) });
                }
                if let Some((uuid, tries)) = self.jump.take() {
                    if *n > 0 { self.jump_to(uuid, tries + 1, cx) } else { self.say(t("messages.jump.far"), cx) }
                }
            }
        }
    }

    /// Another chat came to the front: its draft into the box, its newest line in view.
    fn swap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.store.read(cx).front.clone();
        if now == self.shown {
            return;
        }
        self.shown = now.clone();
        self.reads.clear();
        self.open.clear();
        (self.reply, self.jump, self.selected, self.over, self.fresh, self.flash) = (None, None, None, None, None, None);
        self.nudging = false;
        self.close_picker(false, window, cx);
        self.suggest.clear();
        self.hide_card(cx);
        if let Some(id) = &now {
            self.jolts.remove(id);
        }
        let d = now.map(|id| self.store.read(cx).draft(&id)).unwrap_or_default();
        self.set_mode(d.code, window, cx);
        self.lang = d.lang;
        self.write(d.text, window, cx);
        self.list.reset(self.rows(cx));
        self.to_newest();
        self.focus_box(window, cx);
        cx.notify();
    }

    fn show_tab(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.store.update(cx, |m, cx| m.show(id, cx));
        self.focus_box(window, cx);
    }

    /// Goes through the tabs, round the end.
    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let s = self.store.read(cx);
        let Some(at) = s.tabs.iter().position(|t| Some(t) == s.front.as_ref()).filter(|_| s.tabs.len() > 1) else { return };
        let next = s.tabs[(at as isize + by).rem_euclid(s.tabs.len() as isize) as usize].clone();
        self.show_tab(&next, window, cx);
    }

    fn close_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        self.store.update(cx, |m, cx| m.close(id, cx));
    }

    // ----- the box -----

    fn focus_box(&self, window: &mut Window, cx: &mut App) {
        let f = self.input.read(cx).focus_handle(cx).clone();
        window.focus(&f, cx);
    }

    // ----- selecting -----

    // ----- a quote's message -----

    // ----- the card on hover -----

    // ----- the clock of the nudge -----

    // ----- drawing: the top -----

    // ----- drawing: the lines -----

    // ----- drawing: the box -----
}

fn ease_out(p: f32) -> f32 {
    1.0 - (1.0 - p.clamp(0.0, 1.0)).powi(3)
}

impl ChatPage {
    /// The open chat with its field, or the empty page.
    fn body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        match self.shown.clone() {
            None => ui::controls::empty(icons::FEEDBACK, t("cloud.friends.message"), t("messages.last.none")).into_any_element(),
            Some(id) => {
                let s = self.store.read(cx);
                let gone = s.friend(&id).is_none() && !s.waits_for(&id);
                let rows = list(self.list.clone(), cx.processor(|this, ix, window, cx| this.row(ix, window, cx))).scroll_bar(orbiterm_ui::scroll::thin()).size_full();
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(div().flex_1().min_h_0().child(rows))
                    // Removed from friends: what was said stays, but nothing more goes out.
                    .when(gone, |d| {
                        d.child(
                            div()
                                .flex_none()
                                .mx(u(10.0))
                                .mb(u(6.0))
                                .px(u(10.0))
                                .py(u(6.0))
                                .rounded(u(4.0))
                                .border_1()
                                .border_color(ca("red", 0.45))
                                .bg(ca("red", 0.08))
                                .text_size(u(12.0))
                                .text_center()
                                .text_color(c("red"))
                                .when(hand::own(), |d| d.relative().py_0().line_height(u(18.0)).border_0().bg(transparent_black()).text_left().children(hand::beside(c("red"))))
                                .child(t("messages.chat.notFriends")),
                        )
                    })
                    .child(self.composer(&id, window, cx))
                    .into_any_element()
            }
        }
    }

    /// What was just said to you, above the field.
    fn word(&self) -> Option<Div> {
        self.said.as_ref().map(|(text, _)| {
            div().absolute().left_0().right_0().bottom(u(76.0)).flex().justify_center().child(
                div()
                    .px(u(10.0))
                    .py(u(3.0))
                    .rounded(u(10.0))
                    .border_1()
                    .border_color(orbiterm_ui::hand::rim(0.4))
                    .bg(ca("bg", 0.95))
                    .text_size(u(12.0))
                    .line_height(u(18.0))
                    .text_color(c("hi"))
                    .when(hand::own(), |d| d.as_float().text_color(hand::heading(c("amber"))))
                    .child(text.clone()),
            )
        })
    }
}

impl Render for ChatPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Something moves only while one of these is on its way.
        self.fresh.take_if(|f| f.1.elapsed() > JOLT);
        self.flash.take_if(|f| f.1.elapsed() > FLASH);
        self.jolts.retain(|_, at| at.elapsed() < JOLT);
        // With Reduce Motion only the soft ring (0.9 s) moves.
        let moving = if native::reduce_motion() {
            self.fresh.iter().any(|f| f.1.elapsed().as_secs_f32() < 0.9) || self.jolts.values().any(|at| at.elapsed().as_secs_f32() < 0.9)
        } else {
            self.fresh.is_some() || !self.jolts.is_empty()
        };
        if moving || self.flash.is_some() {
            window.request_animation_frame();
        }
        if self.list.item_count() != self.rows(cx) {
            self.list.reset(self.rows(cx));
            self.to_newest();
        }
        let card = self.card.take().and_then(|c| {
            let drawn = self.card(&c, cx);
            self.card = drawn.is_some().then_some(c);
            drawn
        });
        let body = self.body(window, cx);
        div()
            .id("chat")
            .key_context("Chat")
            .track_focus(&self.focus)
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .font_family(sans())
            .text_color(c("txt"))
            .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                if this.escape(window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, key: &Enter, window, cx| this.enter(key, window, cx)))
            .capture_action(cx.listener(|this, _: &MoveUp, _, cx| this.arrow(false, cx)))
            .capture_action(cx.listener(|this, _: &MoveDown, _, cx| this.arrow(true, cx)))
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| this.tab_key(window, cx)))
            .capture_action(cx.listener(|this, _: &Paste, window, cx| this.paste(window, cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| this.copy(cx)))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| this.key(ev, window, cx)))
            .on_key_up(cx.listener(|this, ev: &KeyUpEvent, _, cx| {
                if matches!(ev.keystroke.key.as_str(), "left" | "right") {
                    this.look_up(cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| this.dragged(ev, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| {
                if let Some(s) = &mut this.selected {
                    s.dragging = false;
                }
            }))
            // A press anywhere else takes the selection away; the message's own comes after this one.
            .capture_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                this.hide_card(cx);
                if ev.button == MouseButton::Left && !ev.modifiers.shift && this.selected.take().is_some() {
                    cx.notify();
                }
            }))
            .child(self.measure(cx))
            .child(self.bar(window, cx))
            .child(body)
            .children(card)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
            .children(self.word())
    }
}

impl ChatPage {
    /// Keeps where the page is drawn; the tabs that fit follow its width.
    fn measure(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (area, page) = (self.area.clone(), cx.weak_entity());
        let keep = move |b: Bounds<Pixels>, _: &mut Window, cx: &mut App| {
            if area.replace(b).size.width != b.size.width {
                cx.defer(move |cx| _ = page.update(cx, |_, cx| cx.notify()));
            }
        };
        canvas(keep, |_, _, _, _| {}).absolute().inset_0()
    }

    /// Says a word above the box for 1.6 s.
    pub(super) fn say(&mut self, text: String, cx: &mut Context<Self>) {
        let gone = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(1600)).await;
            let _ = this.update(cx, |p, cx| {
                p.said = None;
                cx.notify();
            });
        });
        self.said = Some((text.into(), gone));
        cx.notify();
    }
}
