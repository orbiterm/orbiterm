//! The cards of the screen's corner that aren't messages: the daily bonus, the flames, a rare badge, the developer's notice, a
//! comment on your profile, a shared note's and a shared env's invite, two chats writing one file, who fired at you. They stand
//! under the message notices and look like them (messages.css `.mb`).

use crate::fire::{fire_back, shield_chip};
use crate::model::{Card, Moments, OUT_MS};
use crate::world::{Hit, Person};
use crate::{What, hex, sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, tp};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::{c, ca, icon, icons, mono, one_line, pictures, tip};
use orbiterm_ui_messages::data::{ago, clock, plain};
use orbiterm_ui_messages::parts::{admin_mark, dot, face, level_chip, rich};
use std::ops::Range;

const IN_MS: f32 = 420.0;
const BUBBLE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"><path d="M4.2 3h7.6A1.8 1.8 0 0 1 13.6 4.8v4.4a1.8 1.8 0 0 1-1.8 1.8H8.4L5.6 13.4V11H4.2a1.8 1.8 0 0 1-1.8-1.8V4.8A1.8 1.8 0 0 1 4.2 3z"/></svg>"#;
const SHARE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="8.2" cy="12" r="3"/><path d="M11.2 12h8.3M16.6 12v2.6M19.5 12v3"/><path d="M4.2 7.3A9.2 9.2 0 0 1 18.6 5.4"/><path d="M18.9 2.6v3h-3"/><path d="M19.8 16.7A9.2 9.2 0 0 1 5.4 18.6"/><path d="M5.1 21.4v-3h3"/></svg>"#;
const AMBER: u32 = 0xffb020;
const HOT: u32 = 0xff6a1a;

pub struct Corner {
    moments: Entity<Moments>,
    focus: FocusHandle,
    _watch: Subscription,
}

impl Corner {
    pub fn new(moments: Entity<Moments>, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(&moments, |_, _, cx| cx.notify());
        Self { moments, focus: cx.focus_handle(), _watch: watch }
    }

    /// What a press does with the moments.
    fn act(&self, f: impl Fn(&mut Moments, &mut Context<Moments>) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let moments = self.moments.clone();
        move |_, _, cx| {
            cx.stop_propagation();
            moments.update(cx, |m, cx| f(m, cx));
        }
    }

    fn close(&self) -> Stateful<Div> {
        round("close", icons::CLOSE, 0.7, "messages.close").on_click(self.act(|m, cx| m.close(cx)))
    }

    fn button(&self, id: &'static str, key: &str, main: bool, off: bool, f: impl Fn(&mut Moments, &mut Context<Moments>) + 'static) -> Stateful<Div> {
        let label = t(key);
        div()
            .id(id)
            .flex()
            .items_center()
            .h(u(26.0))
            .px(u(12.0))
            .rounded(u(4.0))
            .border_1()
            .map(|d| if main { d.border_color(c("accent")).bg(c("accent")).text_color(c("ink")).font_weight(FontWeight::BOLD) } else { d.border_color(ca("accent", 0.5)).text_color(c("txt")) })
            .aria_label(label.clone())
            .child(label)
            .map(|d| match (off, main) {
                (true, _) => d.opacity(0.5),
                (_, true) => d.hover(|s| s.bg(c("accent-soft"))).cursor(pointer()).on_click(self.act(f)),
                _ => d.hover(|s| s.border_color(c("accent")).text_color(c("hi"))).cursor(pointer()).on_click(self.act(f)),
            })
    }
}

impl Focusable for Corner {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// A round button of a card's head.
fn round(id: &'static str, svg: &'static str, size: f32, label: &str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(20.0))
        .rounded(u(4.0))
        .cursor(pointer())
        .hover(|s| s.bg(ca("accent", 0.2)))
        .aria_label(t(label))
        .tooltip(tip(t(label)))
        .child(icon(svg, size, c("dim")))
}

/// What a card is, on a plate slanted at its right end; its colours, and whether the plate is all there is of the card (a strip).
struct Tag {
    text: AnyElement,
    ground: Background,
    ink: Hsla,
    glow: Hsla,
    alone: bool,
}

