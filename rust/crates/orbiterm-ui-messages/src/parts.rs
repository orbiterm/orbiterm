//! Small drawn parts the friends page, the chat and the notices share: a picture with its presence, chips, the person's
//! menu and its dialogs.

use crate::data::{self, Span};
use crate::store::{Messages, MessagesEvent};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::{self as ui, c, ca, em, layer};

pub fn rank_color(level: i64) -> Hsla {
    let (r, g, b) = xp::rank(level.max(1)).color;
    rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32).into()
}

/// The colour of a presence.
pub fn presence_color(p: &str) -> Hsla {
    c(data::presence_token(p))
}

/// social.js's dot: online filled, idle with a hole, do not disturb with a bar, offline a ring.
pub fn dot(presence: &str, size: f32, ground: Hsla) -> Div {
    let col = presence_color(presence);
    let base = div().relative().flex_none().size(em(size)).rounded_full();
    match presence {
        "online" => base.bg(col).shadow(vec![BoxShadow { color: ca(data::presence_token(presence), 0.6), offset: point(px(0.0), px(0.0)), blur_radius: px(4.0), spread_radius: px(0.0), inset: false }]),
        "idle" => base.bg(col).child(div().absolute().top(em(size * 0.05)).left(em(size * 0.05)).size(em(size * 0.5)).rounded_full().bg(ground)),
        "dnd" => base.bg(col).child(div().absolute().left(em(size * 0.2)).top(em(size * 0.42)).w(em(size * 0.6)).h(em(size * 0.16)).rounded_full().bg(ground)),
        _ => base.border_1().border_color(col),
    }
}

/// A person's picture with their presence on its corner and a ring in the colour of the presence.
pub fn pic(url: Option<&str>, name: &str, size: f32, presence: &str, cx: &mut App) -> Div {
    let ring = match presence {
        "offline" | "invisible" | "" => ca("dim", 0.6),
        p => presence_color(p),
    };
    div()
        .relative()
        .flex_none()
        .size(em(size + 0.3))
        .p(em(0.1))
        .rounded_full()
        .border_1()
        .border_color(ring)
        .child(ui::controls::avatar(url, name, size, cx))
        .child(div().absolute().right(em(-0.1)).bottom(em(-0.1)).child(dot(presence, 0.75, c("panel")).border_2().border_color(c("panel"))))
}

pub fn level_chip(level: i64) -> Div {
    let col = rank_color(level);
    div().flex_none().px(em(0.4)).rounded(em(0.25)).border_1().border_color(col.opacity(0.6)).text_color(col).text_size(em(0.8)).font_weight(FontWeight::BOLD).child(tp("xp.level.short", &[("level", &level.to_string())]))
}

/// The unread count on a card or a tab.
pub fn count_chip(n: i64, hot: bool) -> Div {
    div()
        .flex_none()
        .min_w(em(1.5))
        .h(em(1.5))
        .px(em(0.4))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .text_size(em(0.8))
        .font_weight(FontWeight::BOLD)
        .map(|d| if hot { d.bg(c("accent")).text_color(c("ink")) } else { d.bg(ca("accent", 0.22)).text_color(c("hi")) })
        .child(crate::store::tally(n))
}

/// The "root" plate an admin carries by their name.
pub fn admin_mark() -> Div {
    div().flex_none().px(em(0.35)).rounded(em(0.2)).bg(ca("red", 0.18)).border_1().border_color(ca("red", 0.5)).text_color(c("red")).text_size(em(0.72)).font_weight(FontWeight::BOLD).child("root #")
}

/// A catalog text with its tags as spans: the bold one in `hi`, the quoted in the quiet colour.
pub fn rich(src: &str, base: Hsla) -> Div {
    let spans: Vec<Span> = data::rich(src);
    div().flex().flex_wrap().items_baseline().text_color(base).children(spans.into_iter().map(|s| {
        let d = div().child(s.text.replace(' ', "\u{00a0}").replace("\u{00a0}", " "));
        if s.bold { d.text_color(c("hi")).font_weight(FontWeight::BOLD) } else if s.quote { d.text_color(c("txt2")) } else { d }
    }))
}

/// What a text field says when its frame is a card's field: marks its text with a background where `query` is.
pub fn marked(text: &str, query: &str) -> StyledText {
    let st = StyledText::new(text.to_owned());
    if query.is_empty() {
        return st;
    }
    let (low, q) = (text.to_lowercase(), query.to_lowercase());
    // Only where lowering kept the byte offsets (plain letters).
    if low.len() != text.len() {
        return st;
    }
    match low.find(&q) {
        Some(at) => st.with_highlights([(at..at + q.len(), HighlightStyle { background_color: Some(ca("accent", 0.35)), color: Some(c("hi")), ..Default::default() })]),
        None => st,
    }
}

// ----- the person's menu and what it asks -----

