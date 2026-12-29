//! The cards of the screen's corner that aren't messages: the daily bonus, the flames, a rare badge, the developer's notice, a
//! comment on your profile, a shared note's and a shared env's invite, two chats writing one file, who fired at you. They stand
//! under the message notices and look like them (messages.css `.mb`).

mod env;
mod fired;
mod rounds;

use crate::model::{Card, Moments};
use crate::world::Person;
use crate::{What, hex, sans, u};
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{i18n, t, tp};
use orbiterm_ui::notice::{self, Coming, IN_MS, Look, OUT_MS, Stand, Tag, head, stamp, tag_words};
use orbiterm_ui::person::{Mark, admin_mark, dot, face, level_chip};
use orbiterm_ui::shape::pointer;
use orbiterm_ui::tagged::{plain, styled, styled_as};
use orbiterm_ui::{c, ca, icon, one_line, tip};
use rounds::{Egg, rounds};

const BUBBLE: &str = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.4" stroke-linejoin="round"><path d="M3 3h10a1.5 1.5 0 0 1 1.5 1.5v5.5A1.5 1.5 0 0 1 13 11.5H8.2L5 14v-2.5H3A1.5 1.5 0 0 1 1.5 10V4.5A1.5 1.5 0 0 1 3 3z"/></svg>"#;

pub struct Corner {
    moments: Entity<Moments>,
    focus: FocusHandle,
    /// Which card was drawn last, and what it needs while it comes and goes.
    drawn: u64,
    coming: Coming,
    /// The pointer is on it.
    over: bool,
    _watch: Subscription,
}

type Press = Box<dyn Fn(&mut Moments, &mut Context<Moments>)>;

/// What a card shows: its colours, what a press anywhere on it does (and its name), and what is in it.
struct Face {
    look: Look,
    press: Option<(String, Press)>,
    body: Div,
}

impl Corner {
    pub fn new(moments: Entity<Moments>, cx: &mut Context<Self>) -> Self {
        let watch = cx.observe(&moments, |_, _, cx| cx.notify());
        Self { moments, focus: cx.focus_handle(), drawn: 0, coming: Coming::default(), over: false, _watch: watch }
    }

    /// What a press does with the moments.
    fn act(&self, f: impl Fn(&mut Moments, &mut Context<Moments>) + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let moments = self.moments.clone();
        move |_, _, cx| {
            cx.stop_propagation();
            moments.update(cx, |m, cx| f(m, cx));
        }
    }

    fn close(&self, glow: Hsla) -> Stateful<Div> {
        notice::close(t("messages.close"), glow).on_click(self.act(|m, cx| m.close(cx)))
    }

    /// `.mb-actions button`.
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
            .map(|d| if off { d.opacity(0.5) } else { d.cursor(pointer()).on_click(self.act(f)) })
            .when(!off, |d| {
                d.hover(move |s| {
                    let s = s.border_color(c("accent")).shadow(vec![notice::light(ca("accent", 0.4), 10.0)]);
                    if main { s.bg(c("accent-soft")) } else { s.text_color(c("hi")) }
                })
            })
    }
}