impl Tag {
    fn new(text: impl IntoElement, color: Hsla) -> Tag {
        Tag { text: text.into_any_element(), ground: color.into(), ink: c("ink"), glow: color, alone: false }
    }

    fn strip(text: impl IntoElement, color: Hsla) -> Tag {
        Tag { alone: true, ..Tag::new(text, color) }
    }

    /// From one colour to another, along the plate.
    fn fading(self, from: Hsla, to: Hsla) -> Tag {
        Tag { ground: linear_gradient(90.0, linear_color_stop(from, 0.0), linear_color_stop(to, 1.0)), ..self }
    }
}

/// The strip at the top of a card: what it is, then `who` (or what), the time and the buttons at its right end.
fn head(tag: Tag, who: impl IntoElement, at: Option<i64>, buttons: Vec<Stateful<Div>>) -> Div {
    let Tag { text, ground, ink, glow, alone } = tag;
    let plate = canvas(|_, _, _| {}, move |b, _, window, _| {
        let r = b.size.height.min(px(28.0 * 1.6)) * (8.5 / 28.0);
        let mut path = PathBuilder::fill();
        path.move_to(b.origin + point(r, px(0.0)));
        path.line_to(b.top_right());
        path.line_to(b.bottom_right() - point(r, px(0.0)));
        if alone {
            path.line_to(b.bottom_left() + point(r, px(0.0)));
            path.curve_to(b.bottom_left() - point(px(0.0), r), b.bottom_left());
        } else {
            path.line_to(b.bottom_left());
        }
        path.line_to(b.origin + point(px(0.0), r));
        path.curve_to(b.origin + point(r, px(0.0)), b.origin);
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, ground);
        }
    });
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(u(8.0))
        .min_h(u(28.0))
        .pr(u(if buttons.is_empty() { 12.0 } else { 6.0 }))
        .rounded_t(u(8.5))
        .when(alone, |d| d.rounded_b(u(8.5)))
        .bg(linear_gradient(180.0, linear_color_stop(glow.opacity(0.18), 0.0), linear_color_stop(glow.opacity(0.02), 1.0)))
        .child(
            div()
                .relative()
                .flex()
                .flex_none()
                .self_stretch()
                .items_center()
                .pl(u(9.0))
                .pr(u(14.0))
                .text_size(u(10.5))
                .font_weight(FontWeight::BOLD)
                .text_color(ink)
                .child(plate.absolute().inset_0().size_full())
                .child(div().relative().flex().items_center().gap(u(6.0)).whitespace_nowrap().child(text)),
        )
        .child(div().flex_1().min_w_0().overflow_hidden().flex().items_center().gap(u(6.0)).text_color(c("hi")).font_weight(FontWeight::BOLD).child(who))
        .children(at.map(|at| div().flex_none().text_size(u(11.0)).text_color(c("dim")).child(clock(at))))
        .children(buttons)
}

/// Someone in a card's head: how they are, their name, an admin's mark, their level.
fn who(m: &Moments, p: &Person) -> Div {
    let f = m.world.friend(&p.id);
    let p = f.map_or(p, |f| &f.who);
    let nick = f.and_then(|f| f.nick.clone());
    let name = if p.admin && nick.is_none() { p.name.clone() } else { nick.unwrap_or_else(|| p.handle()) };
    div()
        .flex()
        .items_center()
        .gap(u(6.0))
        .min_w_0()
        .children(f.map(|f| dot(&f.presence, 8.0, c("panel"))))
        .child(one_line(name))
        .when(p.admin, |d| d.child(admin_mark()))
        .when(p.level > 0, |d| d.child(level_chip(p.level)))
}

/// A few words after what a strip is about.
fn small(text: String) -> Div {
    one_line(text).text_color(c("dim")).font_weight(FontWeight::NORMAL)
}