/// The menu of a friend, opened where the pointer is. `holder` keeps it until it is dismissed.
pub fn open_friend_menu(store: &Entity<Messages>, id: &str, in_tab: bool, at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
    let (name, nick, handle, gone) = {
        let s = store.read(cx);
        match s.friend(id) {
            Some(f) => (f.short(), f.nick.is_some(), f.handle(), false),
            None => (s.name_of(id), false, String::new(), true),
        }
    };
    let mut items: Vec<Item> = Vec::new();
    let me = store.read(cx).me.id == id;
    if !gone {
        if !in_tab {
            let st = store.clone();
            let who = id.to_owned();
            items.push(Item::new(t("messages.menu.send"), move |window, cx| {
                st.update(cx, |m, cx| {
                    m.open(&who, cx);
                    cx.emit(MessagesEvent::Open(who.clone()));
                });
                let _ = window;
            }));
        }
        let (st, who) = (store.clone(), id.to_owned());
        items.push(Item::new(t(if me { "messages.menu.viewYours" } else { "messages.menu.view" }), move |_, cx| {
            st.update(cx, |_, cx| cx.emit(MessagesEvent::Profile(who.clone())));
        }));
        if !me {
            let (st, who) = (store.clone(), id.to_owned());
            items.push(Item::new(t(if nick { "messages.menu.nick.change" } else { "messages.menu.nick.add" }), move |window, cx| nick_dialog(&st, &who, window, cx)));
            if nick {
                let (st, who) = (store.clone(), id.to_owned());
                items.push(Item::new(t("messages.menu.nick.remove"), move |_, cx| st.update(cx, |m, cx| m.nickname(&who, "", cx))));
            }
            let h = handle.clone();
            items.push(Item::new(t("messages.menu.copyTag"), move |_, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(h.clone()));
                layer::toast(tp("messages.copiedTag", &[("name", &h)]), cx);
            }));
        }
    }
    if in_tab {
        let (st, who) = (store.clone(), id.to_owned());
        items.push(Item::new(t("messages.menu.closeChat"), move |_, cx| st.update(cx, |m, cx| m.close(&who, cx))));
    }
    if !gone && !me {
        items.push(Item::Separator);
        let (st, who) = (store.clone(), id.to_owned());
        let blocked = store.read(cx).blocked.iter().any(|b| b == id);
        items.push(Item::new(tp(if blocked { "comments.unblock" } else { "comments.block" }, &[("name", &name)]), move |_, cx| st.update(cx, |m, cx| m.block(&who, !blocked, cx))));
        let (st, who) = (store.clone(), id.to_owned());
        items.push(Item::danger(t("messages.menu.remove"), move |window, cx| remove_dialog(&st, &who, window, cx)));
    }
    Menu::open(items, at, window, cx)
}

pub fn remove_dialog(store: &Entity<Messages>, id: &str, window: &mut Window, cx: &mut App) {
    let name = store.read(cx).name_of(id);
    let (st, who) = (store.clone(), id.to_owned());
    ui::ask::confirm(tp("messages.remove.title", &[("name", &name)]), t("messages.remove.text"), t("messages.removeBtn"), window, cx, move |_, cx| st.update(cx, |m, cx| m.remove(&who, cx)));
}

// ----- the nickname -----

struct NickDialog {
    store: Entity<Messages>,
    id: String,
    input: Entity<InputState>,
    focus: FocusHandle,
    had: bool,
    _sub: Subscription,
}

impl Focusable for NickDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx).clone()
    }
}

impl NickDialog {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nick = self.input.read(cx).value().trim().to_owned();
        let (id, st) = (self.id.clone(), self.store.clone());
        st.update(cx, |m, cx| m.nickname(&id, &nick, cx));
        layer::close_sheet(window, cx);
    }
}

pub fn nick_dialog(store: &Entity<Messages>, id: &str, window: &mut Window, cx: &mut App) {
    let (name, nick) = {
        let s = store.read(cx);
        match s.friend(id) {
            Some(f) => (f.name.clone(), f.nick.clone()),
            None => return,
        }
    };
    let had = nick.is_some();
    let st = store.clone();
    let id = id.to_owned();
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("messages.nick.placeholder")).default_value(nick.unwrap_or_default()));
        let sub = cx.subscribe_in(&input, window, |this: &mut NickDialog, _, ev: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = ev {
                this.save(window, cx);
            }
        });
        NickDialog { store: st, id, input, focus: cx.focus_handle(), had, _sub: sub }
    });
    let _ = name;
    layer::sheet(view.clone(), window, cx);
    view.update(cx, |v, cx| {
        let f = v.input.read(cx).focus_handle(cx).clone();
        window.focus(&f, cx);
        v.input.update(cx, |i, cx| i.select_all(window, cx));
    });
}

impl Render for NickDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.store.read(cx).friend(&self.id).map(|f| f.name.clone()).unwrap_or_default();
        let title = tp(if self.had { "messages.nick.change" } else { "messages.nick.add" }, &[("name", &name)]);
        layer::frame(title, 34.0)
            .track_focus(&self.focus)
            .child(div().text_color(c("txt2")).child(t("messages.nick.text")))
            .child(div().mt(em(0.8)).child(ui::field(Input::new(&self.input))))
            .child(
                div()
                    .mt(em(1.0))
                    .flex()
                    .justify_end()
                    .gap(em(0.6))
                    .child(ui::controls::button("nick-cancel", t("messages.cancel"), ui::controls::Look::Plain).on_click(|_, window, cx| layer::close_sheet(window, cx)))
                    .child(ui::controls::button("nick-save", t("messages.save"), ui::controls::Look::Main).on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))),
            )
    }
}
