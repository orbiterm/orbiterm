//! Small drawn parts the friends page, the chat and the notices share: a picture with its presence, chips, the person's
//! menu and its dialogs.

use crate::data::Who;
use crate::store::{Messages, MessagesEvent, Place};
use crate::{hooks, sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{t, tp};
use orbiterm_cloud::xp;
use orbiterm_ui::controls::Look;
use orbiterm_ui::hand::{self, Looks, Pieces, either};
use orbiterm_ui::menu::{Item, Menu};
use orbiterm_ui::person::{face, presence_color, rank_color};
use orbiterm_ui::{self as ui, c, ca, layer};
use std::ops::Range;
use std::time::Duration;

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
// WebKit's own arrows of a list to choose from.
tool_icon!(UP_DOWN, "2", r#"<path d="M3.6 6 8 1.9 12.4 6M3.6 10 8 14.1 12.4 10"/>"#);

// The friends page's (cloud.js FR_IC): thinner than the kit's.
tool_icon!(PERSON, "1.3", r#"<circle cx="8" cy="8" r="6.25"/><circle cx="8" cy="6.3" r="2.1"/><path d="M3.7 12.7c.9-2 2.4-2.9 4.3-2.9s3.4.9 4.3 2.9"/>"#);
tool_icon!(BUBBLE, "1.3", r#"<path d="M3.5 2.75h9a1.75 1.75 0 0 1 1.75 1.75v5a1.75 1.75 0 0 1-1.75 1.75H7.2L4.4 13.75v-2.5h-.9A1.75 1.75 0 0 1 1.75 9.5v-5A1.75 1.75 0 0 1 3.5 2.75z"/>"#);
tool_icon!(NUDGE, "1.3", r#"<path d="M5 3.6h6a1.6 1.6 0 0 1 1.6 1.6v4.2A1.6 1.6 0 0 1 11 11H8.2L6 12.8V11H5a1.6 1.6 0 0 1-1.6-1.6V5.2A1.6 1.6 0 0 1 5 3.6z"/><path d="M1.6 5.8c-.6 1-.6 2.6 0 3.6M14.4 5.8c.6 1 .6 2.6 0 3.6"/>"#);
tool_icon!(CHECK, "1.3", r#"<path d="M3.5 8.4l2.9 2.9 6.1-6.6"/>"#);
tool_icon!(CLOCK, "1.3", r#"<circle cx="8" cy="8" r="6"/><path d="M8 4.8V8l2.2 1.5"/>"#);
tool_icon!(ONWARD, "1.3", r#"<path d="M6 3.5l4.5 4.5L6 12.5"/>"#);
tool_icon!(ADD_PERSON, "1.3", r#"<circle cx="6.2" cy="5.4" r="2.5"/><path d="M1.6 13.6c.7-2.6 2.4-3.9 4.6-3.9 1.2 0 2.2.4 3 1.1"/><path d="M12.3 8.6v5M9.8 11.1h5"/>"#);
tool_icon!(TWO, "1.3", r#"<circle cx="5.8" cy="5.6" r="2.3"/><path d="M1.8 13.2c.6-2.4 2.1-3.6 4-3.6s3.4 1.2 4 3.6"/><circle cx="11.2" cy="6.2" r="1.8"/><path d="M11.4 9.7c1.6.1 2.6 1.1 3 3"/>"#);
tool_icon!(LOOK_FOR, "1.3", r#"<circle cx="7" cy="7" r="4.6"/><path d="M10.4 10.4l3.6 3.6"/>"#);
tool_icon!(CLEAR, "1.3", r#"<path d="M5.6 5.6l4.8 4.8M10.4 5.6l-4.8 4.8"/>"#);
tool_icon!(COPY_NAME, "1.3", r#"<rect x="5.25" y="5.25" width="8" height="8" rx="1.6"/><path d="M10.75 5.25V3.9a1.4 1.4 0 0 0-1.4-1.4H3.9a1.4 1.4 0 0 0-1.4 1.4v5.45a1.4 1.4 0 0 0 1.4 1.4h1.35"/>"#);

/// One of these drawings in the colour of the text around it, as `currentColor` is: light under the pointer when its button is.
pub fn drawing(svg: &'static str, side: f32) -> Div {
    if ui::glyphs::own(svg).is_some() {
        // The theme's own signs come in two sizes.
        return div().size(u(if side < 12.0 { 8.0 } else { 16.0 })).flex_none().child(ui::picture(svg).size_full());
    }
    let name = SharedString::from(format!("drawing-{:p}", svg.as_ptr()));
    let drawn = canvas(|_, _, _| {}, move |b, _, window, cx| {
        let color = window.text_style().color;
        if let Err(e) = window.paint_svg(b, name, Some(svg.as_bytes()), TransformationMatrix::unit(), color, cx) {
            tracing::warn!("a drawing: {e}");
        }
    });
    div().size(u(side)).flex_none().child(drawn.size_full())
}

/// How wide the longest word of a text is: a browser lets a text get no narrower.
pub fn longest_word(text: &str, font: Font, size: impl Into<AbsoluteLength>, window: &Window) -> Pixels {
    let size = size.into().to_pixels(window.rem_size());
    let wide = |w: &str| {
        let run = TextRun { len: w.len(), font: font.clone(), color: black(), background_color: None, underline: None, strikethrough: None };
        window.text_system().shape_line(w.to_owned().into(), size, &[run], None).width
    };
    text.split_whitespace().map(wide).fold(px(0.0), Pixels::max).ceil()
}

/// css `0 <down> <blur> <spread> <colour>`, growing with the text size as the page's do.
pub fn shade(color: Hsla, down: f32, blur: f32, spread: f32) -> BoxShadow {
    let z = ui::scope::zoom();
    BoxShadow { color, offset: point(px(0.0), px(down * z)), blur_radius: px(blur * z), spread_radius: px(spread * z), inset: false }
}

/// The small × that closes something (`.mb-x`).
pub fn cross(id: &'static str, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(20.0))
        .rounded(u(4.0))
        .text_size(u(14.0))
        .line_height(relative(1.0))
        .text_color(c("dim"))
        .cursor(ui::shape::pointer())
        .hover(|s| if hand::own() { s.text_color(hand::on()) } else { s.text_color(c("hi")).bg(ca("accent", 0.2)) })
        .aria_label(label.clone())
        .tooltip(ui::tip(label))
        .child("\u{d7}")
}

/// Somebody's picture in the chat (`.fc-pic`) with the narrow bar of their state: at its right, or under it on their card.
pub fn pic(who: &Who, side: f32, cx: &mut App) -> Div {
    let col = presence_color(&who.presence).opacity(if matches!(who.presence.as_str(), "offline" | "invisible") { 0.7 } else { 1.0 });
    let (letter, top, tall) = match side {
        s if s > 60.0 => (40.0, 0.0, 0.0),
        s if s > 25.0 => (13.0, 0.0, s),
        s if hand::own() => (11.0, 0.0, s),
        _ => (11.0, 0.5, 22.0),
    };
    let bar = div().absolute();
    let bar = if tall == 0.0 {
        bar.left_0().right_0().bottom(u(-4.0)).h(u(2.0)).bg(col)
    } else {
        // Away: striped, so it isn't only its colour that says it.
        let step = if who.presence == "idle" { 5.0 } else { tall };
        let piece = |i: usize| {
            let from = i as f32 * step;
            div().absolute().top(u(from)).w_full().h(u(if step < tall { 3f32.min(tall - from) } else { tall })).bg(col)
        };
        bar.top(u(top)).right(u(-2.0)).w(u(2.0)).h(u(tall)).children((0..(tall / step).ceil() as usize).map(piece))
    };
    let face = face(who.avatar.as_deref(), &who.short, who.xp.as_ref().map_or(1, |x| x.level), side, 2.0, cx).font_family(sans()).text_size(u(letter));
    div().relative().flex_none().size(u(side)).child(face).child(bar)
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
            Some(at) => shown.with_highlights([(at, HighlightStyle { background_color: Some(hand::pick(0.28)), color: Some(either(c("accent-pale"), hand::on())), ..Default::default() })]),
            None => shown,
        }
    })
}

/// The buttons of the friends page and the request banner: filled for what to do, framed for the other, bare for "later".
pub fn act(id: impl Into<ElementId>, icon: Option<&'static str>, label: String, look: Look, height: f32) -> Stateful<Div> {
    plain_act(id, icon, label, height).cursor(ui::shape::pointer()).map(|d| match look {
        Look::Main if hand::own() => d.text_color(c("accent")).font_weight(FontWeight::BOLD).as_main_key().hover(|s| s.as_main_key_over()),
        Look::Quiet if hand::own() => d.border_0().text_color(c("txt3")).font_weight(FontWeight::NORMAL).hover(|s| s.text_color(hand::on())),
        _ if hand::own() => d.text_color(c("txt2")).font_weight(FontWeight::NORMAL).as_key().hover(|s| s.as_key_over()),
        Look::Main => d
            .border_color(c("accent"))
            .bg(c("accent"))
            .text_color(c("ink"))
            .shadow(vec![shade(ca("accent", 0.28), 4.0, 14.0, 0.0), BoxShadow { inset: true, ..shade(white().opacity(0.18), 2.0, 0.0, 0.0) }])
            .hover(|s| s.border_color(c("accent-soft")).bg(c("accent-soft"))),
        Look::Quiet => d.border_color(transparent_black()).text_color(c("txt3")).hover(|s| s.text_color(c("hi"))),
        _ => d.border_color(orbiterm_ui::hand::rim(0.34)).bg(orbiterm_ui::hand::well(0.22)).text_color(c("txt")).hover(|s| s.border_color(orbiterm_ui::hand::rim(0.7)).bg(orbiterm_ui::hand::touch(0.1)).text_color(c("hi"))),
    })
}

/// The same while it can't be pressed (`.fr-btn:disabled`). `under`: the colour it lies on.
pub fn act_off(id: impl Into<ElementId>, icon: Option<&'static str>, label: String, look: Look, height: f32, under: Hsla) -> Stateful<Div> {
    let d = plain_act(id, icon, label, height).cursor_default();
    if hand::own() {
        return d.text_color(c("txt2").opacity(0.45)).font_weight(FontWeight::NORMAL).as_key();
    }
    if look == Look::Main {
        ui::faded(d, c("accent"), c("ink"), under, 0.45).border_color(transparent_black())
    } else {
        d.border_color(orbiterm_ui::hand::rim(0.34 * 0.45)).bg(black().opacity(0.22 * 0.45)).text_color(c("txt").opacity(0.45))
    }
}

fn plain_act(id: impl Into<ElementId>, icon: Option<&'static str>, label: String, height: f32) -> Stateful<Div> {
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
        .font_family(sans())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(u(13.0))
        .line_height(relative(1.0))
        .whitespace_nowrap()
        .aria_label(label.clone())
        .transition(ui::motion::ms(120).only(&[Fading::Background, Fading::Border, Fading::Text, Fading::Opacity]).calm())
        .children(icon.map(|i| drawing(i, 15.0)))
        .child(label)
}

/// A person's picture on the friends page: a ring in the colour of their state, dashed round a request that waits.
pub fn portrait(url: Option<&str>, name: &str, level: i64, side: f32, ring: Ring, cx: &mut App) -> Div {
    let color = match ring {
        Ring::On => either(ca("green", 0.85), c("green")),
        Ring::Off if hand::own() => orbiterm_ui::hair(),
        Ring::Off => rgba(0xb39a8247).into(),
        Ring::Waiting => ca("amber", 0.75),
    };
    div()
        .relative()
        .flex_none()
        .size(u(side))
        .child(initial(url, name, level, side, side * 0.16, cx))
        .child(div().absolute().inset(px(either(-1.5, -1.0))).rounded(u(side * 0.16 + 1.5)).border(px(either(1.5, 1.0))).border_color(color))
        .when(ring == Ring::Waiting, |d| d.child(div().absolute().inset(u(-4.0)).rounded(u(side * 0.16 + 4.0)).border(px(either(1.5, 1.0))).border_dashed().border_color(ca("amber", 0.65))))
}

/// The picture alone, or their initial in their rank's colour (`.fr-av`). Somebody without a level is on the first.
pub fn initial(url: Option<&str>, name: &str, level: i64, side: f32, corner: f32, cx: &mut App) -> Div {
    let level = level.max(1);
    let face = face(url, name, level, side, corner, cx).font_family(sans()).text_size(u(side * 0.44));
    // Its frame is the ring's there.
    if hand::own() { face.border_0() } else { face.bg(rank_color(level).opacity(0.16)) }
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
        .font_family(orbiterm_ui::sysmono())
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(u(11.0))
        .line_height(relative(1.0))
        .as_word(col)
        .text_color(col)
        .tooltip(ui::tip(tp("xp.level.title", &[("level", &level.to_string()), ("rank", &rank)])))
        .child(xp::level_short(level));
    vec![chip.into_any_element(), ui::one_line(rank).text_color(c("txt3")).text_size(u(size)).into_any_element()]
}

/// How far a nudge pushes what it shakes, in points, this long after it began: one jolt in two directions, dying out. None
/// once it is over (WindowShake, and messages.css `ndg-jolt`).
pub fn jolt(after: Duration) -> Option<(f32, f32)> {
    jolt_eased(after, |t| (1.0 - (std::f32::consts::PI * t).cos()) / 2.0)
}

/// `ndg-ring` (Reduce Motion): a soft ring of this spread (px) and this opacity, swelling to 4 px at 35 % of 0.9 s and fading, `ease-out`
/// between the stops. None once it is over.
pub fn ring(after: Duration) -> Option<(f32, f32)> {
    let t = after.as_secs_f32() / 0.9;
    if t >= 1.0 {
        return None;
    }
    let (from, to, p) = if t < 0.35 { ((0.0, 0.0), (4.0, 0.38), t / 0.35) } else { ((4.0, 0.38), (0.0, 0.0), (t - 0.35) / 0.65) };
    let k = orbiterm_ui::ease::ease_out(p);
    Some((from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k))
}

/// The ring's box-shadow at `k` (spread in the page's px, which follow the text size, and opacity).
pub fn ring_shadow(k: (f32, f32), rem: Pixels) -> BoxShadow {
    BoxShadow { color: ca("accent-soft", k.1), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: u(k.0).to_pixels(rem), inset: false }
}

/// The same jolt as a css animation runs it: `ease-in-out` between each two stops (the native windows' shake uses a plain cosine).
pub fn jolt_css(after: Duration) -> Option<(f32, f32)> {
    jolt_eased(after, orbiterm_ui::ease::ease_in_out)
}

fn jolt_eased(after: Duration, ease: fn(f32) -> f32) -> Option<(f32, f32)> {
    #[rustfmt::skip]
    const STOPS: [(f32, f32, f32); 22] = [
        (0.0, 0.0, 0.0), (45.0, 7.7, -4.8), (92.0, -7.3, -3.7), (140.0, 7.0, 4.4), (191.0, -6.6, 2.5), (243.0, 6.2, -3.1), (298.0, -5.9, -2.2), (355.0, 5.5, 1.4),
        (414.0, -5.1, 1.3), (475.0, 4.7, -2.9), (538.0, -4.3, -2.1), (605.0, 3.8, 2.4), (673.0, -3.4, 1.3), (745.0, 3.0, -1.5), (819.0, -2.5, -1.0), (896.0, 2.1, 0.5),
        (977.0, -1.7, 0.4), (1060.0, 1.3, -0.8), (1147.0, -0.9, -0.4), (1237.0, 0.5, 0.3), (1330.0, -0.2, 0.1), (1400.0, 0.0, 0.0),
    ];
    let ms = after.as_secs_f32() * 1000.0;
    let i = STOPS.iter().position(|s| s.0 > ms)?;
    let (a, b) = (STOPS[i - 1], STOPS[i]);
    let k = ease((ms - a.0) / (b.0 - a.0));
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
    // The page's menu puts a sign before these (cloud.js friendMenu).
    let mark = |sign: &str, text: String| if chat { text } else { format!("{sign} {text}") };
    let mut items: Vec<Item> = Vec::new();
    if chat {
        items.push(Item::Head(who.short.clone().into()));
    }
    if who.me {
        items.push(Item::new(word("viewYours", "profile"), with(profile)));
    } else if !who.gone {
        items.push(Item::new(word("send", "message"), with(|st, id, _, cx| st.update(cx, |m, cx| _ = m.open(Some(id), cx)))).icon(BUBBLE));
        items.push(Item::new(word("view", "profile"), with(if chat { profile } else { profile_from_friends })).icon(PERSON));
        if !chat {
            items.extend(hooks(cx).attack_item.and_then(|f| f(id, cx)));
        }
        let ask: fn(&Entity<Messages>, &str, &mut Window, &mut App) = if chat { crate::chat::ask::nickname } else { |st, id, w, cx| crate::friends::ask::nick_box(st, id, Place::Friends, w, cx) };
        items.push(Item::new(mark("✎", if who.nick { word("nick.change", "nickChange") } else { word("nick.add", "nickAdd") }), with(ask)));
        if who.nick {
            let (st, id) = (store.clone(), id.to_owned());
            items.push(Item::new(mark("⌫", word("nick.remove", "nickRemove")), move |_, cx| st.update(cx, |m, cx| m.nickname(&id, "", place, cx))));
        }
        let h = who.handle.clone();
        let store = store.clone();
        items.push(Item::new(mark("⧉", word("copyTag", "copy")), move |_, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string(h.clone()));
            if chat {
                store.update(cx, |m, cx| m.say(tp("messages.copiedTag", &[("name", &h)]), cx));
            } else {
                layer::toast(tp("cloud.nick.copied", &[("handle", &h)]), cx);
            }
        }));
    }
    if chat && tab {
        items.push(Item::new(t("messages.menu.closeChat"), with(|st, id, _, cx| st.update(cx, |m, cx| m.close(id, cx)))));
    }
    if !who.gone && !who.me {
        items.push(Item::Separator);
        let ask: fn(&Entity<Messages>, &str, &mut Window, &mut App) = if chat { crate::chat::ask::remove } else { |st, id, w, cx| crate::friends::ask::remove_box(st, id, Place::Friends, w, cx) };
        items.push(Item::danger(mark("✕", word("remove", "remove")), with(ask)));
    }
    Menu::open(items, at, window, cx)
}

fn profile_from_friends(store: &Entity<Messages>, id: &str, _: &mut Window, cx: &mut App) {
    let id = id.to_owned();
    store.update(cx, |_, cx| cx.emit(MessagesEvent::ProfileFrom(id, "friends")));
}

fn profile(store: &Entity<Messages>, id: &str, _: &mut Window, cx: &mut App) {
    let id = id.to_owned();
    store.update(cx, |_, cx| cx.emit(MessagesEvent::Profile(id)));
}