/// The flame on the ON FIRE plate; it flickers while the edges burn.
fn flame(hot: bool, at: Option<f32>) -> impl IntoElement {
    let colors: [u32; 4] = if hot { [0x2a72ff, 0x5aa2ff, 0xd6ecff, 0xffffff] } else { [0xff3d00, 0xff7a00, 0xffd23f, 0xfff6c8] };
    canvas(|_, _, _| {}, move |b, _, window, _| {
        let k = at.map_or(0.5, |s| 0.5 - 0.5 * (s * std::f32::consts::PI / 0.45).cos());
        let (w, h) = (b.size.width.as_f32() * (0.9 + 0.15 * k), b.size.height.as_f32() * (0.86 + 0.26 * k));
        let foot = b.bottom_left() + point(b.size.width / 2.0, px(0.0));
        let lean = h * 0.07 * (2.0 * k - 1.0);
        for (i, color) in colors.into_iter().enumerate() {
            let s = [1.0, 0.8, 0.55, 0.3][i];
            let (w, h) = (w * s / 2.0, h * s);
            let at = |x: f32, y: f32| foot + point(px(w * x - lean * y), px(-h * y - 0.4 * i as f32));
            let mut p = PathBuilder::fill();
            p.move_to(at(0.0, 1.0));
            p.cubic_bezier_to(at(1.0, 0.34), at(0.5, 0.78), at(1.0, 0.6));
            p.cubic_bezier_to(at(0.0, 0.0), at(1.0, 0.12), at(0.55, 0.0));
            p.cubic_bezier_to(at(-1.0, 0.34), at(-0.55, 0.0), at(-1.0, 0.12));
            p.cubic_bezier_to(at(0.0, 1.0), at(-1.0, 0.6), at(-0.5, 0.78));
            p.close();
            if let Ok(p) = p.build() {
                window.paint_path(p, hex(color));
            }
        }
    })
    .w(u(9.0))
    .h(u(13.0))
}

/// Somebody's picture with a mark on its corner, as a notice carries its app's.
fn picture(url: Option<&str>, name: &str, level: i64, side: f32, mark: AnyElement, ground: Hsla, edge: Hsla, cx: &mut App) -> Div {
    let m = side / 2.0;
    let inset = -(side * 0.14);
    div().relative().flex_none().size(u(side)).child(face(url, name, level, side, 4.0, cx)).child(
        div()
            .absolute()
            .right(u(inset))
            .bottom(u(inset))
            .size(u(m))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .bg(ground)
            .border_1()
            .border_color(edge)
            .shadow(vec![BoxShadow { color: c("surface"), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false }])
            .child(mark),
    )
}

/// Words with the masked ones (a run of █) as one short bar each.
fn masked(text: &str) -> StyledText {
    let mut out = String::from("\u{201c}");
    let mut bars: Vec<Range<usize>> = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("\u{2588}\u{2588}\u{2588}") {
        out.push_str(&rest[..at]);
        let from = out.len();
        out.push_str(&"\u{2588}".repeat(5));
        bars.push(from..out.len());
        rest = rest[at..].trim_start_matches('\u{2588}');
    }
    out.push_str(rest);
    out.push('\u{201d}');
    StyledText::new(out).with_highlights(bars.into_iter().map(|r| (r, HighlightStyle { color: Some(c("txt3")), ..Default::default() })))
}

/// "Claude and Codex", "Claude, Codex, and agy": as the language lists names.
fn names(all: &[String]) -> String {
    let tr = i18n::lang() == "tr";
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} {} {b}", if tr { "ve" } else { "and" }),
        [rest @ .., last] => format!("{}{} {last}", rest.join(", "), if tr { " ve" } else { ", and" }),
    }
}

