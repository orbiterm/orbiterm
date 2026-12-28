//! The messages page and the chat window: tabs, the conversation as a virtual list, and the message box (messages.js CHAT).

use crate::body::{self, Handlers};
use crate::data::{self, Friend};
use crate::emoji::{self, Closed, Picked, Picker};
use crate::parts::{self, count_chip, presence_color};
use crate::store::{Change, Draft, Entry, Messages, MessagesEvent, Msg, Nudge, Sent};
use crate::text;
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{InputEvent, Textarea, TextareaState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::messages::{self as api, Quote};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::pages::Page;
use orbiterm_ui::{self as ui, c, ca, em, icons, mono, one_line};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// The shake of a nudge: how long it lasts.
const SHAKE_MS: u128 = 420;

pub struct ChatPage {
    store: Entity<Messages>,
    lists: HashMap<String, ListState>,
    input: Entity<TextareaState>,
    /// Whose draft the box holds now.
    boxed: Option<String>,
    reply: HashMap<String, Quote>,
    picker: Option<(Entity<Picker>, Subscription)>,
    menu: Option<(Entity<Menu>, Subscription)>,
    suggest: Vec<(String, String)>,
    suggest_at: usize,
    code: bool,
    lang: String,
    expanded: HashSet<String>,
    shake: Option<Instant>,
    /// When this page was last drawn: its clock runs only while it is in front.
    drawn: Instant,
    clock: Option<Task<()>>,
    jump: Option<(String, u8)>,
    boxed_was_empty: bool,
    focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl Focusable for ChatPage {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx).clone()
    }
}

impl Page for ChatPage {
    fn title(&self, cx: &App) -> SharedString {
        let s = self.store.read(cx);
        match s.front.as_deref().map(|f| s.name_of(f)) {
            Some(n) if s.tabs.len() == 1 => n.into(),
            _ => t("cloud.friends.message").into(),
        }
    }

    fn icon(&self) -> &'static str {
        icons::FEEDBACK
    }

    fn dirty(&self, cx: &App) -> bool {
        !self.input.read(cx).value().trim().is_empty()
    }
}

