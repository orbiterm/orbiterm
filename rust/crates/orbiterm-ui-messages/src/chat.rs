//! The chat window's inside: the tabs, the conversation as a virtual list, the card on hover and the message box
//! (messages.js, the CHAT half).

use crate::body::{self, Part, Press, Read, Shown, Spot};
use crate::data::{self, Friend, WhoXp};
use crate::emoji::{self, Closed, Emoji, Picked, Picker};
use crate::parts::{self, CODE, COPY, EMOJI, NUDGE, REPLY, SEND, admin_mark, count_chip, dot, jolt, pic, presence_color, rank_color};
use crate::store::{Change, Draft, Entry, Messages, MessagesEvent, Msg, Nudge, Place, Sent};
use crate::{hooks, native, rem, sans, text, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Copy, InputEditorStyle, Enter, Escape, IndentInline, InputEvent, MoveDown, MoveUp, Paste, Textarea, TextareaState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::messages::Quote;
use orbiterm_cloud::{orbs, xp};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::pages::Page;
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

/// The text selected in one message. `from` is what the first click took: a place, a word or a line.
struct Selected {
    key: String,
    from: (Spot, Spot),
    to: (Spot, Spot),
    clicks: usize,
    dragging: bool,
}

impl Selected {
    fn range(&self) -> (Spot, Spot) {
        (self.from.0.min(self.to.0), self.from.1.max(self.to.1))
    }

    fn is_empty(&self) -> bool {
        let (a, b) = self.range();
        a == b
    }
}

/// The card of the person under the mouse, beside what it is about.
struct Card {
    who: String,
    by: Bounds<Pixels>,
    under: bool,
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
    /// Tabs that were just nudged.
    jolts: HashMap<String, Instant>,
    /// The message a quote leads to, and how many older pages it took so far.
    jump: Option<(String, u8)>,
    width: Rc<Cell<Pixels>>,
    clock: Option<Task<()>>,
    drawn: Instant,
    focus: FocusHandle,
    _subs: [Subscription; 2],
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

    fn icon(&self) -> &'static str {
        icons::FEEDBACK
    }
}