impl Render for Corner {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let moments = self.moments.clone();
        let m = moments.read(cx);
        let Some((up, leaving)) = m.drawn() else { return div().into_any_element() };
        let (since, again, card) = (up.since.elapsed().as_secs_f32() * 1000.0, up.again, up.card.clone());
        // It slides in from the right, unless it took another card's place, and out the same way.
        let (shown, aside) = if leaving {
            (1.0 - (since / OUT_MS as f32).min(1.0), 0.0)
        } else if again {
            (1.0, 0.0)
        } else {
            let p = 1.0 - (1.0 - (since / IN_MS).min(1.0)).powi(3);
            (p, if cx.reduce_motion() { 0.0 } else { 26.0 * (1.0 - p) })
        };
        let burning = matches!(card, Card::Fire { .. }) && m.progress.flames.is_some() && !cx.reduce_motion();
        if (leaving && shown > 0.0) || (!leaving && !again && since < IN_MS) || burning {
            window.request_animation_frame();
        }
        let env = matches!(card, Card::EnvInvite { .. });
        let narrow = matches!(card, Card::Xp { .. } | Card::Fire { .. } | Card::Note { .. });
        let rare = matches!(card, Card::Rare { .. });
        let fired = card == Card::Fired;
        let (edge, press, body) = self.body(card, burning.then_some(since / 1000.0), &moments, cx);
        div()
            .flex()
            .justify_end()
            .max_w_full()
            .child(
                div()
                    .id("moment")
                    .track_focus(&self.focus)
                    .relative()
                    .left(u(aside))
                    .opacity(shown)
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .map(|d| if narrow { d.max_w(u(372.0)) } else if rare { d.max_w(u(520.0)) } else { d.w(u(372.0)) })
                    .rounded(u(if env { 16.0 } else { 10.0 }))
                    .overflow_hidden()
                    .border(px(1.5))
                    .border_color(edge)
                    .bg(linear_gradient(170.0, linear_color_stop(c("glass-top"), 0.0), linear_color_stop(c("surface"), 0.6)))
                    .font_family(if env { sans() } else { mono() })
                    .text_size(u(12.0))
                    .line_height(relative(1.4))
                    .text_color(c("txt"))
                    .occlude()
                    .when_some(press, |d, (title, open)| d.cursor(pointer()).hover(|s| s.border_color(c("hi"))).aria_label(title.clone()).tooltip(tip(title)).on_click(self.act(move |m, cx| open(m, cx))))
                    .when(fired, |d| {
                        d.on_key_down(move |ev, _, cx| {
                            if ev.keystroke.key == "escape" {
                                cx.stop_propagation();
                                moments.update(cx, |m, cx| m.close(cx));
                            }
                        })
                    })
                    .child(body),
            )
            .into_any_element()
    }
}

/// The card's colour, what a press anywhere on it does (and its name), and what is in it.
type Face = (Hsla, Option<(String, Box<dyn Fn(&mut Moments, &mut Context<Moments>)>)>, Div);

fn opens(title: &str, what: What) -> Option<(String, Box<dyn Fn(&mut Moments, &mut Context<Moments>)>)> {
    Some((t(title), Box::new(move |m, cx| m.open(what.clone(), cx))))
}

