//! Small drawn parts the friends page, the chat and the notices share: a picture with its presence, chips, the person's
//! menu and its dialogs.

use crate::data::{self, Tone, Who};
use crate::store::{Messages, MessagesEvent, Place};
use crate::{hooks, sans, u};
use gpui::prelude::*;
use gpui::*;
use gpui_base::input::{Input, InputEvent, InputState};
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::controls::{Look, button};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::{self as ui, c, ca, layer, mono, pictures};
use std::ops::Range;
use std::time::Duration;
use unicode_segmentation::UnicodeSegmentation;

/// The nudge's drawing (messages.js GLYPH), a tick, and the "#" of an admin's plate.
/// The chat box's and a line's tools, drawn as messages.js draws them.
macro_rules! tool_icon {
    ($name:ident, $width:literal, $body:literal) => {
        pub const $name: &str = concat!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width=""#, $width, r#"" stroke-linecap="round" stroke-linejoin="round">"#, $body, "</svg>");
    };
}
tool_icon!(EMOJI, "1.3", r#"<circle cx="8" cy="8" r="6.2"/><path d="M5.4 9.5c.7 1 1.6 1.5 2.6 1.5s1.9-.5 2.6-1.5"/><circle cx="5.9" cy="6.5" r=".9" fill="black" stroke="none"/><circle cx="10.1" cy="6.5" r=".9" fill="black" stroke="none"/>"#);
tool_icon!(CODE, "1.3", r#"<path d="M5.2 4.3 1.6 8l3.6 3.7M10.8 4.3 14.4 8l-3.6 3.7M9.2 2.8 6.8 13.2"/>"#);
tool_icon!(SEND, "1.8", r#"<path d="M2.6 8h9.6M8.4 4.1 12.3 8l-3.9 3.9"/>"#);
tool_icon!(REPLY, "1.4", r#"<path d="M6.2 4 2.6 7.5 6.2 11M2.8 7.5h6.4c2.4 0 4.2 1.7 4.2 4.3"/>"#);
tool_icon!(COPY, "1.4", r#"<rect x="5.3" y="5.3" width="8" height="8.6" rx="1.4"/><path d="M10.6 3.4V3a1.2 1.2 0 0 0-1.2-1.2H3.9A1.2 1.2 0 0 0 2.7 3v6.5a1.2 1.2 0 0 0 1.2 1.2h.4"/>"#);

pub const NUDGE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M5 3.6h6a1.6 1.6 0 0 1 1.6 1.6v4.2A1.6 1.6 0 0 1 11 11H8.2L6 12.8V11H5a1.6 1.6 0 0 1-1.6-1.6V5.2A1.6 1.6 0 0 1 5 3.6z"/><path d="M1.6 5.8c-.6 1-.6 2.6 0 3.6M14.4 5.8c.6 1 .6 2.6 0 3.6"/></svg>"#;
pub const CHECK: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M3.5 8.4l2.9 2.9 6.1-6.6"/></svg>"#;
const HASH: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 10" fill="none" stroke="black" stroke-width="1.3" stroke-linecap="round"><path d="M2.75 .7v8.6M5.25 .7v8.6M.7 3.55h6.6M.7 6.45h6.6"/></svg>"#;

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
    let base = div().relative().flex_none().size(u(size)).rounded_full();
    match presence {
        "online" => base.bg(col).shadow(vec![BoxShadow { color: ca(data::presence_token(presence), 0.75), offset: point(px(0.0), px(0.0)), blur_radius: px(8.0), spread_radius: px(0.0), inset: false }]),
        "idle" => base.bg(col).child(div().absolute().top(u(size * -0.1)).left(u(size * -0.1)).size(u(size * 0.65)).rounded_full().bg(ground)),
        "dnd" => base.bg(col).child(div().absolute().left(u(size * 0.2)).top(u(size * 0.4)).w(u(size * 0.6)).h(u(size * 0.2)).rounded_full().bg(ground)),
        _ => base.border_1().border_color(col),
    }
}

/// A person's picture with slightly round corners, or their first letter in their rank's colour (`.fc-pic`).
pub fn face(url: Option<&str>, name: &str, level: i64, side: f32, corner: f32, cx: &mut App) -> Div {
    let tint = if level > 0 { rank_color(level) } else { c("accent") };
    let picture = url.and_then(|a| pictures::picture(a, (side * 2.6) as u32, cx));
    let letter = name.graphemes(true).next().map(str::to_uppercase).unwrap_or_default();
    div()
        .relative()
        .flex_none()
        .size(u(side))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(corner))
        .overflow_hidden()
        .bg(tint.opacity(0.2))
        .text_color(tint)
        .font_family(mono())
        .font_weight(FontWeight::BOLD)
        .text_size(u(side * 0.46))
        .line_height(relative(1.0))
        .child(letter)
        .when_some(picture, |d, p| d.child(img(p).absolute().inset_0().size_full().rounded(u(corner)).object_fit(ObjectFit::Cover)))
}

/// The same with the narrow bar of their state at its right (`.fc-bar`).
pub fn pic(who: &Who, side: f32, cx: &mut App) -> Div {
    let (col, idle) = (presence_color(&who.presence), who.presence == "idle");
    let bar = div().absolute().top(u(side * 0.02)).right(u(-2.0)).w(u(2.0)).h(u(side * 0.96));
    let bar = if idle {
        // Broken, so it isn't only its colour that says it.
        bar.flex().flex_col().justify_between().children((0..(side / 5.0) as usize).map(|_| div().w_full().h(u(3.0)).bg(col)))
    } else {
        bar.bg(if col == c("dim") { col.opacity(0.7) } else { col })
    };
    div().relative().flex_none().size(u(side)).child(face(who.avatar.as_deref(), &who.short, who.xp.as_ref().map_or(0, |x| x.level), side, 2.0, cx)).child(bar)
}

/// "LV 34" in the rank's colour.
pub fn level_chip(level: i64) -> Div {
    let col = rank_color(level);
    div()
        .flex_none()
        .px(u(5.0))
        .rounded(u(3.0))
        .border_1()
        .border_color(col.opacity(0.55))
        .bg(col.opacity(0.1))
        .text_color(col)
        .font_family(mono())
        .text_size(u(10.0))
        .line_height(u(14.0))
        .font_weight(FontWeight::BOLD)
        .child(tp("xp.level.short", &[("level", &level.to_string())]))
}

/// The unread count on a card.
pub fn count_chip(n: i64) -> Div {
    div()
        .flex_none()
        .min_w(u(16.0))
        .h(u(16.0))
        .px(u(4.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(u(8.0))
        .bg(c("warn"))
        .text_color(white())
        .shadow(vec![BoxShadow { color: ca("warn", 0.6), offset: point(px(0.0), px(0.0)), blur_radius: px(10.0), spread_radius: px(0.0), inset: false }])
        .font_family(sans())
        .text_size(u(10.5))
        .line_height(relative(1.0))
        .font_weight(FontWeight::BOLD)
        .child(n.to_string())
}

/// The plate an admin carries by their name: "root" on black with an orange "#" cell, both slanted. Fixed colours.
pub fn admin_mark() -> Stateful<Div> {
    const HEIGHT: f32 = 14.0;
    const CELL: f32 = 9.5;
    let slanted = |color: Hsla, grow: f32| {
        canvas(|_, _, _| {}, move |b, _, window, _| {
            let b = Bounds::new(b.origin + point(px(grow), px(grow)), size(b.size.width - px(2.0 * grow), b.size.height - px(2.0 * grow)));
            // CSS's skewX(-12deg) about the middle.
            let dx = b.size.height * 0.2126 / 2.0;
            let mut path = PathBuilder::fill();
            path.move_to(b.origin + point(dx, px(0.0)));
            path.line_to(b.top_right() + point(dx, px(0.0)));
            path.line_to(b.bottom_right() - point(dx, px(0.0)));
            path.line_to(b.bottom_left() - point(dx, px(0.0)));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        })
        .absolute()
        .inset_0()
        .size_full()
    };
    let label = t("social.adminAria");
    div()
        .id("admin")
        .relative()
        .flex()
        .flex_none()
        .h(u(HEIGHT))
        .ml(u(5.0))
        .mr(u(3.0))
        .items_center()
        .font_family(mono())
        .text_size(u(9.0))
        .line_height(relative(1.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0xfff1de))
        .aria_label(label.clone())
        .tooltip(ui::tip(label))
        .child(slanted(rgba(0xfff1de42).into(), 0.0))
        .child(slanted(rgb(0x0f0907).into(), 1.0))
        .child(div().pl(u(5.0)).pr(u(4.0)).child("root"))
        .child(div().relative().h_full().w(u(CELL)).flex().items_center().justify_center().child(slanted(rgb(0xff8a1a).into(), 0.0)).child(div().relative().child(svg().data(HASH.as_bytes()).w(u(6.4)).h(u(8.0)).text_color(rgb(0x1a0d00)))))
}

/// A catalog text with its tags and values as one text: the bold in `hi`, the quoted in the quiet colour.
pub fn rich(src: &str, values: &[(&str, &str)]) -> StyledText {
    rich_as(src, values, c("hi"), FontWeight::BOLD)
}

/// `rich` with the bold words in another colour and weight.
pub fn rich_as(src: &str, values: &[(&str, &str)], bold: Hsla, weight: FontWeight) -> StyledText {
    let mut text = String::new();
    let mut marks = Vec::new();
    for (s, tone) in data::rich(src, values) {
        let from = text.len();
        text.push_str(&s);
        let style = match tone {
            Tone::Plain => continue,
            Tone::Bold => HighlightStyle { color: Some(bold), font_weight: Some(weight), ..Default::default() },
            Tone::Quote => HighlightStyle { color: Some(c("txt2")), ..Default::default() },
        };
        marks.push((from..text.len(), style));
    }
    StyledText::new(text).with_highlights(marks)
}

/// Letters as they are compared in a search: no case, no accents, ı as i.
pub fn fold(ch: char) -> impl Iterator<Item = char> {
    use unicode_normalization::UnicodeNormalization;
    let ch = match ch {
        'İ' | 'I' | 'ı' => 'i',
        c => c,
    };
    ch.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).flat_map(char::to_lowercase)
}

/// A name and its tag with what was searched for marked in them, also where it runs from one into the other. `gap` is what
/// stands between the two in the text that is searched.
pub fn marked(name: &str, gap: &str, tag: &str, query: &str) -> [StyledText; 2] {
    let text = format!("{name}{gap}{tag}");
    // Each folded letter with the place of the one it came from.
    let folded: Vec<(char, Range<usize>)> = text.char_indices().flat_map(|(at, ch)| fold(ch).map(move |f| (f, at..at + ch.len_utf8()))).collect();
    let q: Vec<char> = query.chars().flat_map(fold).collect();
    let hit = (!q.is_empty()).then(|| folded.windows(q.len()).find(|w| w.iter().zip(&q).all(|(a, b)| a.0 == *b))).flatten().map(|w| w[0].1.start..w[w.len() - 1].1.end);
    [(0, name), (name.len() + gap.len(), tag)].map(|(from, part)| {
        let shown = StyledText::new(part.to_owned());
        let at = hit.as_ref().map(|h| h.start.clamp(from, from + part.len()) - from..h.end.clamp(from, from + part.len()) - from);
        match at.filter(|at| at.start < at.end) {
            Some(at) => shown.with_highlights([(at, HighlightStyle { background_color: Some(ca("accent", 0.28)), color: Some(c("accent-pale")), ..Default::default() })]),
            None => shown,
        }
    })
}

/// The buttons of the friends page and the request banner: filled for what to do, framed for the other, bare for "later".
pub fn act(id: impl Into<ElementId>, icon: Option<&'static str>, label: String, look: Look, height: f32) -> Stateful<Div> {
    let ink = if look == Look::Main { "ink" } else { "txt" };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(u(7.0))
        .h(u(height))
        .px(u(14.0))
        .rounded(u(7.0))
        .border_1()
        .cursor(ui::shape::pointer())
        .font_family(sans())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(u(13.0))
        .line_height(relative(1.0))
        .whitespace_nowrap()
        .map(|d| match look {
            Look::Main => d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).shadow(vec![BoxShadow { color: ca("accent", 0.28), offset: point(px(0.0), px(4.0)), blur_radius: px(14.0), spread_radius: px(0.0), inset: false }]).hover(|s| s.border_color(c("accent-soft")).bg(c("accent-soft"))),
            Look::Quiet => d.border_color(transparent_black()).text_color(c("txt3")).hover(|s| s.text_color(c("hi"))),
            _ => d.border_color(ca("accent", 0.34)).bg(black().opacity(0.22)).text_color(c("txt")).hover(|s| s.border_color(ca("accent", 0.7)).bg(ca("accent", 0.1)).text_color(c("hi"))),
        })
        .aria_label(label.clone())
        .children(icon.map(|i| ui::icon(i, 15.0 / ui::TEXT, c(ink))))
        .child(label)
}

/// A person's picture on the friends page: a ring in the colour of their state, dashed round a request that waits.
pub fn portrait(url: Option<&str>, name: &str, level: i64, side: f32, ring: Ring, cx: &mut App) -> Div {
    let color = match ring {
        Ring::On => ca("green", 0.85),
        Ring::Off => rgba(0xb39a8247).into(),
        Ring::Waiting => ca("amber", 0.75),
    };
    div()
        .relative()
        .flex_none()
        .size(u(side))
        .child(face(url, name, level, side, side * 0.16, cx).font_family(sans()))
        .child(div().absolute().inset(px(-1.5)).rounded(u(side * 0.16 + 1.5)).border(px(1.5)).border_color(color))
        .when(ring == Ring::Waiting, |d| d.child(div().absolute().inset(u(-4.0)).rounded(u(side * 0.16 + 4.0)).border(px(1.5)).border_dashed().border_color(ca("amber", 0.65))))
}

#[derive(Clone, Copy, PartialEq)]
pub enum Ring {
    On,
    Off,
    Waiting,
}

/// "LV 34" and the rank's name, as the friends page writes them.
pub fn level_and_rank(level: i64, size: f32) -> Vec<AnyElement> {
    if level <= 0 {
        return Vec::new();
    }
    let (col, rank) = (rank_color(level), xp::rank(level).name());
    let chip = div()
        .id("level")
        .flex()
        .flex_none()
        .items_center()
        .h(u(18.0))
        .px(u(5.0))
        .rounded(u(4.0))
        .border_1()
        .border_color(col.opacity(0.5))
        .text_color(col)
        .font_family(mono())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(u(11.0))
        .line_height(relative(1.0))
        .tooltip(ui::tip(tp("xp.level.title", &[("level", &level.to_string()), ("rank", &rank)])))
        .child(xp::level_short(level));
    vec![chip.into_any_element(), ui::one_line(rank).text_color(c("txt3")).text_size(u(size)).into_any_element()]
}

/// How far a nudge pushes what it shakes, in points, this long after it began: one jolt in two directions, dying out. None
/// once it is over (WindowShake, and messages.css `ndg-jolt`).
pub fn jolt(after: Duration) -> Option<(f32, f32)> {
    #[rustfmt::skip]
    const STOPS: [(f32, f32, f32); 22] = [
        (0.0, 0.0, 0.0), (45.0, 7.7, -4.8), (92.0, -7.3, -3.7), (140.0, 7.0, 4.4), (191.0, -6.6, 2.5), (243.0, 6.2, -3.1), (298.0, -5.9, -2.2), (355.0, 5.5, 1.4),
        (414.0, -5.1, 1.3), (475.0, 4.7, -2.9), (538.0, -4.3, -2.1), (605.0, 3.8, 2.4), (673.0, -3.4, 1.3), (745.0, 3.0, -1.5), (819.0, -2.5, -1.0), (896.0, 2.1, 0.5),
        (977.0, -1.7, 0.4), (1060.0, 1.3, -0.8), (1147.0, -0.9, -0.4), (1237.0, 0.5, 0.3), (1330.0, -0.2, 0.1), (1400.0, 0.0, 0.0),
    ];
    let ms = after.as_secs_f32() * 1000.0;
    let i = STOPS.iter().position(|s| s.0 > ms)?;
    let (a, b) = (STOPS[i - 1], STOPS[i]);
    let k = (1.0 - (std::f32::consts::PI * (ms - a.0) / (b.0 - a.0)).cos()) / 2.0;
    Some((a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k))
}

// ----- the person's menu and what it asks -----

type Act = Box<dyn Fn(&mut Window, &mut App)>;

/// The menu of a person: on their card on the friends page, or in the chat (their tab, their name).
pub fn person_menu(store: &Entity<Messages>, id: &str, place: Place, at: Point<Pixels>, window: &mut Window, cx: &mut App) -> Entity<Menu> {
    let who = store.read(cx).who(id, cx);
    let tab = store.read(cx).tabs.iter().any(|t| t == id);
    let chat = place == Place::Chat;
    let with = |f: fn(&Entity<Messages>, &str, &mut Window, &mut App)| -> Act {
        let (st, id) = (store.clone(), id.to_owned());
        Box::new(move |window, cx| f(&st, &id, window, cx))
    };
    // The same items in each place's own words.
    let word = |chat_key: &str, page_key: &str| t(&if chat { format!("messages.menu.{chat_key}") } else { format!("cloud.ctx.{page_key}") });
    let mut items: Vec<Item> = Vec::new();
    if who.me {
        items.push(Item::new(word("viewYours", "profile"), with(profile)));
    } else if !who.gone {
        items.push(Item::new(word("send", "message"), with(|st, id, _, cx| st.update(cx, |m, cx| _ = m.open(Some(id), cx)))));
        items.push(Item::new(word("view", "profile"), with(profile)));
        if !chat {
            items.extend(hooks(cx).attack_item.and_then(|f| f(id, cx)));
        }
        let ask: fn(&Entity<Messages>, &str, &mut Window, &mut App) = if chat { |st, id, w, cx| nick_dialog(st, id, Place::Chat, w, cx) } else { |st, id, w, cx| nick_dialog(st, id, Place::Friends, w, cx) };
        items.push(Item::new(if who.nick { word("nick.change", "nickChange") } else { word("nick.add", "nickAdd") }, with(ask)));
        if who.nick {
            let (st, id) = (store.clone(), id.to_owned());
            items.push(Item::new(word("nick.remove", "nickRemove"), move |_, cx| st.update(cx, |m, cx| m.nickname(&id, "", place, cx))));
        }
        let h = who.handle.clone();
        items.push(Item::new(word("copyTag", "copy"), move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(h.clone()));
            layer::toast(if chat { tp("messages.copiedTag", &[("name", &h)]) } else { tp("cloud.nick.copied", &[("handle", &h)]) }, cx);
        }));
    }
    if chat && tab {
        items.push(Item::new(t("messages.menu.closeChat"), with(|st, id, _, cx| st.update(cx, |m, cx| m.close(id, cx)))));
    }
    if !who.gone && !who.me {
        items.push(Item::Separator);
        let (st, id) = (store.clone(), id.to_owned());
        items.push(Item::danger(word("remove", "remove"), move |window, cx| remove_dialog(&st, &id, place, window, cx)));
    }
    Menu::open(items, at, window, cx)
}

fn profile(store: &Entity<Messages>, id: &str, _: &mut Window, cx: &mut App) {
    let id = id.to_owned();
    store.update(cx, |_, cx| cx.emit(MessagesEvent::Profile(id)));
}

pub fn remove_dialog(store: &Entity<Messages>, id: &str, place: Place, window: &mut Window, cx: &mut App) {
    let Some(name) = store.read(cx).friend(id).map(|f| f.handle()) else { return };
    let (st, id) = (store.clone(), id.to_owned());
    let (title, text) = if place == Place::Chat { (tp("messages.remove.title", &[("name", &name)]), t("messages.remove.text")) } else { (tp("cloud.remove.title", &[("handle", &name)]), t("cloud.remove.body")) };
    ui::ask::confirm(title, text, t("messages.removeBtn"), window, cx, move |_, cx| st.update(cx, |m, cx| m.remove(&id, place, cx)));
}

struct NickDialog {
    store: Entity<Messages>,
    id: String,
    place: Place,
    title: String,
    input: Entity<InputState>,
    _sub: Subscription,
}

impl Focusable for NickDialog {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx).clone()
    }
}

