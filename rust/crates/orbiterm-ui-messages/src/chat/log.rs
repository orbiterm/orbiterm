//! A conversation as the two themes write it: a log. Each line has its time, dim, before it, and a rule in its writer's colour:
//! theirs is sky, yours the accent, with a `>` before it in LuNiZz.
use super::*;
use orbiterm_ui::{glyphs, hair};

/// Where the words begin, and the rule before them.
pub(super) const GUTTER: f32 = 48.0;
const RULE: f32 = 40.0;

/// Whose line it is, in the log's colours.
pub(super) fn writer(mine: bool) -> Hsla {
    c(if mine { "accent" } else { "sky" })
}

/// ── a day ────
pub(super) fn day_rule(at: i64, top: f32) -> Div {
    let row = div().flex().items_center().h(u(18.0)).mt(u(top)).mb(u(6.0)).gap(u(8.0)).text_size(u(12.0)).whitespace_nowrap().text_color(c("amber"));
    row.child(hand::dashes().flex_none().w(u(32.0))).child(data::day_line(at)).child(div().flex_1().child(hand::dashes()))
}

pub(super) fn new_marker(top: f32) -> Div {
    let line = || div().h(px(1.0)).bg(c("warn"));
    let text = orbiterm_ui::shape::upper(&t("messages.newMessages"));
    let row = div().flex().items_center().gap(u(8.0)).mt(u(top)).mb(u(2.0)).text_size(u(12.0)).line_height(u(18.0)).font_weight(FontWeight::BOLD).whitespace_nowrap().text_color(c("warn"));
    row.child(line().flex_none().w(u(32.0))).child(orbiterm_ui::shape::spaced(&text, 0.06)).child(line().flex_1())
}

/// A rocket or a nudge: a line of the log with its mark in the times' column.
pub(super) fn system_row(rocket: bool, mine: bool, at: i64, name: &str, top: f32, shake: (f32, f32)) -> Div {
    let key = format!("messages.sys.{}{}", if rocket { "atk" } else { "ndg" }, if mine { ".mine" } else { "" });
    let mark = div().relative().left(u(shake.0 * 0.5)).top(u(shake.1 * 0.5)).flex().flex_none().justify_end().w(u(36.0)).mr(u(GUTTER - 36.0));
    let mark = if rocket { mark.text_color(c("warn")).child(glyphs::sign("rocket", "🚀", 16.0)) } else { mark.text_color(c("violet")).child(parts::drawing(NUDGE, 16.0)) };
    let words = ui::tagged::styled_as(&t(&key), &[("name", name)], writer(mine), FontWeight::BOLD);
    let time = div().id(SharedString::from(format!("s-{at}"))).flex_none().ml(u(8.0)).text_size(u(11.0)).line_height(u(18.0)).text_color(c("txt3")).tooltip(ui::tip(data::full(at))).child(data::clock(at));
    div().flex().items_center().min_w_0().mt(u(top)).mb(u(4.0)).pr(u(8.0)).child(mark).child(div().min_w_0().text_size(u(12.0)).line_height(u(18.0)).text_color(c("txt3")).child(words)).child(time)
}

/// A line of dashes where a word is on its way.
pub(super) fn dashed_word(width: impl Into<Length> + Clone) -> Div {
    div().w(width).child(hand::dashes())
}

/// The square of a picture that is on its way.
pub(super) fn dashed_face(side: f32) -> Div {
    div().flex_none().size(u(side)).border_1().border_dashed().border_color(hair())
}

/// Three blocks of lines while a conversation loads.
pub(super) fn skeleton() -> AnyElement {
    let blocks: [(f32, &[f32]); 3] = [(92.0, &[0.64, 0.38]), (70.0, &[0.52]), (84.0, &[0.72, 0.58, 0.3])];
    let block = |(name, lines): (f32, &[f32])| {
        let words = div().flex().flex_col().flex_1().min_w_0().gap(u(17.0)).pt(u(11.0)).child(dashed_word(u(name)));
        div().flex().w_full().gap(u(GUTTER - 32.0)).pl(u(8.0)).child(dashed_face(24.0)).child(words.children(lines.iter().map(|w| dashed_word(relative(*w)))))
    };
    div().flex().flex_col().w_full().gap(u(20.0)).pt(u(14.0)).pl(u(14.0)).pr(u(6.0)).children(blocks.into_iter().map(block)).into_any_element()
}