impl ChatPage {
    pub fn new(store: Entity<Messages>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 5).submit_on_enter(true));
        let subs = [
            cx.subscribe_in(&store, window, |this, _, ev: &MessagesEvent, window, cx| this.heard(ev, window, cx)),
            cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
                if matches!(ev, InputEvent::Change) {
                    this.typed(window, cx);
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
            jolts: HashMap::new(),
            jump: None,
            width: Rc::default(),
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
            MessagesEvent::Conv(id, change) if self.shown.as_ref() == Some(id) => self.sync(change, window, cx),
            MessagesEvent::Shake(id) if self.shown.as_ref() != Some(id) => _ = self.jolts.insert(id.clone(), Instant::now()),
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

    fn sync(&mut self, change: &Change, window: &mut Window, cx: &mut Context<Self>) {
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
                    if *n > 0 { self.jump_to(uuid, tries + 1, window, cx) } else { layer::toast(t("messages.jump.far"), cx) }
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

    /// Puts text in the box, with the caret after it.
    fn write(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let end = text.len();
        self.input.update(cx, |i, cx| {
            i.set_value(text, window, cx);
            i.set_selected_range(end..end, cx);
        });
    }

    fn keep_draft(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = &self.shown {
            let d = Draft { text: self.input.read(cx).value().to_string(), code: self.code, lang: self.lang.clone() };
            self.store.update(cx, |m, _| m.set_draft(id, d));
        }
    }

    fn set_mode(&mut self, code: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.code = code;
        self.lang.clear();
        self.suggest.clear();
        self.input.update(cx, |i, cx| {
            i.set_submit_on_enter(!code, cx);
            i.set_soft_wrap(!code, window, cx);
            i.set_auto_grow(1, if code { 10 } else { 5 }, cx);
        });
        cx.notify();
    }

    /// Code mode on or off, as its button and "Send as text" do. Text that is there already tells its language.
    fn switch_mode(&mut self, code: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.set_mode(code, window, cx);
        let text = self.input.read(cx).value();
        if code && !text.trim().is_empty() {
            self.lang = text::guess_lang(&text);
        }
        self.keep_draft(cx);
        self.focus_box(window, cx);
    }

    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = self.input.read(cx).value();
        let max = if self.code { CODE_MAX } else { TEXT_MAX };
        if v.encode_utf16().count() > max {
            self.write(cut(&v, max), window, cx);
        }
        self.look_up(cx);
        self.keep_draft(cx);
        cx.notify();
    }

    /// The emoji whose name is being typed before the caret.
    fn look_up(&mut self, cx: &mut Context<Self>) {
        let i = self.input.read(cx);
        let v = i.value();
        let name = v.get(..i.cursor()).filter(|_| !self.code).and_then(emoji::typed_name);
        let found = name.map(emoji::suggest).unwrap_or_default();
        if self.suggest.iter().map(|e| &e.ch).ne(found.iter().map(|e| &e.ch)) {
            self.suggest = found;
            self.suggest_at = 0;
            cx.notify();
        }
    }

    fn take_suggestion(&mut self, n: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(e) = self.suggest.get(n).copied() else { return };
        let i = self.input.read(cx);
        let to = i.cursor();
        let Some(from) = i.value().get(..to).and_then(|b| b.rfind(':')) else { return };
        Messages::used_emoji(&e.ch);
        self.insert(format!("{} ", e.ch), Some(from..to), window, cx);
    }

    /// Writes into the box where its caret is, or over a stretch of its text.
    fn insert(&mut self, text: String, over: Option<std::ops::Range<usize>>, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| {
            if let Some(r) = over {
                i.set_selected_range(r, cx);
            }
            i.replace(text, window, cx);
        });
        self.typed(window, cx);
        self.suggest.clear();
    }

    fn can_write(&self, cx: &App) -> bool {
        self.shown.as_ref().is_some_and(|id| self.store.read(cx).friend(id).is_some())
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.shown.clone().filter(|_| self.can_write(cx)) else { return };
        let text = self.input.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        if !self.code && is_nudge(&text) {
            self.nudging = true;
            return self.store.update(cx, |m, cx| m.nudge(&id, cx));
        }
        let body = if self.code {
            let code = text.trim_end().trim_start_matches('\n');
            let lang = if self.lang.is_empty() { text::guess_lang(code) } else { self.lang.clone() };
            format!("```{lang}\n{code}\n```")
        } else {
            text.trim().to_owned()
        };
        self.write(String::new(), window, cx);
        self.set_mode(false, window, cx);
        self.keep_draft(cx);
        let quote = self.reply.take();
        self.store.update(cx, |m, cx| m.send(&id, body, quote, cx));
        cx.notify();
    }

    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Code pasted into an empty box goes as code; "Send as text" undoes it.
        let i = self.input.read(cx);
        if self.code || !i.value().trim().is_empty() || !i.focus_handle(cx).is_focused(window) {
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()).filter(|t| text::looks_like_code(t)) else { return };
        cx.stop_propagation();
        self.set_mode(true, window, cx);
        self.write(cut(&text.trim_end().replace("\r\n", "\n"), CODE_MAX), window, cx);
        self.switch_mode(true, window, cx);
    }

    fn start_reply(&mut self, m: &Msg, window: &mut Window, cx: &mut Context<Self>) {
        self.reply = Some(Quote { uuid: Some(m.uuid.clone()), who: if m.mine { "me" } else { "them" }.into(), text: text::quote_line(&m.body) });
        self.focus_box(window, cx);
        cx.notify();
    }

    fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.suggest.clear();
        let picker = cx.new(|cx| Picker::new(window, cx));
        let subs = [
            // It stays open, for more than one.
            cx.subscribe_in(&picker, window, |this, _, ev: &Picked, window, cx| {
                this.insert(ev.0.clone(), None, window, cx);
                this.focus_box(window, cx);
            }),
            cx.subscribe_in(&picker, window, |this, _, _: &Closed, window, cx| _ = this.close_picker(true, window, cx)),
        ];
        let f = picker.read(cx).focus_handle(cx);
        window.focus(&f, cx);
        self.picker = Some((picker, subs));
        cx.notify();
    }

    fn close_picker(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let was = self.picker.take().is_some();
        if was && back {
            self.focus_box(window, cx);
        }
        cx.notify();
        was
    }

    /// The nearest thing first: the card, the emoji, a suggestion, code mode, the reply; then the tab.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if layer::has_sheet(window, cx) {
            return false;
        }
        self.hide_card(cx);
        if self.menu.take().is_some() || self.close_picker(true, window, cx) {
        } else if !self.suggest.is_empty() {
            self.suggest.clear();
        } else if self.code {
            self.switch_mode(false, window, cx);
        } else if self.reply.take().is_some() {
        } else if let Some(id) = self.shown.clone().filter(|_| self.own) {
            self.close_tab(&id, cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    fn enter(&mut self, key: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if !self.input.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        if !self.suggest.is_empty() && !key.shift && !key.secondary {
            self.take_suggestion(self.suggest_at, window, cx);
        } else if if self.code { key.secondary } else { !key.shift } {
            self.send(window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn arrow(&mut self, down: bool, cx: &mut Context<Self>) {
        let n = self.suggest.len();
        if n > 0 {
            self.suggest_at = (self.suggest_at + if down { 1 } else { n - 1 }) % n;
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn tab_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.input.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        if !self.suggest.is_empty() {
            self.take_suggestion(self.suggest_at, window, cx);
        } else if self.code {
            self.insert("  ".into(), None, window, cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        let by = match ev.keystroke.key.as_str() {
            "tab" if m.control => if m.shift { -1 } else { 1 },
            "pagedown" if m.control => 1,
            "pageup" if m.control => -1,
            "]" | "}" if m.platform && m.shift => 1,
            "[" | "{" if m.platform && m.shift => -1,
            "w" if m.secondary(cx) && !m.shift && self.own => {
                if let Some(id) = self.shown.clone() {
                    self.close_tab(&id, cx);
                }
                return cx.stop_propagation();
            }
            "escape" => {
                if self.escape(window, cx) {
                    cx.stop_propagation();
                }
                return;
            }
            k @ ("c" | "a") if m.secondary(cx) && !m.shift && self.focus.is_focused(window) => {
                if k == "c" { self.copy(cx) } else { self.select_all(cx) }
                return cx.stop_propagation();
            }
            _ => {
                // Typing anywhere writes in the box.
                if let Some(ch) = ev.keystroke.key_char.as_ref().filter(|ch| !m.control && !m.platform && !m.alt && !ch.chars().any(char::is_control))
                    && self.focus.is_focused(window)
                    && self.can_write(cx)
                {
                    self.focus_box(window, cx);
                    self.insert(ch.clone(), None, window, cx);
                    self.look_up(cx);
                    cx.stop_propagation();
                }
                return;
            }
        };
        self.step(by, window, cx);
        cx.stop_propagation();
    }

    // ----- selecting -----

    fn pressed(&mut self, key: &str, parts: &[Part], ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = body::spot(parts, ev.position) else { return };
        let took = taken(parts, at, ev.click_count);
        match &mut self.selected {
            Some(s) if ev.modifiers.shift && s.key == key => (s.to, s.dragging) = (took, true),
            s => *s = Some(Selected { key: key.to_owned(), from: took, to: took, clicks: ev.click_count, dragging: true }),
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn dragged(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(s) = self.selected.as_mut().filter(|s| s.dragging) else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            s.dragging = false;
            return;
        }
        let parts = self.parts.borrow();
        let Some(at) = body::spot(&parts, ev.position) else { return };
        let to = taken(&parts, at, s.clicks);
        if s.to != to {
            s.to = to;
            cx.notify();
        }
    }

    fn copy(&self, cx: &mut App) {
        if let Some(s) = self.selected.as_ref().filter(|s| !s.is_empty()) {
            cx.write_to_clipboard(ClipboardItem::new_string(body::selected_text(&self.parts.borrow(), s.range())));
        }
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        let parts = self.parts.borrow();
        if let (Some(s), Some(last)) = (self.selected.as_mut(), parts.last()) {
            s.from = Default::default();
            s.to = (Spot::default(), Spot { part: parts.len() - 1, at: last.text.len() });
            cx.notify();
        }
    }

    // ----- a quote's message -----

    fn jump_to(&mut self, uuid: String, tries: u8, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.shown.clone() else { return };
        let conv = self.store.read(cx).convs.get(&id);
        let at = conv.and_then(|c| c.entries.iter().position(|e| e.msg().is_some_and(|m| m.uuid == uuid)));
        if let Some(at) = at {
            let ix = at + 1;
            self.list.scroll_to(ListOffset { item_ix: ix, offset_in_item: px(0.0) });
            // Into the middle, once the rows around it are laid out.
            let list = self.list.clone();
            cx.on_next_frame(window, move |_, _, cx| {
                let row = list.bounds_for_item(ix).map_or(px(0.0), |b| b.size.height);
                list.scroll_by(-(list.viewport_bounds().size.height - row).max(px(0.0)) / 2.0);
                cx.notify();
            });
            self.flash = Some((uuid, Instant::now()));
            cx.notify();
        } else if tries < 6 && conv.is_some_and(|c| c.more) {
            self.jump = Some((uuid, tries));
            self.store.update(cx, |m, cx| m.load_older(&id, cx));
        } else {
            layer::toast(t("messages.jump.far"), cx);
        }
    }

    // ----- the card on hover -----

    fn hovered(&mut self, who: &str, by: Bounds<Pixels>, under: bool, inside: bool, cx: &mut Context<Self>) {
        if !inside {
            return self.hide_card(cx);
        }
        let who = who.to_owned();
        self.wait_card = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let _ = this.update(cx, |p, cx| {
                if p.menu.is_none() && !p.store.read(cx).who(&who, cx).gone {
                    p.card = Some(Card { who, by, under });
                    cx.notify();
                }
            });
        }));
    }

    fn hide_card(&mut self, cx: &mut Context<Self>) {
        self.wait_card = None;
        if self.card.take().is_some() {
            cx.notify();
        }
    }

    /// Ties an element to somebody: their card on hover, their page on a click, their menu on a right click.
    fn about(&self, el: Stateful<Div>, who: &str, under: bool, click: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let by = Rc::new(Cell::new(Bounds::default()));
        let (seen, id, menu_id, page_id) = (by.clone(), who.to_owned(), who.to_owned(), who.to_owned());
        el.child(canvas(move |b, _, _| seen.set(b), |_, _, _, _| {}).absolute().inset_0())
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| this.hovered(&id, by.get(), under, *inside, cx)))
            .when(click, |d| {
                d.cursor(pointer()).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.profile(&page_id, cx);
                }))
            })
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                let menu = parts::person_menu(&this.store, &menu_id, Place::Chat, ev.position, window, cx);
                this.show_menu(menu, cx);
            }))
    }

    fn profile(&mut self, who: &str, cx: &mut Context<Self>) {
        self.hide_card(cx);
        if !self.store.read(cx).who(who, cx).gone {
            let who = who.to_owned();
            self.store.update(cx, |_, cx| cx.emit(MessagesEvent::Profile(who)));
        }
    }

    fn show_menu(&mut self, menu: Entity<Menu>, cx: &mut Context<Self>) {
        self.hide_card(cx);
        menu.update(cx, |m, _| m.chat_look(sans()));
        let sub = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, sub));
        cx.notify();
    }

    fn message_menu(&mut self, m: &Msg, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut items = Vec::new();
        if m.can_reply() {
            let (this, m) = (cx.entity(), m.clone());
            items.push(Item::new(t("messages.menu.reply"), move |window, cx| this.update(cx, |p, cx| p.start_reply(&m, window, cx))));
        }
        if !m.sealed && !m.body.is_empty() {
            let body = m.body.clone();
            items.push(Item::new(t("messages.menu.copyText"), move |_, cx| copy_text(&body, cx)));
            if let Some(code) = body::code_of(&m.body) {
                items.push(Item::new(t("messages.menu.copyCode"), move |_, cx| copy_code(&code, cx)));
            }
        }
        if !items.is_empty() {
            let menu = Menu::open(items, at, window, cx);
            self.show_menu(menu, cx);
        }
    }

    // ----- the clock of the nudge -----

    /// While the nudge waits its button counts down once a second, only as long as this is drawn.
    fn arm_clock(&mut self, waiting: bool, cx: &mut Context<Self>) {
        self.drawn = Instant::now();
        if !waiting {
            self.clock = None;
        } else if self.clock.is_none() {
            self.clock = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    let on = this.update(cx, |p, cx| {
                        let on = p.drawn.elapsed() < Duration::from_secs(3);
                        if !on {
                            p.clock = None;
                        }
                        cx.notify();
                        on
                    });
                    if !matches!(on, Ok(true)) {
                        break;
                    }
                }
            }));
        }
    }

    // ----- drawing: the top -----

    fn tab(&self, id: &str, front: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (who, unread, nudged) = {
            let s = self.store.read(cx);
            (s.who(id, cx), !front && s.friend(id).is_some_and(|f| f.unread_all() > 0), !front && s.nudged.contains(id))
        };
        let state = data::presence_label(&who.presence, who.afk);
        let sub = match &who.xp {
            _ if who.gone => t("messages.tab.gone"),
            _ if nudged => t("messages.tab.nudged"),
            Some(x) if !who.admin => format!("{state}{}", tp("messages.tab.lv", &[("level", &x.level.to_string())])),
            _ => state,
        };
        let shake = self.jolts.get(id).and_then(|at| jolt(at.elapsed())).unwrap_or_default();
        let group = SharedString::from(format!("tab-{id}"));
        let (show, close, middle) = (id.to_owned(), id.to_owned(), id.to_owned());
        let picture = div().id("pic").relative().flex_none().size(u(28.0)).mr(u(9.0)).child(pic(&who, 28.0, cx));
        let name = div().id("name").min_w_0().child(one_line(who.short.clone())).text_size(u(12.0)).line_height(u(15.0)).font_weight(FontWeight::SEMIBOLD).text_color(presence_color(&who.presence).opacity(if front { 1.0 } else { 0.85 }));
        let page = |d: Stateful<Div>, cx: &mut Context<Self>| {
            let id = id.to_owned();
            d.when(front && !who.gone, |d| {
                d.cursor(pointer()).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.profile(&id, cx);
                }))
            })
        };
        let (picture, name) = (page(picture, cx), page(name, cx).when(front, |d| d.hover(|s| s.underline())));
        let base = div()
            .id(group.clone())
            .group(group.clone())
            .relative()
            .left(u(shake.0 * 0.4))
            .top(u(shake.1 * 0.4))
            .flex()
            .flex_none()
            .items_center()
            .w(u(TAB))
            .h(u(36.0))
            .pl(u(10.0))
            .pr(u(6.0))
            .rounded_t(u(3.0))
            .overflow_hidden()
            .map(|d| if front { d.bg(ca("glass-top", 0.95)) } else { d.hover(|s| s.bg(ca("glass-top", 0.45))) })
            .aria_label(format!("{}, {sub}", who.short))
            // News in a tab at the back: the accent glows from its corner.
            .when(unread, |d| {
                d.child(div().absolute().right_0().bottom_0().w(u(110.0)).h_full().bg(linear_gradient(115.0, linear_color_stop(ca("accent", 0.0), 0.35), linear_color_stop(ca("accent", 0.42), 1.0))))
                    .child(div().absolute().right(u(4.0)).bottom(u(4.0)).size(u(4.0)).rounded_full().bg(c("accent")))
            })
            .child(picture)
            .child(
                div().flex().flex_col().flex_1().min_w_0().child(name).child(
                    div()
                        .flex()
                        .items_center()
                        .text_size(u(10.0))
                        .line_height(u(13.0))
                        .text_color(if unread || nudged { c("accent-soft") } else { c("dim") })
                        .when(who.admin, |d| d.child(admin_mark().ml_0().mr(u(5.0))))
                        .child(one_line(sub)),
                ),
            )
            .child(
                div()
                    .id("x")
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(u(24.0))
                    .ml(u(2.0))
                    .rounded(u(3.0))
                    .text_color(c("dim"))
                    .cursor(pointer())
                    .hover(|s| s.bg(ca("accent", 0.18)).text_color(c("hi")))
                    .when(!front, |d| d.invisible().group_hover(group, |s| s.visible()))
                    .aria_label(t("messages.tab.close"))
                    .tooltip(ui::tip(t("messages.tab.closeTitle")))
                    .child(ui::icon(icons::CLOSE, 1.0, c("dim")))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_tab(&close, cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| this.show_tab(&show, window, cx)))
            .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, _, cx| this.close_tab(&middle, cx)));
        self.about(base, id, true, false, cx)
    }

    fn bar(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (tabs, front) = {
            let s = self.store.read(cx);
            (s.tabs.clone(), s.front.clone())
        };
        // As many as fit, the open one always among them; the rest behind ▾.
        let room = self.width.get() / rem(cx) * ui::TEXT - 6.0 - 38.0 - 28.0;
        let mut shown = tabs.clone();
        if tabs.len() as f32 * TAB > room {
            shown.truncate((((room - MORE) / TAB) as usize).max(1));
            if let Some(f) = front.as_ref().filter(|f| !shown.contains(f)) {
                shown.pop();
                shown.push(f.clone());
            }
        }
        let hidden: Vec<String> = tabs.into_iter().filter(|t| !shown.contains(t)).collect();
        let news = hidden.iter().any(|id| self.store.read(cx).friend(id).is_some_and(|f| f.unread_all() > 0));
        let more = (!hidden.is_empty()).then(|| {
            div()
                .id("more")
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(u(MORE))
                .h(u(36.0))
                .rounded_t(u(3.0))
                .cursor(pointer())
                .hover(|s| s.bg(ca("glass-top", 0.45)).text_color(c("hi")))
                .aria_label(t("messages.chat.moreTitle"))
                .tooltip(ui::tip(t("messages.chat.moreTitle")))
                .font_family(sans())
                .text_size(u(14.0))
                .line_height(u(14.0))
                .text_color(c(if news { "accent" } else { "dim" }))
                .child("\u{25be}")
                .on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                    let items = hidden
                        .iter()
                        .map(|id| {
                            let (page, id) = (cx.entity(), id.clone());
                            let s = this.store.read(cx);
                            let n = s.friend(&id).map_or(0, Friend::unread_all);
                            let name = s.name_of(&id);
                            Item::new(if n > 0 { format!("{name}  ·  {n}") } else { name }, move |window, cx| page.update(cx, |p, cx| p.show_tab(&id, window, cx)))
                        })
                        .collect();
                    let menu = Menu::open(items, ev.position(), window, cx);
                    this.show_menu(menu, cx);
                }))
        });
        let tabs: Vec<AnyElement> = shown
            .iter()
            .enumerate()
            .map(|(i, id)| {
                // A thin line between two that aren't open.
                let edge = i > 0 && front.as_ref() != Some(id) && front.as_ref() != shown.get(i - 1);
                div().relative().flex_none().child(self.tab(id, front.as_ref() == Some(id), cx)).when(edge, |d| d.child(div().absolute().left_0().top(u(8.0)).bottom(u(8.0)).w(px(1.0)).bg(ca("dim2", 0.9)))).into_any_element()
            })
            .collect();
        let width = self.width.clone();
        let page = cx.weak_entity();
        let bar = div()
            .relative()
            .flex()
            .flex_none()
            .items_end()
            .h(u(40.0))
            .pt(u(4.0))
            .pl(u(6.0))
            .bg(ca("deep", 0.55))
            .child(
                canvas(
                    move |b, _, cx| {
                        if width.replace(b.size.width) != b.size.width {
                            cx.defer(move |cx| _ = page.update(cx, |_, cx| cx.notify()));
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(div().flex().flex_none().items_end().children(tabs))
            .children(more)
            // The window's top: it is dragged by it.
            .child(div().id("top").flex_1().h_full().when(self.own, |d| d.window_control_area(WindowControlArea::Drag).on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())))
            .child(
                div()
                    .id("close-all")
                    .flex()
                    .flex_none()
                    .self_center()
                    .items_center()
                    .justify_center()
                    .size(u(28.0))
                    .ml(u(4.0))
                    .mr(u(6.0))
                    .rounded(u(4.0))
                    .cursor(pointer())
                    .hover(|s| s.bg(ca("red", 0.3)).text_color(c("hi")))
                    .aria_label(t("messages.chat.closeWindow"))
                    .tooltip(ui::tip(t("messages.chat.closeAllTitle")))
                    .font_family(sans())
                    .text_size(u(18.0))
                    .line_height(u(18.0))
                    .text_color(c("dim"))
                    .child("\u{d7}")
                    .on_click(cx.listener(|this, _, _, cx| this.store.update(cx, |m, cx| m.close_all(cx)))),
            )
            // Windows: the window's own buttons at the top right (it can't be minimised, it is the chat's).
            .children(self.own.then(|| ui::caption::buttons(ui::caption::Controls { minimize: false, maximize: true }, window, cx)).flatten().map(|b| b.self_start().mt(px(-4.0))));
        div().flex().flex_col().flex_none().child(bar).child(div().h(u(4.0)).bg(ca("glass-top", 0.95))).children(self.switcher(cx))
    }

    /// Other friends' unread messages, one click away.
    fn switcher(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let s = self.store.read(cx);
        let others: Vec<(String, String, String, i64)> = s.list.iter().filter(|f| f.unread_all() > 0 && !s.tabs.contains(&f.id)).map(|f| (f.id.clone(), f.short(), f.presence.clone(), f.unread_all())).collect();
        if others.is_empty() {
            return None;
        }
        let ground = c("bg");
        Some(
            div().id("switch").flex().flex_none().items_center().gap(u(6.0)).pt(u(6.0)).pb(u(2.0)).pl(u(14.0)).pr(u(10.0)).overflow_x_scroll().text_size(u(11.0)).child(div().flex_none().text_color(c("dim")).child(t("messages.switch.label"))).children(others.into_iter().map(|(id, name, presence, n)| {
                div()
                    .id(SharedString::from(format!("to-{id}")))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(5.0))
                    .h(u(22.0))
                    .px(u(8.0))
                    .rounded(u(11.0))
                    .border_1()
                    .border_color(ca("accent", 0.3))
                    .bg(ca("deep", 0.35))
                    .cursor(pointer())
                    .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
                    .aria_label(name.clone())
                    .child(dot(&presence, 7.0, ground))
                    .child(name)
                    .child(count_chip(n).h(u(15.0)))
                    .on_click(cx.listener(move |this, _, window, cx| this.show_tab(&id, window, cx)))
            })),
        )
    }

    // ----- drawing: the lines -----

    fn read_of(&mut self, key: &str, body: &str) -> Rc<Read> {
        if let Some(r) = self.reads.get(key).filter(|r| r.is(body)) {
            return r.clone();
        }
        let r = Rc::new(Read::new(body));
        self.reads.insert(key.to_owned(), r.clone());
        r
    }

    fn row(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(id) = self.shown.clone() else { return div().into_any_element() };
        let store = self.store.clone();
        let s = store.read(cx);
        let Some(conv) = s.convs.get(&id) else { return if ix == 0 { skeleton().into_any_element() } else { div().into_any_element() } };
        let n = conv.entries.len();
        if ix == 0 {
            return self.first_row(&id, conv.more, conv.older, n == 0 && !conv.loaded, conv.failed, cx);
        }
        if ix > n {
            // Nothing written yet: a line says so, under a rocket or a nudge there may be.
            let none = conv.loaded && conv.entries.iter().all(|e| e.msg().is_none());
            let name = s.friend(&id).map(|f| f.name.clone()).unwrap_or_default();
            return div().pb(u(16.0)).when(none, |d| d.child(said(tp("messages.empty", &[("name", &name)])))).into_any_element();
        }
        let (Some(entry), meta) = (conv.entries.get(ix - 1).cloned(), conv.meta.get(ix - 1).copied().unwrap_or_default()) else { return div().into_any_element() };
        let last_rocket = conv.entries[ix..].iter().all(|e| !matches!(e, Entry::Attack { mine: false, .. })) && matches!(entry, Entry::Attack { mine: false, .. });
        let after_line = ix > 1 && conv.entries[ix - 2].msg().is_none();
        let name = s.name_of(&id);
        let sliding = self.fresh.as_ref().filter(|(k, _)| *k == entry.key()).map(|(_, at)| at.elapsed());
        let still = native::reduce_motion();
        let slide = sliding.filter(|_| !still).map_or(1.0, |t| ease_out(t.as_secs_f32() / SLIDE.as_secs_f32()));
        let mut col = div().flex().flex_col().w_full().pl(u(14.0)).pr(u(6.0));
        // The page's margins between neighbours merge into the larger one; each row here is its own box, so the part of a
        // margin the line above already gave is taken off.
        let mut above = if conv.entries[..ix - 1].last().is_some_and(|e| e.msg().is_none()) { 4.0 } else { 0.0 };
        let mut merge = |mt: f32, mb: f32| {
            let gap = mt.max(above) - above;
            above = mb;
            gap
        };
        if meta.day {
            col = col.child(day_rule(entry.at(), merge(12.0, 6.0)));
        } else if meta.gap {
            col = col.child(div().h(u(1.0)).mt(u(merge(12.0, 4.0))).mb(u(4.0)).ml(u(33.0)).child(dashes()));
        }
        if meta.new_marker {
            col = col.child(new_marker(merge(10.0, 2.0)));
        }
        let line = match &entry {
            Entry::Attack { mine, at, .. } | Entry::Nudge { mine, at, .. } => {
                let rocket = matches!(entry, Entry::Attack { .. });
                let shake = sliding.filter(|_| rocket || !mine).and_then(|t| jolt(t.checked_sub(Duration::from_millis(120))?)).filter(|_| !still).unwrap_or_default();
                let fresh_top = meta.day || meta.gap || meta.new_marker;
                col = col.child(system_row(rocket, *mine, *at, &name, merge(if after_line && !fresh_top { 6.0 } else { 14.0 }, 4.0), shake));
                match hooks(cx).fire_back.filter(|_| last_rocket).and_then(|f| f(&id, cx)) {
                    Some(b) => div().flex().flex_wrap().items_center().mt(u(2.0)).mb(u(10.0)).ml(u(33.0)).child(b),
                    None => div(),
                }
            }
            Entry::Msg(m) => {
                if meta.head {
                    let top = !(meta.day || meta.gap || meta.new_marker);
                    col = col.child(self.head_row(&id, m, merge(if top { 16.0 } else { 2.0 }, 0.0), cx));
                }
                self.message_row(m, &name, window, cx)
            }
        };
        col.child(line.relative().top(u(4.0 * (1.0 - slide))).opacity(slide)).into_any_element()
    }

    fn head_row(&self, id: &str, m: &Msg, top: f32, cx: &mut Context<Self>) -> Div {
        let who = self.store.read(cx).who(if m.mine { "me" } else { id }, cx);
        let faint = if m.mine { 0.72 } else { 1.0 };
        let picture = div().id(SharedString::from(format!("p-{}", m.uuid))).relative().flex_none().size(u(23.0)).mr(u(10.0)).opacity(faint).child(pic(&who, 23.0, cx));
        let name = div()
            .id(SharedString::from(format!("n-{}", m.uuid)))
            .relative()
            .min_w_0()
            .opacity(faint)
            .text_size(u(14.0))
            .line_height(u(18.0))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(presence_color(&who.presence))
            .hover(|s| s.underline())
            .child(one_line(if m.mine && who.short.is_empty() { t("messages.me.short") } else { who.short.clone() }));
        let click = !who.gone;
        div()
            .flex()
            .items_center()
            .min_w_0()
            .mt(u(top))
            .pt(u(4.0))
            .child(self.about(picture, &who.id, false, click, cx))
            .child(self.about(name, &who.id, false, click, cx))
            .when(who.admin, |d| d.child(admin_mark()))
            .child(
                div()
                    .id(SharedString::from(format!("t-{}", m.uuid)))
                    .flex_none()
                    .self_end()
                    .ml(u(6.0))
                    .text_size(u(10.0))
                    .line_height(u(15.0))
                    .text_color(c("dim"))
                    .tooltip(ui::tip(data::full(m.at)))
                    .child(data::stamp(m.at)),
            )
    }

    fn message_row(&mut self, m: &Msg, name: &str, _: &mut Window, cx: &mut Context<Self>) -> Div {
        let key = m.uuid.clone();
        let over = self.over.as_ref() == Some(&key);
        let failed = matches!(m.state, Sent::Failed(_));
        let (words, parts) = if m.sealed {
            (div().italic().text_size(u(14.0)).line_height(u(18.0)).text_color(c("dim")).child(t("messages.sealed")), Vec::new())
        } else {
            let read = self.read_of(&key, &m.body);
            let page = cx.weak_entity();
            let press = Rc::new(move |p: Press, _: &mut Window, cx: &mut App| _ = page.update(cx, |this, cx| this.pressed_code(p, cx)));
            let selected = self.selected.as_ref().filter(|s| s.key == key).map(Selected::range);
            body::draw(&read, read.jumbo && m.reply.is_none(), &Shown { key: &key, selected, open: &self.open, copied: self.copied.as_ref().map(|c| c.0.as_str()), press })
        };
        let keep = (self.selected.as_ref().is_some_and(|s| s.key == key)).then(|| (self.parts.clone(), parts.clone()));
        let quote = m.reply.clone().map(|q| {
            let uuid = q.uuid.clone().unwrap_or_default();
            let who = if q.who == "me" { t("messages.you") } else { name.to_owned() };
            div()
                .id(SharedString::from(format!("q-{key}")))
                .flex()
                .flex_col()
                .self_start()
                .max_w_full()
                .gap(px(1.0))
                .mt(u(2.0))
                .mb(u(3.0))
                .py(u(2.0))
                .pl(u(8.0))
                .pr(u(10.0))
                .border_l_2()
                .border_color(c("accent"))
                .rounded_r(u(3.0))
                .bg(ca("deep", 0.45))
                .hover(|s| s.bg(ca("deep", 0.7)))
                .text_size(u(12.0))
                .line_height(u(16.0))
                .cursor(pointer())
                .aria_label(t("messages.showThat"))
                .tooltip(ui::tip(t("messages.showThat")))
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c("accent-soft")).child(who))
                .child(one_line(if q.text.is_empty() { "…".to_owned() } else { q.text.replace('\n', " ") }).text_color(c("dim")))
                .on_click(cx.listener(move |this, _, window, cx| this.jump_to(uuid.clone(), 0, window, cx)))
        });
        let note = match &m.state {
            Sent::Failed(code) => Some(t(match code.as_str() {
                "not_friends" => "messages.note.not_friends",
                "too_long" => "messages.note.too_long",
                _ => "messages.note.retry",
            })),
            _ => None,
        };
        let lit = self.flash.as_ref().filter(|(k, _)| *k == key).map_or(0.0, |(_, at)| {
            let p = at.elapsed().as_secs_f32() / FLASH.as_secs_f32();
            if p < 0.3 { 1.0 } else { 1.0 - ease_out((p - 0.3) / 0.7) }
        });
        let retry = m.can_retry().then(|| m.uuid.clone());
        let (hover_key, down_key, menu_msg) = (key.clone(), key.clone(), m.clone());
        div().child(
            div()
                .id(SharedString::from(format!("m-{key}")))
                .relative()
                .flex()
                .flex_col()
                .min_w_0()
                .py(u(1.5))
                .pr(u(6.0))
                .pl(u(33.0))
                .rounded(u(3.0))
                .when(over, |d| d.bg(ca("accent", 0.07)))
                .when(lit > 0.0, |d| d.bg(ca("accent", 0.24 * lit)).child(div().absolute().left_0().top_0().bottom_0().w(px(2.0)).bg(ca("accent", lit))))
                .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                    if *inside {
                        this.over = Some(hover_key.clone());
                    } else if this.over.as_ref() == Some(&hover_key) && !this.on_tools {
                        this.over = None;
                    }
                    cx.notify();
                }))
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.message_menu(&menu_msg, ev.position, window, cx)))
                .children(quote)
                .child(
                    words
                        .id("words")
                        .map(|d| if failed { d.text_color(c("red-soft")) } else if !m.sealed { d.text_color(c(if m.mine { "txt3" } else { "txt" })) } else { d })
                        .when(m.state == Sent::Sending, |d| d.opacity(0.55))
                        .cursor(if retry.is_some() { pointer() } else { CursorStyle::IBeam })
                        .when(!parts.is_empty(), |d| d.on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.pressed(&down_key, &parts, ev, window, cx))))
                        .when_some(retry, |d, uuid| {
                            d.on_click(cx.listener(move |this, _, _, cx| {
                                if this.selected.as_ref().is_none_or(Selected::is_empty)
                                    && let Some(id) = &this.shown
                                {
                                    this.store.update(cx, |s, cx| s.retry(id, &uuid, cx));
                                }
                            }))
                        }),
                )
                // Where the text of the selection is on the screen, for the mouse that drags over it.
                .when_some(keep, |d, (slot, parts)| d.child(canvas(move |_, _, _| _ = slot.replace(parts), |_, _, _, _| {}).absolute().size_0()))
                .when(over, |d| {
                    d.child(div().absolute().left_0().top(u(3.0)).w(u(29.0)).flex().justify_end().whitespace_nowrap().font_family(mono()).text_size(u(9.5)).line_height(u(14.0)).text_color(c("dim")).child(data::gutter(m.at))).children(self.tools(m, cx))
                })
                .children(note.map(|n| div().text_size(u(11.0)).line_height(u(15.0)).text_color(c("red")).child(n))),
        )
    }

    /// Show the rest of a code box, or its code to the clipboard.
    fn pressed_code(&mut self, p: Press, cx: &mut Context<Self>) {
        match p {
            Press::Open(key) => _ = self.open.insert(key),
            Press::Copy(key, code) => {
                cx.write_to_clipboard(ClipboardItem::new_string(code));
                let back = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_millis(1500)).await;
                    let _ = this.update(cx, |p, cx| {
                        p.copied = None;
                        cx.notify();
                    });
                });
                self.copied = Some((key, back));
            }
        }
        cx.notify();
    }

    /// A line's tools: reply, copy, copy its code.
    fn tools(&self, m: &Msg, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let tool = |id: &'static str, svg: &'static str, label: &str| {
            let label = t(label);
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .size(u(24.0))
                .rounded(u(3.0))
                .cursor(pointer())
                .hover(|s| s.bg(ca("accent", 0.2)))
                .aria_label(label.clone())
                .tooltip(ui::tip(label))
                .child(ui::icon(svg, 16.0 / ui::TEXT, c("txt3")))
        };
        let mut all = Vec::new();
        if m.can_reply() {
            let m = m.clone();
            all.push(tool("reply", REPLY, "messages.tool.reply").on_click(cx.listener(move |this, _, window, cx| this.start_reply(&m, window, cx))));
        }
        if !m.sealed && !m.body.is_empty() {
            let body = m.body.clone();
            all.push(tool("copy", COPY, "messages.tool.copy").on_click(move |_, _, cx| copy_text(&body, cx)));
            if let Some(code) = body::code_of(&m.body) {
                all.push(tool("code", CODE, "messages.tool.copyCode").on_click(move |_, _, cx| copy_code(&code, cx)));
            }
        }
        (!all.is_empty()).then(|| {
            div()
                .id("tools")
                .occlude()
                .absolute()
                .top(u(-15.0))
                .right(u(8.0))
                .flex()
                .gap(u(2.0))
                .p(u(4.0))
                .rounded(u(4.0))
                .border_1()
                .border_color(ca("accent", 0.16))
                .bg(linear_gradient(180.0, linear_color_stop(c("glass-top"), 0.0), linear_color_stop(c("panel"), 1.0)))
                .shadow_lg()
                .on_hover(cx.listener(|this, inside: &bool, _, cx| {
                    this.on_tools = *inside;
                    if !inside {
                        this.over = None;
                        cx.notify();
                    }
                }))
                .children(all)
        })
    }

    /// Above the lines: earlier messages, or why there are none.
    fn first_row(&self, id: &str, more: bool, older: bool, absent: bool, failed: bool, cx: &mut Context<Self>) -> AnyElement {
        let target = id.to_owned();
        if absent {
            return if failed { said(t("messages.loadFailed")).into_any_element() } else { skeleton().into_any_element() };
        }
        if !more {
            return div().h(u(8.0)).into_any_element();
        }
        div()
            .w_full()
            .flex()
            .justify_center()
            .pt(u(12.0))
            .pb(u(8.0))
            .child(
                div()
                    .id("earlier")
                    .px(u(12.0))
                    .py(u(3.0))
                    .rounded(u(10.0))
                    .border_1()
                    .border_color(ca("accent", 0.3))
                    .text_size(u(11.0))
                    .text_color(c("dim"))
                    .cursor(pointer())
                    .when(older, |d| d.opacity(0.6))
                    .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
                    .aria_label(t("messages.earlierTitle"))
                    .tooltip(ui::tip(t("messages.earlierTitle")))
                    .child(t("messages.earlier"))
                    .on_click(cx.listener(move |this, _, _, cx| this.store.update(cx, |m, cx| m.load_older(&target, cx)))),
            )
            .into_any_element()
    }

    // ----- drawing: the box -----

    fn nudge_button(&mut self, id: &str, name: &str, state: Nudge, cx: &mut Context<Self>) -> Stateful<Div> {
        let ready = state == Nudge::Ready;
        let wait = match state {
            Nudge::Wait(s) => Some((s.to_string(), s as f32 / 60.0)),
            Nudge::Streak(s) => Some((format!("{}m", (s + 59) / 60), s as f32 / 600.0)),
            _ => None,
        };
        let s = self.store.read(cx);
        let price = s.me.nudge_price.filter(|_| matches!(state, Nudge::Ready | Nudge::Orb)).map(|p| orbs::orb_text(p, false));
        let why = state.text(name, s);
        let (label, title) = match (&state, &price) {
            (Nudge::Ready, Some(p)) => {
                let v = [("name", name), ("price", p.as_str())];
                (tp("messages.ndg.aria.ready.price", &v), tp("messages.ndg.title.ready.price", &v))
            }
            (Nudge::Ready, None) => (tp("messages.ndg.aria.ready", &[("name", name)]), tp("messages.ndg.title.ready", &[("name", name)])),
            (Nudge::Wait(s), _) => (tp("messages.ndg.aria.wait", &[("name", name), ("count", &s.to_string())]), why),
            (Nudge::Streak(s), _) => (tp("messages.ndg.aria.streak", &[("name", name), ("count", &((s + 59) / 60).to_string())]), why),
            _ => (tp("messages.ndg.aria.other", &[("name", name), ("why", why.trim_end_matches('.'))]), why),
        };
        let id = id.to_owned();
        let col = c("txt3");
        well_tool("nudge", label, title, false)
            .relative()
            .ml(u(4.0))
            .gap(u(5.0))
            .when(price.is_some(), |d| d.w_auto().pl(u(8.0)).pr(u(10.0)))
            .map(|d| if ready { d.cursor(pointer()) } else { d.cursor(CursorStyle::Arrow) })
            .when(wait.is_none(), |d| d.child(svg().data(NUDGE.as_bytes()).size(u(22.0)).flex_none().text_color(if ready { col } else { col.opacity(0.32) })))
            .when_some(price, |d, p| d.child(div().font_family(mono()).font_weight(FontWeight::SEMIBOLD).text_size(u(11.0)).line_height(relative(1.0)).text_color(if ready { c("accent-pale") } else { col.opacity(0.8) }).child(p)))
            .when_some(wait, |d, (left, share)| d.child(ring(share)).child(div().font_weight(FontWeight::BOLD).text_size(u(11.0)).line_height(relative(1.0)).text_color(c("txt2")).child(left)))
            .on_click(cx.listener(move |this, _, _, cx| this.store.update(cx, |m, cx| m.nudge(&id, cx))))
    }

    fn composer(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (name, state) = {
            let s = self.store.read(cx);
            (s.name_of(id), s.friend(id).map(|f| s.nudge_state(f)))
        };
        let gone = state.is_none();
        self.arm_clock(matches!(state, Some(Nudge::Wait(_) | Nudge::Streak(_))), cx);
        let holder = if gone { t("messages.holder.gone") } else if self.code { t("messages.holder.code") } else { tp("messages.holder.message", &[("name", &name)]) };
        if self.holder.as_ref().is_none_or(|h| h.0 != holder || h.1 != gone) {
            self.input.update(cx, |i, cx| {
                i.set_placeholder(holder.clone(), window, cx);
                i.set_disabled(gone, cx);
            });
            self.holder = Some((holder, gone));
        }
        // A clear field in the box's own colour (`background: transparent`, caret and placeholder as the page's).
        self.input.update(cx, |i, _| {
            i.set_editor_style(InputEditorStyle {
                foreground: c("hi"),
                muted_foreground: c("faint"),
                background: gpui::black().opacity(0.004),
                border: gpui::black().opacity(0.004),
                caret: c("accent"),
                ..InputEditorStyle::default()
            })
        });
        let can_send = !gone && !self.input.read(cx).value().trim().is_empty();
        let focused = self.input.read(cx).focus_handle(cx).is_focused(window);
        let nudge = state.map(|s| self.nudge_button(id, &name, s, cx));
        let reply = self.reply.clone().map(|q| {
            let who = if q.who == "me" { t("messages.reply.self") } else { tp("messages.reply.to", &[("name", &name)]) };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(u(8.0))
                .mt(u(6.0))
                .mx(u(6.0))
                .py(u(4.0))
                .pl(u(9.0))
                .pr(u(4.0))
                .border_l_2()
                .border_color(c("accent"))
                .rounded_r(u(3.0))
                .bg(ca("deep", 0.45))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .text_size(u(12.0))
                        .line_height(u(16.0))
                        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c("accent-soft")).child(who))
                        .child(one_line(if q.text.is_empty() { "…".to_owned() } else { q.text }).text_color(c("dim"))),
                )
                .child(ui::icon_button("unreply", icons::CLOSE, t("messages.chat.unreplyTitle")).on_click(cx.listener(|this, _, _, cx| {
                    this.reply = None;
                    cx.notify();
                })))
        });
        let code_bar = self.code.then(|| {
            let small = |id: &'static str, title: &str, label: String| {
                div()
                    .id(id)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(5.0))
                    .h(u(24.0))
                    .px(u(8.0))
                    .rounded(u(3.0))
                    .border_1()
                    .border_color(ca("accent", 0.35))
                    .bg(ca("deep", 0.35))
                    .text_color(c("txt"))
                    .cursor(pointer())
                    .hover(|s| s.border_color(c("accent")).text_color(c("hi")))
                    .aria_label(t(title))
                    .tooltip(ui::tip(t(title)))
                    .child(label)
            };
            let lang = if self.lang.is_empty() { t("messages.lang.guess") } else { text::lang_name(&self.lang) };
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(u(8.0))
                .mt(u(6.0))
                .mx(u(6.0))
                .font_family(mono())
                .text_size(u(11.0))
                .text_color(c("dim"))
                .child(div().font_weight(FontWeight::BOLD).text_color(c("accent")).child(data::plain(&t("messages.chat.codeLabel"), &[])))
                .child(small("lang", "messages.chat.langTitle", lang).child(ui::icon(icons::CHEVRON_DOWN, 0.6, c("dim"))).on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                    let page = cx.entity();
                    let pick = move |l: &'static str| {
                        let page = page.clone();
                        move |_: &mut Window, cx: &mut App| {
                            page.update(cx, |p, cx| {
                                p.lang = l.to_owned();
                                p.keep_draft(cx);
                                cx.notify();
                            })
                        }
                    };
                    let mut items = vec![Item::new(t("messages.lang.guess"), pick(""))];
                    items.extend(text::LANGS.iter().map(|l| Item::new(text::lang_name(l), pick(l))));
                    let menu = Menu::open(items, ev.position(), window, cx);
                    this.show_menu(menu, cx);
                })))
                .child(one_line(t("messages.chat.codeKeys")).flex_1().text_color(c("faint")))
                .child(small("as-text", "messages.chat.asTextTitle", t("messages.chat.asText")).on_click(cx.listener(|this, _, window, cx| this.switch_mode(false, window, cx))))
        });
        let suggest = (!self.suggest.is_empty()).then(|| {
            let each = self.suggest.iter().enumerate().map(|(i, e)| {
                div()
                    .id(("suggest", i))
                    .flex()
                    .items_center()
                    .gap(u(5.0))
                    .h(u(26.0))
                    .px(u(8.0))
                    .rounded(u(3.0))
                    .border_1()
                    .map(|d| if i == self.suggest_at { d.border_color(c("accent")).bg(ca("accent", 0.14)) } else { d.border_color(transparent_black()) })
                    .hover(|s| s.border_color(c("accent")).bg(ca("accent", 0.14)))
                    .cursor(pointer())
                    .aria_label(e.name.clone())
                    .child(div().text_size(u(17.0)).child(e.ch.clone()))
                    .child(format!(":{}", e.codes.first().unwrap_or(&e.name)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.take_suggestion(i, window, cx);
                        this.focus_box(window, cx);
                    }))
            });
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .items_center()
                .gap(u(4.0))
                .mt(u(6.0))
                .mx(u(6.0))
                .p(u(4.0))
                .rounded(u(4.0))
                .border_1()
                .border_color(ca("accent", 0.3))
                .bg(ca("bg", 0.92))
                .text_size(u(12.0))
                .children(each)
                .child(div().ml_auto().pr(u(4.0)).text_size(u(10.0)).text_color(c("faint")).child(t("messages.emoji.pick")))
        });
        let send = div()
            .id("send")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(u(40.0))
            .m(u(3.0))
            .rounded(u(3.0))
            .aria_label(t("messages.chat.send"))
            .tooltip(ui::tip(t("messages.chat.sendTitle")))
            .child(ui::icon(SEND, 20.0 / ui::TEXT, c(if can_send { "ink" } else { "dim" })))
            .map(|d| {
                if !can_send {
                    return d.bg(ca("dim2", 0.45));
                }
                d.bg(linear_gradient(135.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0)))
                    .cursor(pointer())
                    .hover(|s| s.bg(c("accent-soft")))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.send(window, cx);
                        this.focus_box(window, cx);
                    }))
            });
        let field = div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_end()
            .rounded(u(3.0))
            .relative()
            .bg(ca("deep", 0.8))
            .shadow(vec![BoxShadow { color: c("deep"), offset: point(px(0.0), px(0.0)), blur_radius: px(4.0), spread_radius: px(0.0), inset: true }])
            // The focus ring lies outside the box (`0 0 0 1px`), so it is a frame of its own, not a shadow under the fill.
            .when(focused, |d| d.child(div().absolute().top(px(-1.0)).left(px(-1.0)).right(px(-1.0)).bottom(px(-1.0)).rounded(u(4.0)).border_1().border_color(ca("accent", 0.55))))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .my(u(2.0))
                    .py(u(12.0))
                    .pl(u(8.0))
                    .pr(u(4.0))
                    .text_color(c("hi"))
                    .line_height(u(18.0))
                    .map(|d| if self.code { d.font_family(mono()).text_size(u(12.0)) } else { d.text_size(u(14.0)) })
                    .child(Textarea::new(&self.input)),
            )
            .child(send);
        let picking = self.picker.is_some();
        let well = div()
            .flex()
            .flex_none()
            .gap(u(2.0))
            .p(u(2.0))
            .rounded(u(3.0))
            .bg(ca("deep", 0.55))
            .child(well_tool("emoji", t("messages.chat.emoji"), t("messages.chat.emojiTitle"), picking).cursor(pointer()).child(ui::icon(EMOJI, 22.0 / ui::TEXT, c(if picking { "accent-soft" } else { "txt3" }))).on_click(cx.listener(|this, _, window, cx| {
                if !this.close_picker(true, window, cx) {
                    this.open_picker(window, cx);
                }
            })))
            .child(
                well_tool("code", t("messages.chat.code"), t("messages.chat.codeTitle"), self.code)
                    .cursor(pointer())
                    .child(ui::icon(CODE, 22.0 / ui::TEXT, c(if self.code { "accent-soft" } else { "txt3" })))
                    .on_click(cx.listener(|this, _, window, cx| this.switch_mode(!this.code, window, cx))),
            )
            .children(nudge);
        let tall = (window.viewport_size().height / rem(cx) * ui::TEXT - 150.0).clamp(120.0, 300.0);
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .shadow(vec![BoxShadow { color: ca("accent", 0.08), offset: point(px(0.0), px(-1.0)), blur_radius: px(0.0), spread_radius: px(0.0), inset: false }])
            .bg(ca("panel", 0.92))
            .children(reply)
            .children(code_bar)
            .children(suggest)
            .child(div().flex().items_end().gap(u(8.0)).pt(u(6.0)).px(u(6.0)).pb(u(8.0)).child(field).child(well))
            .children(self.picker.as_ref().map(|(p, _)| div().absolute().right(u(6.0)).bottom(relative(1.0)).mb(u(4.0)).w(u(360.0)).max_w(relative(0.97)).h(u(tall)).child(p.clone())))
    }

    /// The small card of somebody: their picture, name and state, their time, their badge and level.
    fn card(&self, card: &Card, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        const W: f32 = 328.0;
        let who = self.store.read(cx).who(&card.who, cx);
        if who.gone {
            return None;
        }
        let (k, view) = (rem(cx) / ui::TEXT, window.viewport_size());
        let (w, gap, edge) = (k * W, k * 11.0, k * 8.0);
        let high = k * 276.0;
        let by = card.by;
        let clamp = |v: Pixels, room: Pixels| v.min(room - edge).max(edge);
        // Under a tab; else at the right of the picture or the name, or at its left when there is no room.
        let (left, top) = if card.under {
            (clamp(by.left(), view.width - w), by.bottom() + gap)
        } else {
            let mut left = by.right() + gap;
            if left + w > view.width - edge {
                left = by.left() - gap - w;
            }
            (if left < edge { clamp(by.left(), view.width - w) } else { left }, clamp(by.top() - k * 18.0, view.height - high))
        };
        let level = who.xp.as_ref().map_or(1, |x| x.level);
        let ring = rank_color(level);
        let state = presence_color(&who.presence);
        let acts: Option<Vec<(String, String)>> = match &who.xp {
            Some(x) if who.me => Some(vec![(t("messages.card.today"), xp::dur(x.today)), (t("messages.card.total"), xp::hours(x.total.unwrap_or(0)))]),
            None if who.me => Some(Vec::new()),
            Some(WhoXp { last24, week, total: Some(total), .. }) => {
                Some(vec![(t("messages.card.last24"), last24.map_or("—".into(), xp::dur)), (t("messages.card.week"), tp("messages.card.days", &[("n", &week.to_string())])), (t("messages.card.total"), xp::hours(*total))])
            }
            _ => None,
        };
        let tag = if who.nick || who.me { who.handle.clone() } else { data::tag4(who.tag) };
        let hooks = hooks(cx);
        let badge = who.badge.as_ref().filter(|b| b.1 > 0).and_then(|(id, tier)| {
            let art = hooks.badge.as_ref()?(id, *tier, 34.0 / ui::TEXT, cx);
            let name = hooks.badge_name.as_ref().map(|f| f(id, cx)).unwrap_or_default();
            let tier = hooks.tier_name.as_ref().map(|f| f(id, *tier, cx)).filter(|n| !n.is_empty()).unwrap_or_else(|| t("messages.card.displayed"));
            Some((art, name, tier))
        });
        let small = |s: String| div().text_size(u(12.0)).text_color(c("dim")).child(s);
        let face = pic(&who, 90.0, cx);
        let body = div()
            .w(u(W))
            .rounded(u(4.0))
            .overflow_hidden()
            .border_1()
            .border_color(ring.opacity(0.28))
            .bg(linear_gradient(155.0, linear_color_stop(c("glass-top"), 0.0), linear_color_stop(c("panel"), 0.75)))
            .shadow_lg()
            .font_family(sans())
            .child(
                div().flex().items_center().gap(u(14.0)).pt(u(16.0)).px(u(16.0)).pb(u(18.0)).child(face).child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(u(3.0))
                        .min_w_0()
                        .child(one_line(who.short.clone()).text_size(u(20.0)).line_height(u(24.0)).font_weight(FontWeight::LIGHT).text_color(state))
                        .child(one_line(tag).text_size(u(12.0)).text_color(c("dim")))
                        .child(div().text_size(u(14.0)).text_color(state).child(data::presence_label(&who.presence, who.afk))),
                ),
            )
            .child(div().flex().items_center().gap(u(20.0)).min_h(u(64.0)).px(u(16.0)).py(u(10.0)).bg(ca("deep", 0.85)).map(|d| match acts {
                None => d.child(small(t("messages.card.private")).italic()),
                Some(a) => d.children(a.into_iter().map(|(k, v)| {
                    div().flex().flex_col().gap(u(3.0)).child(div().text_size(u(10.0)).text_color(c("dim")).child(k)).child(div().font_family(mono()).font_weight(FontWeight::SEMIBOLD).text_size(u(13.0)).text_color(c("hi")).child(v))
                })),
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(10.0))
                    .pt(u(12.0))
                    .px(u(16.0))
                    .pb(u(6.0))
                    .map(|d| match badge {
                        Some((art, name, tier)) => d.child(div().flex_none().size(u(34.0)).child(art)).child(div().flex().flex_col().flex_1().min_w_0().child(one_line(name).text_size(u(13.0)).font_weight(FontWeight::SEMIBOLD)).child(small(tier))),
                        None => d.child(div().flex_1()),
                    })
                    .child(div().flex_none().text_size(u(11.0)).text_color(ring).child(xp::rank(level).name()))
                    .child(div().id("card-level").tooltip(ui::tip(tp("messages.card.level", &[("level", &level.to_string())]))).flex().flex_none().items_center().justify_center().size(u(30.0)).rounded_full().border_2().border_color(ring).font_family(mono()).font_weight(FontWeight::BOLD).text_size(u(12.0)).line_height(relative(1.0)).text_color(c("hi")).child(level.to_string())),
            )
            .child(div().px(u(16.0)).pt(u(2.0)).pb(u(10.0)).text_size(u(11.0)).text_color(c("dim")).child(t(if who.me { "messages.card.hint.me" } else { "messages.card.hint.them" })));
        Some(deferred(anchored().position(point(left, top)).snap_to_window_with_margin(edge).child(body)).with_priority(3).into_any_element())
    }
}