/// The API keeps this many letters of a nickname.
const NICK_MAX: usize = orbiterm_cloud::social::NICKNAME_MAX;

impl NickDialog {
    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let nick = self.input.read(cx).value().trim().to_owned();
        let (id, place) = (self.id.clone(), self.place);
        self.store.update(cx, |m, cx| m.nickname(&id, &nick, place, cx));
        layer::close_sheet(window, cx);
    }
}

pub fn nick_dialog(store: &Entity<Messages>, id: &str, place: Place, window: &mut Window, cx: &mut App) {
    let Some((name, nick)) = store.read(cx).friend(id).map(|f| (f.handle(), f.nick.clone())) else { return };
    let title = match (place == Place::Chat, nick.is_some()) {
        (true, had) => tp(if had { "messages.nick.change" } else { "messages.nick.add" }, &[("name", &name)]),
        (false, had) => tp(if had { "cloud.nick.changeFor" } else { "cloud.nick.addFor" }, &[("who", &name)]),
    };
    let (store, id) = (store.clone(), id.to_owned());
    let view = cx.new(|cx| {
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(t("cloud.nick.placeholder")).default_value(nick.unwrap_or_default()));
        let sub = cx.subscribe_in(&input, window, |this: &mut NickDialog, input, ev: &InputEvent, window, cx| match ev {
            InputEvent::PressEnter { .. } => this.save(window, cx),
            InputEvent::Change => {
                let v = input.read(cx).value();
                if v.chars().count() > NICK_MAX {
                    let cut: String = v.chars().take(NICK_MAX).collect();
                    input.update(cx, |i, cx| {
                        i.set_value(cut.clone(), window, cx);
                        i.set_selected_range(cut.len()..cut.len(), cx);
                    });
                }
                cx.notify();
            }
            _ => {}
        });
        NickDialog { store, id, place, title, input, _sub: sub }
    });
    layer::sheet(view.clone(), window, cx);
    view.update(cx, |v, cx| v.input.update(cx, |i, cx| i.select_all(window, cx)));
}

impl Render for NickDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let n = self.input.read(cx).value().chars().count();
        let chat = self.place == Place::Chat;
        layer::frame(self.title.clone(), 34.0)
            .child(div().text_color(c("txt2")).child(t(if chat { "messages.nick.text" } else { "cloud.nick.body" })))
            .child(div().mt(u(10.0)).relative().child(ui::field(Input::new(&self.input)).pr(u(48.0))).child(div().absolute().right(u(9.0)).top(u(8.0)).text_size(u(11.0)).text_color(c("dim")).child(format!("{n}/{NICK_MAX}"))))
            .child(
                div()
                    .mt(u(12.0))
                    .flex()
                    .justify_end()
                    .gap(u(8.0))
                    .child(button("nick-cancel", t("messages.cancel"), Look::Plain).on_click(|_, window, cx| layer::close_sheet(window, cx)))
                    .child(button("nick-save", t("messages.save"), Look::Main).on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))),
            )
    }
}
