//! The second row of a terminal window's head: the chat's figures and what it does now, and the window's buttons.
use super::signs::{self, Sign};
use super::{Facts, act, copies_reply, env_facts, faint, folder, frame, keyed, pin, starred};
use crate::home::panels::cat_color;
use crate::hub::Hub;
use crate::ui::scope::cpx;
use crate::ui::{self, c, ca, fmt, hand, one_line};
use crate::workspace::Workspace;
use gpui::prelude::*;
use gpui::*;
use orbiterm_base::{now_ms, t, tp};
use orbiterm_engine::view::SessionBrief;
use orbiterm_model::streamer;

pub(super) fn row(f: &Facts, front: &Facts, per_tab: bool, split: bool, color: Hsla, cx: &mut Context<Workspace>) -> Div {
    // The row's own ground is as high as its buttons; its lines run over them.
    let line = |top: f32, strength: f32| div().absolute().left_0().right_0().top(cpx(top)).h(cpx(1.0)).bg(color.opacity(strength));
    let row = div().relative().flex().items_center().gap(cpx(14.0)).h(cpx(30.0)).px(cpx(12.0)).text_size(cpx(10.5)).text_color(faint());
    let (told, buttons) = (figures(f, color, per_tab, split), buttons(f, front, per_tab, split, color, cx));
    if hand::own() {
        return row.child(told).children(buttons).child(line(29.0, 1.0).bg(ui::line()));
    }
    row.child(div().absolute().left_0().right_0().top(cpx(5.0)).h(cpx(20.0)).bg(black().opacity(0.16)))
        .child(told)
        .children(buttons)
        .child(line(5.0, 0.18))
        .child(line(24.0, 0.35))
}

/// A chat's figures and what it does now, or what the terminal is. In a narrow window what matters less isn't there.
fn figures(f: &Facts, color: Hsla, per_tab: bool, split: bool) -> Div {
    let width = f.width * ui::TEXT;
    let row = div().flex().flex_1().min_w_0().h_full().items_center().gap(cpx(14.0)).overflow_hidden().whitespace_nowrap();
    let Some(b) = &f.brief else {
        let text = match f.starting {
            Some(ai) => tp("chat.hud.starting", &[("ai", ai)]),
            None => tp("chat.hud.terminalIn", &[("dir", &folder(f))]),
        };
        return row.child(one_line(text));
    };
    // Each has room from this width up, beside the ones that matter more and all the buttons.
    let (cost, counted, model, spark) = (width >= 570.0, width >= 780.0, width >= 870.0, width >= 980.0);
    row.when(!per_tab, |d| d.child(context_told(b)))
        .when(!b.model.is_empty() && model && !split, |d| {
            let effort = if b.effort.is_empty() { String::new() } else { format!(" · {}", b.effort) };
            d.child(div().flex_none().child(format!("{}{effort}", b.model)))
        })
        // Only Claude's is priced: another AI would show a $0 it didn't cost.
        .when(!b.id.starts_with("ai:") && cost && !split, |d| d.child(div().flex_none().text_color(c("amber")).font_weight(FontWeight::SEMIBOLD).child(fmt::usd(b.cost))))
        .when(!per_tab && counted, |d| {
            let agents = (b.agents_running > 0).then(|| div().text_color(c("violet")).font_weight(FontWeight::SEMIBOLD).child(format!(" · ⤷{}", b.agents_running)));
            d.child(counts(b).children(agents))
        })
        .when(!b.action_name.is_empty() && !split, |d| d.child(action(b)))
        .child(div().flex_1().min_w(cpx(6.0)))
        .when(!b.spark.is_empty() && spark && !split, |d| d.child(bars(&b.spark, color)))
}

fn context_told(b: &SessionBrief) -> Div {
    let light = BoxShadow { color: ca("accent", 0.7), offset: point(px(0.0), px(0.0)), blur_radius: cpx(8.0), spread_radius: px(0.0), inset: false };
    let bar = context(b, (110.0, 6.0)).child(div().absolute().inset_0().w(relative(share(b))).shadow(vec![light]));
    let of = if b.ctx_max > 0.0 { format!(" / {}", fmt::tokens(b.ctx_max)) } else { String::new() };
    div().flex().flex_none().items_center().gap(cpx(6.0)).child(t("chat.hud.ctx")).child(bar).child(div().text_color(c("txt")).child(format!("{}{of}", fmt::tokens(b.ctx as f64))))
}