impl ChatPage {
    pub fn new(store: Entity<Messages>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 5).submit_on_enter(true).placeholder(t("messages.holder.message")));
        let mut subs = Vec::new();
        subs.push(cx.subscribe_in(&store, window, |this, _, ev: &MessagesEvent, window, cx| this.heard(ev, window, cx)));
        subs.push(cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Change => this.typed(window, cx),
            InputEvent::PressEnter { secondary, shift } => this.entered(*secondary, *shift, window, cx),
            _ => {}
        }));
        let mut page = ChatPage {
            store,
            lists: HashMap::new(),
            input,
            boxed: None,
            reply: HashMap::new(),
            picker: None,
            menu: None,
            suggest: Vec::new(),
            suggest_at: 0,
            code: false,
            lang: String::new(),
            expanded: HashSet::new(),
            shake: None,
            drawn: Instant::now(),
            clock: None,
            jump: None,
            boxed_was_empty: true,
            focus: cx.focus_handle(),
            _subs: subs,
        };
        page.swap_draft(window, cx);
        page
    }

    fn front(&self, cx: &App) -> Option<String> {
        self.store.read(cx).front.clone()
    }

    // ----- what the store says -----

    fn heard(&mut self, ev: &MessagesEvent, window: &mut Window, cx: &mut Context<Self>) {
        match ev {
            MessagesEvent::Conv(id, change) => {
                self.sync(id, *change, cx);
                if matches!(change, Change::Head(_)) {
                    self.continue_jump(cx);
                }
            }
            MessagesEvent::Shake(id) => {
                if self.front(cx).as_deref() == Some(id) {
                    self.shake = Some(Instant::now());
                }
            }
            MessagesEvent::Friends => self.swap_draft(window, cx),
            _ => {}
        }
        cx.notify();
    }

    /// The list of a conversation, made when it is first wanted.
    fn list(&mut self, id: &str, cx: &mut Context<Self>) -> ListState {
        if let Some(l) = self.lists.get(id) {
            return l.clone();
        }
        let count = self.store.read(cx).convs.get(id).map_or(0, |c| c.entries.len()) + 1;
        let state = ListState::new(count, ListAlignment::Bottom, px(600.0));
        state.set_follow_mode(FollowMode::Tail);
        let (store, who) = (self.store.clone(), id.to_owned());
        state.set_scroll_handler(move |ev, _, cx| {
            if ev.visible_range.start <= 1 && ev.is_scrolled {
                store.update(cx, |m, cx| m.load_older(&who, cx));
            }
        });
        self.lists.insert(id.to_owned(), state.clone());
        state
    }

    /// Makes the list of a conversation match what the store has, without moving what is on screen.
    fn sync(&mut self, id: &str, change: Change, cx: &mut Context<Self>) {
        let Some(state) = self.lists.get(id).cloned() else { return };
        let have = state.item_count();
        let want = self.store.read(cx).convs.get(id).map_or(0, |c| c.entries.len()) + 1;
        match change {
            Change::Reset => {
                state.reset(want);
                state.scroll_to_end();
                state.set_follow_mode(FollowMode::Tail);
            }
            Change::Tail if want > have => state.splice(have..have, want - have),
            Change::Head(n) => {
                let top = state.logical_scroll_top();
                if n > 0 {
                    state.splice(1..1, n);
                }
                state.remeasure_items(0..1);
                if top.item_ix <= 1 {
                    state.scroll_to(ListOffset { item_ix: n + 1, offset_in_item: if top.item_ix == 1 { top.offset_in_item } else { px(0.0) } });
                }
            }
            _ => {
                if want != have {
                    state.reset(want);
                    state.scroll_to_end();
                } else {
                    state.remeasure();
                }
            }
        }
    }

    /// Puts the draft of the chat in front into the box, and keeps the one that was there.
    fn swap_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.front(cx);
        if now == self.boxed {
            return;
        }
        if let Some(old) = self.boxed.clone() {
            self.save_draft(&old, cx);
        }
        self.boxed = now.clone();
        let d = now.as_ref().map(|id| self.store.read(cx).draft(id)).unwrap_or_default();
        self.code = d.code;
        self.lang = d.lang;
        self.picker = None;
        self.suggest.clear();
        self.set_mode(self.code, window, cx);
        let text = d.text;
        self.input.update(cx, |i, cx| i.set_value(text, window, cx));
        self.arm_clock(cx);
    }

    fn save_draft(&mut self, id: &str, cx: &mut Context<Self>) {
        let d = Draft { text: self.input.read(cx).value().to_string(), code: self.code, lang: self.lang.clone() };
        self.store.update(cx, |m, _| m.set_draft(id, d));
    }

    fn set_mode(&mut self, code: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.code = code;
        let _ = window;
        self.input.update(cx, |i, cx| {
            i.set_submit_on_enter(!code, cx);
            if code { i.set_auto_grow(3, 10, cx) } else { i.set_auto_grow(1, 5, cx) }
        });
        cx.notify();
    }

    // ----- the box -----

    fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.typed_at(false, window, cx);
    }

    fn typed_at(&mut self, at_end: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (value, cursor) = {
            let i = self.input.read(cx);
            let v = i.value().to_string();
            let c = if at_end { v.len() } else { i.cursor() };
            (v, c)
        };
        let before = &value[..cursor.min(value.len())];
        self.suggest = match emoji::typed_name(before) {
            Some(name) => emoji::find(&name, 6).into_iter().map(|e| (e.ch.clone(), e.codes.first().cloned().unwrap_or_else(|| e.name.clone()))).collect(),
            None => Vec::new(),
        };
        self.suggest_at = 0;
        // Code pasted into an empty box goes as code.
        if !self.code && value.lines().count() >= 3 && text::looks_like_code(&value) && value.len() > 40 && self.boxed_was_empty {
            self.lang = text::guess_lang(&value);
            self.set_mode(true, window, cx);
        }
        self.boxed_was_empty = value.is_empty();
        if let Some(id) = self.boxed.clone() {
            self.save_draft(&id, cx);
        }
        cx.notify();
    }

    fn entered(&mut self, secondary: bool, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.suggest.is_empty() {
            self.take_suggestion(window, cx);
            return;
        }
        if self.code {
            if secondary {
                // The box put a new line in for the key; it is not part of what is sent.
                let v = self.input.read(cx).value().to_string();
                let v = v.strip_suffix('\n').unwrap_or(&v).to_owned();
                self.input.update(cx, |i, cx| i.set_value(v, window, cx));
                self.send(window, cx);
            }
        } else if !shift {
            self.send(window, cx);
        }
    }

    fn take_suggestion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((ch, _)) = self.suggest.get(self.suggest_at).cloned() else { return };
        let (value, cursor) = {
            let i = self.input.read(cx);
            (i.value().to_string(), i.cursor())
        };
        let before = &value[..cursor.min(value.len())];
        if let Some(at) = before.rfind(':') {
            let new = format!("{}{} {}", &value[..at], ch, &value[cursor.min(value.len())..]);
            self.input.update(cx, |i, cx| i.set_value(new, window, cx));
        }
        Messages::used_emoji(&ch);
        self.suggest.clear();
        cx.notify();
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.boxed.clone() else { return };
        let raw = self.input.read(cx).value().to_string();
        let text = raw.trim_end().to_owned();
        if text.trim().is_empty() {
            return;
        }
        if !self.code && text.trim() == "/nudge" {
            self.input.update(cx, |i, cx| i.set_value("", window, cx));
            self.store.update(cx, |m, cx| m.nudge(&id, cx));
            return;
        }
        let body = if self.code {
            let lang = if self.lang.is_empty() { text::guess_lang(&text) } else { self.lang.clone() };
            format!("```{lang}\n{}\n```", text.trim_matches('\n'))
        } else {
            text
        };
        if !api::length_ok(&body) {
            ui::layer::toast_error(t("messages.note.too_long"), cx);
            return;
        }
        let quote = self.reply.remove(&id).map(|q| (q, true));
        self.store.update(cx, |m, cx| m.send(&id, body, quote, cx));
        self.input.update(cx, |i, cx| i.set_value("", window, cx));
        self.code = false;
        self.lang.clear();
        self.set_mode(false, window, cx);
        self.suggest.clear();
        self.store.update(cx, |m, _| m.set_draft(&id, Draft::default()));
        cx.notify();
    }

    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.menu.is_some() {
            self.menu = None;
        } else if self.picker.is_some() {
            self.picker = None;
            window.focus(&self.input.read(cx).focus_handle(cx).clone(), cx);
        } else if !self.suggest.is_empty() {
            self.suggest.clear();
        } else if self.code {
            self.set_mode(false, window, cx);
        } else if let Some(id) = self.boxed.clone().filter(|i| self.reply.contains_key(i)) {
            self.reply.remove(&id);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    fn toggle_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.take().is_some() {
            window.focus(&self.input.read(cx).focus_handle(cx).clone(), cx);
            cx.notify();
            return;
        }
        let picker = cx.new(|cx| Picker::new(window, cx));
        let sub = cx.subscribe_in(&picker, window, |this, _, ev: &Picked, window, cx| {
            let e = ev.0.clone();
            this.input.update(cx, |i, cx| i.insert(e, window, cx));
            this.picker = None;
            window.focus(&this.input.read(cx).focus_handle(cx).clone(), cx);
            cx.notify();
        });
        let sub2 = cx.subscribe_in(&picker, window, |this, _, _: &Closed, window, cx| {
            this.picker = None;
            window.focus(&this.input.read(cx).focus_handle(cx).clone(), cx);
            cx.notify();
        });
        picker.update(cx, |p, cx| p.focus_search(window, cx));
        let _ = sub2;
        self.picker = Some((picker, sub));
        cx.notify();
    }

    // ----- for whoever drives the page -----

    /// Puts text in the box, in code mode or not.
    pub fn set_text(&mut self, text: &str, code: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.set_mode(code, window, cx);
        let text = text.to_owned();
        self.input.update(cx, |i, cx| i.set_value(text, window, cx));
        self.typed_at(true, window, cx);
    }

    /// Opens the emoji picker.
    pub fn open_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_none() {
            self.toggle_picker(window, cx);
        }
    }

    /// Replies to a line of the chat in front.
    pub fn reply_to(&mut self, uuid: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.front(cx) else { return };
        let found = self.store.read(cx).convs.get(&id).and_then(|c| c.entries.iter().find_map(|e| if let Entry::Msg(m) = e { (m.uuid == uuid).then(|| quote_of(m, &id)) } else { None }));
        if let Some(q) = found {
            self.start_reply(&id, q, window, cx);
        }
    }

    /// Scrolls the conversation in front by lines of the page (a picture of the middle of a long one).
    pub fn scroll_by(&mut self, items: isize, cx: &mut Context<Self>) {
        let Some(id) = self.front(cx) else { return };
        if let Some(l) = self.lists.get(&id) {
            let top = l.logical_scroll_top();
            l.scroll_to(ListOffset { item_ix: (top.item_ix as isize + items).max(0) as usize, offset_in_item: px(0.0) });
        }
        cx.notify();
    }

    // ----- the clock of the nudge -----

    /// While the nudge waits, the button counts down once a second: only as long as this page is drawn.
    fn arm_clock(&mut self, cx: &mut Context<Self>) {
        let waiting = self.front(cx).and_then(|id| {
            let s = self.store.read(cx);
            s.friend(&id).map(|f| matches!(s.nudge_state(f), Nudge::Wait(_) | Nudge::Streak(_)))
        });
        if waiting != Some(true) {
            self.clock = None;
            return;
        }
        if self.clock.is_some() {
            return;
        }
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let go = this
                    .update(cx, |p, cx| {
                        let alive = p.drawn.elapsed() < Duration::from_secs(3);
                        cx.notify();
                        if !alive {
                            p.clock = None;
                        }
                        alive
                    })
                    .unwrap_or(false);
                if !go {
                    break;
                }
            }
        }));
    }

    // ----- jumping to a message -----

    fn jump_to(&mut self, id: &str, uuid: &str, cx: &mut Context<Self>) {
        let at = self.store.read(cx).convs.get(id).and_then(|c| c.entries.iter().position(|e| matches!(e, Entry::Msg(m) if m.uuid == uuid)));
        match at {
            Some(i) => {
                if let Some(l) = self.lists.get(id) {
                    l.scroll_to(ListOffset { item_ix: i + 1, offset_in_item: px(0.0) });
                }
                self.jump = None;
            }
            None => {
                let more = self.store.read(cx).convs.get(id).is_some_and(|c| c.more);
                if more {
                    self.jump = Some((uuid.to_owned(), 0));
                    self.store.update(cx, |m, cx| m.load_older(id, cx));
                } else {
                    ui::layer::toast(t("messages.jump.far"), cx);
                }
            }
        }
    }

    fn continue_jump(&mut self, cx: &mut Context<Self>) {
        let Some((uuid, tries)) = self.jump.clone() else { return };
        let Some(id) = self.front(cx) else { return };
        if tries >= 6 {
            self.jump = None;
            ui::layer::toast(t("messages.jump.far"), cx);
            return;
        }
        let found = self.store.read(cx).convs.get(&id).is_some_and(|c| c.entries.iter().any(|e| matches!(e, Entry::Msg(m) if m.uuid == uuid)));
        if found {
            self.jump_to(&id, &uuid, cx);
        } else {
            self.jump = Some((uuid, tries + 1));
            if self.store.read(cx).convs.get(&id).is_some_and(|c| c.more) {
                self.store.update(cx, |m, cx| m.load_older(&id, cx));
            } else {
                self.jump = None;
                ui::layer::toast(t("messages.jump.far"), cx);
            }
        }
    }

    // ----- menus -----

    fn show_menu(&mut self, items: Vec<Item>, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let menu = Menu::open(items, at, window, cx);
        let sub = cx.subscribe(&menu, |this, _, _: &DismissEvent, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some((menu, sub));
        cx.notify();
    }

    fn message_menu(&mut self, id: &str, m: &Msg, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let mut items = Vec::new();
        let (this, who) = (cx.entity(), id.to_owned());
        let quote = quote_of(m, &who);
        items.push(Item::new(t("messages.menu.reply"), {
            let this = this.clone();
            let who = who.clone();
            move |window, cx| this.update(cx, |p, cx| p.start_reply(&who, quote.clone(), window, cx))
        }));
        let plain = text::strip_code(&m.body);
        if !plain.is_empty() && !m.sealed {
            let body = m.body.clone();
            items.push(Item::new(t("messages.menu.copyText"), move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(body.clone()));
                ui::layer::toast(t("common.copied"), cx);
            }));
        }
        let codes = body::code_of(&m.body);
        if !codes.is_empty() {
            let all = codes.join("\n\n");
            items.push(Item::new(t("messages.menu.copyCode"), move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(all.clone()));
                ui::layer::toast(t("messages.codeCopied"), cx);
            }));
        }
        self.show_menu(items, at, window, cx);
    }

    fn start_reply(&mut self, id: &str, q: Quote, window: &mut Window, cx: &mut Context<Self>) {
        self.reply.insert(id.to_owned(), q);
        window.focus(&self.input.read(cx).focus_handle(cx).clone(), cx);
        cx.notify();
    }

    // ----- drawing -----

    fn tab(&self, f: Option<&Friend>, id: &str, front: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (name, presence, level, unread, avatar, nudged) = match f {
            Some(f) => (f.short(), f.presence.clone(), f.level, f.unread_all(), f.avatar.clone(), f.nudge.unread > 0),
            None => (self.store.read(cx).name_of(id), "offline".into(), 0, 0, None, false),
        };
        let (show, close, menu_id) = (id.to_owned(), id.to_owned(), id.to_owned());
        let sub = if f.is_none() {
            Some(t("messages.tab.gone"))
        } else if nudged && !front {
            Some(t("messages.tab.nudged"))
        } else {
            None
        };
        div()
            .id(SharedString::from(format!("tab-{id}")))
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(em(0.6))
            .w(em(15.5))
            .h(em(2.9))
            .px(em(0.7))
            .rounded_t(em(0.5))
            .cursor_pointer()
            .when(front, |d| d.bg(ca("accent", 0.14)).border_t_2().border_color(c("accent")))
            .when(!front, |d| d.hover(|s| s.bg(white().opacity(0.04))).when(unread > 0, |d| d.bg(ca("accent", 0.08))))
            .aria_label(format!("{name}{}", if unread > 0 { format!(" ({unread})") } else { String::new() }))
            .child(tab_pic(avatar.as_deref(), &name, &presence, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(one_line(format!("{name}{}", if level > 0 { tp("messages.tab.lv", &[("level", &level.to_string())]) } else { String::new() })).text_color(if front { c("hi") } else { c("txt2") }).font_weight(if unread > 0 { FontWeight::BOLD } else { FontWeight::NORMAL }))
                    .when_some(sub, |d, s| d.child(one_line(s).text_size(em(0.82)).text_color(c("accent-soft")))),
            )
            .when(unread > 0 && !front, |d| d.child(count_chip(unread, true)))
            .child(
                ui::icon_button(SharedString::from(format!("tab-x-{id}")), icons::CLOSE, t("messages.tab.close"))
                    .size(em(1.6))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.close_tab(&close, window, cx);
                    })),
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.store.update(cx, |m, cx| m.show(&show, cx));
                this.swap_draft(window, cx);
                window.focus(&this.input.read(cx).focus_handle(cx).clone(), cx);
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                let items = parts::open_friend_menu(&this.store, &menu_id, true, ev.position, window, cx);
                let sub = cx.subscribe(&items, |this, _, _: &DismissEvent, cx| {
                    this.menu = None;
                    cx.notify();
                });
                this.menu = Some((items, sub));
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Middle, cx.listener({
                let id = id.to_owned();
                move |this, _, window, cx| this.close_tab(&id, window, cx)
            }))
    }

    fn close_tab(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.save_draft(id, cx);
        self.store.update(cx, |m, cx| m.close(id, cx));
        self.swap_draft(window, cx);
        self.lists.remove(id);
    }

    fn bar(&self, cx: &mut Context<Self>) -> Div {
        let (tabs, front, others) = {
            let s = self.store.read(cx);
            let others: Vec<Friend> = s.list.iter().filter(|f| f.unread_all() > 0 && s.front.as_deref() != Some(&f.id)).cloned().collect();
            (s.tabs.clone(), s.front.clone(), others)
        };
        let friends: Vec<Option<Friend>> = tabs.iter().map(|id| self.store.read(cx).friend(id).cloned()).collect();
        let strip = (!others.is_empty()).then(|| {
            div()
                .flex()
                .items_center()
                .gap(em(0.6))
                .px(em(0.8))
                .h(em(2.3))
                .bg(ca("accent", 0.06))
                .border_b_1()
                .border_color(ui::hair())
                .child(div().text_size(em(0.88)).text_color(c("txt3")).child(t("messages.switch.label")))
                .children(others.iter().take(6).map(|f| {
                    let id = f.id.clone();
                    div()
                        .id(SharedString::from(format!("sw-{}", f.id)))
                        .flex()
                        .items_center()
                        .gap(em(0.4))
                        .px(em(0.6))
                        .h(em(1.7))
                        .rounded_full()
                        .border_1()
                        .border_color(ca("accent", 0.45))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca("accent", 0.15)))
                        .aria_label(f.short())
                        .child(f.short())
                        .child(count_chip(f.unread_all(), true))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.store.update(cx, |m, cx| m.open(&id, cx));
                            this.swap_draft(window, cx);
                        }))
                }))
        });
        let more = tabs.len() > 4;
        div()
            .flex()
            .flex_col()
            .flex_none()
            .child(
                div()
                    .flex()
                    .items_end()
                    .h(em(3.2))
                    .px(em(0.4))
                    .pt(em(0.3))
                    .gap(em(0.2))
                    .border_b_1()
                    .border_color(ui::hair())
                    .child(div().flex().flex_1().min_w_0().overflow_hidden().gap(em(0.2)).children(tabs.iter().zip(friends.iter()).map(|(id, f)| self.tab(f.as_ref(), id, front.as_deref() == Some(id), cx))))
                    .when(more, |d| {
                        let tabs = tabs.clone();
                        d.child(ui::icon_button("tabs-more", icons::DOTS, t("messages.chat.moreTitle")).on_click(cx.listener(move |this, ev: &ClickEvent, window, cx| {
                            let items: Vec<Item> = tabs
                                .iter()
                                .map(|id| {
                                    let (st, who, entity) = (this.store.clone(), id.clone(), cx.entity());
                                    let n = st.read(cx).friend(id).map_or(0, Friend::unread_all);
                                    let label = format!("{}{}", st.read(cx).name_of(id), if n > 0 { format!("  ({n})") } else { String::new() });
                                    Item::new(label, move |window, cx| {
                                        st.update(cx, |m, cx| m.show(&who, cx));
                                        entity.update(cx, |p, cx| p.swap_draft(window, cx));
                                    })
                                })
                                .collect();
                            this.show_menu(items, ev.position(), window, cx);
                        })))
                    }),
            )
            .children(strip)
    }

    /// One line of the conversation.
    fn row(&mut self, id: &str, ix: usize, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let store = self.store.clone();
        let s = store.read(cx);
        let Some(conv) = s.convs.get(id) else { return div().into_any_element() };
        if ix == 0 {
            return self.top_row(id, conv.loading, conv.failed, conv.more, conv.older, conv.entries.is_empty(), cx);
        }
        let Some(entry) = conv.entries.get(ix - 1).cloned() else { return div().into_any_element() };
        let meta = conv.meta.get(ix - 1).copied().unwrap_or_default();
        let friend = s.friend(id).cloned();
        let name = friend.as_ref().map(Friend::short).unwrap_or_else(|| t("messages.chat.them"));
        let me_name = t("messages.you");
        let key = entry.key();
        let mut col = div().flex().flex_col().w_full().px(em(1.0));
        if meta.day {
            col = col.child(rule(data::day_line(entry.at()), false));
        } else if meta.gap {
            col = col.child(rule(String::new(), true));
        }
        if meta.new_marker {
            col = col.child(new_marker());
        }
        match entry {
            Entry::Attack { mine, at, .. } => col.child(system_row(true, mine, at, &name)).into_any_element(),
            Entry::Nudge { mine, at, .. } => col.child(system_row(false, mine, at, &name)).into_any_element(),
            Entry::Msg(m) => {
                let presence = friend.as_ref().map(|f| f.presence.clone()).unwrap_or_else(|| "offline".into());
                let avatar = friend.as_ref().and_then(|f| f.avatar.clone());
                let (who_color, who) = if m.mine { (c("accent-soft"), me_name) } else { (presence_color(&presence), name.clone()) };
                let toggle_page = cx.entity();
                let handlers = Handlers {
                    expanded: &self.expanded,
                    key: key.clone(),
                    toggle: std::rc::Rc::new(move |k: String, _, cx: &mut App| {
                        toggle_page.update(cx, |p, cx| {
                            p.expanded.insert(k);
                            if let Some(id) = p.store.read(cx).front.clone()
                                && let Some(l) = p.lists.get(&id)
                            {
                                l.remeasure();
                            }
                            cx.notify();
                        })
                    }),
                };
                let sealed = m.sealed;
                let jumbo = true;
                let content: AnyElement = if sealed { div().italic().text_color(c("dim")).child(t("messages.sealed")).into_any_element() } else { body::body(&m.body, jumbo, &handlers, cx).into_any_element() };
                let failed = matches!(&m.state, Sent::Failed(_));
                let retryable = matches!(&m.state, Sent::Failed(code) if code != "not_friends" && code != "too_long");
                let note = match &m.state {
                    Sent::Failed(code) => Some(match code.as_str() {
                        "offline" => t("messages.notSent.offline"),
                        "not_friends" => t("messages.notSent.notFriends"),
                        "too_long" => t("messages.note.too_long"),
                        _ => t("messages.note.retry"),
                    }),
                    _ => None,
                };
                let group = SharedString::from(format!("msg-{ix}"));
                let (m_menu, m_reply, m_copy, m_retry) = (m.clone(), m.clone(), m.clone(), m.clone());
                let (who_id, who_id2, who_id3, who_id4) = (id.to_owned(), id.to_owned(), id.to_owned(), id.to_owned());
                let head = meta.head.then(|| {
                    div()
                        .flex()
                        .items_center()
                        .gap(em(0.6))
                        .mt(em(0.6))
                        .child(msg_pic(avatar.as_deref(), &who, if m.mine { "online" } else { &presence }, cx))
                        .child(div().font_weight(FontWeight::BOLD).text_color(who_color).child(who.clone()))
                        .child(div().text_size(em(0.82)).text_color(c("dim")).child(data::stamp(m.at)))
                });
                let quote = m.reply.clone().map(|q| {
                    let uuid = q.uuid.clone().unwrap_or_default();
                    let who_q = if q.who == "me" { t("messages.you") } else { name.clone() };
                    let target = who_id4.clone();
                    div()
                        .id(SharedString::from(format!("q-{ix}")))
                        .flex()
                        .flex_col()
                        .mb(em(0.2))
                        .pl(em(0.6))
                        .border_l_2()
                        .border_color(c("accent"))
                        .cursor_pointer()
                        .hover(|s| s.bg(ca("accent", 0.08)))
                        .aria_label(t("messages.showThat"))
                        .child(div().text_size(em(0.85)).font_weight(FontWeight::BOLD).text_color(c("accent-soft")).child(who_q))
                        .child(one_line(text::quote_line(&q.text)).text_size(em(0.9)).text_color(c("txt3")))
                        .on_click(cx.listener(move |this, _, _, cx| this.jump_to(&target, &uuid, cx)))
                });
                col.child(
                    div()
                        .group(group.clone())
                        .relative()
                        .flex()
                        .flex_col()
                        .when(meta.head, |d| d.pt(em(0.2)))
                        .children(head)
                        .child(
                            div()
                                .id(SharedString::from(format!("line-{ix}")))
                                .relative()
                                .pl(em(3.3))
                                .pr(em(6.0))
                                .py(em(0.1))
                                .rounded(em(0.3))
                                .hover(|s| s.bg(white().opacity(0.03)))
                                .when(matches!(m.state, Sent::Sending), |d| d.opacity(0.55))
                                .when(failed, |d| d.text_color(c("red")))
                                .when(retryable, |d| d.cursor_pointer())
                                .children(quote)
                                .child(content)
                                .when_some(note, |d, n| d.child(div().text_size(em(0.82)).text_color(c("red")).child(n)))
                                .child(div().absolute().left(em(0.2)).top(em(0.2)).w(em(2.6)).text_size(em(0.78)).text_color(c("dim")).invisible().group_hover(group.clone(), |s| s.visible()).text_right().child(data::gutter(m.at)))
                                .child(
                                    div()
                                        .absolute()
                                        .right(em(0.3))
                                        .top(em(-0.5))
                                        .flex()
                                        .gap(em(0.1))
                                        .p(em(0.15))
                                        .rounded(em(0.35))
                                        .border_1()
                                        .border_color(ui::line())
                                        .bg(c("panel"))
                                        .invisible()
                                        .group_hover(group, |s| s.visible())
                                        .child(ui::icon_button(SharedString::from(format!("rp-{ix}")), icons::REPLY, t("messages.tool.reply")).size(em(1.7)).on_click(cx.listener(move |this, _, window, cx| {
                                            let q = quote_of(&m_reply, &who_id);
                                            this.start_reply(&who_id, q, window, cx);
                                        })))
                                        .when(!m.sealed, |d| {
                                            d.child(ui::icon_button(SharedString::from(format!("cp-{ix}")), icons::COPY, t("messages.tool.copy")).size(em(1.7)).on_click(move |_, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(m_copy.body.clone()));
                                                ui::layer::toast(t("common.copied"), cx);
                                            }))
                                        }),
                                )
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if retryable {
                                        let uuid = m_retry.uuid.clone();
                                        let who = who_id3.clone();
                                        this.store.update(cx, |s, cx| s.retry(&who, &uuid, cx));
                                    }
                                }))
                                .on_mouse_down(MouseButton::Right, cx.listener(move |this, ev: &MouseDownEvent, window, cx| this.message_menu(&who_id2, &m_menu, ev.position, window, cx))),
                        ),
                )
                .into_any_element()
            }
        }
    }

    fn top_row(&mut self, id: &str, loading: bool, failed: bool, more: bool, older: bool, empty: bool, cx: &mut Context<Self>) -> AnyElement {
        let who = self.store.read(cx).name_of(id);
        let target = id.to_owned();
        if loading {
            return skeleton().into_any_element();
        }
        if failed {
            return div().p(em(1.5)).text_center().text_color(c("dim")).child(t("messages.loadFailed")).into_any_element();
        }
        if more {
            return div()
                .flex()
                .justify_center()
                .py(em(0.8))
                .child(
                    div()
                        .id("earlier")
                        .px(em(0.9))
                        .h(em(2.0))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .border_1()
                        .border_color(ui::hair())
                        .text_size(em(0.9))
                        .text_color(c("accent-soft"))
                        .cursor_pointer()
                        .hover(|s| s.text_color(c("hi")).border_color(c("accent-soft")))
                        .aria_label(t("messages.earlierTitle"))
                        .tooltip(ui::tip(t("messages.earlierTitle")))
                        .child(if older { "…".to_owned() } else { t("messages.earlier") })
                        .on_click(cx.listener(move |this, _, _, cx| this.store.update(cx, |m, cx| m.load_older(&target, cx)))),
                )
                .into_any_element();
        }
        if empty {
            return div().p(em(2.0)).text_center().text_color(c("dim")).child(tp("messages.empty", &[("name", &who)])).into_any_element();
        }
        div().h(em(0.8)).into_any_element()
    }

    fn composer(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (friend, state) = {
            let s = self.store.read(cx);
            (s.friend(id).cloned(), s.friend(id).map(|f| s.nudge_state(f)))
        };
        let gone = friend.is_none();
        let name = friend.as_ref().map(Friend::short).unwrap_or_default();
        let reply = self.reply.get(id).cloned();
        let empty = self.input.read(cx).value().trim().is_empty();
        let placeholder = if gone { t("messages.holder.gone") } else if self.code { t("messages.holder.code") } else { tp("messages.holder.message", &[("name", &name)]) };
        self.input.update(cx, |i, cx| i.set_placeholder(placeholder, window, cx));
        self.input.update(cx, |i, cx| i.set_disabled(gone, cx));
        let nudge_btn = {
            let st = state.unwrap_or(Nudge::NotFriends);
            let ready = st == Nudge::Ready;
            let left = match st {
                Nudge::Wait(s) => Some((s.to_string(), s as f32 / 60.0)),
                Nudge::Streak(s) => Some((format!("{}m", (s + 59) / 60), s as f32 / 600.0)),
                _ => None,
            };
            let price = self.store.read(cx).me.nudge_price.filter(|_| matches!(st, Nudge::Ready | Nudge::Orb));
            let why = {
                let s = self.store.read(cx);
                st.text(&name, s)
            };
            let label = if ready { tp("messages.ndg.aria.ready", &[("name", &name)]) } else { why.clone() };
            let tip = if ready { tp("messages.ndg.title.ready", &[("name", &name)]) } else { why };
            let id = id.to_owned();
            div()
                .id("nudge")
                .relative()
                .flex()
                .items_center()
                .justify_center()
                .gap(em(0.3))
                .min_w(em(2.4))
                .h(em(2.4))
                .px(em(0.4))
                .rounded(em(0.4))
                .border_1()
                .border_color(if ready { ca("accent", 0.5) } else { ui::hair() })
                .when(!ready, |d| d.opacity(0.6).cursor_not_allowed())
                .when(ready, |d| d.cursor_pointer().hover(|s| s.bg(ca("accent", 0.18))))
                .aria_label(label)
                .tooltip(ui::tip(tip))
                .child(ui::icon(icons::NUDGE, 1.2, if ready { c("accent-soft") } else { c("dim") }))
                .when_some(price, |d, p| d.child(div().text_size(em(0.78)).text_color(c("txt3")).child(data::orb_text(p))))
                .when_some(left, |d, (txt, share)| {
                    d.child(div().text_size(em(0.8)).text_color(c("txt2")).child(txt)).child(div().absolute().left_0().bottom_0().h(px(2.0)).w(relative(share.clamp(0.0, 1.0))).bg(c("accent")))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.store.update(cx, |m, cx| m.nudge(&id, cx))))
        };
        let tool = |id: &'static str, svg: &'static str, label: String, on: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .justify_center()
                .size(em(2.4))
                .rounded(em(0.4))
                .border_1()
                .border_color(if on { c("accent") } else { ui::hair() })
                .when(on, |d| d.bg(ca("accent", 0.18)))
                .cursor_pointer()
                .hover(|s| s.bg(ca("accent", 0.14)))
                .aria_label(label.clone())
                .tooltip(ui::tip(label))
                .child(ui::icon(svg, 1.2, if on { c("hi") } else { c("accent-soft") }))
        };
        let can_send = !empty && !gone;
        let send = div()
            .id("send")
            .flex()
            .items_center()
            .justify_center()
            .size(em(3.0))
            .rounded(em(0.5))
            .when(can_send, |d| d.bg(c("accent")).cursor_pointer().hover(|s| s.bg(c("accent-soft"))))
            .when(!can_send, |d| d.bg(ca("accent", 0.2)).opacity(0.5).cursor_not_allowed())
            .aria_label(t("messages.chat.send"))
            .tooltip(ui::tip(t("messages.chat.sendTitle")))
            .child(ui::icon(icons::SEND, 1.3, if can_send { c("ink") } else { c("txt3") }))
            .when(can_send, |d| d.on_click(cx.listener(|this, _, window, cx| this.send(window, cx))));
        let lang_label = if self.lang.is_empty() { t("messages.lang.guess") } else { text::lang_name(&self.lang) };
        let reply_strip = reply.map(|q| {
            let who = if q.who == "me" { t("messages.reply.self") } else { tp("messages.reply.to", &[("name", &name)]) };
            let target = id.to_owned();
            div()
                .flex()
                .items_center()
                .gap(em(0.6))
                .px(em(0.8))
                .py(em(0.35))
                .border_l_2()
                .border_color(c("accent"))
                .bg(ca("accent", 0.07))
                .child(ui::icon(icons::REPLY, 1.0, c("accent-soft")))
                .child(div().flex().flex_col().flex_1().min_w_0().child(div().text_size(em(0.85)).font_weight(FontWeight::BOLD).text_color(c("accent-soft")).child(who)).child(one_line(text::quote_line(&q.text)).text_size(em(0.9)).text_color(c("txt3"))))
                .child(ui::icon_button("unreply", icons::CLOSE, t("messages.chat.unreplyTitle")).size(em(1.7)).on_click(cx.listener(move |this, _, _, cx| {
                    this.reply.remove(&target);
                    cx.notify();
                })))
        });
        let code_bar = self.code.then(|| {
            div()
                .flex()
                .items_center()
                .gap(em(0.6))
                .px(em(0.8))
                .h(em(2.2))
                .bg(black().opacity(0.2))
                .text_size(em(0.88))
                .child(div().text_color(c("accent-soft")).font_weight(FontWeight::BOLD).child(data::plain(&t("messages.chat.codeLabel"))))
                .child(
                    div()
                        .id("lang")
                        .px(em(0.5))
                        .h(em(1.6))
                        .flex()
                        .items_center()
                        .rounded(em(0.3))
                        .border_1()
                        .border_color(ui::hair())
                        .text_color(c("txt2"))
                        .cursor_pointer()
                        .hover(|s| s.text_color(c("hi")))
                        .aria_label(t("messages.chat.langTitle"))
                        .tooltip(ui::tip(t("messages.chat.langTitle")))
                        .child(lang_label)
                        .on_click(cx.listener(|this, ev: &ClickEvent, window, cx| {
                            let mut items = vec![Item::new(t("messages.lang.guess"), {
                                let e = cx.entity();
                                move |_, cx| e.update(cx, |p, cx| {
                                    p.lang.clear();
                                    cx.notify();
                                })
                            })];
                            for l in text::LANGS {
                                let e = cx.entity();
                                items.push(Item::new(text::lang_name(l), move |_, cx| e.update(cx, |p, cx| {
                                    p.lang = l.to_owned();
                                    cx.notify();
                                })));
                            }
                            this.show_menu(items, ev.position(), window, cx);
                        })),
                )
                .child(div().text_color(c("dim")).child(t("messages.chat.codeKeys")))
                .child(div().flex_1())
                .child(
                    div()
                        .id("as-text")
                        .px(em(0.5))
                        .rounded(em(0.3))
                        .text_color(c("accent-soft"))
                        .cursor_pointer()
                        .hover(|s| s.text_color(c("hi")))
                        .aria_label(t("messages.chat.asTextTitle"))
                        .tooltip(ui::tip(t("messages.chat.asTextTitle")))
                        .child(t("messages.chat.asText"))
                        .on_click(cx.listener(|this, _, window, cx| this.set_mode(false, window, cx))),
                )
        });
        let suggest = (!self.suggest.is_empty()).then(|| {
            div().flex().items_center().gap(em(0.4)).px(em(0.8)).py(em(0.3)).bg(black().opacity(0.2)).children(self.suggest.iter().enumerate().map(|(i, (ch, code))| {
                let on = i == self.suggest_at;
                div()
                    .id(("sg", i))
                    .flex()
                    .items_center()
                    .gap(em(0.3))
                    .px(em(0.5))
                    .h(em(1.9))
                    .rounded(em(0.3))
                    .cursor_pointer()
                    .when(on, |d| d.bg(ca("accent", 0.22)))
                    .hover(|s| s.bg(ca("accent", 0.14)))
                    .aria_label(code.clone())
                    .child(div().font_family(crate::emoji_font()).text_size(em(1.3)).child(ch.clone()))
                    .child(div().text_size(em(0.85)).text_color(c("txt3")).child(format!(":{code}")))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.suggest_at = i;
                        this.take_suggestion(window, cx);
                    }))
            }))
            .child(div().flex_1())
            .child(div().text_size(em(0.8)).text_color(c("dim")).child(t("messages.emoji.pick")))
        });
        let field = div()
            .flex_1()
            .min_w_0()
            .px(em(0.8))
            .py(em(0.6))
            .rounded(em(0.5))
            .border_1()
            .border_color(ui::hair())
            .bg(black().opacity(0.22))
            .text_color(c("txt"))
            .when(self.code, |d| d.font_family(mono()).text_size(em(0.95)))
            .child(Textarea::new(&self.input));
        let _ = window;
        div()
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .border_t_1()
            .border_color(ui::hair())
            .children(reply_strip)
            .children(code_bar)
            .children(suggest)
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(em(0.6))
                    .p(em(0.7))
                    .child(div().flex().flex_col().gap(em(0.3)).child(tool("emoji-btn", icons::SMILEY, t("messages.chat.emojiTitle"), self.picker.is_some()).on_click(cx.listener(|this, _, window, cx| this.toggle_picker(window, cx)))).child(
                        tool("code-btn", icons::CODE_BRACKETS, t("messages.chat.codeTitle"), self.code).on_click(cx.listener(|this, _, window, cx| {
                            let on = !this.code;
                            this.set_mode(on, window, cx);
                        })),
                    ))
                    .child(field)
                    .child(div().flex().flex_col().gap(em(0.3)).items_center().child(nudge_btn).child(send)),
            )
            .when_some(self.picker.as_ref().map(|(p, _)| p.clone()), |d, p| d.child(deferred(anchored().anchor(Anchor::BottomLeft).position_mode(AnchoredPositionMode::Local).position(point(px(12.0), px(-4.0))).snap_to_window_with_margin(px(8.0)).child(div().child(p))).with_priority(2)))
    }
}