/// What a click takes: a place, a double one the word, a triple one the line.
fn taken(parts: &[Part], at: Spot, clicks: usize) -> (Spot, Spot) {
    if clicks < 2 { (at, at) } else { body::around(parts, at, clicks > 2) }
}

fn is_nudge(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case("/nudge")
}

/// The start of a text, as long as a box takes it: counted as the API does, in UTF-16.
pub(crate) fn cut(s: &str, max: usize) -> String {
    let mut n = 0;
    s.chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= max
        })
        .collect()
}

fn copy_text(body: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(body.to_owned()));
    layer::toast(t("common.copied"), cx);
}

fn copy_code(code: &str, cx: &mut App) {
    cx.write_to_clipboard(ClipboardItem::new_string(code.to_owned()));
    layer::toast(t("messages.codeCopied"), cx);
}

fn ease_out(p: f32) -> f32 {
    1.0 - (1.0 - p.clamp(0.0, 1.0)).powi(3)
}

/// A 1 px dashed line the width of its box: dashes of 3 px, 2 px apart, as the page's border draws them.
fn dashes() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |b, _, window, _| {
            let rem = window.rem_size();
            let (dash, gap) = (u(3.0).to_pixels(rem), u(2.0).to_pixels(rem));
            let color = ca("dim2", 0.95);
            let mut x = px(0.0);
            while x < b.size.width {
                let w = dash.min(b.size.width - x);
                window.paint_quad(fill(Bounds::new(b.origin + point(x, px(0.0)), size(w, b.size.height)), color));
                x += dash + gap;
            }
        },
    )
    .size_full()
}