fn share(b: &SessionBrief) -> f32 {
    if b.ctx_max > 0.0 { (b.ctx as f64 / b.ctx_max).clamp(0.0, 1.0) as f32 } else { 0.0 }
}

/// How full the chat's context is, as a bar so many points wide and high.
pub fn context(b: &SessionBrief, (width, high): (f32, f32)) -> Div {
    let place = div().relative().flex_none().w(cpx(width));
    let color = c(if share(b) < 0.5 { "accent" } else if share(b) < 0.8 { "amber" } else { "red" });
    let rail = if width >= 90.0 { hand::Rail(10.0, 7.0) } else { hand::Rail(4.0, 5.0) };
    if let Some(bar) = hand::bar(share(b), color, rail) {
        return place.h(cpx(if hand::blocks() { 7.0 } else { 8.0 })).child(bar);
    }
    let full = div().h_full().w(relative(share(b))).bg(linear_gradient(90.0, linear_color_stop(c("accent"), 0.0), linear_color_stop(c("amber"), 1.0)));
    place.h(cpx(high)).bg(white().opacity(0.08)).child(full)
}

pub fn counts(b: &SessionBrief) -> Div {
    let n = |n: i64, color: Hsla| div().font_weight(FontWeight::SEMIBOLD).text_color(color).child(n.to_string());
    let word = |key: &str, end: &str| div().text_color(faint()).child(format!(" {}{end}", t(key)));
    div()
        .flex()
        .flex_none()
        .child(n(b.tools, c("txt")))
        .child(word("chat.hud.tools", " · "))
        .child(n(b.web, c("txt")))
        .child(word("chat.hud.web", " · "))
        .child(n(b.errors, c(if b.errors > 0 { "red" } else { "txt" })))
        .child(word("chat.hud.err", ""))
}

/// The call it is at, and since when.
fn action(b: &SessionBrief) -> Div {
    let label = if streamer::on() { streamer::call(&b.action_cat, &b.action_label) } else { b.action_label.clone() };
    div()
        .flex()
        .min_w_0()
        .overflow_hidden()
        .gap(cpx(5.0))
        .child(div().flex_none().text_color(cat_color(&b.action_cat)).font_weight(FontWeight::BOLD).child(format!("▸ {}", b.action_name)))
        .child(one_line(label).text_color(c("txt")))
        .child(div().flex_none().child(fmt::duration(now_ms() - b.action_since)))
}

/// Its last minutes, a bar for each.
fn bars(values: &[i64], color: Hsla) -> Div {
    if hand::blocks() {
        return div().flex_none().w(cpx(96.0)).h(cpx(18.0)).child(hand::dots(values.iter().map(|v| *v as f64).collect(), color, false));
    }
    let most = values.iter().copied().max().unwrap_or(1).max(1) as f32;
    div().flex().flex_none().items_end().w(cpx(96.0)).h(cpx(18.0)).children(values.iter().map(|v| {
        let high = if *v > 0 { (*v as f32 / most * 16.0).max(3.0) } else { 2.0 };
        div().flex_1().px(cpx(0.5)).child(div().h(cpx(high)).child(hand::column(color.opacity(if *v > 0 { 0.85 } else { 0.18 }))))
    }))
}

enum Face {
    Sign(Sign),
    Word(String),
}