fn quote_of(m: &Msg, _id: &str) -> Quote {
    Quote { uuid: Some(m.uuid.clone()), who: if m.mine { "me".into() } else { "them".into() }, text: api_cut(&m.body) }
}

fn api_cut(s: &str) -> String {
    let mut n = 0;
    s.chars()
        .take_while(|c| {
            n += c.len_utf16();
            n <= api::QUOTE_MAX
        })
        .collect()
}

fn tab_pic(url: Option<&str>, name: &str, presence: &str, cx: &mut App) -> Div {
    div().relative().flex_none().child(ui::controls::avatar(url, name, 2.1, cx)).child(div().absolute().left_0().right_0().bottom(em(-0.2)).h(px(2.0)).rounded_full().bg(if presence == "offline" { ca("dim", 0.7) } else { presence_color(presence) }))
}

fn msg_pic(url: Option<&str>, name: &str, presence: &str, cx: &mut App) -> Div {
    tab_pic(url, name, presence, cx).flex_none()
}

fn rule(label: String, dashed: bool) -> Div {
    let line = || div().flex_1().h(px(1.0)).bg(ui::hair());
    div()
        .flex()
        .items_center()
        .gap(em(0.8))
        .my(em(0.8))
        .text_size(em(0.82))
        .text_color(c("dim"))
        .child(if dashed { div().flex_1().h(px(1.0)).border_t_1().border_dashed().border_color(ui::hair()) } else { line() })
        .when(!label.is_empty(), |d| d.child(label).child(line()))
}