impl Focusable for Corner {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// `.mb-who`: who or what a card is about, cut where the strip ends.
fn whose() -> Div {
    div().relative().flex().items_center().gap(u(6.0)).min_w_0().overflow_hidden().whitespace_nowrap().text_color(c("hi")).font_weight(FontWeight::BOLD)
}

/// The strip's right end: when it was, and its buttons.
fn end(at: Option<i64>, buttons: Vec<Stateful<Div>>) -> Vec<AnyElement> {
    let clock = at.map(|at| div().relative().ml_auto().flex_none().whitespace_nowrap().text_size(u(10.8)).text_color(c("dim")).child(stamp(at as f64)));
    let first = clock.is_none();
    let buttons = buttons.into_iter().enumerate().map(|(i, b)| b.relative().when(first && i == 0, |b| b.ml_auto()).into_any_element());
    clock.map(IntoElement::into_any_element).into_iter().chain(buttons).collect()
}

fn row(who: Div, end: Vec<AnyElement>) -> Vec<AnyElement> {
    std::iter::once(who.into_any_element()).chain(end).collect()
}

/// Someone in a card's strip: how they are, their name, an admin's mark, their level.
fn who(m: &Moments, p: &Person) -> Div {
    let f = m.world.friend(&p.id);
    let p = f.map_or(p, |f| &f.who);
    let name = f.and_then(|f| f.nick.clone()).unwrap_or_else(|| p.handle());
    whose()
        .child(dot(f.map_or("offline", |f| f.presence.as_str()), 8.0, c("panel")))
        .child(div().flex_none().child(name))
        .when(p.admin, |d| d.child(admin_mark(Mark::Small)))
        .when(p.level > 0, |d| d.child(level_chip(p.level)))
}

/// A few words after what a strip is about, as much lighter as the card is.
fn small(text: String, light: f32) -> Div {
    div().flex_none().text_size(u(10.0)).text_color(orbiterm_ui::lit(c("dim"), light)).font_weight(FontWeight::NORMAL).child(text)
}

/// The flame on the ON FIRE plate; it flickers as long as the card stands, `at` seconds by now.
fn flame(hot: bool, at: f32) -> impl IntoElement {
    let (stops, glow) = if hot { ([0xffffff, 0xd6ecff, 0x5aa2ff, 0x2a72ff], 0x3c8cff) } else { ([0xfff6c8, 0xffd23f, 0xff7a00, 0xff3d00], 0xff7800) };
    let stops: Vec<(f32, Hsla)> = [0.0, 0.28, 0.62, 0.88].into_iter().zip(stops.map(hex)).collect();
    canvas(|_, _, _| {}, move |b, _, window, _| {
        // `mb-flame`: 0.45 s up, 0.45 s back, slow at both ends.
        let back = at / 0.45 % 2.0;
        let k = crate::ease::ease_in_out(if back > 1.0 { 2.0 - back } else { back });
        let (sx, sy, lean) = (0.9 + 0.15 * k, 0.86 + 0.26 * k, ((-4.0 + 8.0 * k) as f32).to_radians().tan());
        let one = u(1.0).to_pixels(window.rem_size()).as_f32();
        let foot = b.bottom_left() + point(b.size.width / 2.0, px(0.0));
        let egg = Egg { left: 4.5, right: 4.5, up: 10.14, down: 2.86, top: (4.5, 8.06), foot: (4.05, 4.94) };
        let at = |x: f32, y: f32| {
            // From the gradient's middle to the foot of the flame, which it grows from.
            let up = (2.86 - y) * sy;
            foot + point(px((x * sx - up * lean) * one), px(-up * one))
        };
        let (w, h) = (9.0 * sx * one, 13.0 * sy * one);
        window.paint_box_shadows(Bounds::new(foot - point(px(w / 2.0), px(h)), size(px(w), px(h))), Corners::all(px(w / 2.0)), &[notice::light(hex(glow).opacity(0.9), 8.0)]);
        rounds(window, (4.5 * 2f32.sqrt(), 10.14 * 2f32.sqrt()), &stops, |angle| egg.edge(angle), at);
    })
    .w(u(9.0))
    .h(u(13.0))
}

/// Somebody's picture in a card, with a mark on its corner as a notice carries its app's.
struct Badged {
    side: f32,
    letter: f32,
    mark: f32,
    out: f32,
    ground: Hsla,
    shadows: Vec<BoxShadow>,
}

impl Badged {
    fn view(self, url: Option<&str>, name: &str, level: i64, mark: impl IntoElement, cx: &mut App) -> Div {
        div().relative().flex_none().size(u(self.side)).child(face(url, name, level, self.side, 4.0, cx).text_size(u(self.letter))).child(
            div()
                .absolute()
                .right(u(-self.out))
                .bottom(u(-self.out))
                .size(u(self.mark))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(self.ground)
                .shadow(self.shadows)
                .line_height(relative(1.0))
                .child(mark),
        )
    }
}

/// A ring of one colour round a shape, `wide` points from its edge.
fn ring(color: Hsla, wide: f32, inset: bool) -> BoxShadow {
    BoxShadow { color, offset: point(px(0.0), px(0.0)), blur_radius: px(0.0), spread_radius: px(wide), inset }
}

/// Quoted words; what a spoiler covers (a run of █) is a covered chip in them (`.cm-spm`).
fn quoted(text: &str) -> Div {
    let mut out = String::from("\u{201c}");
    let mut chips = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("\u{2588}\u{2588}\u{2588}") {
        out.push_str(&rest[..at]);
        chips.push(out.len());
        // Room that never breaks, a little wider than the chip.
        out.push_str(&"\u{a0}".repeat(6));
        rest = rest[at..].trim_start_matches('\u{2588}');
    }
    out.push_str(rest);
    out.push('\u{201d}');
    let words = StyledText::new(out);
    let laid = words.layout().clone();
    let drawn = canvas(|_, _, _| {}, move |b, _, window, _| {
        let one = u(12.5).to_pixels(window.rem_size());
        for at in chips.iter().filter_map(|at| laid.position_for_index(*at)).filter(|at| at.y < b.bottom()) {
            let chip = Bounds::new(at + point(one * 0.2, one * 0.325), size(one * 3.2, one * 0.82));
            window.paint_quad(fill(chip, c("txt3")).corner_radii(u(2.0).to_pixels(window.rem_size())));
        }
    });
    div().relative().child(div().line_clamp(2).text_ellipsis().child(words)).child(drawn.absolute().inset_0().size_full())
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

/// How much lighter a card is under the pointer (`filter: brightness()`), and how wide it may be: a strip is as wide as its words.
fn shape(card: &Card) -> (f32, f32, bool) {
    match card {
        Card::Xp { .. } | Card::Fire { .. } => (1.15, 372.0, true),
        Card::Note { .. } => (1.15, 372.0, true),
        Card::Rare { .. } => (1.15, 520.0, true),
        Card::Clash => (1.15, 372.0, false),
        Card::Comment { .. } => (1.12, 372.0, false),
        Card::EnvInvite { .. } => (1.0, 376.0, false),
        Card::NoteInvite { .. } | Card::Fired => (1.0, 372.0, false),
    }
}

impl Render for Corner {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let moments = self.moments.clone();
        let m = moments.read(cx);
        let Some((up, leaving)) = m.drawn() else {
            self.over = false;
            return div().into_any_element();
        };
        let (since, again, n, card) = (up.since.elapsed().as_secs_f32() * 1000.0, up.again, up.n, up.card.clone());
        if n != self.drawn {
            self.drawn = n;
            self.coming.forget();
        }
        // It slides in from the right, unless it took another card's place, and out the same way. With reduced motion only who
        // fired at you stands there at once and an env fades; the others come as ever.
        let still = cx.reduce_motion();
        let (env, fired) = (matches!(card, Card::EnvInvite { .. }), card == Card::Fired);
        let (stand, takes) = match () {
            _ if leaving => (Stand::leaving(since), OUT_MS),
            _ if again || (fired && still) => (Stand::HERE, 0.0),
            _ if env => (Stand::springing(since, still), 480.0),
            _ => (Stand::coming(since), IN_MS),
        };
        if since < takes || matches!(card, Card::Fire { .. }) {
            window.request_animation_frame();
        }
        let (over, wide, strip) = shape(&card);
        let light = stand.light * if self.over { over } else { 1.0 };
        let Face { look, press, body } = self.body(card, light, since / 1000.0, &moments, cx);
        let card = if env { env::card(body) } else { notice::card(Look { light, ..look }, body) };
        let card = card
            .id("moment")
            .track_focus(&self.focus)
            .map(|d| if strip { d.max_w(u(wide)) } else { d.w(u(wide)) })
            .occlude()
            .when(over > 1.0, |d| {
                d.on_hover(cx.listener(|this, over: &bool, _, cx| {
                    this.over = *over;
                    cx.notify();
                }))
            })
            .when_some(press, |d, (title, open)| d.cursor(pointer()).aria_label(title.clone()).tooltip(tip(title)).on_click(self.act(move |m, cx| open(m, cx))))
            .when(fired, |d| {
                d.on_key_down(move |ev, _, cx| {
                    if ev.keystroke.key == "escape" {
                        cx.stop_propagation();
                        moments.update(cx, |m, cx| m.close(cx));
                    }
                })
            });
        div().flex().justify_end().max_w_full().child(self.coming.place(stand, card)).into_any_element()
    }
}

fn opens(title: &str, what: What) -> Option<(String, Press)> {
    Some((t(title), Box::new(move |m, cx| m.open(what.clone(), cx))))
}

impl Corner {
    fn body(&self, card: Card, light: f32, since: f32, moments: &Entity<Moments>, cx: &mut Context<Self>) -> Face {
        match card {
            Card::Xp { gained, level } => {
                let amber = c("amber");
                let sub = if level > 0 { tp("messages.xp.welcomeLevel", &[("level", &level.to_string())]) } else { t("messages.xp.welcome") };
                let said = whose().child(div().flex_none().child(t("messages.xp.daily"))).child(small(sub, light));
                let tag = Tag::strip(tag_words(&format!("+{gained} XP")), amber).light(light);
                Face { look: Look::new(amber), press: opens("messages.profile.title", What::Profile), body: head(tag, row(said, vec![])) }
            }
            Card::Fire { hot } => {
                let (plate, edge, glow) = if hot { ([0x3d86ff, 0x7fb6ff, 0xcfe6ff], [0x3d86ff, 0xeef7ff, 0x7fb6ff, 0x3d86ff], 0x3c8cff) } else { ([0xff3d00, 0xf88008, 0xffb057], [0xff3d00, 0xffd23f, 0xf88008, 0xff3d00], 0xff6000) };
                let (title, sub) = if hot { ("messages.fire.hot.week", "messages.fire.hot.sub") } else { ("messages.fire.top", "messages.fire.top.sub") };
                let words = div().flex().items_center().gap(u(6.0)).child(flame(hot, since)).child(tag_words(&t("messages.fire.tag")));
                let said = whose().child(div().flex_none().child(t(title))).child(small(t(sub), light));
                let tag = Tag::strip(words, hex(glow)).ground(plate.map(hex)).light(light);
                Face { look: Look::new(hex(glow)).edge(edge.map(hex), 2.4), press: opens("messages.profile.title", What::Profile), body: head(tag, row(said, vec![])) }
            }
            Card::Rare { who: p, badge, name, tier, tiers, rare } => {
                let amber = c("amber");
                let hooks = crate::badges();
                let name = if hooks.known(&badge) { hooks.name(&badge) } else { name };
                let name = if name.is_empty() { t("messages.rare.badge") } else { name };
                let tier = hooks.tier_name(&badge, tier, tiers);
                let badge = if tier.is_empty() { name } else { format!("{name} \u{b7} {tier}") };
                let said = who(moments.read(cx), &p).child(small(tp("messages.rare.text", &[("badge", &badge), ("rare", &rare.to_string())]), light));
                let tag = Tag::strip(tag_words(&t("messages.rare.tag")), amber).ground([hex(0xffb057), amber]).light(light);
                let look = Look::new(amber).edge([hex(0xffb057), amber, hex(0xf88008), hex(0xffb057)], 6.0);
                Face { look, press: opens("messages.openChat", What::Chat(p.id)), body: head(tag, row(said, vec![])) }
            }
            Card::Note { title, body } => note(title, body, light),
            Card::Comment { by, text, at, more, .. } => self.comment(by, text, at, more, light, moments, cx),
            Card::NoteInvite { id, owner, title, at } => {
                let title = orbiterm_notes::secrets::veil(&title);
                let title = if title.trim().is_empty() { t("messages.noteInvite.fallback") } else { title.to_string() };
                let m = moments.read(cx);
                let off = m.answering.is_some();
                let from = who(m, &owner);
                let (a, b) = (id.clone(), id);
                let yes = self.button("accept", "messages.accept", true, off, move |m, cx| m.answer_note(a.clone(), true, cx));
                let no = self.button("decline", "messages.decline", false, off, move |m, cx| m.answer_note(b.clone(), false, cx));
                let said = styled_as(&t("messages.noteInvite.text"), &[("name", &owner.handle()), ("title", &title)], c("accent-soft"), FontWeight::NORMAL);
                let accent = c("accent");
                let tag = Tag::new(tag_words(&t("messages.noteInvite.tag")), accent).light(light);
                let body = div()
                    .child(head(tag, row(from, end(Some(at), vec![self.close(accent)]))))
                    .child(words(said.into_any_element()))
                    .child(div().flex().gap(u(8.0)).pt(u(6.0)).px(u(12.0)).pb(u(12.0)).child(yes).child(no));
                Face { look: Look::new(accent), press: None, body }
            }
            Card::EnvInvite { id, from, title, files, vars, at } => Face { look: Look::new(c("accent")), press: None, body: self.env(id, from, title, files, vars, at, moments, cx) },
            Card::Clash => {
                let red = c("red");
                let look = Look::new(red).edge([red, c("amber"), red], 2.4);
                let Some((k, more)) = moments.read(cx).clash_face.clone() else { return Face { look, press: None, body: div() } };
                let mut both = tp("messages.clash.both", &[("chats", &names(&k.chats))]);
                if more > 0 {
                    both += &format!(" \u{b7} {}", tp("messages.clash.more", &[("count", &more.to_string())]));
                }
                let said = whose().child(div().flex_none().child(k.file)).child(small(both, light));
                let tag = Tag::new(tag_words(&t("messages.clash.tag")), red).light(light);
                let path = words(div().child(k.path).into_any_element()).pb(u(11.0)).text_size(u(10.8)).text_color(c("dim"));
                let body = div().child(head(tag, row(said, end(None, vec![self.close(red)])))).child(path);
                Face { look, press: opens("messages.clash.title", What::Clash), body }
            }
            Card::Fired => self.fired(light, moments, cx),
        }
    }