fn said(text: String) -> Div {
    div().px(u(20.0)).py(u(40.0)).text_size(u(13.0)).line_height(u(18.2)).text_center().text_color(c("dim")).child(text)
}

/// One of the three buttons beside the box.
fn well_tool(id: &'static str, label: String, title: String, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(42.0))
        .rounded(u(2.0))
        .bg(if on { ca("accent", 0.22) } else { ca("glass-top", 0.55) })
        .when(!on, |d| d.hover(|s| s.bg(ca("glass-top", 0.95))))
        .aria_label(label)
        .tooltip(ui::tip(title))
}

/// How much of a nudge's wait is left, as a ring.
fn ring(share: f32) -> impl IntoElement {
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let r = (b.size.width / 2.0) - px(1.0);
        let mut arc = |from: f32, to: f32, color: Hsla| {
            let mut path = PathBuilder::stroke(px(2.0));
            let n = ((to - from) * 60.0).ceil().max(1.0) as usize;
            for i in 0..=n {
                let a = (from + (to - from) * i as f32 / n as f32) * std::f32::consts::TAU;
                let p = b.center() + point(r * a.sin(), -r * a.cos());
                if i == 0 { path.move_to(p) } else { path.line_to(p) }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        };
        let share = share.clamp(0.0, 1.0);
        if share < 1.0 {
            arc(share, 1.0, ca("dim2", 0.95));
        }
        if share > 0.0 {
            arc(0.0, share, ca("accent-soft", 0.9));
        }
    })
    .absolute()
    .left(u(7.0))
    .top(u(7.0))
    .size(u(28.0))
}