fn new_marker() -> Div {
    div()
        .flex()
        .items_center()
        .gap(em(0.8))
        .my(em(0.5))
        .text_size(em(0.82))
        .text_color(c("accent"))
        .font_weight(FontWeight::BOLD)
        .child(div().flex_1().h(px(1.0)).bg(ca("accent", 0.6)))
        .child(t("messages.newMessages"))
        .child(div().flex_1().h(px(1.0)).bg(ca("accent", 0.6)))
}

/// A rocket's line or a nudge's: a round icon, who did it, the time.
fn system_row(rocket: bool, mine: bool, at: i64, name: &str) -> Div {
    let key = format!("messages.sys.{}{}", if rocket { "atk" } else { "ndg" }, if mine { ".mine" } else { "" });
    let line = tp(&key, &[("name", name)]);
    div()
        .flex()
        .items_center()
        .gap(em(0.7))
        .my(em(0.4))
        .pl(em(0.2))
        .child(div().flex().items_center().justify_center().size(em(1.9)).rounded_full().bg(ca("accent", 0.14)).child(ui::icon(if rocket { icons::ROCKET } else { icons::NUDGE }, 1.1, c("accent-soft"))))
        .child(div().flex_1().min_w_0().child(parts::rich(&line, c("txt3"))))
        .child(div().text_size(em(0.82)).text_color(c("dim")).child(data::clock(at)))
}