/// A button of the row: `active` it is filled with its colour, `dot` marks something to look at.
fn square(id: &'static str, face: Face, active: bool, dot: bool, help: String, color: Hsla) -> Stateful<Div> {
    let (ink, over, ground) = match (hand::own(), active) {
        (false, true) => (c("ink"), c("ink"), color),
        (false, false) => (c("dim"), c("hi"), transparent_black()),
        (true, true) if hand::blocks() => (c("ink"), c("ink"), hand::on()),
        (true, true) => (hand::on(), hand::on(), hand::pick(0.0)),
        (true, false) => (c("txt2"), hand::on(), transparent_black()),
    };
    let color = if hand::own() && active { hand::on() } else { color };
    let light = BoxShadow { color: color.opacity(if active { 0.6 } else { 0.12 }), offset: point(px(0.0), px(0.0)), blur_radius: cpx(12.0), spread_radius: px(0.0), inset: false };
    let (wide, face) = match face {
        Face::Sign(sign) => (24.0, sign.draw(ink).group_hover(id, |s| s.text_color(over)).into_any_element()),
        Face::Word(word) => (34.0, div().text_size(cpx(10.0)).font_weight(FontWeight::BOLD).child(word).into_any_element()),
    };
    div()
        .id(id)
        .group(id)
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .w(cpx(wide))
        .h(cpx(20.0))
        .bg(ground)
        .text_color(ink)
        .cursor_pointer()
        .hover(|s| if hand::own() && !active { s.text_color(over).bg(hand::touch(0.0)) } else { s.text_color(over).shadow(vec![light]) })
        .aria_label(SharedString::from(help.clone()))
        .tooltip(ui::tip(help))
        .child(face)
        .child(frame(color.opacity(if active { 1.0 } else { hand::either(0.4, 0.55) })).group_hover(id, |s| s.border_color(color).text_color(color)))
        .when(dot, |d| d.child(div().absolute().top(cpx(-2.0)).right(cpx(-2.0)).size(cpx(6.0)).rounded_full().bg(c("amber"))))
}

/// The buttons at the row's end. With split panes each pane's bar has its own (each may run in another folder).
fn buttons(f: &Facts, front: &Facts, per_tab: bool, split: bool, color: Hsla, cx: &mut Context<Workspace>) -> Vec<Stateful<Div>> {
    let mut all = Vec::new();
    let terminal = f.status() == "terminal";
    let ai = if cfg!(windows) { f.brief.is_some() } else { !terminal };
    if ai && !split && f.brief.as_ref().is_none_or(copies_reply) {
        all.push(square("copy-reply", Face::Sign(signs::COPY), false, false, keyed("chat.help.copyReply", "copyReply"), color).on_click(act(f.id, Workspace::copy_reply, cx)));
    }
    if ai && !split {
        all.push(square("read-reply", Face::Word(t("chat.reader.button")), false, false, keyed("chat.help.speedRead", "speedRead"), color).on_click(act(front.id, Workspace::speed_read, cx)));
    }
    if !split || front.env_open {
        let env = env_facts(front, cx);
        all.push(square("env", Face::Word("env".into()), front.env_open, env.dot, env_help(front, env.unsaved), c("amber")).on_click(act(front.id, Workspace::env_files, cx)));
    }
    if !per_tab && (ai || !cfg!(windows)) {
        let starred = starred(f.brief.as_ref(), Hub::global(cx).read(cx));
        let help = t(match (cfg!(windows), starred) {
            (true, true) => "chat.star.on",
            (true, false) => "chat.star.off",
            (false, true) => "chat.help.favRemove",
            (false, false) => "chat.help.favAdd",
        });
        all.push(square("star", Face::Sign(if starred { signs::STAR_FILL } else { signs::STAR }), starred, false, help, c("amber")).on_click(act(f.id, Workspace::star, cx)));
    }
    let pinned = crate::pin::is(cx.entity_id(), cx);
    let help = t(if pinned { "chat.help.pinOff" } else { "chat.help.pinOn" });
    all.push(square("pin", Face::Sign(if pinned { signs::PIN_FILL } else { signs::PIN }), pinned, false, help, color).on_click(act(f.id, pin, cx)));
    // With two or more tabs the × of each chip ends that tab, and each pane's bar has its own end: the window's would be ambiguous.
    if !per_tab {
        let end = t(if cfg!(windows) { "chat.help.endTerminalWin" } else if !terminal { "chat.help.endChat" } else { "chat.help.endTerminal" });
        all.push(square("end", Face::Sign(signs::POWER), false, false, end, c("red")).on_click(act(f.id, Workspace::ask_end, cx)));
    }
    all
}

/// What the env button says. Open, it goes back to the terminal; Windows names its own keys (Ctrl+Shift+E), as env.js does.
fn env_help(f: &Facts, unsaved: bool) -> String {
    if f.env_open {
        return t(if cfg!(windows) { "env.tip.back" } else { "chat.help.envBack" });
    }
    let more = if unsaved { t("chat.help.envUnsaved") } else { String::new() };
    format!("{}{more}", t(if cfg!(windows) { "env.tip.open" } else { "chat.help.env" }))
}