fn day_rule(at: i64, top: f32) -> Div {
    let line = || div().h(px(1.0)).bg(ca("dim2", 0.85));
    div().flex().items_center().h(u(18.0)).mt(u(top)).mb(u(6.0)).gap(u(8.0)).text_size(u(10.0)).whitespace_nowrap().text_color(c("dim")).child(line().flex_none().w(relative(0.2))).child(data::day_line(at)).child(line().flex_1())
}

fn new_marker(top: f32) -> Div {
    let line = || div().h(px(1.0)).bg(ca("accent", 0.5));
    let text = orbiterm_ui::shape::upper(&t("messages.newMessages"));
    div().flex().items_center().gap(u(8.0)).mt(u(top)).mb(u(2.0)).text_size(u(10.0)).whitespace_nowrap().text_color(c("accent")).child(line().flex_none().w(relative(0.2))).child(orbiterm_ui::shape::spaced(&text, 0.06, u(10.0))).child(line().flex_1())
}

/// A rocket's line or a nudge's: a round mark, who did it, the time.
fn system_row(rocket: bool, mine: bool, at: i64, name: &str, top: f32, shake: (f32, f32)) -> Div {
    let key = format!("messages.sys.{}{}", if rocket { "atk" } else { "ndg" }, if mine { ".mine" } else { "" });
    let (hot, amber): (Hsla, Hsla) = (rgb(0xff6a1a).into(), rgb(0xffb020).into());
    let (ground, edge, ink) = match (rocket, mine) {
        (true, _) => (hot.opacity(0.14), hot.opacity(0.55), amber),
        (_, true) => (transparent_black(), ca("dim2", 0.95), c("txt3")),
        _ => (ca("accent-soft", 0.13), ca("accent-soft", 0.4), c("accent-soft")),
    };
    div()
        .flex()
        .items_center()
        .gap(u(10.0))
        .min_w_0()
        .mt(u(top))
        .mb(u(4.0))
        .py(u(2.0))
        .pr(u(6.0))
        .child(
            div()
                .relative()
                .left(u(shake.0 * 0.5))
                .top(u(shake.1 * 0.5))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .size(u(23.0))
                .rounded_full()
                .border_1()
                .border_color(edge)
                .bg(ground)
                .map(|d| if rocket { d.text_size(u(12.0)).line_height(relative(1.0)).child("🚀") } else { d.child(svg().data(NUDGE.as_bytes()).size(u(15.0)).text_color(ink)) }),
        )
        .child(div().min_w_0().text_size(u(13.0)).line_height(u(18.0)).text_color(c(if mine { "txt3" } else { "txt2" })).child(parts::rich_as(&t(&key), &[("name", name)], c(if mine { "txt2" } else { "hi" }), FontWeight::SEMIBOLD)))
        .child(div().id(SharedString::from(format!("s-{at}"))).flex_none().self_end().text_size(u(10.0)).line_height(u(15.0)).text_color(c("dim")).tooltip(ui::tip(data::full(at))).child(data::clock(at)))
}