fn skeleton() -> Div {
    let bar = |w: f32| div().h(em(0.8)).w(relative(w)).rounded(em(0.3)).bg(white().opacity(0.06));
    div().flex().flex_col().gap(em(1.4)).p(em(1.2)).children([(vec![0.3, 0.6, 0.35]), (vec![0.22, 0.5]), (vec![0.28, 0.7, 0.55, 0.3])].into_iter().map(move |lines| {
        div().flex().gap(em(0.8)).child(div().size(em(2.1)).rounded_full().bg(white().opacity(0.06))).child(div().flex().flex_col().flex_1().gap(em(0.5)).children(lines.into_iter().map(bar)))
    }))
}

impl Render for ChatPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.drawn = Instant::now();
        self.arm_clock(cx);
        let id = self.front(cx);
        let shake = self.shake.map(|t| t.elapsed().as_millis()).filter(|ms| *ms < SHAKE_MS);
        if shake.is_some() {
            window.request_animation_frame();
        } else {
            self.shake = None;
        }
        let dx = shake.map_or(0.0, |ms| {
            let k = 1.0 - ms as f32 / SHAKE_MS as f32;
            (ms as f32 / 28.0).sin() * 7.0 * k
        });
        let gone = id.as_ref().is_some_and(|i| self.store.read(cx).friend(i).is_none());
        let body: AnyElement = match id.clone() {
            None => ui::controls::empty(icons::FEEDBACK, t("cloud.friends.message"), t("messages.last.none")).into_any_element(),
            Some(id) => {
                let state = self.list(&id, cx);
                let who = id.clone();
                let list_el = list(state, cx.processor(move |this, ix, window, cx| this.row(&who, ix, window, cx))).size_full();
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .child(div().id("conversation").flex_1().min_h_0().child(list_el))
                    .when(gone, |d| d.child(div().flex_none().px(em(1.0)).py(em(0.5)).bg(ca("amber", 0.12)).text_color(c("amber")).child(t("messages.chat.notFriends"))))
                    .child(self.composer(&id, window, cx))
                    .into_any_element()
            }
        };
        div()
            .id("chat-page")
            .key_context("Chat")
            .track_focus(&self.focus)
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .left(px(dx))
            .font_family(crate::sans())
            .text_color(c("txt"))
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                let k = ev.keystroke.key.as_str();
                let m = &ev.keystroke.modifiers;
                match k {
                    "escape" if this.escape(window, cx) => cx.stop_propagation(),
                    "tab" if this.code && !m.shift => {
                        this.input.update(cx, |i, cx| i.insert("  ", window, cx));
                        cx.stop_propagation();
                    }
                    "tab" if !this.suggest.is_empty() => {
                        this.take_suggestion(window, cx);
                        cx.stop_propagation();
                    }
                    "down" | "up" if !this.suggest.is_empty() => {
                        let n = this.suggest.len();
                        this.suggest_at = if k == "down" { (this.suggest_at + 1) % n } else { (this.suggest_at + n - 1) % n };
                        cx.notify();
                        cx.stop_propagation();
                    }
                    "tab" if m.control => {
                        let (tabs, front) = {
                            let s = this.store.read(cx);
                            (s.tabs.clone(), s.front.clone())
                        };
                        if let Some(at) = tabs.iter().position(|t| Some(t) == front.as_ref()) {
                            let next = tabs[(at + if m.shift { tabs.len() - 1 } else { 1 }) % tabs.len()].clone();
                            this.store.update(cx, |s, cx| s.show(&next, cx));
                            this.swap_draft(window, cx);
                        }
                        cx.stop_propagation();
                    }
                    _ => {}
                }
            }))
            .child(self.bar(cx))
            .child(body)
            .children(self.menu.as_ref().map(|(m, _)| m.clone()))
    }
}