impl Corner {
    fn body(&self, card: Card, burning: Option<f32>, moments: &Entity<Moments>, cx: &mut Context<Self>) -> Face {
        let accent = c("accent");
        match card {
            Card::Xp { gained, level } => {
                let amber = c("amber");
                let sub = if level > 0 { tp("messages.xp.welcomeLevel", &[("level", &level.to_string())]) } else { t("messages.xp.welcome") };
                let said = div().flex().gap(u(6.0)).min_w_0().child(div().flex_none().child(t("messages.xp.daily"))).child(small(sub));
                (amber, opens("messages.profile.title", What::Profile), head(Tag::strip(format!("+{gained} XP"), amber), said, None, vec![]))
            }
            Card::Fire { hot } => {
                let (from, to, edge) = if hot { (0x3d86ff, 0xcfe6ff, 0x7fb6ff) } else { (0xff3d00, 0xffb057, 0xf88008) };
                let (title, sub) = if hot { ("messages.fire.hot.week", "messages.fire.hot.sub") } else { ("messages.fire.top", "messages.fire.top.sub") };
                let tag = div().flex().items_center().gap(u(6.0)).child(flame(hot, burning)).child(t("messages.fire.tag"));
                let said = div().flex().gap(u(6.0)).min_w_0().child(div().flex_none().child(t(title))).child(small(t(sub)));
                (hex(edge), opens("messages.profile.title", What::Profile), head(Tag::strip(tag, hex(edge)).fading(hex(from), hex(to)), said, None, vec![]))
            }
            Card::Rare { who: p, badge, name, tier, tiers, rare } => {
                let amber = c("amber");
                let hooks = crate::badges();
                let name = if hooks.known(&badge) { hooks.name(&badge) } else { name };
                let name = if name.is_empty() { t("messages.rare.badge") } else { name };
                let tier = hooks.tier_name(&badge, tier, tiers);
                let badge = if tier.is_empty() { name } else { format!("{name} \u{b7} {tier}") };
                let text = tp("messages.rare.text", &[("badge", &badge), ("rare", &rare.to_string())]);
                let said = div().flex().gap(u(6.0)).min_w_0().child(who(moments.read(cx), &p).flex_none()).child(small(text));
                (amber, opens("messages.openChat", What::Chat(p.id)), head(Tag::strip(t("messages.rare.tag"), amber).fading(hex(0xffb057), amber), said, None, vec![]))
            }
            Card::Note { title, body } => {
                let sub = match body.char_indices().nth(110) {
                    _ if body.is_empty() => t("messages.note.from"),
                    Some((at, _)) => format!("{}\u{2026}", &body[..at]),
                    None => body,
                };
                let press = opens("messages.note.title", What::Notifications);
                if title.chars().count() + sub.chars().count() <= 34 {
                    let said = div().flex().gap(u(6.0)).min_w_0().child(div().flex_none().child(title)).child(small(sub));
                    return (accent, press, head(Tag::strip(t("messages.note.tag"), accent), said, None, vec![]));
                }
                // More than a strip holds: its words go under it.
                let body = div().flex().flex_col().child(head(Tag::new(t("messages.note.tag"), accent), one_line(title), None, vec![])).child(div().px(u(12.0)).pt(u(7.0)).pb(u(10.0)).text_color(c("txt2")).child(sub));
                (accent, press, body)
            }
            Card::Comment { by, text, at, more, .. } => {
                let m = moments.read(cx);
                let f = m.world.friend(&by.id);
                let p = f.map_or(&by, |f| &f.who).clone();
                let name = f.and_then(|f| f.nick.clone()).unwrap_or_else(|| by.some_name());
                let mut tag = div().flex().items_center().gap(u(6.0)).child(icon(BUBBLE, 13.0 / orbiterm_ui::TEXT, c("ink"))).child(t("messages.comment.tag"));
                if more > 0 {
                    let others = tp("messages.comment.more", &[("count", &more.to_string()), ("n", &more.to_string())]);
                    tag = tag.child(div().id("more").px(u(5.0)).rounded(u(8.0)).bg(black().opacity(0.28)).text_color(white()).tooltip(tip(others)).child(format!("+{more}")));
                }
                let place = one_line(t("messages.comment.where")).text_color(c("txt2")).font_weight(FontWeight::NORMAL);
                let mark = icon(BUBBLE, 13.0 / orbiterm_ui::TEXT, accent).into_any_element();
                let body = div()
                    .flex()
                    .gap(u(12.0))
                    .pt(u(12.0))
                    .px(u(12.0))
                    .pb(u(13.0))
                    .child(picture(p.avatar.as_deref(), &name, p.level, 44.0, mark, c("glass-top"), ca("accent", 0.55), cx))
                    .child(div().flex_1().min_w_0().child(line(tp("messages.comment.line", &[("name", &name)]), 14.0)).children(
                        (!text.is_empty()).then(|| div().mt(u(3.0)).text_size(u(12.5)).line_height(relative(1.45)).text_color(c("txt2")).line_clamp(2).text_ellipsis().child(masked(&text))),
                    ));
                (accent, opens("messages.comment.title", What::Comments), div().child(head(Tag::new(tag, accent), place, Some(at), vec![self.close()])).child(body))
            }
            Card::NoteInvite { id, owner, title, at } => {
                let title = orbiterm_notes::secrets::veil(&title);
                let title = if title.trim().is_empty() { t("messages.noteInvite.fallback") } else { title.to_string() };
                let m = moments.read(cx);
                let off = m.answering.is_some();
                let from = who(m, &owner);
                let (a, b) = (id.clone(), id);
                let yes = self.button("accept", "messages.accept", true, off, move |m, cx| m.answer_note(a.clone(), true, cx));
                let no = self.button("decline", "messages.decline", false, off, move |m, cx| m.answer_note(b.clone(), false, cx));
                let said = rich(&t("messages.noteInvite.text"), &[("name", &owner.handle()), ("title", &title)]);
                (
                    accent,
                    None,
                    div()
                        .child(head(Tag::new(t("messages.noteInvite.tag"), accent), from, Some(at), vec![self.close()]))
                        .child(div().pt(u(9.0)).px(u(12.0)).pb(u(4.0)).text_size(u(13.0)).line_height(relative(1.45)).text_color(c("hi")).child(said))
                        .child(div().flex().gap(u(8.0)).pt(u(6.0)).px(u(12.0)).pb(u(12.0)).child(yes).child(no)),
                )
            }
            Card::EnvInvite { id, from, title, files, vars, at } => (ca("accent", 0.42), None, self.env(id, from, title, files, vars, at, moments, cx)),
            Card::Clash => {
                let red = c("red");
                let Some((k, more)) = moments.read(cx).clash_face.clone() else { return (red, None, div()) };
                let mut both = tp("messages.clash.both", &[("chats", &names(&k.chats))]);
                if more > 0 {
                    both += &format!(" \u{b7} {}", tp("messages.clash.more", &[("count", &more.to_string())]));
                }
                let said = div().flex().gap(u(6.0)).min_w_0().child(one_line(k.file).flex_none().max_w(u(150.0))).child(small(both));
                (
                    red,
                    opens("messages.clash.title", What::Clash),
                    div()
                        .child(head(Tag::new(t("messages.clash.tag"), red), said, None, vec![self.close()]))
                        .child(div().pt(u(9.0)).px(u(12.0)).pb(u(11.0)).text_size(u(10.8)).text_color(c("dim")).child(k.path)),
                )
            }
            Card::Fired => self.fired(moments, cx),
        }
    }

