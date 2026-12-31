//! Who fired at you (`.mb.fired`): one rocket with what you two said last, or a row for each of several.

use super::*;
use crate::attack::mmss;
use crate::fire::{fire_back, shield_chip};
use crate::world::Hit;
use orbiterm_ui::fmt::{clip, passed, time_of_day};
use orbiterm_ui::icons;

const AMBER: u32 = 0xffb020;
const HOT: u32 = 0xff6a1a;
const ROCKET: &str = "\u{1F680}";

fn tag(text: String, light: f32) -> Tag {
    Tag::new(tag_words(&text), hex(AMBER)).ink(hex(0x1a0d00)).glow(warm()).light(light)
}

/// What the card is lit in.
fn warm() -> Hsla {
    hand::either(hex(HOT), c("warn"))
}

/// `.fd-pic`: somebody's picture with the rocket on its corner; small in a row.
fn pictured(url: Option<&str>, name: &str, level: i64, small: bool, cx: &mut App) -> Div {
    let hot = hex(HOT);
    let mut shadows = vec![ring(c("surface"), if small { 1.5 } else { 2.0 }, false), ring(hot.opacity(0.9), if small { 2.5 } else { 3.0 }, false)];
    let (side, letter, mark, out, size) = if small { (28.0, 12.0, 15.0, 5.0, 8.0) } else { (44.0, 18.0, 22.0, 6.0, 12.0) };
    if !small {
        shadows.push(notice::light(hot.opacity(0.6), 12.0));
    }
    // The first of css's shadows lies on top.
    shadows.reverse();
    Badged { side, letter, mark, out, ground: hex(0x1c0d04), shadows }.view(url, name, level, if hand::own() { glyphs::sign("rocket", ROCKET, if small { 8.0 } else { 16.0 }).text_color(warm()) } else { div().text_size(u(size)).child(ROCKET) }, cx)
}

/// What you call who fired: your nickname for them, else their name.
fn name_of(m: &Moments, h: &Hit) -> String {
    let name = m.world.friend(&h.fid).map(|f| f.short()).or_else(|| h.nick.clone()).unwrap_or_else(|| h.from.name.clone());
    if name.is_empty() { t("messages.fired.friend") } else { name }
}

/// `.fd-foot`: your shield at the left, Fire back at the right.
fn foot(shield: Option<AnyElement>, fire: Option<AnyElement>) -> Div {
    div().flex().flex_wrap().items_center().justify_between().gap_x(u(12.0)).gap_y(u(8.0)).pt(u(10.0)).px(u(12.0)).pb(u(12.0)).children(shield).children(fire)
}

impl Corner {
    pub(super) fn fired(&self, light: f32, moments: &Entity<Moments>, cx: &mut Context<Self>) -> Face {
        let hot = warm();
        let look = Look::new(hot).edge([hot, hex(AMBER), hex(0xff3d1a), hot], 6.0).loud();
        let hits = moments.read(cx).hits_face.clone();
        let Some(first) = hits.first().cloned() else { return Face { look, press: None, body: div() } };
        let shield_say = match moments.read(cx).shield_left() {
            left if left > 0 => tp("messages.fired.shield", &[("clock", &mmss(left))]),
            _ => String::new(),
        };
        if hits.len() == 1 {
            let (press, body) = self.one(&first, &shield_say, light, moments, cx);
            return Face { look, press, body };
        }
        Face { look, press: None, body: self.many(&hits, &shield_say, light, moments, cx) }
    }