    fn comment(&self, by: Person, text: String, at: i64, more: i64, light: f32, moments: &Entity<Moments>, cx: &mut Context<Self>) -> Face {
        let accent = c("accent");
        let m = moments.read(cx);
        let f = m.world.friend(&by.id);
        let p = f.map_or(&by, |f| &f.who).clone();
        let name = f.and_then(|f| f.nick.clone()).unwrap_or_else(|| by.some_name());
        let mut tag = div().flex().items_center().gap(u(6.0)).child(icon(BUBBLE, 13.0 / orbiterm_ui::TEXT, c("ink"))).child(tag_words(&t("messages.comment.tag")));
        if more > 0 {
            let others = tp("messages.comment.more", &[("count", &more.to_string()), ("n", &more.to_string())]);
            tag = tag.child(div().id("more").ml(u(1.0)).px(u(5.0)).rounded(u(8.0)).bg(black().opacity(0.28)).text_color(white()).text_size(u(9.8)).line_height(relative(1.5)).tooltip(tip(others)).child(format!("+{more}")));
        }
        let place = whose().text_color(c("txt2")).font_weight(FontWeight::NORMAL).child(t("messages.comment.where"));
        let picture = Badged { side: 44.0, letter: 18.0, mark: 22.0, out: 6.0, ground: c("glass-top"), shadows: vec![ring(c("surface"), 2.0, false), ring(ca("accent", 0.55), 1.0, true)] };
        let quote = (!text.is_empty()).then(|| div().mt(u(3.0)).text_size(u(12.5)).line_height(relative(1.45)).text_color(c("txt2")).child(quoted(&text)));
        let body = div()
            .flex()
            .gap(u(12.0))
            .pt(u(12.0))
            .px(u(12.0))
            .pb(u(13.0))
            .child(picture.view(p.avatar.as_deref(), &name, p.level, icon(BUBBLE, 13.0 / orbiterm_ui::TEXT, accent), cx))
            .child(div().flex_1().min_w_0().child(line(tp("messages.comment.line", &[("name", &name)]), 14.0)).children(quote));
        let head = head(Tag::new(tag, accent).light(light), row(place, end(Some(at), vec![self.close(accent)])));
        Face { look: Look::new(accent), press: opens("messages.comment.title", What::Comments), body: div().child(head).child(body) }
    }
}

/// The developer's notice. The page cuts its words where one line of the strip ends, in the middle of a letter when they are
/// longer; here such words go under the strip.
fn note(title: String, body: String, light: f32) -> Face {
    let accent = c("accent");
    let sub = match body.char_indices().nth(110) {
        _ if body.is_empty() => t("messages.note.from"),
        Some((at, _)) => format!("{}\u{2026}", &body[..at]),
        None => body,
    };
    let (look, press) = (Look::new(accent), opens("messages.note.title", What::Notifications));
    let mark = t("messages.note.tag");
    let plate = tag_words(&mark);
    // Letters are 0.6 of their size wide; the plate, the gaps and the strip's end take the rest.
    let long = |s: &str, one: f32| s.chars().count() as f32 * one;
    if long(&title, 7.2) + long(&sub, 6.0) + long(&mark, 7.22) <= 372.0 - 49.0 {
        let said = whose().child(div().flex_none().child(title)).child(small(sub, light));
        return Face { look, press, body: head(Tag::strip(plate, accent).light(light), row(said, vec![])) };
    }
    let strip = head(Tag::new(plate, accent).light(light), row(whose().child(one_line(title)), vec![]));
    Face { look, press, body: div().flex().flex_col().child(strip).child(div().px(u(12.0)).pt(u(7.0)).pb(u(10.0)).text_color(c("txt2")).child(sub)) }
}

/// `.mb-text`.
fn words(said: AnyElement) -> Div {
    div().pt(u(9.0)).px(u(12.0)).pb(u(4.0)).text_size(u(13.0)).line_height(relative(1.45)).text_color(c("hi")).child(said)
}

/// A card's one bold line.
fn line(text: String, size: f32) -> Div {
    div().text_size(u(size)).line_height(relative(1.35)).font_weight(FontWeight::BOLD).text_color(c("hi")).child(text)
}