/// What lies behind a message, and the marks before it: its ground, its writer's rule, its time.
pub(super) struct Under {
    pub mine: bool,
    pub at: i64,
    pub over: bool,
    pub failed: bool,
    /// A click on a quote led to it a moment ago.
    pub led_to: bool,
}

impl Under {
    pub fn pieces(self) -> Vec<Div> {
        let ground = match (self.led_to, self.over) {
            (true, _) => hand::pick(0.0),
            (_, true) => if hand::blocks() { ca("rule", 0.2) } else { hand::touch(0.0) },
            _ if hand::blocks() && self.mine => ca("accent", 0.12),
            _ if hand::blocks() => Hsla::from(rgb(0x60a5ff)).opacity(0.08),
            _ => transparent_black(),
        };
        let rule = if self.failed { c("red") } else { writer(self.mine).opacity(if hand::blocks() { 1.0 } else { 0.6 }) };
        let time = div().absolute().left_0().top(u(2.0)).w(u(36.0)).flex().justify_end().whitespace_nowrap().text_size(u(11.0)).line_height(u(14.0)).text_color(c("txt3")).child(data::gutter(self.at));
        let mut all = vec![
            div().absolute().top_0().bottom_0().right_0().left(if hand::blocks() { u(RULE) } else { u(0.0) }).bg(ground),
            div().absolute().top_0().bottom_0().left(u(RULE)).w(px(if hand::blocks() { 2.0 } else { 1.0 })).bg(rule),
            time,
        ];
        if self.mine && hand::characters() {
            all.push(div().absolute().top_0().left(u(GUTTER)).text_size(u(12.0)).line_height(u(18.0)).font_weight(FontWeight::BOLD).text_color(writer(true)).child(">"));
        }
        all
    }

    /// Where its words begin.
    pub fn inset(mine: bool) -> f32 {
        GUTTER + if mine && hand::characters() { 14.0 } else { 0.0 }
    }
}

/// The message another one answers, or the one that is being answered: behind a line at its left.
pub(super) fn quoted(who: String, text: String) -> Div {
    let name = div().font_weight(FontWeight::BOLD).text_color(c("amber")).child(who);
    div().relative().flex().flex_col().min_w_0().max_w_full().px(u(8.0)).text_size(u(12.0)).line_height(u(18.0)).children(hand::beside(c("amber"))).child(name).child(one_line(text).text_color(c("txt3")))
}

/// One of the three tools beside the field: its sign alone.
pub(super) fn tool(tool: Stateful<Div>, on: bool, still: bool) -> Stateful<Div> {
    let tool = tool.w(u(34.0)).rounded_none().bg(transparent_black()).text_color(c(if still { "txt3" } else { "txt2" }));
    match on {
        true => tool.bg(hand::pick(0.0)).text_color(hand::on()),
        false if still => tool,
        false => tool.hover(|s| s.text_color(hand::on())),
    }
}

/// How much of a nudge's wait is left: a bar under its seconds.
pub(super) fn wait_bar(share: f32) -> Div {
    div().absolute().left(u(5.0)).bottom(u(7.0)).w(u(24.0)).h(u(4.0)).children(hand::bar(share, c("amber"), hand::Rail(3.0, 4.0)))
}

/// The send button: `[ ]` round its arrow.
pub(super) fn send(button: Stateful<Div>, can_send: bool) -> Stateful<Div> {
    let button = button.h(u(32.0)).w(u(40.0)).mx_0().my(u(7.0));
    if can_send { button.text_color(c("accent")).as_main_key().hover(|s| s.as_main_key_over()) } else { button.text_color(c("txt3")).as_key() }
}