/// The shapes of a conversation that is on its way.
fn skeleton() -> Div {
    let grey = || div().rounded(u(3.0)).bg(ca("accent", 0.11));
    let blocks: [(f32, &[f32]); 3] = [(92.0, &[0.64, 0.38]), (70.0, &[0.52]), (84.0, &[0.72, 0.58, 0.3])];
    div().flex().flex_col().gap(u(20.0)).pt(u(14.0)).pl(u(14.0)).pr(u(6.0)).children(blocks.into_iter().map(|(name, lines)| {
        div().flex().w_full().gap(u(9.0)).child(grey().flex_none().size(u(23.0))).child(div().flex().flex_col().flex_1().min_w_0().gap(u(8.0)).pt(u(6.0)).child(grey().h(u(10.0)).w(u(name))).children(lines.iter().map(|w| grey().h(u(9.0)).w(relative(*w)))))
    }))
}

impl Render for ChatPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Something moves only while one of these is on its way.
        self.fresh.take_if(|f| f.1.elapsed() > JOLT);
        self.flash.take_if(|f| f.1.elapsed() > FLASH);
        self.jolts.retain(|_, at| at.elapsed() < JOLT);
        if !native::reduce_motion() && (self.fresh.is_some() || !self.jolts.is_empty()) || self.flash.is_some() {
            window.request_animation_frame();
        }
        if self.list.item_count() != self.rows(cx) {
            self.list.reset(self.rows(cx));
            self.to_newest();
        }
        let card = self.card.take().and_then(|c| {
            let drawn = self.card(&c, window, cx);
            self.card = drawn.is_some().then_some(c);
            drawn
        });
        let body: AnyElement = match self.shown.clone() {
            None => ui::controls::empty(icons::FEEDBACK, t("cloud.friends.message"), t("messages.last.none")).into_any_element(),
            Some(id) => {
                let gone = self.store.read(cx).friend(&id).is_none();
                let rows = list(self.list.clone(), cx.processor(|this, ix, window, cx| this.row(ix, window, cx))).size_full();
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
                                .child(t("messages.chat.notFriends")),
                        )
                    })
                    .child(self.composer(&id, window, cx))
                    .into_any_element()
            }
        };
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
            .child(self.bar(window, cx))
            .child(body)
            .children(card)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}