    // ---------- who fired at you ----------

    fn fired(&self, moments: &Entity<Moments>, cx: &mut Context<Self>) -> Face {
        let (hot, amber) = (hex(HOT), hex(AMBER));
        let hits = moments.read(cx).hits_face.clone();
        let Some(first) = hits.first().cloned() else { return (hot, None, div()) };
        let shield_say = match moments.read(cx).shield_left() {
            left if left > 0 => tp("messages.fired.shield", &[("clock", &crate::attack::mmss(left))]),
            _ => String::new(),
        };
        let tag = |text: String| Tag { ink: hex(0x1a0d00), glow: hot, ..Tag::new(text, amber) };
        let foot = |shield: Option<AnyElement>, fire: Option<AnyElement>| div().flex().flex_wrap().items_center().justify_between().gap_x(u(12.0)).gap_y(u(8.0)).pt(u(10.0)).px(u(12.0)).pb(u(12.0)).child(div().children(shield)).children(fire);
        if hits.len() == 1 {
            let (name, avatar, level, last, from) = {
                let m = moments.read(cx);
                let f = m.world.friend(&first.fid);
                let p = f.map_or(&first.from, |f| &f.who);
                (name_of(m, &first), p.avatar.clone(), p.level, f.and_then(|f| f.last.clone()), who(m, p))
            };
            let meta = match last {
                Some((said, at, mine)) if !said.is_empty() => {
                    rich(&t(if mine { "messages.last.you" } else { "messages.last.them" }), &[("said", &orbiterm_ui::fmt::clip(&said, 120)), ("ago", &ago(at))]).into_any_element()
                }
                _ => div().child(t("messages.last.none")).into_any_element(),
            };
            let shield = shield_chip(cx);
            let open = {
                let fid = first.fid.clone();
                round("expand", icons::EXPAND, 0.9, "messages.openChat").on_click(self.act(move |m, cx| m.open_chat_of_hit(&fid, cx)))
            };
            let mark = div().text_size(u(12.0)).child("\u{1F680}").into_any_element();
            let body = div()
                .child(head(tag(t("messages.fired.tag")), from, Some(first.at), vec![open, self.close()]))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(u(12.0))
                        .pt(u(12.0))
                        .px(u(12.0))
                        .pb(u(4.0))
                        .child(picture(avatar.as_deref(), &name, level, 44.0, mark, hex(0x1c0d04), hot.opacity(0.9), cx))
                        .child(div().flex_1().min_w_0().child(line(tp("messages.fired.line", &[("name", &name)]), 14.0)).child(div().mt(u(2.0)).truncate().text_color(c("txt3")).child(meta))),
                )
                .child(foot(shield, Some(fire_back(&first.fid, false))));
            let fid = first.fid.clone();
            let aria = tp("messages.fired.aria", &[("name", &name), ("ago", &ago(first.at)), ("shield", &shield_say)]);
            return (hot, Some((t("messages.openChat"), Box::new(move |m, cx| m.open_chat_of_hit(&fid, cx)))), div().child(div().id("fired-card").aria_label(aria).child(body)));
        }
        let since = div().child(small(tp("messages.fired.since", &[("clock", &clock(hits.iter().map(|h| h.at).min().unwrap_or(first.at)))])));
        let mut rows = div().flex().flex_col().pt(u(6.0)).px(u(6.0));
        for (i, h) in hits.iter().enumerate() {
            let (name, avatar, level) = {
                let m = moments.read(cx);
                let p = m.world.friend(&h.fid).map_or(&h.from, |f| &f.who);
                (name_of(m, h), p.avatar.clone(), p.level)
            };
            let fid = h.fid.clone();
            let mark = div().text_size(u(8.0)).child("\u{1F680}").into_any_element();
            rows = rows.child(
                div()
                    .id(SharedString::from(format!("hit-{}", h.id)))
                    .flex()
                    .items_center()
                    .gap(u(10.0))
                    .min_h(u(40.0))
                    .px(u(6.0))
                    .py(u(4.0))
                    .rounded(u(5.0))
                    .cursor(pointer())
                    .when(i > 0, |d| d.border_t_1().border_color(hot.opacity(0.14)))
                    .hover(|s| s.bg(hot.opacity(0.1)))
                    .aria_label(tp("messages.fired.rowAria", &[("name", &name), ("ago", &ago(h.at))]))
                    .tooltip(tip(tp("messages.fired.openWith", &[("name", &name)])))
                    .on_click(self.act(move |m, cx| m.open_chat_of_hit(&fid, cx)))
                    .child(picture(avatar.as_deref(), &name, level, 28.0, mark, hex(0x1c0d04), hot.opacity(0.9), cx))
                    .child(div().flex_1().min_w_0().truncate().child(line(tp("messages.fired.row", &[("name", &name)]), 13.0)))
                    .child(div().flex_none().text_size(u(11.0)).text_color(c("txt3")).child(ago(h.at)))
                    .child(fire_back(&h.fid, true)),
            );
        }
        let shield = shield_chip(cx);
        let tag = tag(tp("messages.fired.manyTag", &[("count", &hits.len().to_string())]));
        let end = if shield.is_some() { foot(shield, None) } else { div().h(u(6.0)) };
        let who = names(&hits.iter().map(|h| name_of(moments.read(cx), h)).collect::<Vec<_>>());
        let aria = format!("{} {shield_say}", tp("messages.fired.many", &[("count", &hits.len().to_string()), ("names", &who)])).trim().to_owned();
        (hot, None, div().child(div().id("fired-card").aria_label(aria).child(head(tag, since, None, vec![self.close()])).child(rows).child(end)))
    }

    // ---------- a shared env ----------

    /// The env's own look (`.mb.env`): the sender's round picture with the project's tile on its corner.
    fn env(&self, id: String, from: Person, title: String, files: i64, vars: i64, at: i64, moments: &Entity<Moments>, cx: &mut Context<Self>) -> Div {
        const FACES: [[usize; 2]; 12] = [[12, 3], [13, 5], [11, 3], [10, 2], [7, 6], [13, 9], [15, 7], [7, 12], [11, 6], [13, 14], [14, 12], [10, 3]];
        const TILES: [[&str; 2]; 5] = [["accent-soft", "accent"], ["a11", "a3"], ["a7", "a6"], ["a13", "a5"], ["a10", "a2"]];
        let avatar = moments.read(cx).world.friend(&from.id).and_then(|f| f.who.avatar.clone()).or(from.avatar.clone());
        let counts = plain(&t("messages.envInvite.counts"), &[("files", &tp("env.share.files", &[("count", &files.to_string())])), ("vars", &tp("env.variables", &[("count", &vars.to_string())]))]);
        let words: Vec<&str> = from.name.split_whitespace().collect();
        let first = |s: &str| s.chars().next().map(String::from).unwrap_or_default();
        let initials = match words.as_slice() {
            [a, b, ..] => first(a) + &first(b),
            [a] => first(a),
            [] => "?".into(),
        };
        let upper = orbiterm_ui::shape::upper;
        let [f1, f2] = FACES[hash(&from.id) as usize % FACES.len()].map(|n| c(&format!("a{n}")));
        let [t1, t2] = TILES[hash(&id) as usize % TILES.len()].map(c);
        let slope = |a: Hsla, b: Hsla| linear_gradient(145.0, linear_color_stop(a, 0.0), linear_color_stop(b, 1.0));
        let photo = avatar.and_then(|a| pictures::picture(&a, 96, cx));
        let letter = title.trim().chars().next().map_or("?".into(), |ch| upper(&ch.to_string()));
        let (open, no) = (id.clone(), id);
        let pill = |id: &'static str, key: &str| {
            let label = t(key);
            div().id(id).flex().items_center().h(u(28.0)).px(u(13.0)).rounded_full().cursor(pointer()).text_size(u(12.5)).font_weight(FontWeight::SEMIBOLD).aria_label(label.clone()).child(label)
        };
        div()
            .pt(u(14.0))
            .pr(u(14.0))
            .pb(u(14.0))
            .pl(u(16.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(6.0))
                    .text_color(c("accent-soft"))
                    .child(icon(SHARE, 14.0 / orbiterm_ui::TEXT, c("accent-soft")))
                    .child(div().text_size(u(11.0)).font_weight(FontWeight::BOLD).child(upper(&t("messages.envInvite.tag"))))
                    .child(div().ml_auto().text_size(u(11.0)).text_color(c("txt3")).child(ago(at)))
                    .child(self.close()),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(u(14.0))
                    .mt(u(10.0))
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .size(u(44.0))
                            .child(
                                div().size_full().flex().items_center().justify_center().overflow_hidden().rounded_full().bg(slope(f1, f2)).text_color(c("ink")).text_size(u(16.0)).font_weight(FontWeight::BOLD).map(|d| match photo {
                                    Some(photo) => d.child(img(photo).size_full().rounded_full().object_fit(ObjectFit::Cover)),
                                    None => d.child(upper(&initials)),
                                }),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .right(u(-5.0))
                                    .bottom(u(-5.0))
                                    .size(u(22.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(u(6.5))
                                    .bg(slope(t1, t2))
                                    .shadow(vec![BoxShadow { color: c("glass-top"), offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(2.0), inset: false }])
                                    .text_color(c("ink"))
                                    .text_size(u(12.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(letter),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_size(u(14.0)).line_height(relative(1.4)).child(rich(&t("messages.envInvite.text"), &[("name", &from.handle()), ("title", &title)])))
                            .child(div().mt(u(2.0)).text_color(c("txt3")).child(counts)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(u(8.0))
                    .mt(u(12.0))
                    .child(pill("env-no", "messages.envInvite.decline").bg(ca("hi", 0.08)).text_color(c("txt")).hover(|s| s.bg(ca("hi", 0.14))).on_click(self.act(move |m, cx| m.answer_env(no.clone(), false, cx))))
                    .child(
                        pill("env-open", "messages.envInvite.open")
                            .bg(linear_gradient(180.0, linear_color_stop(c("accent-soft"), 0.0), linear_color_stop(c("accent"), 1.0)))
                            .text_color(c("ink"))
                            .hover(|s| s.opacity(0.9))
                            .on_click(self.act(move |m, cx| m.answer_env(open.clone(), true, cx))),
                    ),
            )
    }
}

/// A card's one bold line.
fn line(text: String, size: f32) -> Div {
    div().text_size(u(size)).line_height(relative(1.35)).font_weight(FontWeight::BOLD).text_color(c("hi")).child(text)
}

/// What you call who fired: your nickname for them, else their name.
fn name_of(m: &Moments, h: &Hit) -> String {
    let name = m.world.friend(&h.fid).map(|f| f.short()).or_else(|| h.nick.clone()).unwrap_or_else(|| h.from.name.clone());
    if name.is_empty() { t("messages.fired.friend") } else { name }
}

/// FNV-1a: which colours a person and a project get, the same as everywhere else the env sharing draws them.
fn hash(s: &str) -> u32 {
    s.bytes().fold(2_166_136_261, |h, b| (h ^ b as u32).wrapping_mul(16_777_619))
}