    fn one(&self, h: &Hit, shield_say: &str, light: f32, moments: &Entity<Moments>, cx: &mut Context<Self>) -> (Option<(String, Press)>, Div) {
        let hot = warm();
        let (name, avatar, level, last, from) = {
            let m = moments.read(cx);
            let f = m.world.friend(&h.fid);
            let p = f.map_or(&h.from, |f| &f.who);
            let (avatar, level) = looks(m, &h.fid);
            (name_of(m, h), avatar, level, f.and_then(|f| f.last.clone()), who(m, p))
        };
        let meta = match last {
            Some((said, at, mine)) if !said.is_empty() => styled(&t(if mine { "messages.last.you" } else { "messages.last.them" }), &[("said", &clip(&said, 120)), ("ago", &passed(at as f64))]).into_any_element(),
            _ => div().child(t("messages.last.none")).into_any_element(),
        };
        let open = |fid: String| move |m: &mut Moments, cx: &mut Context<Moments>| m.open_chat_of_hit(&fid, cx);
        let expand = notice::button("expand", t("messages.openChat"), hot, orbiterm_ui::picture(icons::EXPAND).size(u(hand::either(13.0, 16.0))).text_color(c(hand::either("dim", "txt2")))).on_click(self.act(open(h.fid.clone())));
        let shield = shield_chip(cx);
        let body = div()
            .child(head(tag(t("messages.fired.tag"), light), row(from, end(Some(h.at), vec![expand, self.close(hot, cx)]))))
            .child(
                div().flex().items_center().gap(u(12.0)).pt(u(12.0)).px(u(12.0)).pb(u(4.0)).child(pictured(avatar.as_deref(), &name, level, false, cx)).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(line(tp("messages.fired.line", &[("name", &name)]), 14.0))
                        .child(div().mt(u(2.0)).truncate().text_size(u(12.0)).text_color(c("txt3")).child(meta)),
                ),
            )
            .child(foot(shield, Some(fire_back(&h.fid, &name, false))));
        let aria = tp("messages.fired.aria", &[("name", &name), ("ago", &passed(h.at as f64)), ("shield", shield_say)]);
        (Some((t("messages.openChat"), Box::new(open(h.fid.clone())))), div().child(div().id("fired-card").aria_label(aria).child(body)))
    }

    fn many(&self, hits: &[Hit], shield_say: &str, light: f32, moments: &Entity<Moments>, cx: &mut Context<Self>) -> Div {
        let hot = warm();
        let oldest = hits.iter().map(|h| h.at).min().unwrap_or_default();
        let since = whose().child(small(tp("messages.fired.since", &[("clock", &time_of_day(oldest as f64))]), light));
        let mut rows = div().flex().flex_col().pt(u(6.0)).px(u(6.0));
        for (i, h) in hits.iter().enumerate() {
            let (name, avatar, level) = {
                let m = moments.read(cx);
                let (avatar, level) = looks(m, &h.fid);
                (name_of(m, h), avatar, level)
            };
            let fid = h.fid.clone();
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
                    .when(i > 0 && hand::own(), |d| d.relative().children(hand::parting()))
                    .when(i > 0 && !hand::own(), |d| d.border_t_1().border_color(hot.opacity(0.14)))
                    .hover(|s| s.bg(hand::either(hot.opacity(0.1), hand::touch(0.1))))
                    .aria_label(tp("messages.fired.rowAria", &[("name", &name), ("ago", &passed(h.at as f64))]))
                    .tooltip(tip(tp("messages.fired.openWith", &[("name", &name)])))
                    .on_click(self.act(move |m, cx| m.open_chat_of_hit(&fid, cx)))
                    .child(pictured(avatar.as_deref(), &name, level, true, cx))
                    .child(div().flex_1().min_w_0().truncate().child(line(tp("messages.fired.row", &[("name", &name)]), 13.0)))
                    .child(div().flex_none().text_size(u(11.0)).text_color(c("txt3")).child(passed(h.at as f64)))
                    .child(fire_back(&h.fid, &name, true)),
            );
        }
        let tag = tag(tp("messages.fired.manyTag", &[("count", &hits.len().to_string())]), light);
        let who = names(&hits.iter().map(|h| name_of(moments.read(cx), h)).collect::<Vec<_>>());
        let aria = format!("{} {shield_say}", tp("messages.fired.many", &[("count", &hits.len().to_string()), ("names", &who)])).trim().to_owned();
        let shield = shield_chip(cx);
        div().child(div().id("fired-card").aria_label(aria).child(head(tag, row(since, end(None, vec![self.close(hot, cx)])))).child(rows).child(foot(shield, None)))
    }
}
